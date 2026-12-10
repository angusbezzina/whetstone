//! The decision loop: the brief before a change (`wh explain --for <paths>`
//! and `--base <ref>`, as JSON and as `--format markdown`), which holds the
//! covering rules and only the principles, trade-offs and campaigns they
//! lead to, with a bounded fallback for paths no rule reads; the judgement a
//! passed check still owes; and turning a reviewer's correction into the
//! rulebook (`wh change --from-diff`).

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};

const RULEBOOK: &str = "whetstone/rulebook.json";
const DBG_QUERY: &str =
    r#"((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))"#;

struct Repo {
    _temp: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
}

impl Repo {
    fn new(book: &Value) -> Self {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().join("project");
        let home = temp.path().join("home");
        for dir in ["src", "lib", "whetstone"] {
            fs::create_dir_all(root.join(dir)).expect("dir");
        }
        fs::create_dir_all(&home).expect("home");
        let repo = Self {
            _temp: temp,
            root,
            home,
        };
        repo.git(&["init", "--quiet", "--initial-branch=main"]);
        repo.git(&["config", "user.name", "Test Owner"]);
        repo.git(&["config", "user.email", "owner@example.invalid"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        repo.write_book(book);
        repo.write("src/main.rs", "fn main() {\n    dbg!(1);\n}\n");
        repo.write("lib/core.rs", "fn core() {}\n");
        repo.write("README.md", "# Project\n");
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "--quiet", "-m", "Start"]);
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("git");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("utf-8")
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(path, text).expect("write");
    }

    fn write_book(&self, book: &Value) {
        fs::write(
            self.root.join(RULEBOOK),
            serde_json::to_vec_pretty(book).expect("encode"),
        )
        .expect("rulebook");
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(args)
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("run whetstone")
    }

    fn wh(&self, args: &[&str]) -> Value {
        let mut args = args.to_vec();
        args.insert(0, "--json");
        let output = self.run(&args);
        serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!(
                "expected JSON ({error})\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        })
    }

    fn markdown(&self, args: &[&str]) -> String {
        let mut args = args.to_vec();
        args.extend(["--format", "markdown"]);
        let output = self.run(&args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("utf-8")
    }
}

fn criterion(question: &str) -> Value {
    json!({"question": question, "unsure": "The diff does not show it.", "examples": [
        {"input": "yes case", "expected": "pass", "reason": "The answer is yes."},
        {"input": "no case", "expected": "flag", "reason": "The answer is no."}
    ]})
}

fn principle(id: &str, extra: Value) -> Value {
    let mut value = json!({
        "id": id,
        "statement": format!("The statement of {id}."),
        "rationale": format!("The reason for {id}."),
        "source": {"kind": "custom"},
    });
    for (key, field) in extra.as_object().expect("object") {
        value[key] = field.clone();
    }
    value
}

/// `src/**` is read by a tolerate AST rule serving principle.finish and a
/// rubric serving principle.clear; `lib/**` by a must rule serving
/// principle.lib. principle.finish yields to principle.clear (both in
/// play), principle.speed to principle.finish (in play: its target is
/// briefed) and principle.lib to principle.far (out of play for `src`).
fn book() -> Value {
    json!({
        "schema": "whetstone.rulebook.v1",
        "purpose": {"statement": "Ship finished code.", "rationale": "Unfinished code costs the reader."},
        "campaigns": [
            {"id": "campaign.finish", "statement": "Finished work only.", "why": "Trust."},
            {"id": "campaign.debug", "statement": "No debug output.", "why": "Noise.",
             "measures": [{"rule": "rule.no-dbg", "target": 0}]},
            {"id": "campaign.lib", "statement": "A clean library.", "why": "Reuse."}
        ],
        "categories": [{"id": "quality", "owner": "@team-quality"}],
        "principles": [
            principle("principle.clear", json!({})),
            principle("principle.far", json!({})),
            principle("principle.finish", json!({"category": "quality", "campaign": "campaign.finish",
                "yields_to": [{"principle": "principle.clear", "reason": "Clarity first."}]})),
            principle("principle.lib", json!({"campaign": "campaign.lib",
                "yields_to": [{"principle": "principle.far", "reason": "Out of play for src."}]})),
            principle("principle.speed", json!({
                "yields_to": [{"principle": "principle.finish", "reason": "Finish before speed."}]}))
        ],
        "rules": [
            {
                "id": "rule.lib-no-dbg",
                "statement": "No dbg! in the library.",
                "rationale": "Library output is the caller's.",
                "strength": "must",
                "enforcer": {"kind": "ast", "query": DBG_QUERY, "language": "rust"},
                "examples": [
                    {"input": "fn f() { dbg!(1); }", "expected": "flag", "reason": "a dbg!", "path": "lib/a.rs"},
                    {"input": "fn f() {}", "expected": "pass", "reason": "none", "path": "lib/a.rs"}
                ],
                "source": {"kind": "principle", "reference": "principle.lib"},
                "paths": ["lib/**"]
            },
            {
                "id": "rule.no-dbg",
                "statement": "No dbg! is left in the source.",
                "rationale": "Debug output is unfinished work.",
                "strength": "tolerate",
                "tolerated": 1,
                "enforcer": {"kind": "ast", "query": DBG_QUERY, "language": "rust"},
                "examples": [
                    {"input": "fn f() { dbg!(1); }", "expected": "flag", "reason": "a dbg!", "path": "src/a.rs"},
                    {"input": "fn f() {}", "expected": "pass", "reason": "none", "path": "src/a.rs"}
                ],
                "source": {"kind": "principle", "reference": "principle.finish"},
                "paths": ["src/**"]
            },
            {
                "id": "rule.small-functions",
                "statement": "A function reads in one screen.",
                "rationale": "Readers hold one screen at a time.",
                "strength": "should",
                "enforcer": {"kind": "rubric", "scope": "the diff's functions", "criteria": [
                    criterion("Is each new function under 40 lines?"),
                    criterion("Does each function do one thing?"),
                    criterion("Does each name say what the function does?")
                ]},
                "source": {"kind": "principle", "reference": "principle.clear"},
                "paths": ["src/**"]
            }
        ]
    })
}

fn ids(list: &Value) -> Vec<String> {
    list.as_array()
        .expect("array")
        .iter()
        .map(|item| item["id"].as_str().expect("id").to_string())
        .collect()
}

#[test]
fn the_brief_holds_the_linked_principles_tradeoffs_in_play_and_served_campaigns() {
    let repo = Repo::new(&book());
    let brief = repo.wh(&["explain", "--for", "src/main.rs"]);
    assert_eq!(brief["state"], "success", "{brief}");
    let data = &brief["data"];
    assert_eq!(ids(&data["rules"]), ["rule.no-dbg", "rule.small-functions"]);
    // Linked only: principle.lib, .far and .speed are not briefed.
    assert_eq!(
        ids(&data["principles"]),
        ["principle.clear", "principle.finish"]
    );
    let finish = &data["principles"][1];
    assert_eq!(finish["rationale"], "The reason for principle.finish.");
    assert_eq!(finish["category"], "quality");
    assert_eq!(finish["owner"], "@team-quality");
    assert_eq!(
        finish["yields_to"],
        json!([{"target": "principle.clear", "target_statement": "The statement of principle.clear.", "reason": "Clarity first."}])
    );
    // A pair whose yielding principle is not linked is in play through its
    // target, and is read there once.
    assert_eq!(
        finish["yielded_by"],
        json!([{"principle": "principle.speed", "statement": "The statement of principle.speed.", "reason": "Finish before speed."}])
    );
    assert!(data["principles"][0].get("yielded_by").is_none());
    // Served by a linked principle, or measured by a covering rule.
    assert_eq!(
        ids(&data["campaigns"]),
        ["campaign.finish", "campaign.debug"]
    );
    assert_eq!(
        data["campaigns"][1]["measures"],
        json!([{"rule": "rule.no-dbg", "target": 0, "count": 1}])
    );
    assert!(data.get("fallback").is_none(), "{data}");
    // Each rule keeps its chain, which names its principle by id.
    assert_eq!(
        data["rules"][0]["chain"]["principle"]["id"],
        "principle.finish"
    );
    assert!(data.get("tradeoffs").is_none() && data.get("has_rubrics").is_none());
    let text = data["text"].as_str().expect("text");
    assert!(
        text.contains("yields to principle.clear: Clarity first."),
        "{text}"
    );
    assert!(text.contains("principle.speed yields to it"), "{text}");
}

#[test]
fn what_nothing_in_scope_leads_to_leaves_the_brief_byte_identical() {
    let repo = Repo::new(&book());
    let json_before = repo
        .run(&["--json", "explain", "--for", "src/main.rs"])
        .stdout;
    let markdown_before = repo.markdown(&["explain", "--for", "src/main.rs"]);

    let mut grown = book();
    grown["principles"]
        .as_array_mut()
        .expect("principles")
        .push(principle(
            "principle.unrelated",
            json!({"yields_to": [{"principle": "principle.lib", "reason": "Between two unlinked principles."}]}),
        ));
    grown["campaigns"].as_array_mut().expect("campaigns").push(
        json!({"id": "campaign.unserved", "statement": "Nothing serves this.", "why": "Later."}),
    );
    repo.write_book(&grown);

    assert_eq!(
        String::from_utf8_lossy(
            &repo
                .run(&["--json", "explain", "--for", "src/main.rs"])
                .stdout
        ),
        String::from_utf8_lossy(&json_before)
    );
    assert_eq!(
        repo.markdown(&["explain", "--for", "src/main.rs"]),
        markdown_before
    );
}

#[test]
fn an_unread_path_gets_the_purpose_and_a_bounded_fallback() {
    let mut many = book();
    for index in 0..9 {
        many["principles"]
            .as_array_mut()
            .expect("principles")
            .push(principle(&format!("principle.extra-{index}"), json!({})));
    }
    let repo = Repo::new(&many);
    let brief = repo.wh(&["explain", "--for", "src/main.rs", "docs/new.md"]);
    let data = &brief["data"];
    assert_eq!(data["unread"], json!(["docs/new.md"]));
    assert_eq!(
        data["purpose"]["rationale"],
        "Unfinished code costs the reader."
    );
    let fallback = &data["fallback"];
    // 14 held, 2 briefed in full: 12 left, 7 shown, 5 counted.
    assert_eq!(fallback["principles"].as_array().expect("list").len(), 7);
    assert_eq!(fallback["more"], 5);
    assert!(fallback["principles"][0].get("rationale").is_none());
    let briefed = ids(&data["principles"]);
    assert!(ids(&fallback["principles"])
        .iter()
        .all(|id| !briefed.contains(id)));

    let markdown = repo.markdown(&["explain", "--for", "docs/new.md"]);
    assert!(markdown.contains("## Uncovered paths"), "{markdown}");
    assert!(
        markdown.contains("No rule reads: `docs/new.md`."),
        "{markdown}"
    );
    assert!(
        markdown.contains("7 more principle(s): run `wh` for the map."),
        "{markdown}"
    );
    assert!(!markdown.contains("The reason for principle.extra-0"));
}

#[test]
fn base_briefs_the_branch_and_fails_closed_on_a_ref_it_cannot_read() {
    let repo = Repo::new(&book());
    let empty = repo.wh(&["explain", "--base", "main"]);
    assert_eq!(empty["state"], "success", "{empty}");
    assert_eq!(
        empty["data"]["resolved"],
        json!({"kind": "base", "base": "main", "paths": []})
    );
    assert_eq!(empty["data"]["rules"], json!([]));
    assert!(empty["summary"]
        .as_str()
        .expect("summary")
        .contains("Nothing changed since main"));
    let markdown = repo.markdown(&["explain", "--base", "main"]);
    assert!(markdown.contains("Nothing changed"), "{markdown}");

    repo.git(&["checkout", "--quiet", "-b", "work"]);
    repo.write("lib/core.rs", "fn core() {\n    let _ = 1;\n}\n");
    repo.write("docs/plan.md", "# Plan\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "--quiet", "-m", "Work"]);
    let brief = repo.wh(&["explain", "--base", "main"]);
    assert_eq!(
        brief["data"]["resolved"]["paths"],
        json!(["docs/plan.md", "lib/core.rs"])
    );
    assert_eq!(ids(&brief["data"]["rules"]), ["rule.lib-no-dbg"]);
    assert_eq!(ids(&brief["data"]["principles"]), ["principle.lib"]);
    assert_eq!(ids(&brief["data"]["campaigns"]), ["campaign.lib"]);
    assert_eq!(brief["data"]["unread"], json!(["docs/plan.md"]));
    // Combined with --for, both are briefed.
    let both = repo.wh(&["explain", "--base", "main", "--for", "src/main.rs"]);
    assert_eq!(
        ids(&both["data"]["rules"]),
        ["rule.lib-no-dbg", "rule.no-dbg", "rule.small-functions"]
    );

    let unknown = repo.wh(&["explain", "--base", "no-such-branch"]);
    assert_eq!(unknown["state"], "needs_input", "{unknown}");
    let output = repo.run(&[
        "explain",
        "--base",
        "no-such-branch",
        "--format",
        "markdown",
    ]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
}

#[test]
fn markdown_puts_tradeoffs_first_and_lists_criteria_and_hard_checks() {
    let repo = Repo::new(&book());
    let markdown = repo.markdown(&["explain", "--for", "src/main.rs", "README.md"]);
    let order = [
        "# Decision brief: 2 path(s)",
        "## Purpose",
        "## Trade-offs in play",
        "## Principles",
        "## Campaigns",
        "## Judgement",
        "## Hard checks",
        "## Uncovered paths",
    ];
    let positions = order
        .iter()
        .map(|heading| {
            markdown
                .find(heading)
                .unwrap_or_else(|| panic!("{heading} missing:\n{markdown}"))
        })
        .collect::<Vec<_>>();
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "{markdown}"
    );
    assert!(markdown.contains("- `principle.finish` yields to `principle.clear`: Clarity first."));
    assert!(
        markdown.contains("- `principle.speed` yields to `principle.finish`: Finish before speed.")
    );
    assert!(markdown.contains(
        "1. Is each new function under 40 lines?\n   Unsure when: The diff does not show it."
    ));
    assert!(markdown.contains("3. Does each name say what the function does?"));
    assert!(!markdown.contains("[ ]"), "criteria are not checkboxes");
    assert!(!markdown.contains("yes case"), "examples stay in the JSON");
    assert!(
        markdown.contains(
            "| `rule.no-dbg` | tolerate (1) | AST query | proven | `wh check --rule rule.no-dbg` |"
        ),
        "{markdown}"
    );
    assert!(markdown.contains("- `campaign.debug`: No debug output. (rule.no-dbg: 1 -> 0)"));
    assert!(!markdown.contains("Out of play for src"), "{markdown}");
    assert!(
        !markdown.contains("The reason for principle.lib"),
        "{markdown}"
    );
    // Deterministic, and the same selection as the JSON.
    assert_eq!(
        markdown,
        repo.markdown(&["explain", "--for", "src/main.rs", "README.md"])
    );
}

#[test]
fn markdown_without_a_change_is_needs_input() {
    let repo = Repo::new(&book());
    let output = repo.run(&["explain", "--format", "markdown"]);
    assert_eq!(output.status.code(), Some(6), "needs_input");
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--for <paths> or --base <ref>"));
    let envelope = repo.wh(&["explain", "--format", "markdown"]);
    assert_eq!(envelope["state"], "needs_input");
}

#[test]
fn a_brief_over_whetstones_own_rulebook_is_selective_and_stable() {
    let own: Value = serde_json::from_slice(
        &fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(RULEBOOK)).expect("own rulebook"),
    )
    .expect("JSON");
    let repo = Repo::new(&own);
    let markdown = repo.markdown(&["explain", "--for", "src/lib.rs"]);
    assert!(markdown.starts_with("# Decision brief: 1 path(s)\n"));
    assert!(markdown.contains("## Purpose"));
    assert!(markdown.contains("## Hard checks"));
    assert_eq!(markdown, repo.markdown(&["explain", "--for", "src/lib.rs"]));
    let brief = repo.wh(&["explain", "--for", "src/lib.rs"]);
    let linked = brief["data"]["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .filter_map(|rule| rule["chain"]["principle"]["id"].as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let briefed = ids(&brief["data"]["principles"]);
    assert!(!briefed.is_empty());
    assert!(briefed.iter().all(|id| linked.contains(id.as_str())));
}

#[test]
fn restating_a_principle_to_add_a_tradeoff_keeps_its_source_and_reason() {
    let mut pack = book();
    pack["principles"][1]["source"] =
        json!({"kind": "pstack", "id": "prove-it-works", "version": "0.15.5"});
    let repo = Repo::new(&pack);
    let change = repo.wh(&[
        "change",
        "--kind",
        "principle",
        "--record-id",
        "principle.far",
        "--content",
        "The statement of principle.far.",
        "--yields-to",
        "principle.clear",
        "--yields-reason",
        "Clarity first.",
    ]);
    assert_eq!(change["state"], "success", "{change}");
    let written: Value =
        serde_json::from_slice(&fs::read(repo.root.join(RULEBOOK)).expect("read")).expect("JSON");
    let far = written["principles"]
        .as_array()
        .expect("principles")
        .iter()
        .find(|entry| entry["id"] == "principle.far")
        .expect("principle.far");
    assert_eq!(far["source"]["kind"], "pstack", "{far}");
    assert_eq!(far["rationale"], "The reason for principle.far.");
    assert_eq!(far["yields_to"][0]["principle"], "principle.clear");
}

#[test]
fn a_check_a_rubric_covers_names_the_judgement_owed_and_the_brief_command() {
    let repo = Repo::new(&book());
    repo.git(&["checkout", "--quiet", "-b", "work"]);
    repo.write(
        "src/main.rs",
        "fn main() {\n    dbg!(1);\n    let _ = 2;\n}\n",
    );
    repo.git(&["commit", "--quiet", "-am", "Work"]);

    let with = repo.run(&["--json", "check", "--base", "main"]);
    let envelope: Value = serde_json::from_slice(&with.stdout).expect("JSON");
    assert_eq!(envelope["state"], "success", "{envelope}");
    assert_eq!(
        ids(&envelope["data"]["judgement"]),
        ["rule.small-functions"]
    );
    let actions = envelope["permitted_actions"].as_array().expect("actions");
    assert!(
        actions.contains(&json!("wh explain --base main --format markdown")),
        "{actions:?}"
    );
    let annotations = repo.run(&["check", "--base", "main", "--format", "annotations"]);
    let annotated = String::from_utf8_lossy(&annotations.stdout);
    assert!(!annotated.contains("::notice"), "{annotated}");
    assert!(!annotated.contains("Judgement owed"), "{annotated}");

    // Without the rubric: the same state and exit code, and no action.
    let mut without = book();
    without["rules"].as_array_mut().expect("rules").pop();
    without["principles"][0]["id"] = json!("principle.clear");
    repo.write_book(&without);
    let bare = repo.run(&["--json", "check", "--base", "main"]);
    assert_eq!(bare.status.code(), with.status.code());
    let bare: Value = serde_json::from_slice(&bare.stdout).expect("JSON");
    assert_eq!(bare["state"], envelope["state"]);
    assert!(bare["data"].get("judgement").is_none());
    assert!(!bare["permitted_actions"]
        .as_array()
        .expect("actions")
        .iter()
        .any(|action| action
            .as_str()
            .is_some_and(|text| text.starts_with("wh explain"))));

    // Without a base, the brief is for the changed paths the rubric covers.
    repo.write_book(&book());
    repo.write(
        "src/main.rs",
        "fn main() {\n    dbg!(1);\n    let _ = 3;\n}\n",
    );
    let changed = repo.wh(&["check", "--changed"]);
    assert!(changed["permitted_actions"]
        .as_array()
        .expect("actions")
        .contains(&json!("wh explain --for src/main.rs --format markdown")));
}

/// A branch whose one commit corrects `src/main.rs`, as a reviewer would.
fn corrected(repo: &Repo) {
    repo.git(&["checkout", "--quiet", "-b", "review"]);
    repo.write(
        "src/main.rs",
        "fn main() {\n    dbg!(1);\n    let total = 2;\n}\n",
    );
    repo.git(&["commit", "--quiet", "-am", "Correct the name"]);
}

fn rubric_examples(repo: &Repo, criterion: usize) -> Vec<Value> {
    let book: Value =
        serde_json::from_slice(&fs::read(repo.root.join(RULEBOOK)).expect("read")).expect("JSON");
    let rule = book["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .find(|rule| rule["id"] == "rule.small-functions")
        .expect("rubric")
        .clone();
    rule["enforcer"]["criteria"][criterion - 1]["examples"]
        .as_array()
        .expect("examples")
        .clone()
}

#[test]
fn a_correction_finds_the_rules_that_already_read_its_files() {
    let repo = Repo::new(&book());
    corrected(&repo);
    let found = repo.wh(&["change", "--from-diff", "HEAD"]);
    assert_eq!(found["state"], "needs_input", "{found}");
    let matching = &found["data"]["matching_rules"];
    assert_eq!(ids(matching), ["rule.no-dbg", "rule.small-functions"]);
    assert_eq!(matching[0]["validation"], "hard");
    assert_eq!(matching[1]["validation"], "soft");
    assert_eq!(
        matching[1]["criteria"].as_array().expect("criteria").len(),
        3
    );
    let actions = found["permitted_actions"]
        .as_array()
        .expect("actions")
        .iter()
        .map(|action| action.as_str().expect("text").to_string())
        .collect::<Vec<_>>();
    assert!(actions.contains(&"wh change --from-diff HEAD --append-examples --kind rule --record-id rule.no-dbg --preview".to_string()), "{actions:?}");
    assert!(actions.contains(&"wh change --from-diff HEAD --append-criterion <N> --kind rule --record-id rule.small-functions --rationale <why it flags> --preview".to_string()), "{actions:?}");
    // One pointer for a trade-off, to the principle the rubric serves.
    let pointers = actions
        .iter()
        .filter(|action| action.starts_with("if the correction is a trade-off"))
        .collect::<Vec<_>>();
    assert_eq!(pointers.len(), 1, "{actions:?}");
    assert!(pointers[0].contains("--record-id principle.clear"));
    assert!(pointers[0].ends_with("--yields-to <principle id> --yields-reason <why> --preview"));
    // Drafting a new rule is still offered.
    assert!(actions
        .iter()
        .any(|action| action.contains("--record-id rule.<name>")));
    // A covered correction gets no draft of a new rule.
    assert!(found["data"].get("draft_rule").is_none(), "{found}");
    assert!(!found["summary"]
        .as_str()
        .expect("summary")
        .contains("No rule reads"));
    assert!(!actions
        .iter()
        .any(|action| action.starts_with("wh change --kind rule")));
}

/// A rulebook with a principle and no rule, so no rule reads any file.
fn no_rules() -> Value {
    json!({
        "schema": "whetstone.rulebook.v1",
        "purpose": {"statement": "Ship finished code.", "rationale": "Unfinished code costs the reader."},
        "principles": [principle("principle.finish", json!({}))],
        "rules": []
    })
}

fn texts(list: &Value) -> Vec<String> {
    list.as_array()
        .expect("array")
        .iter()
        .map(|item| item.as_str().expect("text").to_string())
        .collect()
}

#[test]
fn a_correction_no_rule_reads_offers_the_draft_of_a_new_rule() {
    let repo = Repo::new(&no_rules());
    repo.git(&["checkout", "--quiet", "-b", "review"]);
    repo.write("src/main.rs", "fn main() {\n    let total = 1;\n}\n");
    repo.git(&["commit", "--quiet", "-am", "Drop the dbg!"]);

    let found = repo.wh(&["change", "--from-diff", "HEAD"]);
    assert_eq!(found["state"], "needs_input", "{found}");
    let summary = found["summary"].as_str().expect("summary");
    assert!(
        summary.contains("No rule reads the corrected files"),
        "{summary}"
    );
    assert_eq!(found["data"]["matching_rules"], json!([]));
    let draft = &found["data"]["draft_rule"];
    let command = draft["command"].as_str().expect("command");
    assert_eq!(
        command,
        "wh change --kind rule --record-id rule.<name> --content <what must hold> --rationale <why> --serves <principle id> --strength <must|should> --ast <query with @match> --language <language> --path src/main.rs --flag-example '    dbg!(1);' --flag-path src/main.rs --flag-reason 'What the reviewer corrected in HEAD.' --pass-example '    let total = 1;' --pass-path src/main.rs --pass-reason 'The correction in HEAD.' --preview"
    );
    assert_eq!(draft["flag_examples"], 1);
    assert_eq!(draft["pass_examples"], 1);
    assert_eq!(draft["missing"], json!([]));
    assert_eq!(draft["paths"], json!(["src/main.rs"]));
    let actions = texts(&found["permitted_actions"]);
    assert_eq!(actions[0], command, "{actions:?}");

    // Filled in, the draft runs as it stands and its examples prove the rule.
    let filled = command
        .replacen("wh change", "--json change", 1)
        .replace("rule.<name>", "rule.no-dbg")
        .replace("<what must hold>", "'No dbg! is left in the source.'")
        .replace("<why>", "'Debug output is unfinished work.'")
        .replace("<principle id>", "principle.finish")
        .replace("<must|should>", "should")
        .replace("<query with @match>", &format!("'{DBG_QUERY}'"))
        .replace("<language>", "rust");
    let output = Command::new("sh")
        .arg("-c")
        .arg(format!("\"$WH\" {filled}"))
        .env("WH", env!("CARGO_BIN_EXE_whetstone"))
        .current_dir(&repo.root)
        .env("HOME", &repo.home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run the draft");
    let previewed: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "expected JSON ({error})\n{}",
            String::from_utf8_lossy(&output.stderr)
        )
    });
    assert_eq!(previewed["state"], "needs_decision", "{previewed:#}");
    assert_eq!(
        previewed["data"]["fixtures"][0]["state"], "proven",
        "{previewed:#}"
    );
}

#[test]
fn a_correction_that_only_adds_lines_drafts_a_pass_example_and_says_so() {
    let repo = Repo::new(&no_rules());
    corrected(&repo);
    let found = repo.wh(&["change", "--from-diff", "HEAD"]);
    let summary = found["summary"].as_str().expect("summary");
    assert!(
        summary.contains("No rule reads the corrected files"),
        "{summary}"
    );
    assert!(
        summary.contains("HEAD removes no line, so the draft has no flag example"),
        "{summary}"
    );
    let draft = &found["data"]["draft_rule"];
    assert_eq!(draft["flag_examples"], 0);
    assert_eq!(draft["pass_examples"], 1);
    assert_eq!(draft["missing"], json!(["flag"]));
    let command = draft["command"].as_str().expect("command");
    assert!(!command.contains("--flag-example"), "{command}");
    assert!(command.ends_with(
        "--pass-example '    let total = 2;' --pass-path src/main.rs --pass-reason 'The correction in HEAD.' --preview"
    ), "{command}");
}

#[test]
fn a_draft_from_a_large_correction_takes_the_first_hunks_and_says_how_many_it_left_out() {
    let repo = Repo::new(&no_rules());
    for index in 0..10 {
        repo.write(&format!("src/many/f{index}.rs"), "fn a() {}\n");
    }
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "--quiet", "-m", "many files"]);
    for index in 0..10 {
        repo.write(&format!("src/many/f{index}.rs"), "fn b() {}\n");
    }
    repo.git(&["commit", "--quiet", "-am", "rename them all"]);
    let found = repo.wh(&["change", "--from-diff", "HEAD"]);
    assert!(found["summary"]
        .as_str()
        .expect("summary")
        .contains("2 more hunk(s) were left out (the first 8 are taken)."));
    let draft = &found["data"]["draft_rule"];
    assert_eq!(draft["flag_examples"], 8);
    assert_eq!(draft["pass_examples"], 8);
    assert_eq!(draft["left_out"], 2);
    assert_eq!(draft["paths"].as_array().expect("paths").len(), 10);
    let command = draft["command"].as_str().expect("command");
    assert_eq!(command.matches("--flag-example").count(), 8);
    assert!(!command.contains("--flag-path src/many/f9.rs"), "{command}");
}

#[test]
fn append_criterion_anchors_a_rubric_with_the_changed_lines_and_the_reason() {
    let repo = Repo::new(&book());
    corrected(&repo);
    let before = rubric_examples(&repo, 3);
    let preview = repo.wh(&[
        "change",
        "--from-diff",
        "HEAD",
        "--append-criterion",
        "3",
        "--kind",
        "rule",
        "--record-id",
        "rule.small-functions",
        "--rationale",
        "A bare number says nothing; name what it holds.",
        "--preview",
    ]);
    assert_eq!(preview["state"], "needs_decision", "{preview}");
    assert_eq!(preview["data"]["from_diff"]["criterion"], 3);
    assert_eq!(
        rubric_examples(&repo, 3),
        before,
        "a preview writes nothing"
    );

    let written = repo.wh(&[
        "change",
        "--from-diff",
        "HEAD",
        "--append-criterion",
        "3",
        "--kind",
        "rule",
        "--record-id",
        "rule.small-functions",
        "--rationale",
        "A bare number says nothing; name what it holds.",
    ]);
    assert_eq!(written["state"], "success", "{written}");
    let after = rubric_examples(&repo, 3);
    assert_eq!(
        &after[..before.len()],
        &before[..],
        "earlier anchors are kept"
    );
    let added = &after[before.len()..];
    assert_eq!(added.len(), 1, "{added:?}");
    // Only the changed lines: the hunk added one line and removed none.
    assert_eq!(added[0]["input"], "    let total = 2;\n");
    assert_eq!(added[0]["expected"], "pass");
    assert!(added[0]["reason"]
        .as_str()
        .expect("reason")
        .starts_with("A bare number says nothing; name what it holds. (after, HEAD"));
    // Other criteria are untouched.
    assert_eq!(rubric_examples(&repo, 1).len(), 2);
}

#[test]
fn append_criterion_refuses_what_it_cannot_anchor() {
    let repo = Repo::new(&book());
    corrected(&repo);
    let ask = |args: &[&str]| {
        let mut all = vec!["change", "--from-diff", "HEAD", "--kind", "rule"];
        all.extend_from_slice(args);
        let response = repo.wh(&all);
        assert_eq!(response["state"], "needs_input", "{response}");
        response["blocking_questions"][0]
            .as_str()
            .expect("question")
            .to_string()
    };
    assert!(ask(&[
        "--append-criterion",
        "4",
        "--record-id",
        "rule.small-functions",
        "--rationale",
        "why"
    ])
    .contains("numbered 1 to 3"));
    assert!(ask(&[
        "--append-criterion",
        "1",
        "--record-id",
        "rule.small-functions"
    ])
    .contains("--rationale"));
    assert!(ask(&[
        "--append-criterion",
        "1",
        "--record-id",
        "rule.no-dbg",
        "--rationale",
        "why"
    ])
    .contains("--append-examples"));
    assert!(ask(&[
        "--append-criterion",
        "1",
        "--record-id",
        "rule.missing",
        "--rationale",
        "why"
    ])
    .contains("not a rule"));
    let both = repo.run(&[
        "change",
        "--from-diff",
        "HEAD",
        "--append-criterion",
        "1",
        "--append-examples",
        "--kind",
        "rule",
        "--record-id",
        "rule.small-functions",
    ]);
    assert_eq!(both.status.code(), Some(2), "the flags conflict");
}

#[test]
fn append_criterion_refuses_a_hunk_too_long_for_an_anchor() {
    let repo = Repo::new(&book());
    repo.git(&["checkout", "--quiet", "-b", "long"]);
    repo.write(
        "src/main.rs",
        &format!(
            "fn main() {{\n    dbg!(1);\n    let _ = \"{}\";\n}}\n",
            "x".repeat(1600)
        ),
    );
    repo.git(&["commit", "--quiet", "-am", "Long"]);
    let response = repo.wh(&[
        "change",
        "--from-diff",
        "HEAD",
        "--append-criterion",
        "1",
        "--kind",
        "rule",
        "--record-id",
        "rule.small-functions",
        "--rationale",
        "why",
        "--preview",
    ]);
    assert_eq!(response["state"], "needs_input", "{response}");
    assert!(response["blocking_questions"][0]
        .as_str()
        .expect("question")
        .contains("over 1500 characters"));
}

/// The jq filter the scaffolded workflow uses to decide whether a pull
/// request's brief goes to the job summary.
fn summary_filter() -> String {
    let template = include_str!("../assets/ci/whetstone.yml");
    let start = template.find("jq -e '").expect("the filter") + "jq -e '".len();
    let end = start + template[start..].find('\'').expect("its end");
    template[start..end].to_string()
}

fn summary_wanted(brief: &[u8]) -> bool {
    let mut jq = Command::new("jq")
        .args(["-e", &summary_filter()])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("jq");
    std::io::Write::write_all(jq.stdin.as_mut().expect("stdin"), brief).expect("write");
    jq.wait().expect("jq").success()
}

#[test]
fn the_decision_loop_walks_brief_check_capture_and_ci() {
    let repo = Repo::new(&book());
    repo.git(&["checkout", "--quiet", "-b", "work"]);
    repo.write(
        "src/main.rs",
        "fn main() {\n    dbg!(1);\n    let n = 2;\n}\n",
    );
    repo.write("docs/new.md", "# New\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "--quiet", "-m", "Work"]);

    // Brief: linked principles with their reasons and trade-offs, the
    // served and measured campaigns, and the fallback for the new file,
    // without the out-of-scope principle's rationale.
    let brief = repo.run(&["--json", "explain", "--base", "main"]);
    let envelope: Value = serde_json::from_slice(&brief.stdout).expect("JSON");
    let data = &envelope["data"];
    assert_eq!(
        data["resolved"]["paths"],
        json!(["docs/new.md", "src/main.rs"])
    );
    assert_eq!(
        ids(&data["principles"]),
        ["principle.clear", "principle.finish"]
    );
    assert_eq!(
        data["principles"][1]["yields_to"][0]["target"],
        "principle.clear"
    );
    assert_eq!(
        ids(&data["campaigns"]),
        ["campaign.finish", "campaign.debug"]
    );
    assert_eq!(data["unread"], json!(["docs/new.md"]));
    assert!(ids(&data["fallback"]["principles"]).contains(&"principle.lib".to_string()));
    assert!(!String::from_utf8_lossy(&brief.stdout).contains("The reason for principle.lib"));
    assert!(
        summary_wanted(&brief.stdout),
        "a rubric applies, so CI writes the brief"
    );

    let markdown = repo.markdown(&["explain", "--base", "main"]);
    assert!(markdown.contains("`principle.finish` yields to `principle.clear`"));
    assert!(markdown.contains("1. Is each new function under 40 lines?"));
    assert!(markdown.contains("## Hard checks"));

    // Check: passes, owes judgement, names the brief, adds no annotation.
    let check = repo.run(&["--json", "check", "--base", "main"]);
    assert_eq!(check.status.code(), Some(0));
    let check: Value = serde_json::from_slice(&check.stdout).expect("JSON");
    assert_eq!(ids(&check["data"]["judgement"]), ["rule.small-functions"]);
    assert!(check["permitted_actions"]
        .as_array()
        .expect("actions")
        .contains(&json!("wh explain --base main --format markdown")));

    // Capture: the rules reading the corrected file, then a rubric anchor.
    let found = repo.wh(&["change", "--from-diff", "HEAD"]);
    assert_eq!(
        ids(&found["data"]["matching_rules"]),
        ["rule.no-dbg", "rule.small-functions"]
    );
    let anchored = repo.wh(&[
        "change",
        "--from-diff",
        "HEAD",
        "--append-criterion",
        "1",
        "--kind",
        "rule",
        "--record-id",
        "rule.small-functions",
        "--rationale",
        "Name what it holds.",
        "--preview",
    ]);
    assert_eq!(anchored["state"], "needs_decision", "{anchored}");
    assert_eq!(anchored["data"]["from_diff"]["examples"], 2);

    // CI: the scaffold carries the conditional summary step, no comment.
    let wired = repo.wh(&["init", "--action", "wire", "--ci"]);
    assert_eq!(wired["state"], "success", "{wired}");
    let workflow =
        fs::read_to_string(repo.root.join(".github/workflows/whetstone.yml")).expect("workflow");
    assert!(workflow.contains("$GITHUB_STEP_SUMMARY"));
    assert!(!workflow.contains("gh pr comment") && !workflow.contains("WHETSTONE_PR_BRIEF"));

    // A brief with no rubric and no trade-off writes no summary.
    let quiet = repo.run(&["--json", "explain", "--for", "docs/new.md"]);
    assert!(!summary_wanted(&quiet.stdout));
}

#[test]
fn check_judgement_carries_category_owner_and_owners() {
    let mut multi = book();
    multi["categories"] = json!([
        {"id": "quality", "owners": ["@a", "@b"]}
    ]);
    // Give principle.clear (which rule.small-functions serves) the quality category.
    multi["principles"][0]["category"] = json!("quality");
    let repo = Repo::new(&multi);

    let check = repo.wh(&["check"]);
    assert_eq!(check["state"], "success", "{check}");
    let judgement = check["data"]["judgement"].as_array().expect("judgement");
    assert_eq!(judgement.len(), 1, "{judgement:?}");
    assert_eq!(judgement[0]["id"], "rule.small-functions");
    assert_eq!(judgement[0]["category"], "quality");
    assert_eq!(judgement[0]["owner"], "@a");
    assert_eq!(judgement[0]["owners"], json!(["@a", "@b"]));

    // When the rubric's principle has no category, category/owner are null and owners is [].
    let uncat_repo = Repo::new(&book());
    let uncat_check = uncat_repo.wh(&["check"]);
    let uncat_j = &uncat_check["data"]["judgement"][0];
    assert!(uncat_j["category"].is_null(), "{uncat_j}");
    assert!(uncat_j["owner"].is_null(), "{uncat_j}");
    assert_eq!(uncat_j["owners"], json!([]));
}

#[test]
fn brief_markdown_and_explain_text_list_every_category_owner() {
    let mut multi = book();
    multi["categories"] = json!([
        {"id": "quality", "owners": ["@a", "@b"]}
    ]);
    let repo = Repo::new(&multi);

    let markdown = repo.markdown(&["explain", "--for", "src/main.rs"]);
    assert!(
        markdown.contains("`principle.finish` (quality, @a, @b)"),
        "{markdown}"
    );

    let brief_json = repo.wh(&["explain", "--for", "src/main.rs"]);
    let brief_text = brief_json["data"]["text"].as_str().expect("text");
    assert!(
        brief_text.contains("principle.finish (quality, @a, @b)"),
        "{brief_text}"
    );

    let explained = repo.wh(&["explain", "principle.finish"]);
    let explain_text = explained["data"]["text"].as_str().expect("text");
    assert!(
        explain_text.contains("Category: quality, owned by @a, @b"),
        "{explain_text}"
    );
    assert!(
        explain_text.contains("(category quality, owned by @a, @b)"),
        "{explain_text}"
    );
}

#[test]
fn explain_base_and_check_ci_and_sweep_surface_structured_rubrics_tradeoffs_and_globbed_paths() {
    let mut multi = book();
    // Give the rubric a brace-globbed path pattern (common in TS/JS/monorepos)
    // and ensure a principle trade-off is active.
    multi["rules"][2]["paths"] = json!(["apps/{web,api}/src/**/*.{ts,tsx}", "src/**/"]);
    multi["rules"][0]["strength"] = json!("should");
    multi["rules"][0]["paths"] = json!(["src/**"]);
    let repo = Repo::new(&multi);
    repo.write("apps/api/src/routes/health.ts", "export const ok = true;\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "--quiet", "-m", "Add api route"]);

    // Branch change touching a brace-globbed TS file and a Rust file with dbg!
    repo.git(&["checkout", "--quiet", "-b", "upkeep/sweep-fix"]);
    repo.write(
        "apps/web/src/components/Button.tsx",
        "export function Button() { return null; }\n",
    );
    repo.write(
        "src/main.rs",
        "fn main() {\n    dbg!(1);\n    let _ = 2;\n}\n",
    );
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "--quiet", "-m", "Touch web component and main"]);

    // 1. wh explain --base main --json: deterministic structured rubrics + tradeoffs.
    let explain = repo.wh(&["explain", "--base", "main"]);
    assert_eq!(explain["state"], "success", "{explain}");
    let rubrics = explain["data"]["rubrics"]
        .as_array()
        .expect("data.rubrics array");
    assert_eq!(rubrics.len(), 1, "{rubrics:?}");
    let rubric = &rubrics[0];
    assert_eq!(rubric["id"], "rule.small-functions");
    assert_eq!(rubric["rule"], "rule.small-functions");
    let digest = rubric["rule_digest"].as_str().expect("rule_digest");
    assert!(
        digest.starts_with("sha256:") && digest.len() == "sha256:".len() + 64,
        "invalid rule_digest: {digest}"
    );
    assert_eq!(rubric["scope"], "the diff's functions");
    assert_eq!(rubric["criteria"].as_array().expect("criteria").len(), 3);
    assert_eq!(
        rubric["matched_paths"],
        json!(["apps/web/src/components/Button.tsx", "src/main.rs"])
    );
    assert_eq!(
        rubric["yields_to"],
        json!([{
            "principle": "principle.finish",
            "principle_statement": "The statement of principle.finish.",
            "yields_to": "principle.clear",
            "yields_to_statement": "The statement of principle.clear.",
            "reason": "Clarity first."
        }])
    );
    // BriefRule also carries digest.
    let brief_rubric_rule = explain["data"]["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .find(|r| r["id"] == "rule.small-functions")
        .expect("rule.small-functions");
    assert_eq!(brief_rubric_rule["digest"], digest);

    let finish_principle = explain["data"]["principles"]
        .as_array()
        .expect("principles")
        .iter()
        .find(|p| p["id"] == "principle.finish")
        .expect("principle.finish");
    assert_eq!(
        finish_principle["yields_to"][0]["target"],
        "principle.clear"
    );
    assert_eq!(finish_principle["yields_to"][0]["reason"], "Clarity first.");

    // 2. wh check --ci --base main --json: matches brace-globbed rubric paths,
    //    surfaces rule_digest + matched_paths + files_in_scope + tradeoffs,
    //    and never alters exit code.
    let ci_check = repo.run(&["--json", "check", "--ci", "--base", "main"]);
    assert_eq!(ci_check.status.code(), Some(0));
    let ci_env: Value = serde_json::from_slice(&ci_check.stdout).expect("JSON");
    assert_eq!(ci_env["state"], "success", "{ci_env}");
    let ci_judgement = ci_env["data"]["judgement"]
        .as_array()
        .expect("ci judgement");
    assert_eq!(ci_judgement.len(), 1, "{ci_judgement:?}");
    assert_eq!(ci_judgement[0]["id"], "rule.small-functions");
    assert_eq!(ci_judgement[0]["rule"], "rule.small-functions");
    assert_eq!(ci_judgement[0]["rule_digest"], digest);
    assert_eq!(
        ci_judgement[0]["matched_paths"],
        json!(["apps/web/src/components/Button.tsx", "src/main.rs"])
    );
    assert_eq!(ci_judgement[0]["files_in_scope"], 2);
    assert_eq!(ci_judgement[0]["yields_to"], rubric["yields_to"]);
    assert!(
        ci_env["data"]["tradeoffs"].as_array().is_some_and(|t| t
            .iter()
            .any(|item| item["principle"] == "principle.finish"
                && item["yields_to"] == "principle.clear")),
        "{ci_env}"
    );

    // 3. wh check --sweep --json: surfaces applicable rubrics in data.judgement
    //    and active tradeoffs in data.tradeoffs, while keeping mechanical
    //    findings.json pure and exit codes unchanged.
    let sweep_json = repo.run(&["--json", "check", "--sweep"]);
    assert_eq!(sweep_json.status.code(), Some(0));
    let sweep_env: Value = serde_json::from_slice(&sweep_json.stdout).expect("JSON");
    assert_eq!(sweep_env["state"], "success", "{sweep_env}");
    let sweep_findings = sweep_env["data"]["findings"]
        .as_array()
        .expect("sweep findings");
    assert!(
        sweep_findings
            .iter()
            .all(|f| f["responsibility"] != "rule.small-functions"),
        "rubrics must never enter mechanical findings.json: {sweep_findings:?}"
    );
    assert!(
        sweep_findings
            .iter()
            .any(|f| f["responsibility"] == "rule.no-dbg"),
        "mechanical should rule still emits findings: {sweep_findings:?}"
    );
    let sweep_judgement = sweep_env["data"]["judgement"]
        .as_array()
        .expect("sweep judgement");
    assert_eq!(sweep_judgement.len(), 1, "{sweep_judgement:?}");
    assert_eq!(sweep_judgement[0]["rule"], "rule.small-functions");
    assert_eq!(sweep_judgement[0]["rule_digest"], digest);
    let matched = sweep_judgement[0]["matched_paths"]
        .as_array()
        .expect("matched_paths");
    assert!(matched.contains(&json!("apps/api/src/routes/health.ts")));
    assert!(matched.contains(&json!("apps/web/src/components/Button.tsx")));
    assert!(matched.contains(&json!("src/main.rs")));
    assert_eq!(sweep_judgement[0]["files_in_scope"], matched.len());
    assert!(
        sweep_env["data"]["tradeoffs"].as_array().is_some_and(|t| t
            .iter()
            .any(|item| item["principle"] == "principle.finish"
                && item["yields_to"] == "principle.clear")),
        "{sweep_env}"
    );

    // Plain `wh check --sweep` prints ONLY the pure mechanical findings.json array.
    let sweep_plain = repo.run(&["check", "--sweep"]);
    assert_eq!(sweep_plain.status.code(), Some(0));
    let plain_findings: Vec<Value> =
        serde_json::from_slice(&sweep_plain.stdout).expect("findings.json array");
    assert!(plain_findings
        .iter()
        .all(|f| f["responsibility"] != "rule.small-functions"));
}
