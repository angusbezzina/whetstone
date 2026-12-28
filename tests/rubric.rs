//! A way down for rubrics: what is known of each criterion, the calibration
//! a person records, and a criterion that graduates into a hard rule its own
//! examples prove. `WH_TODAY` sets the date of each command.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{json, Value};
use whetstone::domain::ActorKind;
use whetstone::service::{ChangeKind, ChangeRequest, CommandService, ServiceRequest};

const TODAY: &str = "2026-12-28";
const LATER: &str = "2027-02-10";
const RULEBOOK: &str = "whetstone/rulebook.json";
const RUBRIC: &str = "rule.tidy";
const HARD: &str = "rule.no-dbg";
const QUERY: &str = r#"((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))"#;

struct Repo {
    _temp: tempfile::TempDir,
    root: PathBuf,
}

fn criterion(question: &str) -> Value {
    json!({"question": question, "examples": [
        {"input": "good", "expected": "pass", "reason": "Yes."},
        {"input": "bad", "expected": "flag", "reason": "No."}
    ]})
}

/// A rubric rule with these criteria and, given, other enforcer fields.
fn rubric(criteria: Vec<Value>, fields: Value) -> Value {
    let mut rule = json!({
        "id": RUBRIC,
        "statement": "Changes are tidy.",
        "rationale": "Readers pay for the rest.",
        "strength": "should",
        "enforcer": {"kind": "rubric", "scope": "the diff", "criteria": criteria},
        "source": {"kind": "owner"},
        "paths": ["src/**"],
        "review_by": "2027-01-27"
    });
    for (key, value) in fields.as_object().expect("fields") {
        rule["enforcer"][key] = value.clone();
    }
    rule
}

/// A must rule against `dbg!`, proven by its two examples.
fn no_dbg() -> Value {
    json!({
        "id": HARD,
        "statement": "No dbg! is left.",
        "rationale": "Unfinished.",
        "strength": "must",
        "enforcer": {"kind": "ast", "query": QUERY, "language": "rust"},
        "examples": [
            {"input": "fn f() { dbg!(1); }", "expected": "flag", "reason": "Left in."},
            {"input": "fn f() {}", "expected": "pass", "reason": "Clean."}
        ],
        "source": {"kind": "owner"},
        "paths": ["src/**"]
    })
}

/// The criterion a tool can answer: two source anchors a correction added
/// and two in prose.
fn dbg_criterion() -> Value {
    json!({"question": "Is every debug print gone?", "examples": [
        {"input": "no debug output", "expected": "pass", "reason": "Yes."},
        {"input": "fn a() { dbg!(2); }", "expected": "flag", "reason": "Left.", "path": "src/a.rs", "escaped": "patch"},
        {"input": "prints its state", "expected": "flag", "reason": "No."},
        {"input": "fn a() { log(2); }", "expected": "pass", "reason": "Logged.", "path": "src/a.rs", "escaped": "patch"}
    ]})
}

fn left(count: usize) -> Value {
    (0..count)
        .map(|index| json!({"question": format!("Gone {index}?"), "rule": "rule.gone"}))
        .collect()
}

impl Repo {
    fn new(rules: Vec<Value>) -> Self {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().join("project");
        std::fs::create_dir_all(root.join("src")).expect("project");
        std::fs::create_dir_all(root.join("whetstone/checks")).expect("checks");
        let repo = Self { _temp: temp, root };
        repo.git(&["init", "--quiet", "-b", "main"]);
        repo.git(&["config", "user.name", "Owner"]);
        repo.git(&["config", "user.email", "owner@example.invalid"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        repo.write("src/lib.rs", "pub fn run() {}\n");
        repo.write_rules(rules);
        repo.commit("base");
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(&self.root)
            .output()
            .expect("git");
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).expect("utf-8")
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "--quiet", "-m", message]);
    }

    fn write(&self, path: &str, text: &str) {
        std::fs::write(self.root.join(path), text).expect("write");
    }

    fn write_rules(&self, rules: Vec<Value>) {
        let book = json!({
            "schema": "whetstone.rulebook.v1",
            "purpose": {"statement": "Ship."},
            "principles": [],
            "rules": rules,
        });
        self.write(
            RULEBOOK,
            &serde_json::to_string_pretty(&book).expect("JSON"),
        );
    }

    fn run_on(&self, today: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(args)
            .current_dir(&self.root)
            .env("WH_TODAY", today)
            .output()
            .expect("whetstone")
    }

    fn on(&self, today: &str, args: &[&str]) -> Value {
        let output = self.run_on(today, &[args, &["--json"]].concat());
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{args:?}: {error}: {output:?}"))
    }

    fn change(&self, id: &str, flags: &[&str]) -> Value {
        self.on(
            TODAY,
            &[&["change", "--kind", "rule", "--record-id", id], flags].concat(),
        )
    }

    fn graduate(&self, number: usize, flags: &[&str]) -> Value {
        let spec = format!("{RUBRIC}={number}");
        self.change(HARD, &[&["--graduate", &spec], flags].concat())
    }

    /// `--graduate rule.tidy=<number>` into `id`, run by a person.
    fn graduate_as_person(&self, id: &str, number: usize, preview: bool) -> Value {
        let response = CommandService.execute(ServiceRequest::Change(ChangeRequest {
            project_dir: self.root.clone(),
            actor: ActorKind::Person,
            kind: Some(ChangeKind::Rule),
            record_id: Some(id.into()),
            graduate: Some(format!("{RUBRIC}={number}")),
            preview,
            ..ChangeRequest::default()
        }));
        serde_json::to_value(response).expect("envelope")
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.root.join(RULEBOOK)).expect("rulebook")
    }

    fn book(&self) -> Value {
        serde_json::from_str(&self.text()).expect("JSON")
    }

    fn rule(&self, id: &str) -> Value {
        self.book()["rules"]
            .as_array()
            .expect("rules")
            .iter()
            .find(|rule| rule["id"] == id)
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// Write a calibration file and record it.
    fn calibrate(&self, file: &Value) -> Value {
        let path = self.root.parent().expect("parent").join("calibration.json");
        std::fs::write(&path, file.to_string()).expect("calibration");
        self.change(RUBRIC, &["--calibration", path.to_str().expect("path")])
    }

    fn rubric_facts(&self) -> Value {
        self.on(TODAY, &["explain", RUBRIC])["data"]["rubric"].clone()
    }
}

fn refused(response: &Value) -> String {
    assert_eq!(response["state"], "needs_input", "{response:#}");
    response["blocking_questions"].to_string()
}

fn succeeded(response: &Value) {
    assert_eq!(response["state"], "success", "{response:#}");
}

fn counts(number: usize, disagree: u32, flags: u32) -> Value {
    json!({"criterion": number, "agree": 10 - disagree, "disagree": disagree,
        "flags": flags, "flags_confirmed": flags, "unsure": 0})
}

fn measured() -> Value {
    json!({"judge": "judge-1", "samples": 10,
        "criteria": [counts(1, 1, 3), counts(2, 0, 0), counts(3, 0, 4)]})
}

fn numbers(value: &Value, key: &str) -> Vec<Value> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("no list: {value}"))
        .iter()
        .map(|item| item[key].clone())
        .collect()
}

#[test]
fn a_rubric_shows_the_anchors_of_each_criterion_and_where_they_came_from() {
    let repo = Repo::new(vec![rubric(
        vec![criterion("One?"), criterion("Two?"), criterion("Three?")],
        json!({}),
    )]);
    repo.write("src/lib.rs", "pub fn run() { old(); }\n");
    repo.commit("old");
    repo.write("src/lib.rs", "pub fn run() { new(); }\n");
    repo.commit("fix");
    let written = repo.change(
        RUBRIC,
        &[
            "--from-diff",
            "HEAD",
            "--append-criterion",
            "2",
            "--rationale",
            "It is old.",
        ],
    );
    succeeded(&written);
    // The echoed command says which criterion, and the anchors where.
    let command = written["data"]["command"].as_str().expect("command");
    assert!(
        command.contains("--from-diff HEAD --append-criterion 2"),
        "{command}"
    );
    let anchors = &repo.rule(RUBRIC)["enforcer"]["criteria"][1]["examples"];
    assert_eq!(
        numbers(anchors, "path"),
        [
            Value::Null,
            Value::Null,
            json!("src/lib.rs"),
            json!("src/lib.rs")
        ]
    );

    let facts = repo.rubric_facts();
    assert_eq!(facts["calibration"], json!({"state": "never"}));
    assert_eq!(facts["graduated"], json!([]));
    assert_eq!(
        facts["criteria"][1],
        json!({"criterion": 2, "question": "Two?", "anchors": 4, "escaped": 2,
            "added_later": 2, "calibration": null})
    );
    assert_eq!(facts["criteria"][0]["added_later"], 0);

    let line = "Criterion 2: Two? 4 anchors, 2 from corrections, 2 added since it was written";
    let explained = repo.on(TODAY, &["explain", RUBRIC]);
    let text = explained["data"]["text"].as_str().expect("text");
    assert!(text.contains(&format!("\n{line}\n")), "{text}");
    let page = repo.run_on(TODAY, &["explain", RUBRIC, "--format", "markdown"]);
    let page = String::from_utf8_lossy(&page.stdout).to_string();
    assert!(page.starts_with("# `rule.tidy`\n"), "{page}");
    assert!(page.contains(&format!("\n- {line}\n")), "{page}");
    assert!(page.contains("\n- Calibration: never\n"), "{page}");

    // Another kind of rule has no such facts.
    repo.write_rules(vec![no_dbg()]);
    let hard = repo.on(TODAY, &["explain", HARD]);
    assert_eq!(hard["data"].get("rubric"), None);
    let page = repo.run_on(TODAY, &["explain", HARD, "--format", "markdown"]);
    assert!(!page.status.success());
}

#[test]
fn a_rubric_reads_with_fewer_criteria_only_when_the_rest_graduated() {
    let repo = Repo::new(vec![no_dbg()]);
    for (criteria, graduated, reads) in [
        (3, 0, true),
        (2, 0, false),
        (2, 1, true),
        (1, 1, false),
        (1, 2, true),
        (0, 3, false),
        (7, 2, true),
        (8, 0, false),
    ] {
        let criteria = (0..criteria)
            .map(|index| criterion(&format!("{index}?")))
            .collect::<Vec<_>>();
        let named = format!("{} left, {graduated} graduated", criteria.len());
        let fields = if graduated == 0 {
            json!({})
        } else {
            json!({"graduated": left(graduated)})
        };
        repo.write_rules(vec![no_dbg(), rubric(criteria, fields)]);
        let check = repo.on(TODAY, &["check"]);
        assert_eq!(check["state"] == "success", reads, "{named}: {check:#}");
    }

    // A rubric of one is handed to a host as any other, without what left
    // it or what its judge was measured at.
    repo.write_rules(vec![
        no_dbg(),
        rubric(vec![criterion("Last?")], json!({"graduated": left(2)})),
    ]);
    succeeded(&repo.calibrate(&json!({
        "judge": "judge-1", "samples": 10, "criteria": [counts(1, 1, 1)]
    })));
    let check = repo.on(TODAY, &["check"]);
    let brief = repo.on(TODAY, &["explain", "--for", "src/lib.rs"]);
    let in_brief = brief["data"]["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .find(|rule| rule["id"] == RUBRIC)
        .expect("the rubric");
    for handed in [
        &check["data"]["judgement"][0],
        &brief["data"]["rubrics"][0],
        in_brief,
    ] {
        let text = handed.to_string();
        assert!(text.contains("Last?"), "{text}");
        assert!(
            !text.contains("Gone") && !text.contains("judge-1"),
            "{text}"
        );
    }
    let gone = check["data"]["judgement"][0]["criteria"].as_array();
    assert_eq!(gone.map(Vec::len), Some(1));

    // Rewriting the rubric keeps what graduated.
    let edit = |questions: &[&str]| {
        let mut flags = vec!["--rubric-scope", "the change"];
        let numbered = (1..=questions.len())
            .map(|number| (format!("{number}=a"), format!("{number}=b")))
            .collect::<Vec<_>>();
        for (question, (pass, flag)) in questions.iter().zip(&numbered) {
            flags.extend(["--criterion", question]);
            flags.extend(["--criterion-pass", pass, "--criterion-flag", flag]);
        }
        repo.change(RUBRIC, &flags)
    };
    succeeded(&edit(&["Reworded?"]));
    assert_eq!(repo.rule(RUBRIC)["enforcer"]["graduated"], left(2));
    assert_eq!(repo.rubric_facts()["calibration"]["state"], "stale");
    // An edit never writes a short rubric of its own.
    repo.write_rules(vec![no_dbg()]);
    let short = repo.change(
        RUBRIC,
        &[
            "--content",
            "Tidy.",
            "--rationale",
            "Why.",
            "--definition",
            &json!({"type": "rule", "strength": "should", "enforcer":
                {"kind": "rubric", "scope": "s", "criteria": [criterion("A?")], "graduated": left(2)}})
            .to_string(),
        ],
    );
    assert!(refused(&short).contains("--graduate"), "{short:#}");
}

#[test]
fn a_criterion_graduates_with_the_anchors_a_tool_can_read() {
    let repo = Repo::new(vec![
        no_dbg(),
        rubric(
            vec![
                criterion("One?"),
                dbg_criterion(),
                criterion("Three?"),
                criterion("Four?"),
            ],
            json!({}),
        ),
    ]);
    let calibration = json!({"judge": "judge-1", "samples": 10,
        "criteria": [counts(1, 1, 1), counts(2, 2, 2), counts(4, 4, 4)]});
    succeeded(&repo.calibrate(&calibration));
    let before = repo.text();

    let preview = repo.graduate(2, &["--preview"]);
    assert_eq!(preview["state"], "needs_decision", "{preview:#}");
    assert_eq!(repo.text(), before, "a preview writes nothing");
    let written = repo.graduate(2, &[]);
    succeeded(&written);
    for response in [&preview, &written] {
        let graduation = &response["data"]["graduation"];
        assert_eq!(graduation["rule"], HARD);
        assert_eq!(graduation["rubric"], RUBRIC);
        assert_eq!(graduation["criterion"], 2);
        assert_eq!(graduation["question"], "Is every debug print gone?");
        assert_eq!(numbers(&graduation["carried"], "anchor"), [2, 4]);
        assert_eq!(numbers(&graduation["not_carried"], "anchor"), [1, 3]);
        assert!(graduation["not_carried"][0]["why"].is_string());
        assert_eq!(graduation["rubric_retired"], false);
        let side = |at: &str| {
            graduation["diff"][at]["enforcer"]["criteria"]
                .as_array()
                .map(Vec::len)
        };
        assert_eq!((side("before"), side("after")), (Some(4), Some(3)));
        assert_eq!(
            response["data"]["diff"]["after"]["examples"]
                .as_array()
                .map(Vec::len),
            Some(4)
        );
        assert_eq!(numbers(&response["data"]["changes"], "id"), [HARD, RUBRIC]);
        assert!(
            response["summary"]
                .as_str()
                .expect("summary")
                .contains("2 anchors carried, 2 not carried"),
            "{response:#}"
        );
        assert_eq!(response["data"]["fixtures"][0]["state"], "proven");
    }
    assert_eq!(
        preview["data"]["write_command"],
        "wh change --kind rule --record-id rule.no-dbg --graduate rule.tidy=2"
    );

    let hard = repo.rule(HARD);
    let sources = &dbg_criterion()["examples"];
    assert_eq!(hard["examples"][2], sources[1], "escaped is kept");
    assert_eq!(hard["examples"][3], sources[3]);
    let rubric = repo.rule(RUBRIC)["enforcer"].clone();
    assert_eq!(
        numbers(&rubric["criteria"], "question"),
        ["One?", "Three?", "Four?"]
    );
    assert_eq!(
        rubric["graduated"],
        json!([{"question": "Is every debug print gone?", "rule": HARD, "anchors_carried": 2}])
    );
    // What was measured follows its criterion to the new number, and is
    // stale.
    let counted = &rubric["calibration"]["criteria"];
    assert_eq!(numbers(counted, "criterion"), [1, 3]);
    assert_eq!(numbers(counted, "disagree"), [1, 4]);
    let facts = repo.rubric_facts();
    assert_eq!(facts["calibration"]["state"], "stale");
    assert_eq!(facts["criteria"][2]["calibration"]["disagree"], 4);

    // The new numbering is the one every other flag takes.
    succeeded(&repo.change(RUBRIC, &["--add-criterion-pass", "3=fine"]));
    let four = &repo.rule(RUBRIC)["enforcer"]["criteria"][2];
    assert_eq!(four["question"], "Four?");
    assert_eq!(four["examples"][2]["input"], "fine");
    assert!(refused(&repo.graduate(4, &[])).contains("3 criteria"));
}

#[test]
fn the_hard_rule_may_be_drafted_by_the_request_that_fills_it() {
    let repo = Repo::new(vec![rubric(
        vec![dbg_criterion(), criterion("Two?"), criterion("Three?")],
        json!({}),
    )]);
    let draft = [
        "--content",
        "No dbg! is left.",
        "--rationale",
        "Unfinished.",
        "--strength",
        "must",
        "--ast",
        QUERY,
        "--language",
        "rust",
        "--path",
        "src/**",
    ];
    // Its only examples are the anchors, and they prove it.
    succeeded(&repo.graduate(1, &draft));
    let hard = repo.rule(HARD);
    assert_eq!(hard["examples"].as_array().map(Vec::len), Some(2));
    assert_eq!(hard["strength"], "must");
    assert_eq!(
        repo.rule(RUBRIC)["enforcer"]["criteria"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    repo.commit("graduate");

    // The next criterion's anchors are not of this rule's kind, so the rule
    // needs examples of its own, and then a person.
    let before = repo.text();
    let mut other = draft.to_vec();
    let todo = QUERY.replace("dbg", "todo");
    other[7] = &todo;
    let spec = format!("{RUBRIC}=1");
    let new = |flags: &[&str]| {
        repo.change(
            "rule.no-todo",
            &[&["--graduate", &spec], other.as_slice(), flags].concat(),
        )
    };
    let bare = refused(&new(&[]));
    assert!(bare.contains("no_evidence"), "{bare}");
    assert!(bare.contains("--flag-example"), "{bare}");
    // No allowance stands in for the proof.
    let excused = new(&[
        "--unproven-until",
        "2027-03-01",
        "--unproven-reason",
        "Soon.",
        "--allow-unvalidated",
    ]);
    assert!(refused(&excused).contains("no_evidence"), "{excused:#}");
    assert_eq!(repo.text(), before);
    let agent = refused(&new(&[
        "--flag-example",
        "fn f() { todo!(); }",
        "--pass-example",
        "fn f() {}",
    ]));
    assert!(agent.contains("a person must run this"), "{agent}");
    assert_eq!(repo.text(), before);
}

#[test]
fn an_anchor_the_hard_rule_judges_the_other_way_refuses_the_request() {
    let mut wrong = dbg_criterion();
    wrong["examples"][3]["input"] = json!("fn a() { dbg!(\"wanted\"); }");
    let repo = Repo::new(vec![
        no_dbg(),
        rubric(
            vec![wrong, criterion("Two?"), criterion("Three?")],
            json!({}),
        ),
    ]);
    let before = repo.text();
    let question = refused(&repo.graduate(1, &[]));
    assert!(
        question.contains("Anchor 4") && question.contains("src/a.rs"),
        "{question}"
    );
    assert_eq!(repo.text(), before);

    // A fragment no parser can read gives no verdict, so it stays behind.
    let mut fragment = dbg_criterion();
    fragment["examples"][3]["input"] = json!("} else { log(2)");
    repo.write_rules(vec![
        no_dbg(),
        rubric(
            vec![fragment, criterion("Two?"), criterion("Three?")],
            json!({}),
        ),
    ]);
    let written = repo.graduate(1, &[]);
    succeeded(&written);
    let graduation = &written["data"]["graduation"];
    assert_eq!(numbers(&graduation["carried"], "anchor"), [2]);
    assert_eq!(numbers(&graduation["not_carried"], "anchor"), [1, 3, 4]);

    for (id, spec, why) in [
        (HARD, "rule.tidy", "<rubric rule id>=<N>"),
        (HARD, "rule.tidy=0", "<rubric rule id>=<N>"),
        (HARD, "rule.tidy=9", "names none of them"),
        (HARD, "rule.none=1", "is not a rule"),
        (HARD, "rule.no-dbg=1", "is not a rubric"),
        (RUBRIC, "rule.tidy=1", "is a rubric"),
    ] {
        let response = repo.change(id, &["--graduate", spec]);
        assert!(refused(&response).contains(why), "{spec}: {response:#}");
    }
    let nameless = repo.on(TODAY, &["change", "--graduate", "rule.tidy=1"]);
    assert!(refused(&nameless).contains("--record-id"), "{nameless:#}");
}

#[test]
fn a_command_rule_takes_only_the_anchors_its_command_can_read() {
    let command = |id: &str, command: &str| {
        json!({
            "id": id, "statement": "No dbg! is left.", "rationale": "Unfinished.",
            "strength": "must", "source": {"kind": "owner"}, "paths": ["src/**"],
            "enforcer": {"kind": "validator", "command": command},
            "examples": [
                {"input": "The project in dirty.", "expected": "flag", "reason": "Left in.", "fixture": "whetstone/fixtures/dirty"},
                {"input": "The project in clean.", "expected": "pass", "reason": "Clean.", "fixture": "whetstone/fixtures/clean"}
            ]
        })
    };
    let repo = Repo::new(vec![
        command("rule.project", "test ! -e src/dirty.rs"),
        command("rule.script", "whetstone/checks/no-dbg.sh"),
        rubric(
            vec![dbg_criterion(), dbg_criterion(), criterion("Three?")],
            json!({}),
        ),
    ]);
    for (path, text) in [
        ("dirty/src/dirty.rs", "fn f() { dbg!(1); }\n"),
        ("clean/src/lib.rs", "fn f() {}\n"),
    ] {
        let path = repo.root.join("whetstone/fixtures").join(path);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture");
        std::fs::write(path, text).expect("fixture");
    }
    let script = "#!/bin/sh\nfound=0\nwhile IFS= read -r path; do\n  if grep -q 'dbg!' \"$path\"; then echo \"$path:1: dbg! left in\"; found=1; fi\ndone < \"$WH_PATHS\"\nexit $found\n";
    repo.write("whetstone/checks/no-dbg.sh", script);
    std::fs::set_permissions(
        repo.root.join("whetstone/checks/no-dbg.sh"),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("chmod");
    repo.commit("fixtures");

    // Its fixtures prove it, and no anchor is a project.
    let project = repo.graduate_as_person("rule.project", 1, false);
    succeeded(&project);
    assert_eq!(project["data"]["graduation"]["carried"], json!([]));
    assert_eq!(
        project["data"]["graduation"]["not_carried"]
            .as_array()
            .map(Vec::len),
        Some(4)
    );
    // A script that reads the files it is given runs over an anchor.
    let script = repo.change("rule.script", &["--graduate", "rule.tidy=1"]);
    succeeded(&script);
    assert_eq!(
        numbers(&script["data"]["graduation"]["carried"], "anchor"),
        [2, 4]
    );
}

#[test]
fn graduating_the_last_criterion_retires_the_rubric() {
    let repo = Repo::new(vec![
        no_dbg(),
        rubric(vec![criterion("Last?")], json!({"graduated": left(2)})),
    ]);
    let preview = repo.graduate_as_person(HARD, 1, true);
    assert_eq!(
        preview["data"]["graduation"]["rubric_retired"], true,
        "{preview:#}"
    );
    let written = repo.graduate_as_person(HARD, 1, false);
    succeeded(&written);
    let reason = "Every criterion graduated into a hard rule: rule.gone, rule.no-dbg. With no anchor carried, on a person's word: \"Last?\".";
    let graduation = &written["data"]["graduation"];
    assert_eq!(graduation["retired_reason"], reason);
    assert_eq!(graduation["diff"]["after"], Value::Null);
    assert_eq!(repo.rule(RUBRIC), Value::Null);
    assert_eq!(
        repo.book()["retired"],
        json!([{"id": RUBRIC, "reason": reason}])
    );
    succeeded(&repo.on(TODAY, &["change", "--accept"]));
}

#[test]
fn a_calibration_is_whole_numbers_a_person_commits_and_says_when_it_is_stale() {
    let repo = Repo::new(vec![
        no_dbg(),
        rubric(
            vec![criterion("One?"), criterion("Two?"), criterion("Three?")],
            json!({}),
        ),
    ]);
    let before = repo.text();
    let with = |key: &str, value: Value| {
        let mut file = measured();
        file[key] = value;
        file
    };
    let mut ratio = measured();
    ratio["criteria"][0]["agree"] = json!(0.9);
    let mut confirmed = measured();
    confirmed["criteria"][0]["flags_confirmed"] = json!(9);
    for (file, why) in [
        (ratio, "whole numbers"),
        (with("score", json!(1)), "score"),
        (confirmed, "confirms at most"),
        (with("samples", json!(5)), "over its samples"),
        (
            with("criteria", json!([counts(4, 0, 0)])),
            "counts criterion 4",
        ),
        (
            with("criteria", json!([counts(1, 0, 0), counts(1, 0, 0)])),
            "once",
        ),
        (with("rule_digest", json!("sha256:0")), "another revision"),
    ] {
        assert!(refused(&repo.calibrate(&file)).contains(why), "{file}");
    }
    let mixed = repo.change(
        RUBRIC,
        &["--calibration", "x.json", "--content", "Other words."],
    );
    assert!(refused(&mixed).contains("on its own"), "{mixed:#}");
    let hard = repo.change(HARD, &["--calibration", "x.json"]);
    assert!(refused(&hard).contains("is not a rubric"), "{hard:#}");
    assert_eq!(repo.text(), before);

    let digest = repo.on(TODAY, &["explain", RUBRIC])["data"]["rule"]["digest"].clone();
    succeeded(&repo.calibrate(&with("rule_digest", digest)));
    let held = repo.rule(RUBRIC)["enforcer"]["calibration"].clone();
    assert_eq!(held["date"], TODAY);
    assert_eq!(held["criteria"], measured()["criteria"]);
    assert_eq!(held.get("rule_digest"), None);
    let facts = repo.rubric_facts();
    assert_eq!(
        facts["calibration"],
        json!({"state": "current", "date": TODAY, "judge": "judge-1", "samples": 10})
    );
    assert_eq!(facts["criteria"][0]["calibration"], counts(1, 1, 3));
    // Recording it again judges the same criteria.
    succeeded(&repo.calibrate(&with("date", json!("2026-12-01"))));
    let again = &repo.rule(RUBRIC)["enforcer"]["calibration"];
    assert_eq!(again["criteria_digest"], held["criteria_digest"]);
    assert_eq!(again["date"], "2026-12-01");
    // Another wording of the rule asks the same; another anchor does not.
    succeeded(&repo.change(RUBRIC, &["--content", "Changes stay tidy."]));
    assert_eq!(repo.rubric_facts()["calibration"]["state"], "current");
    succeeded(&repo.change(RUBRIC, &["--add-criterion-flag", "1=worse"]));
    assert_eq!(repo.rubric_facts()["calibration"]["state"], "stale");
}

#[test]
fn a_rubric_past_its_date_names_the_criteria_to_read_for_a_pattern() {
    let mut corrected = criterion("Three?");
    for input in ["a", "b", "c"] {
        corrected["examples"].as_array_mut().expect("examples").push(
            json!({"input": input, "expected": "flag", "reason": "Missed.", "escaped": "patch"}),
        );
    }
    let repo = Repo::new(vec![rubric(
        vec![criterion("One?"), criterion("Two?"), corrected],
        json!({}),
    )]);
    let decision = || {
        let view = repo.on(LATER, &["explain", "decisions"]);
        (
            view["data"]["decisions"][0]["rubric"].clone(),
            view["data"]["text"].as_str().expect("text").to_string(),
        )
    };
    let (facts, _) = decision();
    assert_eq!(facts, repo.rubric_facts());
    assert_eq!(
        numbers(&facts["criteria"], "read_for_pattern"),
        [Value::Null, Value::Null, json!(true)]
    );
    // The judge never told a change from another by the second one.
    succeeded(&repo.calibrate(&measured()));
    let (facts, text) = decision();
    assert_eq!(
        numbers(&facts["criteria"], "read_for_pattern"),
        [Value::Null, json!(true), json!(true)]
    );
    assert!(
        text.contains("Calibration: current, 10 samples judged by judge-1 on 2026-12-28"),
        "{text}"
    );
    assert!(
        text.contains("calibration: 9 agree, 1 disagree, 3 of 3 flags confirmed, 0 unsure"),
        "{text}"
    );
    // A calibration of other criteria says nothing of these.
    succeeded(&repo.change(RUBRIC, &["--add-criterion-flag", "1=worse"]));
    let (facts, _) = decision();
    assert_eq!(facts["criteria"][1].get("read_for_pattern"), None);
}

#[test]
fn a_pack_carries_what_graduated_and_leaves_the_calibration() {
    let mut last = dbg_criterion();
    last["question"] = json!("Last?");
    let repo = Repo::new(vec![rubric(vec![last], json!({"graduated": left(2)}))]);
    succeeded(&repo.calibrate(&json!({
        "judge": "judge-1", "samples": 10, "criteria": [counts(1, 1, 1)]
    })));
    repo.commit("calibrate");
    let pack = repo.root.parent().expect("parent").join("rules.pack.json");
    let pack = pack.to_str().expect("path");
    succeeded(&repo.on(TODAY, &["change", "--export-pack", pack]));
    let text = std::fs::read_to_string(pack).expect("pack");
    assert!(
        !text.contains("calibration") && !text.contains("src/a.rs"),
        "{text}"
    );

    let into = Repo::new(vec![no_dbg()]);
    let imported = CommandService.execute(ServiceRequest::Change(ChangeRequest {
        project_dir: into.root.clone(),
        actor: ActorKind::Person,
        import_pack: Some(pack.into()),
        allow_commands: true,
        ..ChangeRequest::default()
    }));
    succeeded(&serde_json::to_value(imported).expect("envelope"));
    let enforcer = into.rule(RUBRIC)["enforcer"].clone();
    assert_eq!(enforcer["graduated"], left(2));
    assert_eq!(enforcer["criteria"].as_array().map(Vec::len), Some(1));
    assert_eq!(enforcer.get("calibration"), None);
}

#[test]
fn only_a_person_graduates_a_criterion_no_anchor_of_which_is_carried() {
    let repo = Repo::new(vec![
        no_dbg(),
        rubric(
            vec![criterion("One?"), criterion("Two?"), criterion("Three?")],
            json!({}),
        ),
    ]);
    let before = repo.text();
    for flags in [&[][..], &["--preview"]] {
        let refusal = refused(&repo.graduate(1, flags));
        assert!(refusal.contains("a person must run this"), "{refusal}");
        assert!(refusal.contains("counts as an agent"), "{refusal}");
    }
    assert_eq!(repo.text(), before);

    let written = repo.graduate_as_person(HARD, 1, false);
    succeeded(&written);
    let summary = written["summary"].as_str().expect("summary");
    assert!(
        summary.contains("No anchor was carried") && summary.contains("on your word"),
        "{summary}"
    );
    assert_eq!(
        repo.rule(RUBRIC)["enforcer"]["graduated"],
        json!([{"question": "One?", "rule": HARD, "anchors_carried": 0}])
    );
    let explained = repo.on(TODAY, &["explain", RUBRIC])["data"]["text"].to_string();
    assert!(
        explained.contains("no anchor carried; replaced on a person's word"),
        "{explained}"
    );
}

#[test]
fn a_graduation_speaks_of_the_hard_rule_it_wrote() {
    let repo = Repo::new(vec![rubric(
        vec![dbg_criterion(), criterion("Two?"), criterion("Three?")],
        json!({}),
    )]);
    let written = repo.change(
        "rule.unfinished",
        &[
            "--graduate",
            "rule.tidy=1",
            "--content",
            "No dbg! is left.",
            "--rationale",
            "Unfinished.",
            "--strength",
            "must",
            "--ast",
            QUERY,
            "--language",
            "rust",
        ],
    );
    succeeded(&written);
    let summary = written["summary"].as_str().expect("summary");
    assert!(!summary.contains("A rubric runs nothing here"), "{summary}");
}

#[test]
fn a_calibration_names_the_criteria_it_judged() {
    let repo = Repo::new(vec![rubric(
        vec![criterion("One?"), criterion("Two?"), criterion("Three?")],
        json!({}),
    )]);
    repo.write("src/lib.rs", "pub fn ran() {}\n");
    let brief = repo.on(TODAY, &["explain", "--for", "src/lib.rs"]);
    let check = repo.on(TODAY, &["check", "--changed"]);
    let handed = &check["data"]["judgement"][0];
    let digest = handed["criteria_digest"].clone();
    assert!(digest.is_string(), "{check:#}");
    assert_eq!(
        brief["data"]["rubrics"][0]["criteria_digest"], digest,
        "{brief:#}"
    );
    let with = |key: &str, value: &Value| {
        let mut file = measured();
        file[key] = value.clone();
        file
    };
    // Another review date changes the rule and none of its criteria.
    succeeded(&repo.change(RUBRIC, &["--review-by", "2027-01-20"]));
    let stale = refused(&repo.calibrate(&with("rule_digest", &handed["rule_digest"])));
    assert!(
        stale.contains("give the criteria_digest") && stale.contains("instead of rule_digest"),
        "{stale}"
    );
    succeeded(&repo.calibrate(&with("criteria_digest", &digest)));
    assert_eq!(
        repo.rule(RUBRIC)["enforcer"]["calibration"]["criteria_digest"],
        digest
    );

    succeeded(&repo.change(RUBRIC, &["--add-criterion-flag", "1=worse"]));
    let other = refused(&repo.calibrate(&with("criteria_digest", &digest)));
    assert!(other.contains("judged other criteria"), "{other}");
}
