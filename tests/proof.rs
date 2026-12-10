//! A rule's fixtures: its examples run against its own enforcer, through
//! `wh check --fixtures` and in CI for the rules a change touched. Every
//! project is a throwaway Git repository; the tools are small shell scripts.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};

#[path = "support/rulebook.rs"]
mod rulebook;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_whetstone"))
}

fn wh(args: &[&str], cwd: &Path) -> Output {
    Command::new(bin())
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run whetstone")
}

fn envelope(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{error}: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn repository() -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    git(root, &["config", "user.name", "Owner"]);
    git(root, &["config", "user.email", "owner@example.test"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    temp
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    fs::write(path, text).expect("write");
}

fn commit_all(root: &Path, message: &str) -> String {
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", message]);
    git(root, &["rev-parse", "HEAD"])
}

/// A fixture pair under `whetstone/fixtures/<name>/`: `flag/src/a.txt`
/// holds `bad`, `pass/src/a.txt` holds `good`.
fn pair(root: &Path, name: &str, bad: &str, good: &str) -> Value {
    write(
        root,
        &format!("whetstone/fixtures/{name}/flag/src/a.txt"),
        bad,
    );
    write(
        root,
        &format!("whetstone/fixtures/{name}/pass/src/a.txt"),
        good,
    );
    json!([
        {"input": "A file with the bad word.", "expected": "flag", "reason": "It breaks the rule.", "fixture": format!("whetstone/fixtures/{name}/flag")},
        {"input": "A file without it.", "expected": "pass", "reason": "It holds.", "fixture": format!("whetstone/fixtures/{name}/pass")},
    ])
}

fn proofs(envelope: &Value) -> Vec<(String, String)> {
    envelope["data"]["gates"]
        .as_array()
        .expect("gates")
        .iter()
        .map(|gate| {
            (
                gate["id"].as_str().expect("id").to_string(),
                gate["proof"].as_str().expect("proof").to_string(),
            )
        })
        .collect()
}

#[test]
fn lint_formatter_test_and_script_rules_are_proven_by_their_fixtures() {
    let temp = repository();
    let root = temp.path();
    write(
        root,
        "tools/lint.sh",
        "#!/bin/sh\ngrep -rl bad src | sed 's/^/X101 bad word in /'\nexit 0\n",
    );
    write(
        root,
        "tools/fmt.sh",
        "#!/bin/sh\nif grep -rq ' $' src; then echo 'src/a.txt: trailing space'; exit 1; fi\n",
    );
    write(
        root,
        "tools/test.sh",
        "#!/bin/sh\nif grep -rq FAIL src; then echo 'a test failed'; exit 1; fi\n",
    );
    write(
        root,
        "whetstone/checks/no-bad.sh",
        "#!/bin/sh\nstatus=0\nwhile read -r p; do if grep -q bad \"$p\"; then echo \"$p:1: bad word\"; status=1; fi; done < \"$WH_PATHS\"\nexit $status\n",
    );
    write(root, "src/a.txt", "good\n");
    let lint = pair(root, "lint", "bad\n", "good\n");
    let formatter = pair(root, "fmt", "trailing \n", "tidy\n");
    let test = pair(root, "test", "FAIL\n", "ok\n");
    rulebook::add_rule(
        root,
        "rule.lint",
        "No bad words.",
        &json!({"strength": "must", "enforcer": {"kind": "lint", "tool": "sh tools/lint.sh", "code": "X101"}, "examples": lint}),
    );
    rulebook::add_rule(
        root,
        "rule.fmt",
        "Formatted.",
        &json!({"strength": "must", "enforcer": {"kind": "formatter", "tool": "sh tools/fmt.sh"}, "examples": formatter}),
    );
    rulebook::add_rule(
        root,
        "rule.test",
        "Tests pass.",
        &json!({"strength": "must", "enforcer": {"kind": "test", "command": "sh tools/test.sh"}, "examples": test}),
    );
    rulebook::add_rule(
        root,
        "rule.script",
        "No bad words in source.",
        &json!({"strength": "should", "paths": ["src/**"], "enforcer": {"kind": "validator", "command": "sh whetstone/checks/no-bad.sh"}, "examples": [
            {"input": "bad\n", "expected": "flag", "reason": "The word.", "path": "src/x.txt"},
            {"input": "good\n", "expected": "pass", "reason": "Fine.", "path": "src/x.txt"},
        ]}),
    );
    commit_all(root, "rules");

    let output = wh(&["check", "--fixtures", "--json"], root);
    let response = envelope(&output);
    assert_eq!(response["state"], "success", "{response:#}");
    assert_eq!(
        proofs(&response),
        [
            ("rule.fmt".to_string(), "proven".to_string()),
            ("rule.lint".to_string(), "proven".to_string()),
            ("rule.script".to_string(), "proven".to_string()),
            ("rule.test".to_string(), "proven".to_string()),
        ]
    );
    let script = &response["data"]["gates"][2]["fixtures"]["examples"][0];
    assert_eq!(script["actual"], "flag");
    assert_eq!(script["location"], "src/x.txt:1", "{script}");
    // A run writes nothing in the working tree.
    assert_eq!(git(root, &["status", "--porcelain"]), "");

    // One rule, by name.
    let one = envelope(&wh(
        &["check", "--fixtures", "--rule", "rule.lint", "--json"],
        root,
    ));
    assert_eq!(
        proofs(&one),
        [("rule.lint".to_string(), "proven".to_string())]
    );
}

#[test]
fn a_missing_tool_is_unknown_and_a_rule_without_fixtures_has_no_evidence() {
    let temp = repository();
    let root = temp.path();
    let examples = pair(root, "gone", "bad\n", "good\n");
    rulebook::add_rule(
        root,
        "rule.gone",
        "A tool that is not installed.",
        &json!({"strength": "must", "enforcer": {"kind": "lint", "tool": "wh-no-such-linter --check", "code": "X1"}, "examples": examples}),
    );
    rulebook::add_rule(
        root,
        "rule.bare",
        "A command with no fixture.",
        &json!({"strength": "must", "enforcer": {"kind": "test", "command": "true"}, "examples": [
            {"input": "Prose about a failure.", "expected": "flag", "reason": "No fixture to run."}
        ]}),
    );
    commit_all(root, "rules");
    let output = wh(&["check", "--fixtures", "--json"], root);
    assert_eq!(output.status.code(), Some(3), "unknown is not green");
    let response = envelope(&output);
    assert_eq!(response["state"], "unknown");
    assert_eq!(
        proofs(&response),
        [
            ("rule.bare".to_string(), "no_evidence".to_string()),
            ("rule.gone".to_string(), "unknown".to_string()),
        ]
    );
}

#[test]
fn ci_runs_the_fixtures_of_the_rules_a_change_touched_and_a_failing_must_fixture_fails_it() {
    let temp = repository();
    let root = temp.path();
    write(root, "src/lib.rs", "pub fn f() {}\n");
    let query = r#"((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))"#;
    let examples = json!([
        {"input": "fn f() { dbg!(1); }\n", "expected": "flag", "reason": "A debug macro.", "path": "src/lib.rs"},
        {"input": "fn f() {}\n", "expected": "pass", "reason": "None.", "path": "src/lib.rs"},
    ]);
    for id in ["rule.kept", "rule.edited"] {
        rulebook::add_rule(
            root,
            id,
            "No dbg!.",
            &json!({"strength": "must", "enforcer": {"kind": "ast", "query": query, "language": "rust"}, "examples": examples}),
        );
    }
    let base = commit_all(root, "base");

    // Re-aim one rule's query so its flag example no longer matches.
    let path = root.join("whetstone/rulebook.json");
    let mut book: Value = serde_json::from_slice(&fs::read(&path).expect("read")).expect("JSON");
    for rule in book["rules"].as_array_mut().expect("rules") {
        if rule["id"] == "rule.edited" {
            rule["enforcer"]["query"] = json!(query.replace("dbg", "todo"));
        }
    }
    fs::write(&path, serde_json::to_vec_pretty(&book).expect("JSON")).expect("write");
    commit_all(root, "re-aim a rule");

    let dry = envelope(&wh(
        &["check", "--ci", "--base", &base, "--dry-run", "--json"],
        root,
    ));
    let planned = dry["data"]["fixtures"]
        .as_array()
        .expect("fixtures")
        .iter()
        .map(|entry| entry["id"].as_str().expect("id"))
        .collect::<Vec<_>>();
    assert_eq!(planned, ["rule.edited"], "{dry:#}");

    let output = wh(&["check", "--ci", "--base", &base, "--json"], root);
    let response = envelope(&output);
    assert_eq!(response["state"], "violated", "{response:#}");
    assert_ne!(output.status.code(), Some(0));
    let gates = response["data"]["fixtures"]["gates"]
        .as_array()
        .expect("fixture gates");
    assert_eq!(gates.len(), 1, "only the touched rule's fixtures run");
    assert_eq!(gates[0]["id"], "rule.edited");
    assert_eq!(gates[0]["proof"], "failing");
    assert!(response["data"]["fixtures"]["seconds"].is_number());

    let annotations = wh(
        &["check", "--ci", "--base", &base, "--format", "annotations"],
        root,
    );
    let text = String::from_utf8_lossy(&annotations.stdout);
    assert!(
        text.lines().any(
            |line| line.starts_with("::error file=whetstone/rulebook.json,line=")
                && line.contains("rule.edited%3A fixtures failing")
        ),
        "{text}"
    );

    // With nothing touched since, no fixture runs.
    let head = git(root, &["rev-parse", "HEAD"]);
    let clean = envelope(&wh(&["check", "--ci", "--base", &head, "--json"], root));
    assert_eq!(clean["data"]["fixtures"]["gates"], json!([]), "{clean:#}");
}

#[test]
fn ci_reports_a_should_rules_failing_fixture_without_blocking() {
    let temp = repository();
    let root = temp.path();
    write(root, "src/lib.rs", "pub fn f() {}\n");
    rulebook::add_rule(
        root,
        "rule.must",
        "No unsafe.",
        &json!({"strength": "must", "enforcer": {"kind": "ast", "query": "(unsafe_block) @match", "language": "rust"}}),
    );
    let base = commit_all(root, "base");
    rulebook::add_rule(
        root,
        "rule.soft",
        "No dbg!.",
        &json!({"strength": "should", "enforcer": {"kind": "ast", "query": "(unsafe_block) @match", "language": "rust"}, "examples": [
            {"input": "fn f() { dbg!(1); }\n", "expected": "flag", "reason": "Wrong query.", "path": "src/lib.rs"},
        ]}),
    );
    commit_all(root, "add a should rule");
    let response = envelope(&wh(&["check", "--ci", "--base", &base, "--json"], root));
    assert_eq!(response["state"], "success", "{response:#}");
    assert_eq!(response["data"]["fixtures"]["gates"][0]["proof"], "failing");
    assert!(response["summary"]
        .as_str()
        .expect("summary")
        .contains("does not block"));
}

fn rule_in_dash<'a>(dash: &'a Value, id: &str) -> &'a Value {
    dash["data"]["current"]["groups"]
        .as_array()
        .expect("groups")
        .iter()
        .flat_map(|group| group["rules"].as_array().expect("rules"))
        .find(|rule| rule["id"] == id)
        .unwrap_or_else(|| panic!("{id} on the page"))
}

#[test]
fn explain_and_dash_agree_on_proof_and_a_read_runs_no_command() {
    let temp = repository();
    let root = temp.path();
    write(root, "src/lib.rs", "pub fn f() {}\n");
    // Running this command leaves a mark, so a read that ran it would show.
    write(
        root,
        "tools/mark.sh",
        "#!/bin/sh\ntouch \"$HOME_MARK\"\ntouch ran.mark\ngrep -rq FAIL src && exit 1\nexit 0\n",
    );
    let examples = pair(root, "mark", "FAIL\n", "ok\n");
    let book = json!({
        "schema": "whetstone.rulebook.v1",
        "mission": {"statement": "Ship working code.", "rationale": "People depend on it."},
        "principles": [{"id": "principle.small", "statement": "Keep changes small.", "source": {"kind": "custom"}}],
        "rules": [],
    });
    write(root, "whetstone/rulebook.json", &book.to_string());
    let query = r#"((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))"#;
    rulebook::add_rule(
        root,
        "rule.no-dbg",
        "No dbg!.",
        &json!({"strength": "must", "enforcer": {"kind": "ast", "query": query, "language": "rust"}, "source": {"kind": "principle", "reference": "principle.small"}, "examples": [
            {"input": "fn f() { dbg!(1); }\n", "expected": "flag", "reason": "A debug macro.", "path": "src/lib.rs"},
            {"input": "fn f() {}\n", "expected": "pass", "reason": "None.", "path": "src/lib.rs"},
        ]}),
    );
    rulebook::add_rule(
        root,
        "rule.marked",
        "Tests pass.",
        &json!({"strength": "must", "enforcer": {"kind": "test", "command": "sh tools/mark.sh"}, "examples": examples}),
    );
    // add_rule writes the owner as source; aim rule.no-dbg at the principle.
    let path = root.join("whetstone/rulebook.json");
    let mut written: Value = serde_json::from_slice(&fs::read(&path).expect("read")).expect("JSON");
    written["rules"][0]["source"] = json!({"kind": "principle", "reference": "principle.small"});
    fs::write(&path, serde_json::to_vec_pretty(&written).expect("JSON")).expect("write");
    commit_all(root, "rules");

    let dash = envelope(&wh(&["dash", "--json"], root));
    let explain = envelope(&wh(&["explain", "rule.no-dbg", "--json"], root));
    assert_eq!(
        rule_in_dash(&dash, "rule.no-dbg")["proof"]["state"],
        "proven"
    );
    assert_eq!(
        rule_in_dash(&dash, "rule.no-dbg")["proof"],
        explain["data"]["rule"]["proof"],
        "one computation"
    );
    assert_eq!(
        rule_in_dash(&dash, "rule.marked")["proof"]["state"],
        "not_run"
    );
    let marked = envelope(&wh(&["explain", "rule.marked", "--json"], root));
    assert_eq!(marked["data"]["rule"]["proof"]["state"], "not_run");
    assert!(
        !root.join("ran.mark").exists(),
        "a read never runs a rule's command"
    );
    let health = dash["data"]["current"]["health"]["items"]
        .as_array()
        .expect("health");
    let proof = health
        .iter()
        .find(|item| item["kind"] == "proof")
        .expect("a proof health item");
    assert!(
        health.iter().all(|item| !item["fix"].is_null()),
        "{health:#?}"
    );
    assert_eq!(proof["records"], json!(["rule.marked"]), "{proof:#}");

    // Running the fixtures leaves evidence a read then shows.
    let ran = envelope(&wh(
        &["check", "--fixtures", "--rule", "rule.marked", "--json"],
        root,
    ));
    assert_eq!(ran["data"]["gates"][0]["proof"], "proven", "{ran:#}");
    let again = envelope(&wh(&["explain", "rule.marked", "--json"], root));
    assert_eq!(again["data"]["rule"]["proof"]["state"], "proven");
    assert_eq!(git(root, &["status", "--porcelain"]), "");

    // The chain reaches the mission from a rule and from a principle.
    let text = explain["data"]["text"].as_str().expect("text");
    assert!(
        text.contains("Chain: serves principle.small, under the purpose: Ship working code."),
        "{text}"
    );
    assert!(text.contains("Proof: proven"), "{text}");
    assert!(
        text.contains("Rerun: wh check --fixtures --rule rule.no-dbg"),
        "{text}"
    );
    assert_eq!(
        explain["data"]["chain"]["principle"]["id"],
        "principle.small"
    );
    let principle = envelope(&wh(&["explain", "principle.small", "--json"], root));
    assert_eq!(principle["data"]["rules"][0]["proof"], "proven");
    assert!(principle["data"]["rules"][0]["scope"]
        .as_str()
        .expect("scope")
        .starts_with("every file with"));
    assert_eq!(
        principle["data"]["chain"]["mission"]["statement"],
        "Ship working code."
    );
    let mission = envelope(&wh(&["explain", "mission", "--json"], root));
    assert_eq!(mission["state"], "success", "{mission:#}");
    assert_eq!(
        mission["data"]["mission"]["rationale"],
        "People depend on it."
    );
    assert_eq!(
        mission["data"]["principles"],
        json!([{"id": "principle.small", "statement": "Keep changes small.", "rules": 1, "proven": 1}])
    );
    assert_eq!(mission["data"]["decisions"][0]["change"], "set");
    let unlinked = envelope(&wh(&["explain", "rule.marked", "--json"], root));
    assert!(unlinked["data"]["text"]
        .as_str()
        .expect("text")
        .contains("serves no principle, so nothing links it to the purpose"));
}

#[test]
fn a_seeded_must_violation_is_blocked_by_ci_and_its_repair_passes() {
    let temp = repository();
    let root = temp.path();
    write(root, "src/lib.rs", "pub fn f() -> u8 {\n    1\n}\n");
    commit_all(root, "source");
    let ok = |args: &[&str]| {
        let response = envelope(&wh(args, root));
        assert_eq!(response["state"], "success", "{args:?}: {response:#}");
        response
    };
    ok(&[
        "change",
        "--json",
        "--kind",
        "mission",
        "--content",
        "Ship finished code.",
    ]);
    ok(&[
        "change",
        "--json",
        "--kind",
        "principle",
        "--record-id",
        "principle.finish",
        "--content",
        "Finish the work before calling it done.",
    ]);
    let drafted = ok(&[
        "change", "--json", "--kind", "rule", "--record-id", "rule.no-dbg",
        "--content", "No dbg! in the source.", "--rationale", "Debug output is unfinished work.",
        "--serves", "principle.finish",
        "--definition", &json!({"type": "rule", "strength": "must", "paths": ["src/**"],
            "enforcer": {"kind": "ast", "language": "rust", "query": "((macro_invocation macro: (identifier) @name) @match (#eq? @name \"dbg\"))"},
            "examples": [
                {"input": "fn f() -> u8 {\n    dbg!(1)\n}\n", "expected": "flag", "reason": "Left in.", "path": "src/lib.rs"},
                {"input": "fn f() -> u8 {\n    1\n}\n", "expected": "pass", "reason": "Finished.", "path": "src/lib.rs"}
            ]}).to_string(),
    ]);
    assert_eq!(drafted["data"]["fixtures"][0]["state"], "proven");
    ok(&[
        "change",
        "--json",
        "--accept",
        "--rationale",
        "Hold the first rule.",
    ]);
    let explained = ok(&["explain", "--json", "rule.no-dbg"]);
    assert_eq!(
        explained["data"]["chain"]["mission"]["statement"],
        "Ship finished code."
    );
    let base = git(root, &["rev-parse", "HEAD"]);

    write(root, "src/lib.rs", "pub fn f() -> u8 {\n    dbg!(1)\n}\n");
    commit_all(root, "seed a violation");
    let blocked = wh(
        &["check", "--ci", "--base", &base, "--format", "annotations"],
        root,
    );
    assert_eq!(
        blocked.status.code(),
        Some(1),
        "a must violation fails the check"
    );
    let text = String::from_utf8_lossy(&blocked.stdout);
    assert!(
        text.lines()
            .any(|line| line.starts_with("::error file=src/lib.rs,line=2,title=rule.no-dbg")),
        "{text}"
    );

    write(root, "src/lib.rs", "pub fn f() -> u8 {\n    2\n}\n");
    commit_all(root, "repair");
    let repaired = wh(&["check", "--ci", "--base", &base, "--json"], root);
    let response = envelope(&repaired);
    assert_eq!(repaired.status.code(), Some(0), "{response:#}");
}

#[test]
fn each_template_drafts_a_proven_should_rule_and_the_list_is_in_the_envelope() {
    let temp = repository();
    let root = temp.path();
    for ext in ["rs", "ts", "py"] {
        write(root, &format!("src/handlers/h.{ext}"), "\n");
        write(root, &format!("src/m.{ext}"), "\n");
    }
    write(root, "src/notes.txt", "fine\n");
    write(
        root,
        "whetstone/rulebook.json",
        &json!({
            "schema": "whetstone.rulebook.v1",
            "mission": {"statement": "Ship."},
            "principles": [],
            "rules": [],
        })
        .to_string(),
    );
    commit_all(root, "base");

    let list = envelope(&wh(&["change", "--template", "list", "--json"], root));
    let names = list["data"]["templates"]
        .as_array()
        .expect("templates")
        .iter()
        .map(|template| template["name"].as_str().expect("name"))
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "import-boundary",
            "forbidden-api",
            "naming",
            "script",
            "prose-budget"
        ]
    );

    for language in ["rust", "typescript", "python"] {
        for (template, params) in [
            (
                "import-boundary",
                vec!["from=src/handlers/**", "forbidden=storage"],
            ),
            ("forbidden-api", vec!["name=eval", "paths=src/**"]),
            (
                "naming",
                vec![
                    "kind=function",
                    "pattern=^[a-z][a-z0-9_]*$",
                    "good=parse_input",
                    "bad=ParseInput",
                ],
            ),
        ] {
            let id = format!("rule.{template}-{language}");
            let language_param = format!("language={language}");
            let mut args = vec![
                "change",
                "--json",
                "--template",
                template,
                "--record-id",
                &id,
                "--param",
                &language_param,
            ];
            for param in &params {
                args.extend(["--param", param]);
            }
            let response = envelope(&wh(&args, root));
            assert_eq!(
                response["state"], "success",
                "{template} {language}: {response:#}"
            );
            assert_eq!(
                response["data"]["fixtures"][0]["state"], "proven",
                "{template} {language}"
            );
            let book: Value = serde_json::from_slice(
                &fs::read(root.join("whetstone/rulebook.json")).expect("read"),
            )
            .expect("JSON");
            let rule = book["rules"]
                .as_array()
                .expect("rules")
                .iter()
                .find(|rule| rule["id"] == id.as_str())
                .expect("drafted");
            assert_eq!(
                rule["strength"], "should",
                "a template rule starts as should"
            );
        }
    }

    // The script template previews without writing, then writes its script.
    let script_args = [
        "change",
        "--json",
        "--template",
        "script",
        "--param",
        "name=no-secrets",
        "--param",
        "pattern=SECRET_[A-Z]+",
        "--param",
        "flag=token = SECRET_KEY",
        "--param",
        "paths=src/**",
    ];
    let mut preview = script_args.to_vec();
    preview.push("--preview");
    let previewed = envelope(&wh(&preview, root));
    assert_eq!(previewed["state"], "needs_decision", "{previewed:#}");
    assert_eq!(
        previewed["data"]["fixtures"][0]["state"], "proven",
        "{previewed:#}"
    );
    assert!(previewed["data"]["template"]["files"][0]["text"]
        .as_str()
        .expect("script text")
        .contains("pattern='SECRET_[A-Z]+'"));
    assert!(
        !root.join("whetstone/checks/no-secrets.sh").exists(),
        "a preview writes nothing"
    );
    let written = envelope(&wh(&script_args, root));
    assert_eq!(written["state"], "success", "{written:#}");
    assert!(root.join("whetstone/checks/no-secrets.sh").exists());

    // An unknown template, or one missing a parameter, says what it needs.
    let unknown = envelope(&wh(&["change", "--json", "--template", "nope"], root));
    assert_eq!(unknown["state"], "needs_input");
    assert!(unknown["data"]["templates"].is_array());
    let missing = envelope(&wh(
        &[
            "change",
            "--json",
            "--template",
            "import-boundary",
            "--param",
            "language=rust",
        ],
        root,
    ));
    assert_eq!(missing["state"], "needs_input");
    assert!(missing["blocking_questions"][0]
        .as_str()
        .expect("question")
        .contains("--param from="));
}

#[test]
fn a_reviewers_correction_seeds_a_fixture_pair_and_a_template_proves_it() {
    let temp = repository();
    let root = temp.path();
    write(
        root,
        "whetstone/rulebook.json",
        &json!({
            "schema": "whetstone.rulebook.v1",
            "mission": {"statement": "Ship."},
            "principles": [],
            "rules": [],
        })
        .to_string(),
    );
    write(root, "src/handlers/orders.rs", "use crate::storage::Db;\n");
    write(root, "src/storage.rs", "pub struct Db;\n");
    commit_all(root, "a handler reaches storage directly");
    write(
        root,
        "src/handlers/orders.rs",
        "use crate::storage::interface::Db;\n",
    );
    commit_all(root, "review: go through the interface");
    let patch = git(root, &["diff", "HEAD~1", "HEAD"]);
    write(root, "fix.patch", &format!("{patch}\n"));

    for spec in ["HEAD", "HEAD~1..HEAD", "fix.patch"] {
        let candidate = envelope(&wh(&["change", "--json", "--from-diff", spec], root));
        assert_eq!(candidate["state"], "needs_input", "{spec}: {candidate:#}");
        let examples = &candidate["data"]["needs_enforcer"][0]["examples"];
        assert_eq!(
            *examples,
            json!([
                {"input": "use crate::storage::Db;\n", "expected": "flag", "reason": format!("What the reviewer corrected in {spec}."), "path": "src/handlers/orders.rs"},
                {"input": "use crate::storage::interface::Db;\n", "expected": "pass", "reason": format!("The correction in {spec}."), "path": "src/handlers/orders.rs"},
            ]),
            "{spec}"
        );
    }

    let drafted = envelope(&wh(
        &[
            "change",
            "--json",
            "--from-diff",
            "HEAD",
            "--template",
            "import-boundary",
            "--param",
            "language=rust",
            "--param",
            "from=src/handlers/**",
            "--param",
            "forbidden=storage",
            "--param",
            "allowed=storage::interface",
            "--record-id",
            "rule.handlers-use-the-interface",
        ],
        root,
    ));
    assert_eq!(drafted["state"], "success", "{drafted:#}");
    let report = &drafted["data"]["fixtures"][0];
    assert_eq!(report["state"], "proven", "{report:#}");
    assert_eq!(
        report["counts"]["run"], 5,
        "the template's three examples and the diff's two"
    );

    // A large diff is capped, and says how many hunks it left out.
    for index in 0..10 {
        write(root, &format!("src/many/f{index}.rs"), "fn a() {}\n");
    }
    commit_all(root, "many files");
    for index in 0..10 {
        write(root, &format!("src/many/f{index}.rs"), "fn b() {}\n");
    }
    commit_all(root, "rename them all");
    let capped = envelope(&wh(&["change", "--json", "--from-diff", "HEAD"], root));
    assert_eq!(capped["data"]["left_out"], 2, "{capped:#}");
    assert!(capped["summary"]
        .as_str()
        .expect("summary")
        .contains("2 more hunk(s) were left out"));
}

#[test]
fn an_agent_drives_prose_to_a_proven_draft_from_the_envelope_alone() {
    let temp = repository();
    let root = temp.path();
    write(
        root,
        "whetstone/rulebook.json",
        &json!({
            "schema": "whetstone.rulebook.v1",
            "mission": {"statement": "Ship."},
            "principles": [],
            "rules": [],
        })
        .to_string(),
    );
    write(
        root,
        "src/handlers/orders.rs",
        "use crate::service::Orders;\n",
    );
    commit_all(root, "base");

    // 1. Prose: the candidate names what to do next.
    let compiled = envelope(&wh(
        &[
            "change",
            "--json",
            "--from-text",
            "Handlers must not import the storage module directly.",
        ],
        root,
    ));
    let candidate = &compiled["data"]["needs_enforcer"][0];
    let id = candidate["suggested_record_id"]
        .as_str()
        .expect("an id")
        .to_string();
    let prose = candidate["prose"].as_str().expect("prose").to_string();
    let strength = candidate["strength"]
        .as_str()
        .expect("strength")
        .to_string();
    assert!(candidate["preview"]
        .as_str()
        .expect("a preview command")
        .contains("--flag-example"));
    assert!(candidate["templates"]
        .as_array()
        .expect("templates")
        .iter()
        .any(|template| template["name"] == "import-boundary"));

    // 2. A first query misses: the loop says which example fails and why.
    let attempt = |query: &str, preview: bool| {
        let mut args = vec![
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            &id,
            "--content",
            &prose,
            "--rationale",
            "Handlers go through the service layer.",
            "--strength",
            &strength,
            "--path",
            "src/handlers/**",
            "--ast",
            query,
            "--language",
            "rust",
            "--flag-example",
            "use crate::storage::Db;\n",
            "--flag-path",
            "src/handlers/a.rs",
            "--pass-example",
            "use crate::service::Orders;\n",
            "--pass-path",
            "src/handlers/a.rs",
        ];
        if preview {
            args.push("--preview");
        }
        envelope(&wh(&args, root))
    };
    let missed = attempt(
        r#"((use_declaration) @match (#match? @match "storagex"))"#,
        true,
    );
    assert_eq!(missed["state"], "needs_input", "{missed:#}");
    let looped = &missed["data"]["loop"][0];
    assert_eq!(looped["proof"], "failing");
    assert_eq!(looped["failing"][0]["expected"], "flag");
    assert_eq!(looped["failing"][0]["why"], "The query matched nothing.");

    // 3. The corrected query holds both examples and matches nothing here.
    let query = r#"((use_declaration) @match (#match? @match "\\bstorage\\b"))"#;
    let fixed = attempt(query, true);
    assert_eq!(fixed["state"], "needs_decision", "{fixed:#}");
    let looped = &fixed["data"]["loop"][0];
    assert_eq!(looped["proof"], "proven");
    assert_eq!(looped["repository"]["matched"], 0);
    assert!(looped["next"]
        .as_str()
        .expect("next")
        .contains("stop for a person"));

    // 4. Written as a draft, then a person accepts.
    let written = attempt(query, false);
    assert_eq!(written["state"], "success", "{written:#}");
    assert_eq!(written["data"]["fixtures"][0]["state"], "proven");
}
