//! Deterministic, lossless Markdown projection (`wh dash --format markdown`)
//! directly from `PageView`, including piped stdout behavior and `--detail`.

#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::{json, Value};

const RULEBOOK: &str = "whetstone/rulebook.json";
const DBG_QUERY: &str =
    r#"((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))"#;
const TODO_QUERY: &str =
    r#"((macro_invocation macro: (identifier) @name) @match (#eq? @name "todo"))"#;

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
        fs::create_dir_all(root.join("src")).expect("src");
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
        fs::write(repo.root.join("src/main.rs"), "fn main() {}\n").expect("source");
        repo.write_book(book);
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "--quiet", "-m", "Adopt rich rulebook"]);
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

    fn run_raw(&self, args: &[&str]) -> (i32, String, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(args)
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("run whetstone");
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }
}

fn rich_rulebook() -> Value {
    json!({
        "schema": "whetstone.rulebook.v1",
        "purpose": {
            "statement": "Ship reliable payments without regressions.",
            "rationale": "Every outage costs customer trust."
        },
        "campaigns": [
            {
                "id": "campaign.zero-debug",
                "statement": "Eliminate all debug macros from production crates.",
                "why": "Debug output leaks payloads and noise.",
                "status": "active",
                "measures": [
                    { "rule": "rule.tolerate-todo", "target": 0 }
                ]
            },
            {
                "id": "campaign.idle-target",
                "statement": "Reduce cold start below 50ms.",
                "why": "Fast CLI ergonomics.",
                "status": "active"
            }
        ],
        "categories": [
            {
                "id": "reliability",
                "owner": "@platform-eng",
                "statement": "Production stability and clean failure paths."
            },
            {
                "id": "maintainability",
                "owner": "@dx-team"
            },
            {
                "id": "security",
                "owners": ["@a", "@b"]
            }
        ],
        "principles": [
            {
                "id": "principle.no-unfinished-work",
                "statement": "Keep unfinished debug artifacts out of shipped code.",
                "rationale": "Placeholders fail in production.",
                "category": "reliability",
                "campaign": "campaign.zero-debug",
                "source": { "kind": "custom" }
            },
            {
                "id": "principle.clear-api-names",
                "statement": "Public API names communicate intent without abbreviations.",
                "category": "maintainability",
                "yields_to": [
                    {
                        "principle": "principle.no-unfinished-work",
                        "reason": "Safety outranks naming polish during incident fixes."
                    }
                ],
                "source": { "kind": "custom" }
            },
            {
                "id": "principle.unserved-gap",
                "statement": "Document every breaking wire change.",
                "source": { "kind": "custom" }
            }
        ],
        "rules": [
            {
                "id": "rule.no-dbg",
                "statement": "Source has no dbg! macro.",
                "rationale": "Debug prints are unfinished work.",
                "strength": "must",
                "paths": ["src/**"],
                "enforcer": {
                    "kind": "ast",
                    "query": DBG_QUERY,
                    "language": "rust"
                },
                "examples": [
                    { "input": "fn f() { dbg!(1); }", "expected": "flag", "reason": "dbg macro", "path": "src/main.rs" },
                    { "input": "fn f() {}", "expected": "pass", "reason": "clean function", "path": "src/main.rs" }
                ],
                "source": { "kind": "principle", "reference": "principle.no-unfinished-work" }
            },
            {
                "id": "rule.tolerate-todo",
                "statement": "Burn down remaining todo! macros.",
                "rationale": "Placeholders panic at runtime.",
                "strength": "tolerate",
                "tolerated": 3,
                "campaign": "campaign.zero-debug",
                "paths": ["src/**"],
                "enforcer": {
                    "kind": "ast",
                    "query": TODO_QUERY,
                    "language": "rust"
                },
                "examples": [
                    { "input": "fn f() { todo!(); }", "expected": "flag", "reason": "todo macro", "path": "src/main.rs" },
                    { "input": "fn f() {}", "expected": "pass", "reason": "implemented", "path": "src/main.rs" }
                ],
                "source": { "kind": "principle", "reference": "principle.no-unfinished-work" }
            },
            {
                "id": "rule.api-naming-rubric",
                "statement": "Public functions use clear domain verb phrases.",
                "rationale": "Callers should not guess abbreviations.",
                "strength": "should",
                "paths": ["src/**"],
                "enforcer": {
                    "kind": "rubric",
                    "scope": "public function signatures in the diff",
                    "criteria": [
                        {
                            "question": "Does each public function start with a clear verb?",
                            "unsure": "If the function is a trait impl whose name is fixed upstream.",
                            "examples": [
                                { "input": "pub fn charge_card()", "expected": "pass", "reason": "clear verb phrase" },
                                { "input": "pub fn card_data()", "expected": "flag", "reason": "noun-only action name" }
                            ]
                        },
                        {
                            "question": "Is the name free of cryptic abbreviations?",
                            "examples": [
                                { "input": "pub fn retry_count()", "expected": "pass", "reason": "full words" },
                                { "input": "pub fn rty_cnt()", "expected": "flag", "reason": "cryptic abbreviation" }
                            ]
                        },
                        {
                            "question": "Does the name match its actual side effects?",
                            "examples": [
                                { "input": "pub fn persist_invoice()", "expected": "pass", "reason": "signals write" },
                                { "input": "pub fn get_invoice_and_write()", "expected": "flag", "reason": "hidden mutation" }
                            ]
                        }
                    ]
                },
                "source": { "kind": "principle", "reference": "principle.clear-api-names" }
            },
            {
                "id": "rule.unlinked-orphan",
                "statement": "Avoid unlinked orphan checks.",
                "rationale": "Demonstrates an unlinked rule gap.",
                "strength": "should",
                "paths": ["src/**"],
                "enforcer": {
                    "kind": "ast",
                    "query": DBG_QUERY,
                    "language": "rust"
                },
                "source": { "kind": "owner" }
            }
        ],
        "retired": [
            {
                "id": "rule.legacy-check",
                "reason": "Replaced by native rustfmt."
            }
        ]
    })
}

#[test]
fn piped_dash_format_markdown_emits_lossless_hierarchy_not_json() {
    let repo = Repo::new(&rich_rulebook());

    // Create a pending draft so pending diffs + commit preview are exercised too.
    let (code, stdout, stderr) = repo.run_raw(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.no-dbg",
        "--rationale",
        "Debug prints are unfinished work and leak payloads.",
    ]);
    assert_eq!(code, 0, "draft failed:\nstdout: {stdout}\nstderr: {stderr}");

    // Piped stdout (Command::output captures stdout via pipe) MUST still emit Markdown, not JSON.
    let (code, md, stderr) = repo.run_raw(&["dash", "--format", "markdown"]);
    assert_eq!(code, 0, "dash --format markdown failed: {stderr}");
    assert!(
        md.starts_with("# Whetstone Rulebook — "),
        "piped --format markdown must emit Markdown, not JSON:\n{md}"
    );
    assert!(
        serde_json::from_str::<Value>(&md).is_err(),
        "output must be Markdown, not JSON"
    );

    // 1. Purpose & rationale
    assert!(md.contains("## Purpose"), "{md}");
    assert!(
        md.contains("Ship reliable payments without regressions."),
        "{md}"
    );
    assert!(md.contains("Every outage costs customer trust."), "{md}");

    // 2. Campaigns (measured + idle gap)
    assert!(md.contains("## Campaigns"), "{md}");
    assert!(md.contains("`campaign.zero-debug`"), "{md}");
    assert!(md.contains("`rule.tolerate-todo`: 3 -> 0 (open)"), "{md}");
    assert!(md.contains("`campaign.idle-target`"), "{md}");
    assert!(
        md.contains("Idle (gap: nothing serves or measures it)"),
        "{md}"
    );

    // 3. Categories (@owner, statement) -> Principles (yields-to, campaign, uncategorized, unserved gap) -> Rules
    assert!(
        md.contains("### Category: `reliability` (@platform-eng)"),
        "{md}"
    );
    assert!(
        md.contains("Production stability and clean failure paths."),
        "{md}"
    );
    assert!(
        md.contains("### Category: `maintainability` (@dx-team)"),
        "{md}"
    );
    assert!(md.contains("### Category: `security` (@a, @b)"), "{md}");
    assert!(md.contains("#### `principle.no-unfinished-work`"), "{md}");
    assert!(md.contains("campaign: `campaign.zero-debug`"), "{md}");
    assert!(md.contains("#### `principle.clear-api-names`"), "{md}");
    assert!(
        md.contains("Yields to `principle.no-unfinished-work`: Safety outranks naming polish during incident fixes."),
        "{md}"
    );
    assert!(md.contains("### Uncategorized Principles"), "{md}");
    assert!(md.contains("#### `principle.unserved-gap`"), "{md}");
    assert!(
        md.contains("**Gap:** No rule serves this principle"),
        "{md}"
    );

    // Hard rules & soft rubric
    assert!(md.contains("**`rule.no-dbg`** [`must` · hard check: `ast` · proof: `proven` (2 examples: 1 flag, 1 pass)] _(draft: changed)_"), "{md}");
    assert!(md.contains("commit: yes · push: yes · CI: yes"), "{md}");
    assert!(md.contains("**`rule.tolerate-todo`** [`tolerate 3` · hard check: `ast` · proof: `proven` (2 examples: 1 flag, 1 pass)]"), "{md}");
    assert!(
        md.contains(
            "**`rule.api-naming-rubric`** [`should` · soft rubric · proof: `judged_by_host`]"
        ),
        "{md}"
    );
    assert!(
        md.contains("Rubric scope: public function signatures in the diff (3 criteria)"),
        "{md}"
    );
    assert!(md.contains("1. Does each public function start with a clear verb? _[unsure: If the function is a trait impl whose name is fixed upstream.]_"), "{md}");

    // 4. Unlinked rules
    assert!(
        md.contains("## Unlinked Rules (Gap — serves no principle)"),
        "{md}"
    );
    assert!(md.contains("**`rule.unlinked-orphan`**"), "{md}");

    // 5. Health & coverage gaps
    assert!(md.contains("## Health & Coverage Gaps"), "{md}");
    assert!(md.contains("Fix: `"), "{md}");

    // 6. Pending drafts & Retired
    assert!(md.contains("## Pending Drafts (1)"), "{md}");
    assert!(md.contains("`rationale`: `Debug prints are unfinished work.` -> `Debug prints are unfinished work and leak payloads.`"), "{md}");
    assert!(md.contains("wh change --accept"), "{md}");
    assert!(md.contains("## Retired (1)"), "{md}");
    assert!(md.contains("**`rule.legacy-check`**"), "{md}");
    assert!(md.contains("Replaced by native rustfmt."), "{md}");

    // Compact mode omits expanded criterion examples; --detail includes them
    assert!(
        !md.contains("pub fn charge_card()"),
        "compact mode should not expand rubric examples:\n{md}"
    );
    let (code_detail, md_detail, stderr_detail) =
        repo.run_raw(&["dash", "--format", "markdown", "--detail"]);
    assert_eq!(
        code_detail, 0,
        "dash --format markdown --detail failed: {stderr_detail}"
    );
    assert!(md_detail.contains("pub fn charge_card()"), "{md_detail}");
    assert!(md_detail.contains("fn f() { dbg!(1); }"), "{md_detail}");

    // Explicit --json returns envelope with exact same data.markdown
    let (code_json, json_stdout, stderr_json) =
        repo.run_raw(&["dash", "--format", "markdown", "--json"]);
    assert_eq!(
        code_json, 0,
        "dash --format markdown --json failed: {stderr_json}"
    );
    let envelope: Value = serde_json::from_str(&json_stdout).expect("json envelope");
    assert_eq!(envelope["data"]["markdown"].as_str(), Some(md.as_str()));
}
