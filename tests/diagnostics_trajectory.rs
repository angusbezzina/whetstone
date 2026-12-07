//! Zero-DB over-time rule diagnostics & trajectory tests:
//! - Per-gate telemetry (`duration_ms`, `files_in_scope`, `finding_count`, `suppression_count`, `suppression_delta`)
//! - Exact-code inline suppression audit & base-compared delta
//! - Scope-rot detection (`files_in_scope == 0`) without falsely flagging active rubrics
//! - Git-derived trajectory (`tolerate` burn-down, `exclude`/`sweep_unsure` churn,
//!   strength trajectory, proof depth) in `wh explain`, `wh dash --format markdown`, and `PageView`.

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
        fs::write(
            repo.root.join("src/main.rs"),
            "#[allow(dead_code)]\nfn unused() {}\nfn main() {}\n",
        )
        .expect("main");
        fs::write(repo.root.join("src/lib.rs"), "pub fn ok() {}\n").expect("lib");
        repo.write_book(book);
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "--quiet", "-m", "Initial rulebook"]);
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

    fn wh_json(&self, args: &[&str]) -> (i32, Value) {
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

    fn wh_raw(&self, args: &[&str]) -> (i32, String) {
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
        )
    }
}

#[test]
fn check_telemetry_suppression_delta_and_scope_rot() {
    let book = json!({
        "schema": "whetstone.rulebook.v1",
        "purpose": { "statement": "Keep code clean." },
        "principles": [
            { "id": "principle.clean", "statement": "No unfinished code.", "source": { "kind": "custom" } }
        ],
        "rules": [
            {
                "id": "rule.no-dbg",
                "statement": "Source has no dbg! macro.",
                "rationale": "No debug prints.",
                "strength": "must",
                "paths": ["src/**"],
                "enforcer": { "kind": "ast", "query": DBG_QUERY, "language": "rust" },
                "examples": [
                    { "input": "fn f() { dbg!(1); }", "expected": "flag", "reason": "dbg", "path": "src/main.rs" },
                    { "input": "fn f() {}", "expected": "pass", "reason": "clean", "path": "src/main.rs" }
                ],
                "source": { "kind": "principle", "reference": "principle.clean" }
            },
            {
                "id": "rule.no-dead-code",
                "statement": "No dead code lint warnings.",
                "rationale": "Delete unused code.",
                "strength": "should",
                "paths": ["src/**"],
                "enforcer": { "kind": "lint", "tool": "true", "code": "dead_code" },
                "source": { "kind": "principle", "reference": "principle.clean" }
            },
            {
                "id": "rule.rotted-scope",
                "statement": "Legacy directory stays clean.",
                "rationale": "Old folder.",
                "strength": "should",
                "paths": ["legacy/**"],
                "enforcer": { "kind": "ast", "query": TODO_QUERY, "language": "rust" },
                "source": { "kind": "principle", "reference": "principle.clean" }
            },
            {
                "id": "rule.active-rubric",
                "statement": "Names are clear.",
                "rationale": "Clarity.",
                "strength": "should",
                "paths": ["src/**"],
                "enforcer": {
                    "kind": "rubric",
                    "scope": "public functions",
                    "criteria": [
                        { "question": "Q1?", "examples": [
                            { "input": "a", "expected": "pass", "reason": "ok" },
                            { "input": "b", "expected": "flag", "reason": "bad" }
                        ]},
                        { "question": "Q2?", "examples": [
                            { "input": "a", "expected": "pass", "reason": "ok" },
                            { "input": "b", "expected": "flag", "reason": "bad" }
                        ]},
                        { "question": "Q3?", "examples": [
                            { "input": "a", "expected": "pass", "reason": "ok" },
                            { "input": "b", "expected": "flag", "reason": "bad" }
                        ]}
                    ]
                },
                "source": { "kind": "principle", "reference": "principle.clean" }
            }
        ]
    });
    let repo = Repo::new(&book);

    // 1. Passing check: verify duration_ms, files_in_scope, finding_count, suppression_count.
    let (code, resp) = repo.wh_json(&["check"]);
    assert_eq!(code, 0, "{resp}");
    let gates = resp["data"]["gates"].as_array().expect("gates");
    let dbg_gate = gates
        .iter()
        .find(|g| g["id"] == "rule.no-dbg")
        .expect("present");
    assert!(dbg_gate["duration_ms"].is_u64(), "{dbg_gate}");
    assert_eq!(dbg_gate["files_in_scope"], json!(2));
    assert_eq!(dbg_gate["finding_count"], json!(0));
    assert!(dbg_gate.get("suppression_count").is_none());

    let lint_gate = gates
        .iter()
        .find(|g| g["id"] == "rule.no-dead-code")
        .expect("present");
    assert_eq!(lint_gate["files_in_scope"], json!(2));
    assert_eq!(lint_gate["suppression_count"], json!(1), "{lint_gate}");

    let rotted_gate = gates
        .iter()
        .find(|g| g["id"] == "rule.rotted-scope")
        .expect("present");
    assert_eq!(rotted_gate["files_in_scope"], json!(0));

    // 2. Failing check + new inline suppression: verify finding_count and suppression_delta relative to HEAD~1.
    fs::write(
        repo.root.join("src/lib.rs"),
        "#[allow(clippy::dead_code)]\npub fn f() { dbg!(1); }\n",
    )
    .expect("write");
    repo.git(&["add", "src/lib.rs"]);
    repo.git(&["commit", "--quiet", "-m", "Add dbg and suppression"]);

    let (code, resp) = repo.wh_json(&["check", "--base", "HEAD~1"]);
    assert_eq!(code, 1, "must rule fails: {resp}");
    let gates = resp["data"]["gates"].as_array().expect("gates");
    let dbg_gate = gates
        .iter()
        .find(|g| g["id"] == "rule.no-dbg")
        .expect("present");
    assert_eq!(dbg_gate["finding_count"], json!(1), "{dbg_gate}");
    let lint_gate = gates
        .iter()
        .find(|g| g["id"] == "rule.no-dead-code")
        .expect("present");
    assert_eq!(lint_gate["suppression_count"], json!(2), "{lint_gate}");
    assert_eq!(lint_gate["suppression_delta"], json!(1), "{lint_gate}");

    // 3. Scope-rot health warning in PageView, wh explain, and wh dash --format markdown
    //    (and active rubric is NOT falsely flagged as scope rot).
    let (code, explain_rot) = repo.wh_json(&["explain", "rule.rotted-scope"]);
    assert_eq!(code, 0, "{explain_rot}");
    assert_eq!(
        explain_rot["data"]["trajectory"]["files_in_scope"],
        json!(0)
    );
    assert_eq!(explain_rot["data"]["trajectory"]["scope_rot"], json!(true));
    assert!(
        explain_rot["data"]["text"]
            .as_str()
            .expect("present")
            .contains("scope rot"),
        "{explain_rot}"
    );

    let (code, explain_lint) = repo.wh_json(&["explain", "rule.no-dead-code"]);
    assert_eq!(code, 0, "{explain_lint}");
    assert_eq!(
        explain_lint["data"]["trajectory"]["suppression_count"],
        json!(2)
    );
    assert!(
        explain_lint["data"]["text"]
            .as_str()
            .expect("present")
            .contains("2 inline suppressions"),
        "{explain_lint}"
    );

    let (code, md) = repo.wh_raw(&["dash", "--format", "markdown"]);
    assert_eq!(code, 0);
    assert!(md.contains("0 files in scope (scope rot)"), "{md}");
    assert!(md.contains("2 inline suppressions"), "{md}");
    assert!(
        !md.contains("rule.active-rubric: its paths match no file"),
        "active rubric covering src/** must not trigger scope rot:\n{md}"
    );
}

#[test]
fn git_derived_trajectory_tracks_tolerate_burndown_churn_promotions_and_proof_depth() {
    // Commit 1: rule.evolving starts as `should` with 2 examples;
    //           rule.burn starts as `tolerate 12`;
    //           rule.stalled starts as `tolerate 14`.
    let mut book = json!({
        "schema": "whetstone.rulebook.v1",
        "purpose": { "statement": "Measure trajectory." },
        "principles": [
            { "id": "principle.clean", "statement": "Keep code clean.", "source": { "kind": "custom" } }
        ],
        "rules": [
            {
                "id": "rule.evolving",
                "statement": "No dbg! macro.",
                "rationale": "Debug noise.",
                "strength": "should",
                "paths": ["src/**"],
                "enforcer": { "kind": "ast", "query": DBG_QUERY, "language": "rust" },
                "examples": [
                    { "input": "fn a() { dbg!(1); }", "expected": "flag", "reason": "The rule must flag it.", "path": "src/main.rs" },
                    { "input": "fn a() {}", "expected": "pass", "reason": "The rule must pass it.", "path": "src/main.rs" }
                ],
                "source": { "kind": "principle", "reference": "principle.clean" }
            },
            {
                "id": "rule.burn",
                "statement": "Eliminate todo! macro.",
                "rationale": "Placeholders panic.",
                "strength": "tolerate",
                "tolerated": 12,
                "paths": ["src/**"],
                "enforcer": { "kind": "ast", "query": TODO_QUERY, "language": "rust" },
                "source": { "kind": "principle", "reference": "principle.clean" }
            },
            {
                "id": "rule.stalled",
                "statement": "Stalled todo debt.",
                "rationale": "Track stalled count.",
                "strength": "tolerate",
                "tolerated": 14,
                "paths": ["src/**"],
                "enforcer": { "kind": "ast", "query": TODO_QUERY, "language": "rust" },
                "source": { "kind": "principle", "reference": "principle.clean" }
            }
        ]
    });
    let repo = Repo::new(&book);

    // Commit 2: narrow rule.evolving with `exclude`, append a cited pass example, lower rule.burn 12 -> 4.
    book["rules"][0]["exclude"] = json!(["src/tests/**"]);
    book["rules"][0]["examples"]
        .as_array_mut()
        .expect("present")
        .push(json!({
            "input": "fn t() { dbg!(1); }",
            "expected": "pass",
            "reason": "PR #42 false positive in test helper",
            "path": "src/tests/t.rs"
        }));
    book["rules"][1]["tolerated"] = json!(4);
    repo.write_book(&book);
    repo.git(&["add", RULEBOOK]);
    repo.git(&[
        "commit",
        "--quiet",
        "-m",
        "Narrow evolving rule and burn down todo",
    ]);

    // Commit 3: add `sweep_unsure` to rule.evolving + promote should -> must;
    //           graduate rule.burn tolerate 4 -> must (0).
    book["rules"][0]["sweep_unsure"] = json!([{
        "paths": ["src/debug/**"],
        "reason": "Debug utilities may inspect values"
    }]);
    book["rules"][0]["strength"] = json!("must");
    book["rules"][1]["strength"] = json!("must");
    book["rules"][1]
        .as_object_mut()
        .expect("present")
        .remove("tolerated");
    repo.write_book(&book);
    repo.git(&["add", RULEBOOK]);
    repo.git(&[
        "commit",
        "--quiet",
        "-m",
        "Promote evolving and graduate burn to must",
    ]);

    // Verify rule.evolving trajectory in wh explain --json
    let (code, exp_evolving) = repo.wh_json(&["explain", "rule.evolving"]);
    assert_eq!(code, 0, "{exp_evolving}");
    let traj = &exp_evolving["data"]["trajectory"];
    assert_eq!(traj["narrowing_churn"], json!(2), "{traj}");
    assert_eq!(
        traj["strength_trajectory"]
            .as_array()
            .expect("present")
            .len(),
        1
    );
    assert_eq!(traj["strength_trajectory"][0]["from"], json!("should"));
    assert_eq!(traj["strength_trajectory"][0]["to"], json!("must"));
    assert_eq!(traj["proof_depth"]["total_examples"], json!(3));
    assert_eq!(traj["proof_depth"]["added_post_creation"], json!(1));
    assert_eq!(traj["proof_depth"]["cited_examples"], json!(1));
    let txt = exp_evolving["data"]["text"].as_str().expect("present");
    assert!(txt.contains("strength: should -> must"), "{txt}");
    assert!(txt.contains("narrowed 2 times"), "{txt}");
    assert!(txt.contains("+1 post-creation, 1 cited"), "{txt}");

    // Verify rule.burn tolerate burn-down (12 -> 4 -> 0)
    let (code, exp_burn) = repo.wh_json(&["explain", "rule.burn"]);
    assert_eq!(code, 0, "{exp_burn}");
    let counts: Vec<u64> = exp_burn["data"]["trajectory"]["tolerate_history"]
        .as_array()
        .expect("present")
        .iter()
        .map(|p| p["count"].as_u64().expect("present"))
        .collect();
    assert_eq!(counts, vec![12, 4, 0], "{exp_burn}");
    assert!(
        exp_burn["data"]["text"]
            .as_str()
            .expect("present")
            .contains("tolerate: 12 -> 4 -> 0"),
        "{exp_burn}"
    );

    // Verify rule.stalled unchanged at 14
    let (code, exp_stalled) = repo.wh_json(&["explain", "rule.stalled"]);
    assert_eq!(code, 0, "{exp_stalled}");
    assert!(
        exp_stalled["data"]["text"]
            .as_str()
            .expect("present")
            .contains("tolerate: 14 (unchanged since "),
        "{exp_stalled}"
    );

    // Verify wh dash --format markdown and PageView share the exact same typed trajectory!
    let (code, md) = repo.wh_raw(&["dash", "--format", "markdown"]);
    assert_eq!(code, 0);
    assert!(md.contains("tolerate: 12 -> 4 -> 0"), "{md}");
    assert!(md.contains("strength: should -> must"), "{md}");
    assert!(md.contains("narrowed 2 times"), "{md}");

    let page = whetstone::service::load_page(&repo.root).expect("load_page");
    let evolving_view = page
        .groups
        .iter()
        .flat_map(|g| g.rules.iter())
        .find(|r| r.id == "rule.evolving")
        .expect("rule.evolving in PageView");
    let page_traj = evolving_view
        .trajectory
        .as_ref()
        .expect("trajectory on RuleView");
    assert_eq!(page_traj.narrowing_churn, 2);
    assert_eq!(page_traj.proof_depth.added_post_creation, 1);
}
