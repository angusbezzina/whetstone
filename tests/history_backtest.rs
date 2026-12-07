//! Zero-DB Git history backtesting (`wh check --rule <id> --history N` and
//! `wh change --preview --history N`) for content-pure AST and `whetstone/checks/`
//! script rules, plus honest explanations for non-replayable enforcers.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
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
        fs::create_dir_all(root.join("src")).expect("src");
        fs::create_dir_all(root.join("whetstone/checks")).expect("checks");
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

        // Write a tiny script checker under whetstone/checks/no-secret.sh
        let script = repo.root.join("whetstone/checks/no-secret.sh");
        fs::write(
            &script,
            "#!/bin/sh\nstatus=0\nwhile IFS= read -r f; do\n  if grep -n 'SECRET_TOKEN' \"$f\" >/dev/null 2>&1; then\n    line=$(grep -n 'SECRET_TOKEN' \"$f\" | head -n1 | cut -d: -f1)\n    echo \"$f:$line hardcoded SECRET_TOKEN\"\n    status=1\n  fi\ndone < \"$WH_PATHS\"\nexit $status\n",
        )
        .expect("script");
        let mut perms = fs::metadata(&script).expect("meta").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).expect("chmod");

        fs::write(repo.root.join("src/main.rs"), "fn main() {}\n").expect("main");
        repo.write_book(book);
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "--quiet", "-m", "Commit 1: initial clean"]);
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
}

fn rulebook() -> Value {
    json!({
        "schema": "whetstone.rulebook.v1",
        "purpose": { "statement": "Backtest rules accurately." },
        "principles": [
            { "id": "principle.clean", "statement": "Ship clean code.", "source": { "kind": "custom" } }
        ],
        "rules": [
            {
                "id": "rule.no-dbg",
                "statement": "Source has no dbg! macro.",
                "rationale": "No debug prints.",
                "strength": "should",
                "paths": ["src/**"],
                "enforcer": { "kind": "ast", "query": DBG_QUERY, "language": "rust" },
                "examples": [
                    { "input": "fn f() { dbg!(1); }", "expected": "flag", "reason": "dbg", "path": "src/main.rs" },
                    { "input": "fn f() {}", "expected": "pass", "reason": "clean", "path": "src/main.rs" }
                ],
                "source": { "kind": "principle", "reference": "principle.clean" }
            },
            {
                "id": "rule.no-secret",
                "statement": "No hardcoded SECRET_TOKEN.",
                "rationale": "Secrets belong in env.",
                "strength": "should",
                "paths": ["src/**"],
                "enforcer": { "kind": "validator", "command": "sh whetstone/checks/no-secret.sh" },
                "source": { "kind": "principle", "reference": "principle.clean" }
            },
            {
                "id": "rule.lint-only",
                "statement": "No clippy warnings.",
                "rationale": "Keep lint clean.",
                "strength": "should",
                "paths": ["src/**"],
                "enforcer": { "kind": "lint", "tool": "cargo clippy", "code": "dead_code" },
                "source": { "kind": "principle", "reference": "principle.clean" }
            }
        ]
    })
}

#[test]
fn history_backtesting_replays_ast_and_script_rules_and_explains_non_replayable() {
    let repo = Repo::new(&rulebook());

    // Commit 2: out-of-scope docs commit (should NOT increment commits_in_scope for src/**)
    fs::write(repo.root.join("README.md"), "# Docs\n").expect("readme");
    repo.git(&["add", "README.md"]);
    repo.git(&["commit", "--quiet", "-m", "Commit 2: docs only"]);

    // Commit 3: introduces a bug `dbg!(1)` AND a `SECRET_TOKEN` in src/bug.rs
    fs::write(
        repo.root.join("src/bug.rs"),
        "pub fn broken() { let _s = \"SECRET_TOKEN\"; dbg!(1); }\n",
    )
    .expect("bug");
    repo.git(&["add", "src/bug.rs"]);
    repo.git(&[
        "commit",
        "--quiet",
        "-m",
        "Commit 3: introduce bug and secret",
    ]);

    // Commit 4: fixes src/bug.rs (removes both dbg! and SECRET_TOKEN -> fixed_later!)
    fs::write(repo.root.join("src/bug.rs"), "pub fn fixed() {}\n").expect("fix");
    repo.git(&["add", "src/bug.rs"]);
    repo.git(&["commit", "--quiet", "-m", "Commit 4: fix bug and secret"]);

    // Commit 5: introduces a surviving `dbg!(2)` in src/idiom.rs (survives untouched on HEAD!)
    fs::write(
        repo.root.join("src/idiom.rs"),
        "pub fn diag() { dbg!(2); }\n",
    )
    .expect("idiom");
    repo.git(&["add", "src/idiom.rs"]);
    repo.git(&["commit", "--quiet", "-m", "Commit 5: surviving dbg idiom"]);

    // Dirty uncommitted working-tree file to prove history replay never mutates working tree!
    fs::write(repo.root.join("src/dirty_untracked.rs"), "// dirty\n").expect("dirty");
    let before_status = repo.git(&["status", "--porcelain"]);

    // 1. AST rule replay across 10 commits (5 exist; 4 touch src/**; 2 flag: commit 3 fixed later, commit 5 survived to HEAD)
    let (code, resp) = repo.wh_json(&["check", "--rule", "rule.no-dbg", "--history", "10"]);
    assert_eq!(code, 0, "{resp}");
    let report = &resp["data"]["history"][0];
    assert_eq!(report["rule"], json!("rule.no-dbg"));
    assert_eq!(report["replayable"], json!(true));
    assert_eq!(report["commits_inspected"], json!(5), "{report}");
    assert_eq!(report["commits_in_scope"], json!(4), "{report}");
    assert_eq!(report["commits_flagged"], json!(2), "{report}");
    assert_eq!(report["commits_fixed_later"], json!(1), "{report}");
    assert_eq!(report["commits_survived_to_head"], json!(1), "{report}");
    assert!(
        (report["historical_flag_rate"].as_f64().expect("rate") - 0.5).abs() < 1e-6,
        "{report}"
    );
    assert_eq!(repo.git(&["status", "--porcelain"]), before_status);

    // 2. Script validator rule replay across 10 commits (commit 3 flagged SECRET_TOKEN and was fixed in commit 4!)
    let (code, script_resp) =
        repo.wh_json(&["check", "--rule", "rule.no-secret", "--history", "10"]);
    assert_eq!(code, 0, "{script_resp}");
    let script_report = &script_resp["data"]["history"][0];
    assert_eq!(script_report["replayable"], json!(true), "{script_report}");
    assert_eq!(
        script_report["commits_in_scope"],
        json!(4),
        "{script_report}"
    );
    assert_eq!(
        script_report["commits_flagged"],
        json!(1),
        "{script_report}"
    );
    assert_eq!(
        script_report["commits_fixed_later"],
        json!(1),
        "{script_report}"
    );
    assert_eq!(
        script_report["commits_survived_to_head"],
        json!(0),
        "{script_report}"
    );
    assert_eq!(repo.git(&["status", "--porcelain"]), before_status);

    // 3. Non-replayable enforcer (lint) returns honest explanation without faking results.
    let (code, lint_resp) = repo.wh_json(&["check", "--rule", "rule.lint-only", "--history", "10"]);
    assert_eq!(code, 0, "{lint_resp}");
    let lint_report = &lint_resp["data"]["history"][0];
    assert_eq!(lint_report["replayable"], json!(false), "{lint_report}");
    assert!(
        lint_report["reason"]
            .as_str()
            .expect("reason")
            .contains("content-pure AST and whetstone/checks/ script rules"),
        "{lint_report}"
    );

    // 4. `wh change --preview --history 10` replays a candidate rule edit without writing to disk!
    let (code, preview_resp) = repo.wh_json(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.no-dbg",
        "--exclude",
        "src/idiom.rs",
        "--preview",
        "--history",
        "10",
    ]);
    assert_eq!(
        code, 5,
        "preview returns needs_decision (5): {preview_resp}"
    );
    assert_eq!(preview_resp["data"]["written"], json!(false));
    let preview_hist = &preview_resp["data"]["history"];
    assert_eq!(preview_hist["replayable"], json!(true), "{preview_hist}");
    // Excluding src/idiom.rs drops surviving commit 5 -> only commit 3 flagged (fixed_later = 1, survived = 0)!
    assert_eq!(preview_hist["commits_flagged"], json!(1), "{preview_hist}");
    assert_eq!(
        preview_hist["commits_fixed_later"],
        json!(1),
        "{preview_hist}"
    );
    assert_eq!(
        preview_hist["commits_survived_to_head"],
        json!(0),
        "{preview_hist}"
    );
    assert_eq!(repo.git(&["status", "--porcelain"]), before_status);
}
