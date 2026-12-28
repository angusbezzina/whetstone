//! The rules worth retiring: a rule that repeats another rule's check, a
//! rule that reads no file and a lint rule suppressed more often than held
//! are named, with their reason and the retire
//! command, by `wh check`, the bare `wh` map, `wh dash` and `wh explain`;
//! nothing is said when there are none, and a check's verdict never moves.
//! `wh change` refuses a draft that repeats a held rule's check, and the
//! batch drafts (prose, starters) skip it by name.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};

#[path = "support/rulebook.rs"]
mod rulebook;

struct Repo {
    _temp: tempfile::TempDir,
    root: PathBuf,
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

impl Repo {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().join("project");
        std::fs::create_dir_all(root.join("src")).expect("project");
        git(&root, &["init", "--quiet"]);
        git(&root, &["config", "user.name", "Test Owner"]);
        git(&root, &["config", "user.email", "owner@example.invalid"]);
        git(&root, &["config", "commit.gpgsign", "false"]);
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").expect("write");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "--quiet", "-m", "base"]);
        Self { _temp: temp, root }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(args)
            .current_dir(&self.root)
            .output()
            .expect("whetstone")
    }

    fn wh(&self, args: &[&str]) -> Value {
        let mut all = args.to_vec();
        all.push("--json");
        let output = self.run(&all);
        serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!(
                "no envelope ({error}): {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        })
    }

    fn ok(&self, args: &[&str]) -> Value {
        let response = self.wh(args);
        assert_eq!(response["state"], "success", "{args:?}: {response}");
        response
    }

    fn rulebook(&self) -> String {
        std::fs::read_to_string(self.root.join("whetstone/rulebook.json")).expect("rulebook")
    }

    /// A rule written straight into the file, as a hand edit would.
    fn hand_written(&self, id: &str, command: &str, paths: &[&str]) {
        rulebook::add_rule(
            &self.root,
            id,
            &format!("{id} holds."),
            &json!({
                "type": "rule",
                "strength": "must",
                "enforcer": {"kind": "validator", "command": command},
                "paths": paths,
            }),
        );
    }
}

fn validator(id: &str, command: &str, path: &str) -> Vec<String> {
    [
        "change",
        "--kind",
        "rule",
        "--record-id",
        id,
        "--content",
        "The rule holds.",
        "--rationale",
        "It matters.",
        "--strength",
        "must",
        "--validator",
        command,
        "--path",
        path,
        "--allow-unvalidated",
        "--unproven-until",
        "9999-12-31",
        "--unproven-reason",
        "Not what is tested.",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

fn strings(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

#[test]
fn a_draft_that_repeats_a_held_rules_check_is_refused_by_name() {
    let repo = Repo::new();
    repo.ok(&["change", "--kind", "mission", "--content", "Ship."]);
    repo.ok(&strings(&validator("rule.held", "true", "src/**")));
    let before = repo.rulebook();

    // By flags.
    let refused = repo.wh(&strings(&validator("rule.again", "true", "src/**")));
    assert_eq!(refused["state"], "conflict", "{refused}");
    let summary = refused["summary"].as_str().expect("summary");
    assert!(
        summary.contains("rule.again would run the same check as rule.held"),
        "{summary}"
    );
    assert!(
        summary.contains("the rulebook was not changed"),
        "{summary}"
    );
    assert_eq!(
        refused["data"]["duplicate"],
        json!({"rule": "rule.again", "of": "rule.held"})
    );
    assert_eq!(repo.rulebook(), before);

    // By a definition.
    let refused = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.again",
        "--content",
        "The rule holds.",
        "--rationale",
        "It matters.",
        "--definition",
        r#"{"type":"rule","strength":"should","enforcer":{"kind":"validator","command":"true"},"paths":["src/**"]}"#,
        "--allow-unvalidated",
    ]);
    assert_eq!(refused["state"], "conflict", "{refused}");
    assert_eq!(repo.rulebook(), before);

    // The held rule itself can still change, and a rule over other files is
    // a different check.
    repo.ok(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.held",
        "--content",
        "The rule still holds.",
    ]);
    repo.ok(&strings(&validator("rule.elsewhere", "true", "tests/**")));
}

#[test]
fn rules_that_share_a_script_reading_the_rule_id_are_different_checks() {
    let repo = Repo::new();
    std::fs::create_dir_all(repo.root.join("whetstone/checks")).expect("checks");
    std::fs::write(
        repo.root.join("whetstone/checks/family.sh"),
        "#!/bin/sh\ncase \"$WH_RULE\" in\n  rule.one) exit 0 ;;\n  rule.two) exit 0 ;;\nesac\n",
    )
    .expect("script");
    repo.ok(&["change", "--kind", "mission", "--content", "Ship."]);
    repo.ok(&strings(&validator(
        "rule.one",
        "sh whetstone/checks/family.sh",
        "src/**",
    )));
    repo.ok(&strings(&validator(
        "rule.two",
        "sh whetstone/checks/family.sh",
        "src/**",
    )));
    assert_eq!(
        repo.ok(&["dash"])["data"]["current"]["retire_candidates"],
        json!([])
    );
}

#[test]
fn prose_and_starters_that_repeat_a_held_check_are_skipped_by_name() {
    let repo = Repo::new();
    std::fs::write(
        repo.root.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\n",
    )
    .expect("manifest");
    repo.ok(&["change", "--kind", "mission", "--content", "Ship."]);
    repo.ok(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.formatted",
        "--content",
        "Rust is formatted.",
        "--rationale",
        "Diffs stay small.",
        "--strength",
        "must",
        "--formatter",
        "cargo fmt --all -- --check",
        "--allow-unvalidated",
        "--unproven-until",
        "9999-12-31",
        "--unproven-reason",
        "Not what is tested.",
    ]);
    repo.ok(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.tests",
        "--content",
        "The tests pass.",
        "--rationale",
        "Proof before done.",
        "--strength",
        "must",
        "--test",
        "cargo test",
        "--allow-unvalidated",
        "--unproven-until",
        "9999-12-31",
        "--unproven-reason",
        "Not what is tested.",
    ]);
    let before = repo.rulebook();

    let compiled = repo.wh(&[
        "change",
        "--from-text",
        "Code must be formatted with cargo fmt.",
    ]);
    let already = &compiled["data"]["already"][0];
    assert_eq!(already["record_id"], "rule.formatted", "{compiled}");
    assert_eq!(
        already["reason"], "rule.formatted already runs this check",
        "{compiled}"
    );
    assert_eq!(repo.rulebook(), before);

    let agreed = repo.wh(&[
        "init",
        "--action",
        "agree",
        "--starter",
        "rule.prove-it-works",
    ]);
    assert!(
        agreed
            .to_string()
            .contains("rule.prove-it-works was not drafted: rule.tests already runs its check."),
        "{agreed}"
    );
    assert_eq!(repo.rulebook(), before);
}

#[test]
fn each_surface_names_the_rules_worth_retiring_and_the_verdict_holds() {
    let repo = Repo::new();
    repo.hand_written("rule.held", "true", &["src/**"]);
    repo.hand_written("rule.again", "true", &["src/**"]);
    repo.hand_written("rule.nowhere", "true", &["lib/**"]);
    // A lint rule the code turns off twice and keeps in one file.
    std::fs::write(
        repo.root.join("src/old.rs"),
        "#[allow(dead_code)]\nfn a() {}\n#[allow(dead_code)]\nfn b() {}\n",
    )
    .expect("write");
    rulebook::add_rule(
        &repo.root,
        "rule.suppressed",
        "No dead code.",
        &json!({
            "type": "rule",
            "strength": "should",
            "enforcer": {"kind": "lint", "tool": "true", "code": "dead_code"},
            "paths": ["src/**"],
        }),
    );

    let expected = json!([
        {
            "rule": "rule.again",
            "reason": "duplicate",
            "of": "rule.held",
            "why": "it runs the same check as rule.held (the same validator over the same files), so every break is reported twice",
            "retire": "wh change --retire rule.again --rationale \"<why>\"",
            "instead": "wh change --kind rule --record-id rule.again --path <glob>",
        },
        {
            "rule": "rule.nowhere",
            "reason": "scope_rot",
            "why": "its paths match no file in this repository (scope rot), so it cannot flag",
            "retire": "wh change --retire rule.nowhere --rationale \"<why>\"",
            "instead": "wh change --kind rule --record-id rule.nowhere --path <glob>",
        },
        {
            "rule": "rule.suppressed",
            "reason": "fought_not_followed",
            "suppressions": 2,
            "held": 1,
            "why": "the code suppresses it inline 2 times and holds it in only 1 file in scope with no suppression, so it is fought more than followed",
            "retire": "wh change --retire rule.suppressed --rationale \"<why>\"",
            "instead": "wh change --kind rule --record-id rule.suppressed --exclude <glob> (narrow it to where it holds)",
        },
    ]);

    // wh check: one closing line, the field, and the verdict unmoved.
    let check = repo.run(&["check", "--json"]);
    assert_eq!(check.status.code(), Some(0));
    let check: Value = serde_json::from_slice(&check.stdout).expect("envelope");
    assert_eq!(check["state"], "success", "{check}");
    assert_eq!(check["data"]["retire_candidates"], expected);
    let summary = check["summary"].as_str().expect("summary");
    assert!(
        summary.contains(
            "Worth retiring: rule.again (duplicates rule.held), rule.nowhere (reads no file), rule.suppressed (suppressed 2 times, held in 1 file)."
        ),
        "{summary}"
    );
    assert!(
        summary.contains("wh change --retire rule.again --rationale"),
        "{summary}"
    );

    // The bare map and wh dash: the candidates, and one Health item.
    for view in [repo.ok(&[]), repo.ok(&["dash"])] {
        let current = &view["data"]["current"];
        assert_eq!(current["retire_candidates"], expected, "{view}");
        let items = current["health"]["items"].as_array().expect("items");
        let retire = items
            .iter()
            .filter(|item| item["kind"] == "retire")
            .collect::<Vec<_>>();
        assert_eq!(retire.len(), 1, "{items:?}");
        assert_eq!(
            retire[0]["records"],
            json!(["rule.again", "rule.nowhere", "rule.suppressed"])
        );
        assert!(
            retire[0]["text"]
                .as_str()
                .expect("text")
                .contains("rule.again repeats rule.held; rule.nowhere reads no file; rule.suppressed is suppressed 2 times and held in 1 file"),
            "{}",
            retire[0]
        );
        assert!(
            !items.iter().any(|item| item["text"]
                .as_str()
                .is_some_and(|text| text.contains("(scope rot)."))),
            "the scope rot is named once: {items:?}"
        );
    }
    let page = repo.run(&["dash", "--format", "markdown"]);
    let page = String::from_utf8_lossy(&page.stdout);
    assert!(
        page.contains("**[retire]** 3 rules are worth retiring"),
        "{page}"
    );

    // wh explain: on the rule named, and on the rule whose check it repeats.
    let again = repo.ok(&["explain", "rule.again"]);
    assert_eq!(again["data"]["retire_candidates"], json!([expected[0]]));
    let text = again["data"]["text"].as_str().expect("text");
    assert!(
        text.contains("Worth retiring: it runs the same check as rule.held"),
        "{text}"
    );
    assert!(
        again["permitted_actions"]
            .to_string()
            .contains("wh change --retire rule.again"),
        "{again}"
    );
    let held = repo.ok(&["explain", "rule.held"]);
    let text = held["data"]["text"].as_str().expect("text");
    assert!(
        text.contains("Worth retiring: rule.again, which repeats this rule's check"),
        "{text}"
    );
    let nowhere = repo.ok(&["explain", "rule.nowhere"]);
    assert_eq!(nowhere["data"]["retire_candidates"], json!([expected[1]]));
    let suppressed = repo.ok(&["explain", "rule.suppressed"]);
    assert_eq!(
        suppressed["data"]["retire_candidates"],
        json!([expected[2]])
    );
}

#[test]
fn with_nothing_worth_retiring_every_surface_is_silent() {
    let repo = Repo::new();
    repo.hand_written("rule.one", "true", &["src/**"]);
    repo.hand_written("rule.two", "true other", &["src/**"]);

    let check = repo.ok(&["check"]);
    assert_eq!(check["data"]["retire_candidates"], json!([]));
    assert!(
        !check["summary"]
            .as_str()
            .expect("summary")
            .contains("retir"),
        "{check}"
    );
    for view in [repo.ok(&[]), repo.ok(&["dash"])] {
        let current = &view["data"]["current"];
        assert_eq!(current["retire_candidates"], json!([]));
        assert!(
            !current["health"]["items"]
                .as_array()
                .expect("items")
                .iter()
                .any(|item| item["kind"] == "retire"),
            "{view}"
        );
    }
    let explained = repo.ok(&["explain", "rule.one"]);
    assert!(explained["data"].get("retire_candidates").is_none());
    assert!(
        !explained["data"]["text"]
            .as_str()
            .expect("text")
            .contains("Worth retiring"),
        "{explained}"
    );
}
