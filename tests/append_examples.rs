//! Append-only regression example workflows on `wh change`:
//! - Hard rules: `--add-pass-example` / `--add-flag-example`
//! - Diff capture: `--from-diff <commit> --append-examples`
//! - Soft rubrics: `--add-criterion-pass` / `--add-criterion-flag`
//! - Cap enforcement (`MAX_RULE_EXAMPLES` = 32), missing-rule refusal, and command echo.

#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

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
        fs::create_dir_all(root.join("src/tests")).expect("src/tests");
        fs::create_dir_all(root.join("whetstone")).expect("whetstone");
        fs::create_dir_all(&home).expect("home");
        let repo = Self {
            _temp: temp,
            root,
            home,
        };
        repo.git(&["init", "--quiet"]);
        repo.git(&["config", "user.name", "Test Owner"]);
        repo.git(&["config", "user.email", "owner@example.invalid"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        fs::write(repo.root.join("src/main.rs"), "fn main() {}\n").expect("main");
        fs::write(repo.root.join("src/tests/helper.rs"), "pub fn h() {}\n").expect("helper");
        repo.write_book(book);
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

    fn write_book(&self, book: &Value) {
        fs::write(
            self.root.join(RULEBOOK),
            serde_json::to_vec_pretty(book).expect("encode"),
        )
        .expect("rulebook");
    }

    fn rulebook(&self) -> Value {
        serde_json::from_slice(&fs::read(self.root.join(RULEBOOK)).expect("read")).expect("JSON")
    }

    fn wh(&self, args: &[&str]) -> (i32, Value) {
        let mut full = args.to_vec();
        full.insert(full.len().min(1), "--json");
        let output = Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(&full)
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("run whetstone");
        let code = output.status.code().unwrap_or(-1);
        let value: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!(
                "expected JSON ({error})\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        });
        (code, value)
    }
}

fn starter_book() -> Value {
    json!({
        "schema": "whetstone.rulebook.v1",
        "purpose": { "statement": "Keep code clean." },
        "principles": [
            {
                "id": "principle.clean",
                "statement": "No unfinished work.",
                "source": { "kind": "custom" }
            }
        ],
        "rules": [
            {
                "id": "rule.no-dbg",
                "statement": "Source has no dbg! macro.",
                "rationale": "Debug output is unfinished work.",
                "strength": "must",
                "paths": ["src/**"],
                "enforcer": {
                    "kind": "ast",
                    "query": DBG_QUERY,
                    "language": "rust"
                },
                "examples": [
                    { "input": "fn f() { dbg!(1); }", "expected": "flag", "reason": "dbg in prod", "path": "src/main.rs" },
                    { "input": "fn f() {}", "expected": "pass", "reason": "clean prod", "path": "src/main.rs" }
                ],
                "source": { "kind": "principle", "reference": "principle.clean" }
            },
            {
                "id": "rule.naming-rubric",
                "statement": "Public APIs use clear verb names.",
                "rationale": "Readers should know intent immediately.",
                "strength": "should",
                "paths": ["src/**"],
                "enforcer": {
                    "kind": "rubric",
                    "scope": "public functions in the diff",
                    "criteria": [
                        {
                            "question": "Does the function name start with a verb?",
                            "examples": [
                                { "input": "pub fn load_config()", "expected": "pass", "reason": "verb" },
                                { "input": "pub fn config_data()", "expected": "flag", "reason": "noun" }
                            ]
                        },
                        {
                            "question": "Is it free of abbreviations?",
                            "examples": [
                                { "input": "pub fn retry_count()", "expected": "pass", "reason": "full words" },
                                { "input": "pub fn rty_cnt()", "expected": "flag", "reason": "abbrev" }
                            ]
                        },
                        {
                            "question": "Does the name match side effects?",
                            "examples": [
                                { "input": "pub fn save_state()", "expected": "pass", "reason": "clear write" },
                                { "input": "pub fn read_and_mutate()", "expected": "flag", "reason": "mixed" }
                            ]
                        }
                    ]
                },
                "source": { "kind": "principle", "reference": "principle.clean" }
            }
        ]
    })
}

#[test]
fn add_pass_example_flips_proof_to_failing_until_rule_is_tightened_and_preserves_prior() {
    let repo = Repo::new(&starter_book());

    // 1. Append a false positive under src/tests/helper.rs with --preview:
    //    existing rule still flags it -> proof flips to failing, rulebook untouched.
    let (_code, resp) = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.no-dbg",
        "--add-pass-example",
        "fn helper() { dbg!(42); }",
        "--pass-path",
        "src/tests/helper.rs",
        "--pass-reason",
        "Test helper diagnostic allowed",
        "--preview",
    ]);
    assert_eq!(resp["state"].as_str(), Some("needs_input"), "{resp}");
    assert_eq!(resp["data"]["written"], json!(false));
    assert_eq!(
        resp["data"]["fixtures"][0]["state"].as_str(),
        Some("failing"),
        "{resp}"
    );
    assert_eq!(
        resp["data"]["loop"][0]["proof"].as_str(),
        Some("failing"),
        "{resp}"
    );
    assert_eq!(
        resp["data"]["fixtures"][0]["examples"]
            .as_array()
            .map(Vec::len),
        Some(3),
        "must evaluate all 3 examples (2 existing + 1 appended): {resp}"
    );
    let cmd = resp["data"]["command"].as_str().expect("command echo");
    assert!(cmd.contains("--add-pass-example"), "{cmd}");

    // 2. Tighten rule with --exclude 'src/tests/**' AND append the false-positive pass example:
    //    proof flips back to proven and preserves the original 2 examples -> 3 total!
    let (code, resp) = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.no-dbg",
        "--exclude",
        "src/tests/**",
        "--add-pass-example",
        "fn helper() { dbg!(42); }",
        "--pass-path",
        "src/tests/helper.rs",
        "--pass-reason",
        "Test helper diagnostic allowed",
    ]);
    assert_eq!(code, 0, "{resp}");
    assert_eq!(resp["state"].as_str(), Some("success"), "{resp}");
    assert_eq!(
        resp["data"]["fixtures"][0]["state"].as_str(),
        Some("proven"),
        "{resp}"
    );
    let book = repo.rulebook();
    let examples = book["rules"]
        .as_array()
        .expect("present")
        .iter()
        .find(|r| r["id"] == "rule.no-dbg")
        .expect("present")["examples"]
        .as_array()
        .expect("present");
    assert_eq!(
        examples.len(),
        3,
        "prior 2 examples preserved + 1 appended: {examples:?}"
    );
    assert_eq!(examples[0]["input"], "fn f() { dbg!(1); }");
    assert_eq!(examples[1]["input"], "fn f() {}");
    assert_eq!(examples[2]["input"], "fn helper() { dbg!(42); }");
    assert_eq!(examples[2]["reason"], "Test helper diagnostic allowed");
}

#[test]
fn from_diff_append_examples_appends_pairs_without_replacing_prior_examples() {
    let repo = Repo::new(&starter_book());

    // Commit a bug fix that removes dbg!(99) from src/main.rs.
    fs::write(repo.root.join("src/main.rs"), "fn main() { dbg!(99); }\n").expect("write");
    repo.git(&["add", "src/main.rs"]);
    repo.git(&["commit", "--quiet", "-m", "Introduce dbg"]);
    fs::write(repo.root.join("src/main.rs"), "fn main() { let _ = 99; }\n").expect("write");
    repo.git(&["add", "src/main.rs"]);
    repo.git(&["commit", "--quiet", "-m", "Remove dbg"]);

    let (code, resp) = repo.wh(&[
        "change",
        "--from-diff",
        "HEAD",
        "--append-examples",
        "--kind",
        "rule",
        "--record-id",
        "rule.no-dbg",
    ]);
    assert_eq!(code, 0, "{resp}");
    assert_eq!(resp["state"].as_str(), Some("success"), "{resp}");
    assert_eq!(
        resp["data"]["fixtures"][0]["state"].as_str(),
        Some("proven"),
        "{resp}"
    );
    let cmd = resp["data"]["command"].as_str().expect("command echo");
    assert!(cmd.contains("--from-diff HEAD --append-examples"), "{cmd}");

    let book = repo.rulebook();
    let examples = book["rules"]
        .as_array()
        .expect("present")
        .iter()
        .find(|r| r["id"] == "rule.no-dbg")
        .expect("present")["examples"]
        .as_array()
        .expect("present");
    assert_eq!(
        examples.len(),
        4,
        "2 prior examples + 1 flag + 1 pass from diff: {examples:?}"
    );
    assert_eq!(examples[0]["input"], "fn f() { dbg!(1); }");
    assert_eq!(examples[1]["input"], "fn f() {}");
    assert_eq!(examples[2]["expected"], "flag");
    assert_eq!(examples[3]["expected"], "pass");
}

#[test]
fn add_criterion_examples_appends_to_targeted_criterion_and_preserves_others() {
    let repo = Repo::new(&starter_book());

    let (code, resp) = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.naming-rubric",
        "--add-criterion-pass",
        "1=pub fn verify_token() — real calibration pass",
        "--add-criterion-flag",
        "2=pub fn cfg_mgr() — cryptic double abbreviation",
    ]);
    assert_eq!(code, 0, "{resp}");
    assert_eq!(resp["state"].as_str(), Some("success"), "{resp}");
    let cmd = resp["data"]["command"].as_str().expect("command echo");
    assert!(cmd.contains("--add-criterion-pass"), "{cmd}");
    assert!(cmd.contains("--add-criterion-flag"), "{cmd}");

    let book = repo.rulebook();
    let criteria = book["rules"]
        .as_array()
        .expect("present")
        .iter()
        .find(|r| r["id"] == "rule.naming-rubric")
        .expect("present")["enforcer"]["criteria"]
        .as_array()
        .expect("present");
    assert_eq!(criteria.len(), 3, "all 3 criteria preserved");
    assert_eq!(
        criteria[0]["examples"].as_array().expect("present").len(),
        3
    );
    assert_eq!(criteria[0]["examples"][2]["input"], "pub fn verify_token()");
    assert_eq!(
        criteria[0]["examples"][2]["reason"],
        "real calibration pass"
    );
    assert_eq!(
        criteria[1]["examples"].as_array().expect("present").len(),
        3
    );
    assert_eq!(criteria[1]["examples"][2]["input"], "pub fn cfg_mgr()");
    assert_eq!(
        criteria[1]["examples"][2]["reason"],
        "cryptic double abbreviation"
    );
    assert_eq!(
        criteria[2]["examples"].as_array().expect("present").len(),
        2,
        "criterion 3 untouched"
    );

    // Out-of-range criterion is refused cleanly.
    let (_code, bad) = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.naming-rubric",
        "--add-criterion-pass",
        "9=pub fn ok()",
    ]);
    assert_eq!(bad["state"].as_str(), Some("needs_input"), "{bad}");
    assert!(
        bad["blocking_questions"][0]
            .as_str()
            .unwrap_or_default()
            .contains("out of range"),
        "{bad}"
    );
}

#[test]
fn append_examples_enforces_max_rule_examples_and_missing_rule_errors() {
    let mut book = starter_book();
    // Fill rule.no-dbg up to 32 examples (MAX_RULE_EXAMPLES).
    let examples = book["rules"][0]["examples"]
        .as_array_mut()
        .expect("present");
    while examples.len() < 32 {
        examples.push(json!({
            "input": format!("fn ok_{}() {{}}", examples.len()),
            "expected": "pass",
            "reason": "clean",
            "path": "src/main.rs"
        }));
    }
    let repo = Repo::new(&book);

    // 33rd example must be refused with clear message.
    let (_code, over) = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.no-dbg",
        "--add-pass-example",
        "fn ok_33() {}",
        "--pass-path",
        "src/main.rs",
    ]);
    assert_eq!(over["state"].as_str(), Some("needs_input"), "{over}");
    assert!(
        over["blocking_questions"][0]
            .as_str()
            .unwrap_or_default()
            .contains("32"),
        "must name the 32 example cap: {over}"
    );

    // Targeting a missing rule must be refused cleanly.
    let (_code, missing) = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.does-not-exist",
        "--add-pass-example",
        "fn ok() {}",
    ]);
    assert_eq!(missing["state"].as_str(), Some("needs_input"), "{missing}");
    assert!(
        missing["blocking_questions"][0]
            .as_str()
            .unwrap_or_default()
            .contains("does not exist"),
        "{missing}"
    );

    // Rubric length cap (MAX_RUBRIC_EXAMPLE_REASON = 300) is enforced cleanly.
    let long_reason = format!("1=pub fn ok() — {}", "x".repeat(305));
    let (_code, too_long) = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.naming-rubric",
        "--add-criterion-pass",
        &long_reason,
    ]);
    assert_eq!(
        too_long["state"].as_str(),
        Some("needs_input"),
        "{too_long}"
    );
    assert!(
        too_long["blocking_questions"][0]
            .as_str()
            .unwrap_or_default()
            .contains("300"),
        "{too_long}"
    );
}
