//! Every rule that does not block has a date someone decides it by: what
//! `wh change` writes, what each surface shows once the date is past, and
//! the command each outcome runs. `WH_TODAY` sets the date of each command.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};

const TODAY: &str = "2026-12-28";
const QUERY: &str = r#"((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))"#;

struct Repo {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("git");
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

impl Repo {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().join("project");
        std::fs::create_dir_all(root.join("src")).expect("project");
        git(&root, &["init", "--quiet", "-b", "main"]);
        git(&root, &["config", "user.name", "Owner"]);
        git(&root, &["config", "user.email", "owner@example.invalid"]);
        git(&root, &["config", "commit.gpgsign", "false"]);
        std::fs::write(root.join("src/lib.rs"), "pub fn run() {}\n").expect("source");
        let repo = Self { _temp: temp, root };
        repo.ok(&["change", "--kind", "mission", "--content", "Ship."]);
        repo.commit("base");
        repo
    }

    fn commit(&self, message: &str) {
        git(&self.root, &["add", "-A"]);
        git(&self.root, &["commit", "--quiet", "-m", message]);
    }

    fn run_on(&self, today: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(args)
            .current_dir(&self.root)
            .env("WH_TODAY", today)
            .output()
            .expect("whetstone")
    }

    fn on(&self, today: &str, args: &[&str]) -> (Option<i32>, Value) {
        let output = self.run_on(today, &[args, &["--json"]].concat());
        let value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{args:?}: {error}: {output:?}"));
        (output.status.code(), value)
    }

    fn wh(&self, args: &[&str]) -> Value {
        self.on(TODAY, args).1
    }

    fn ok(&self, args: &[&str]) -> Value {
        let response = self.wh(args);
        assert_eq!(response["state"], "success", "{args:?}: {response:#}");
        response
    }

    /// Run a command line the product printed, through a shell.
    fn shell(&self, today: &str, line: &str) -> Value {
        let line = line.replacen("wh ", "\"$WH\" ", 1);
        let output = Command::new("sh")
            .args(["-c", &format!("{line} --json")])
            .current_dir(&self.root)
            .env("WH", env!("CARGO_BIN_EXE_whetstone"))
            .env("WH_TODAY", today)
            .output()
            .expect("sh");
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{line}: {error}: {output:?}"))
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.root.join("whetstone/rulebook.json")).expect("rulebook")
    }

    fn book(&self) -> Value {
        serde_json::from_str(&self.text()).expect("rulebook JSON")
    }

    fn rule(&self, id: &str) -> Value {
        self.book()["rules"]
            .as_array()
            .expect("rules")
            .iter()
            .find(|rule| rule["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} is not in the rulebook"))
    }

    /// Write a rule straight into the file, as a rulebook from before review
    /// dates holds it.
    fn hand_write(&self, id: &str, fields: Value) {
        let mut rule = json!({
            "id": id,
            "statement": format!("{id} holds."),
            "rationale": "The team relies on it.",
            "strength": "should",
            "enforcer": {"kind": "ast", "query": QUERY, "language": "rust"},
            "source": {"kind": "owner"},
        });
        for (key, value) in fields.as_object().expect("fields") {
            rule[key] = value.clone();
        }
        let mut book = self.book();
        book["rules"].as_array_mut().expect("rules").push(rule);
        std::fs::write(
            self.root.join("whetstone/rulebook.json"),
            serde_json::to_vec_pretty(&book).expect("JSON"),
        )
        .expect("write");
    }
}

/// What the day `TODAY` and the built-in 30 days make.
const DUE: &str = "2027-01-27";
const LATER: &str = "2027-02-10";

const EXAMPLES: [&str; 4] = [
    "--flag-example",
    "fn f() { dbg!(1); }",
    "--pass-example",
    "fn f() {}",
];

fn new_rule<'a>(strength: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    [
        &[
            "change",
            "--kind",
            "rule",
            "--record-id",
            "rule.no-dbg",
            "--content",
            "No dbg! is left.",
            "--rationale",
            "It's unfinished work.",
            "--strength",
            strength,
            "--ast",
            QUERY,
            "--language",
            "rust",
        ],
        extra,
    ]
    .concat()
}

fn edit<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    [
        &["change", "--kind", "rule", "--record-id", "rule.no-dbg"],
        extra,
    ]
    .concat()
}

fn rubric_rule() -> Vec<&'static str> {
    vec![
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.names",
        "--content",
        "Names say what a thing is.",
        "--rationale",
        "Readers rely on them.",
        "--strength",
        "should",
        "--rubric-scope",
        "Names in the change.",
        "--criterion",
        "Does each name say what it holds?",
        "--criterion",
        "Is each word spelled out?",
        "--criterion",
        "Is one thing called one name?",
        "--criterion-pass",
        "1=let users = users();",
        "--criterion-flag",
        "1=let x = users();",
        "--criterion-pass",
        "2=let users = users();",
        "--criterion-flag",
        "2=let x = users();",
        "--criterion-pass",
        "3=let users = users();",
        "--criterion-flag",
        "3=let x = users();",
    ]
}

/// The question a refused command asks.
fn refused(response: &Value) -> String {
    assert_ne!(response["state"], "success", "{response:#}");
    response["blocking_questions"][0]
        .as_str()
        .or(response["summary"].as_str())
        .expect("a question")
        .to_string()
}

fn command<'a>(decision: &'a Value, outcome: &str) -> &'a str {
    decision["commands"][outcome]
        .as_str()
        .unwrap_or_else(|| panic!("no {outcome}: {decision:#}"))
}

#[test]
fn a_rule_that_does_not_block_is_written_with_a_date_to_decide_by() {
    let repo = Repo::new();
    repo.ok(&new_rule("should", &EXAMPLES));
    assert_eq!(repo.rule("rule.no-dbg")["review_by"], DUE);
    repo.ok(&rubric_rule());
    assert_eq!(repo.rule("rule.names")["review_by"], DUE);

    // A later edit of something else keeps the date.
    let (_, later) = repo.on(LATER, &edit(&["--rationale", "It is noise."]));
    assert_eq!(later["state"], "success", "{later:#}");
    assert_eq!(repo.rule("rule.no-dbg")["review_by"], DUE);

    // A rule that becomes must has nothing left to decide; one that stops
    // being must does, from that day.
    repo.ok(&edit(&[
        "--review-by",
        "2027-03-01",
        "--review-reason",
        "The team is away.",
    ]));
    assert_eq!(repo.rule("rule.no-dbg")["review_note"], "The team is away.");
    repo.ok(&edit(&["--strength", "must"]));
    let rule = repo.rule("rule.no-dbg");
    assert_eq!(rule.get("review_by"), None, "{rule:#}");
    assert_eq!(rule.get("review_note"), None, "{rule:#}");
    assert!(
        refused(&repo.wh(&edit(&["--review-by", "2027-03-01"]))).contains("no review date"),
        "a must rule takes none"
    );
    let (_, demoted) = repo.on(LATER, &edit(&["--strength", "tolerate", "--tolerate", "2"]));
    assert_eq!(demoted["state"], "success", "{demoted:#}");
    assert_eq!(repo.rule("rule.no-dbg")["review_by"], "2027-03-12");
}

#[test]
fn a_new_rule_takes_the_date_it_is_given_and_the_rulebooks_period() {
    let repo = Repo::new();
    repo.ok(&new_rule("should", &["--review-by", "2027-06-01"]));
    assert_eq!(repo.rule("rule.no-dbg")["review_by"], "2027-06-01");

    repo.ok(&["change", "--kind", "defaults", "--review-days", "14"]);
    assert_eq!(repo.book()["defaults"], json!({"review_days": 14}));
    repo.ok(&rubric_rule());
    assert_eq!(repo.rule("rule.names")["review_by"], "2027-01-11");
    repo.ok(&["change", "--kind", "defaults", "--review-days", "default"]);
    assert_eq!(repo.book().get("defaults"), None);

    for days in ["0", "366", "soon"] {
        let output = repo.run_on(
            TODAY,
            &["change", "--kind", "defaults", "--review-days", days],
        );
        assert_eq!(output.status.code(), Some(2), "{days}: {output:?}");
    }
    assert!(refused(&repo.wh(&edit(&["--review-days", "9"]))).contains("--kind defaults"));
}

#[test]
fn accepting_a_new_period_names_the_defaults_in_the_commit() {
    let repo = Repo::new();
    repo.ok(&["change", "--kind", "defaults", "--review-days", "14"]);
    let map = repo.ok(&[]);
    assert_eq!(
        map["data"]["current"]["pending"]["changes"][0]["id"], "defaults",
        "{map:#}"
    );
    repo.ok(&["change", "--accept", "--rationale", "Decide sooner."]);
    let subject = Command::new("git")
        .args(["log", "-1", "--format=%s"])
        .current_dir(&repo.root)
        .output()
        .expect("git");
    assert_eq!(
        String::from_utf8_lossy(&subject.stdout).trim(),
        "Change the defaults in the rulebook"
    );
}

#[test]
fn moving_a_date_later_needs_a_reason_and_the_refusal_says_the_command() {
    let repo = Repo::new();
    repo.ok(&new_rule("should", &[]));
    let question = refused(&repo.wh(&edit(&["--review-by", "2027-04-01"])));
    let (_, command) = question.split_once("needs a reason: ").expect("a command");
    let moved = repo.shell(TODAY, &command.replace("<why>", "It is not settled."));
    assert_eq!(moved["state"], "success", "{moved:#}");
    let rule = repo.rule("rule.no-dbg");
    assert_eq!(rule["review_by"], "2027-04-01");
    assert_eq!(rule["review_note"], "It is not settled.");

    // Sooner needs no reason.
    repo.ok(&edit(&["--review-by", "2027-01-05"]));
    assert_eq!(repo.rule("rule.no-dbg")["review_by"], "2027-01-05");
}

#[test]
fn a_rulebook_from_before_review_dates_is_read_written_and_checked_as_it_was() {
    let repo = Repo::new();
    repo.hand_write("rule.old", json!({"paths": ["src/**"]}));
    repo.commit("rules");
    let digest = |response: &Value| response["data"]["rule"]["digest"].clone();
    let before = digest(&repo.ok(&["explain", "rule.old"]));

    let (code, check) = repo.on("2030-01-01", &["check"]);
    assert_eq!(code, Some(0), "{check:#}");
    assert_eq!(check["data"].get("decisions_owed"), None);
    assert!(!check["summary"]
        .as_str()
        .expect("text")
        .contains("Decision owed"));

    // Neither another record's edit nor its own puts a date on it.
    repo.ok(&new_rule("should", &[]));
    assert_eq!(repo.rule("rule.old").get("review_by"), None);
    assert_eq!(digest(&repo.ok(&["explain", "rule.old"])), before);
    repo.ok(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.old",
        "--rationale",
        "Another reason.",
    ]);
    assert_eq!(repo.rule("rule.old").get("review_by"), None);
}

#[test]
fn a_check_names_the_decisions_owed_last_and_keeps_its_verdict() {
    let repo = Repo::new();
    repo.ok(&new_rule("should", &[]));
    repo.ok(&rubric_rule());
    repo.commit("rules");

    // The date itself is still in time.
    let (on_time, check) = repo.on(DUE, &["check"]);
    assert_eq!(check["data"].get("decisions_owed"), None, "{check:#}");
    let (code, late) = repo.on(LATER, &["check"]);
    assert_eq!(code, on_time);
    assert_eq!(late["state"], check["state"]);
    let owed = late["data"]["decisions_owed"].as_array().expect("owed");
    assert_eq!(owed.len(), 2);
    assert_eq!(owed[0]["id"], "rule.names");
    assert_eq!(owed[0]["commands"]["promote"], Value::Null);
    assert_eq!(owed[1]["reasons"], json!(["review_date"]));
    assert_eq!(owed[1]["days_overdue"], 14);
    assert_eq!(owed[1]["extend_to"], "2027-03-12");
    let line = "Decision owed: 2 rules are past their review date. Run: wh explain decisions";
    assert_eq!(
        late["summary"].as_str().expect("text").lines().last(),
        Some(line)
    );

    let (_, one) = repo.on(LATER, &["check", "--rule", "rule.no-dbg"]);
    assert!(
        one["summary"]
            .as_str()
            .expect("text")
            .ends_with("Decision owed: 1 rule is past its review date. Run: wh explain decisions"),
        "{one:#}"
    );
    let hook = repo.run_on(LATER, &["check", "--hook", "pre-push"]);
    let said = String::from_utf8_lossy(&hook.stderr).to_string();
    assert_eq!(hook.status.code(), Some(0), "{said}");
    assert_eq!(said.lines().last(), Some(line), "{said}");
    // CI says it too, and passes.
    let (code, ci) = repo.on(LATER, &["check", "--ci", "--base", "HEAD"]);
    assert_eq!(code, Some(0), "{ci:#}");
    assert_eq!(
        ci["data"]["decisions_owed"].as_array().map(Vec::len),
        Some(2)
    );
}

#[test]
fn explain_decisions_gives_the_facts_and_a_command_per_outcome_that_runs() {
    let repo = Repo::new();
    repo.ok(&new_rule("should", &["--exclude", "it's gen/**"]));
    repo.commit("rules");
    let (_, none) = repo.on(DUE, &["explain", "decisions"]);
    assert_eq!(none["state"], "success");
    assert_eq!(none["data"]["decisions"], json!([]));

    let (_, view) = repo.on(LATER, &["explain", "decisions", "--history", "5"]);
    assert_eq!(view["state"], "success", "{view:#}");
    assert_eq!(view["data"]["resolved"]["kind"], "decisions");
    let decision = &view["data"]["decisions"][0];
    assert_eq!(decision["id"], "rule.no-dbg");
    assert!(decision["age_days"].is_i64(), "{decision:#}");
    assert_eq!(decision["trajectory"]["files_in_scope"], 1, "{decision:#}");
    assert_eq!(decision["history"]["commits_flagged"], 0, "{decision:#}");
    assert_eq!(decision["retire_candidate"], Value::Null);
    let (_, plain) = repo.on(LATER, &["explain", "decisions"]);
    assert_eq!(plain["data"]["decisions"][0].get("history"), None);

    let run = |outcome: &str| {
        let line = command(decision, outcome)
            .replace("<code it must flag>", "fn f() { dbg!(1); }")
            .replace("<code it must pass>", "fn f() {}")
            .replace("<glob>", "src/gen/**")
            .replace("<why>", "It is not settled.");
        let response = repo.shell(LATER, &line);
        let state = if outcome == "tighten" {
            "needs_decision"
        } else {
            "success"
        };
        assert_eq!(response["state"], state, "{line}: {response:#}");
        let after = repo.book()["rules"].clone();
        git(&repo.root, &["checkout", "--quiet", "--", "whetstone"]);
        after
    };
    assert_eq!(run("promote")[0]["strength"], "must");
    let before = repo.text();
    run("tighten");
    assert_eq!(repo.text(), before, "tighten previews");
    let extended = run("extend");
    assert_eq!(extended[0]["review_by"], "2027-03-12");
    assert_eq!(extended[0]["review_note"], "It is not settled.");
    assert_eq!(run("retire"), json!([]));

    // A rubric is narrowed, extended and retired the same way.
    repo.ok(&rubric_rule());
    repo.commit("a rubric");
    let (_, view) = repo.on(LATER, &["explain", "decisions"]);
    let rubric = &view["data"]["decisions"][0];
    assert_eq!(rubric["id"], "rule.names");
    for outcome in ["tighten", "extend", "retire"] {
        let line = command(rubric, outcome)
            .replace("<glob>", "src/gen/**")
            .replace("<why>", "It is not settled.");
        let response = repo.shell(LATER, &line);
        let state = if outcome == "tighten" {
            "needs_decision"
        } else {
            "success"
        };
        assert_eq!(response["state"], state, "{line}: {response:#}");
        git(&repo.root, &["checkout", "--quiet", "--", "whetstone"]);
    }

    let markdown = repo.run_on(LATER, &["explain", "decisions", "--format", "markdown"]);
    let markdown = String::from_utf8_lossy(&markdown.stdout).to_string();
    assert!(markdown.starts_with("# Decisions owed\n"), "{markdown}");
    assert!(markdown.contains("- Extend: `wh change"), "{markdown}");
}

#[test]
fn a_record_named_decisions_is_still_explained_and_history_goes_with_no_other_target() {
    let repo = Repo::new();
    repo.ok(&new_rule("should", &[]));
    assert!(
        refused(&repo.wh(&["explain", "rule.no-dbg", "--history", "5"]))
            .contains("wh explain decisions")
    );
    repo.hand_write("decisions", json!({}));
    let named = repo.ok(&["explain", "decisions"]);
    assert_eq!(named["data"]["rule"]["id"], "decisions", "{named:#}");
}

#[test]
fn the_map_the_rule_and_the_markdown_page_show_the_date_and_the_counts() {
    let repo = Repo::new();
    repo.ok(&new_rule("should", &[]));
    repo.ok(&rubric_rule());
    repo.hand_write(
        "rule.bare",
        json!({"strength": "must", "paths": ["src/*.rs"]}),
    );
    repo.commit("rules");

    let (_, map) = repo.on(LATER, &[]);
    let current = &map["data"]["current"];
    let counts = &current["header"]["counts"];
    assert_eq!(counts["unproven_must"], 1, "{counts:#}");
    assert_eq!(counts["past_review"], 2);
    assert_eq!(counts["retired"], 0);
    assert_eq!(counts["rubric_criteria"], 3);
    assert_eq!(
        current["header"]["upkeep"],
        json!([
            "1 must rule without proof",
            "2 should or tolerate rules past review date",
            "3 rubric criteria"
        ])
    );
    let (_, check) = repo.on(LATER, &["check"]);
    assert_eq!(current["decisions_owed"], check["data"]["decisions_owed"]);

    let (_, rule) = repo.on(LATER, &["explain", "rule.no-dbg"]);
    assert_eq!(rule["data"]["rule"]["review_by"], DUE);
    assert_eq!(rule["data"]["rule"]["days_overdue"], 14);
    let (_, rule) = repo.on(DUE, &["explain", "rule.no-dbg"]);
    assert_eq!(rule["data"]["rule"].get("days_overdue"), None);

    let page = |today: &str| {
        let output = repo.run_on(today, &["dash", "--format", "markdown"]);
        String::from_utf8_lossy(&output.stdout).to_string()
    };
    let late = page(LATER);
    assert!(
        late.contains("  - Decision owed: review date 2027-01-27, 14 days ago"),
        "{late}"
    );
    assert!(
        late.contains("1 must rule without proof · 2 should or tolerate rules past review date"),
        "{late}"
    );
    assert!(page(DUE).contains("  - Decide by 2027-01-27"));
}

/// The strength and review date of every rule in the rulebook.
fn dates(repo: &Repo) -> Vec<(String, Value)> {
    repo.book()["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .map(|rule| {
            (
                rule["strength"].as_str().expect("strength").to_string(),
                rule.get("review_by").cloned().unwrap_or(Value::Null),
            )
        })
        .collect()
}

#[test]
fn rules_that_arrive_by_prose_or_by_pack_are_dated_too() {
    let expect = |repo: &Repo, path: &str| {
        let dates = dates(repo);
        assert!(
            dates.iter().any(|(strength, _)| strength != "must"),
            "{path}: nothing to date in {dates:?}"
        );
        for (strength, date) in dates {
            let due = if strength == "must" {
                Value::Null
            } else {
                json!(DUE)
            };
            assert_eq!(date, due, "{path}: a {strength} rule");
        }
    };

    let prose = Repo::new();
    prose.wh(&[
        "change",
        "--from-text",
        "Code should be formatted with cargo fmt.",
    ]);
    expect(&prose, "--from-text");

    // A pack carries neither its rule's date nor the reason it moved.
    let from = Repo::new();
    from.ok(&new_rule("should", &EXAMPLES));
    from.ok(&edit(&[
        "--review-by",
        "2027-12-01",
        "--review-reason",
        "Ours alone.",
    ]));
    from.ok(&["change", "--accept", "--rationale", "Share it."]);
    let pack = from.root.parent().expect("parent").join("rules.pack.json");
    let pack = pack.to_str().expect("path");
    from.ok(&["change", "--export-pack", pack]);
    let text = std::fs::read_to_string(pack).expect("pack");
    assert!(!text.contains("review_"), "{text}");
    let into = Repo::new();
    into.ok(&["change", "--import-pack", pack]);
    expect(&into, "--import-pack");
}

#[test]
fn a_map_with_nothing_to_keep_up_prints_no_counts() {
    let repo = Repo::new();
    repo.ok(&new_rule("should", &EXAMPLES));
    repo.commit("rules");
    let map = repo.wh(&[]);
    assert_eq!(map["data"]["current"]["header"]["counts"]["retired"], 0);
    for args in [&[][..], &["dash", "--format", "markdown"]] {
        let output = repo.run_on(TODAY, args);
        let text = String::from_utf8_lossy(&output.stdout).to_string();
        for count in ["without proof", "0 retired", "rubric criteria"] {
            assert!(!text.contains(count), "{args:?}: {text}");
        }
    }
}

#[test]
fn a_date_moved_earlier_drops_the_reason_it_moved_later() {
    let repo = Repo::new();
    repo.ok(&new_rule("should", &EXAMPLES));
    repo.ok(&edit(&[
        "--review-by",
        "2027-03-01",
        "--review-reason",
        "The team is away.",
    ]));
    let given = refused(&repo.wh(&edit(&[
        "--review-by",
        "2027-02-01",
        "--review-reason",
        "Sooner.",
    ])));
    assert!(given.contains("drop --review-reason"), "{given}");
    repo.ok(&edit(&["--review-by", "2027-02-01"]));
    let rule = repo.rule("rule.no-dbg");
    assert_eq!(rule["review_by"], "2027-02-01");
    assert_eq!(rule.get("review_note"), None, "{rule:#}");
}

#[test]
fn the_markdown_refusal_lists_its_targets() {
    let repo = Repo::new();
    repo.ok(&new_rule("should", &EXAMPLES));
    let output = repo.run_on(TODAY, &["explain", "rule.no-dbg", "--format", "markdown"]);
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        said.contains("--base <ref>), the rules owed a decision"),
        "{said}"
    );
}
