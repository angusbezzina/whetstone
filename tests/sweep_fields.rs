//! The fields that say what agents may do with a rule's flags and how a
//! sweep files them, set through `wh change`: an agent cannot widen what
//! agents may do or the edit budget and a person can, out-of-range
//! priorities and doubts that cover every flag are refused, what was set
//! lands in `whetstone/rulebook.json`, and the old names `sweep` and
//! `sweep_scope` still read. Every repository is a throwaway.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};
use tempfile::TempDir;
use whetstone::domain::ActorKind;
use whetstone::service::{ChangeKind, ChangeRequest, CommandService, ServiceRequest, ServiceState};

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .env("GIT_CEILING_DIRECTORIES", root.parent().expect("parent"))
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_whetstone"))
        .args(args)
        .current_dir(root)
        .env("GIT_CEILING_DIRECTORIES", root.parent().expect("parent"))
        .output()
        .expect("whetstone")
}

fn wh(root: &Path, args: &[&str]) -> Value {
    let output = run(root, args);
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "wh {args:?} did not print JSON ({error}): {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn repository() -> TempDir {
    let temp = TempDir::new().expect("temp");
    let root = temp.path();
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.email", "owner@example.com"]);
    git(root, &["config", "user.name", "Owner"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    std::fs::create_dir_all(root.join("src")).expect("src");
    std::fs::write(
        root.join("src/config.py"),
        "import json\n\ndef load(path):\n    return json.load(open(path))\n",
    )
    .expect("write");
    std::fs::write(root.join("README.md"), "notes\n").expect("write");
    std::fs::write(root.join(".gitignore"), "secrets/\n").expect("write");
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "start"]);
    temp
}

/// Record a rule draft through the binary (inspect, then confirm).
/// Draft a rule into the rulebook file through the binary.
fn draft_rule(root: &Path, id: &str, statement: &str, definition: Value) -> Value {
    wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            id,
            "--content",
            statement,
            "--definition",
            &definition.to_string(),
            "--rationale",
            "Drafted for the test.",
        ],
    )
}

const PRINT: &str = "((call function: (identifier) @f) @match (#eq? @f \"print\"))";

fn print_rule(strength: &str) -> Value {
    json!({
        "type": "rule",
        "strength": strength,
        "enforcer": {"kind": "ast", "language": "python", "query": PRINT},
    })
}

#[test]
fn a_rules_sweep_fields_are_set_through_change_into_the_rulebook() {
    let temp = repository();
    let root = temp.path();
    let mission = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "mission",
            "--content",
            "Ship.",
        ],
    );
    assert_eq!(mission["state"], "success", "{mission}");
    let rule = |strength: &str, class: Option<&str>| {
        let mut definition = print_rule(strength);
        if let Some(class) = class {
            definition["when_flagged"] = json!({"agents_may": class});
        }
        definition
    };

    // An agent cannot widen what agents may do; a person can.
    let widened = draft_rule(
        root,
        "rule.print-should",
        "Prefer logging to print.",
        rule("should", Some("draft_pr")),
    );
    assert!(
        widened["blocking_questions"]
            .to_string()
            .contains("cannot widen"),
        "{widened}"
    );
    let mut definition = rule("should", Some("draft_pr"));
    definition["when_flagged"]["priority"] = json!(0);
    let by_person = CommandService.execute(ServiceRequest::Change(ChangeRequest {
        project_dir: root.to_path_buf(),
        actor: ActorKind::Person,
        kind: Some(ChangeKind::Rule),
        record_id: Some("rule.print-should".into()),
        content: Some("Prefer logging to print.".into()),
        rationale: Some("Mechanical, safe to open as a draft PR.".into()),
        definition: Some(Box::new(
            serde_json::from_value(definition).expect("definition"),
        )),
        ..ChangeRequest::default()
    }));
    assert_eq!(
        by_person.state,
        ServiceState::Success,
        "{}",
        by_person.summary
    );
    // A priority outside 0..4 and a doubt that covers every flag are refused.
    for (name, bad) in [
        ("priority-5", json!({"sweep_priority": 5})),
        (
            "unsure-all",
            json!({"sweep_unsure": [{"paths": ["**"], "reason": "everything"}]}),
        ),
        (
            "unsure-any",
            json!({"sweep_unsure": [{"matching": ".*", "reason": "everything"}]}),
        ),
        (
            "unsure-blank",
            json!({"sweep_unsure": [{"paths": ["src/**"], "reason": " "}]}),
        ),
    ] {
        let mut definition = rule("should", None);
        for (key, value) in bad.as_object().expect("object") {
            definition[key] = value.clone();
        }
        let refused = draft_rule(root, "rule.print-bad", "Bad.", definition);
        assert!(
            refused["state"] != "success" && refused["data"]["written"].is_null(),
            "{name}: {refused}"
        );
    }
    // Each reads its own files: one check under two ids is refused.
    for (id, strength, paths) in [
        ("rule.print-doubtful", "should", "src/*.py"),
        ("rule.print-must", "must", "**/*.py"),
    ] {
        let mut definition = rule(strength, None);
        definition["paths"] = json!([paths]);
        definition["examples"] = json!([
            {"input": "print(1)\n", "expected": "flag", "reason": "It prints."},
            {"input": "x = 1\n", "expected": "pass", "reason": "It does not."},
        ]);
        let drafted = draft_rule(root, id, "Print is a smell.", definition);
        assert_eq!(drafted["state"], "success", "{drafted}");
    }

    // The file holds what was set; a class or priority left out is absent.
    let book: Value = serde_json::from_slice(
        &std::fs::read(root.join("whetstone/rulebook.json")).expect("rulebook"),
    )
    .expect("rulebook JSON");
    let field_of = |id: &str, field: &str| {
        book["rules"]
            .as_array()
            .and_then(|rules| rules.iter().find(|rule| rule["id"] == id).cloned())
            .map(|rule| rule.pointer(field).cloned().unwrap_or(Value::Null))
    };
    assert_eq!(
        field_of("rule.print-should", "/when_flagged/agents_may"),
        Some(json!("draft_pr"))
    );
    assert_eq!(
        field_of("rule.print-should", "/when_flagged/priority"),
        Some(json!(0))
    );
    assert_eq!(
        field_of("rule.print-doubtful", "/when_flagged"),
        Some(Value::Null)
    );
    assert_eq!(
        field_of("rule.print-must", "/when_flagged"),
        Some(Value::Null)
    );
    assert_eq!(
        field_of("rule.print-bad", "/id"),
        None,
        "a refused rule is never written"
    );
}

#[test]
fn the_flags_set_and_edit_what_agents_may_do_and_the_sweep_fields_one_by_one() {
    let temp = repository();
    let root = temp.path();
    let mission = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "mission",
            "--content",
            "Ship.",
        ],
    );
    assert_eq!(mission["state"], "success", "{mission}");
    // Flags only, through the binary: an agent may set a narrow class.
    let drafted = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            "rule.print",
            "--content",
            "Prefer logging to print.",
            "--rationale",
            "Routable output.",
            "--strength",
            "should",
            "--ast",
            PRINT,
            "--language",
            "python",
            "--agents-may",
            "discuss",
            "--priority",
            "1",
            "--unsure-path",
            "scripts/**",
            "--unsure-reason",
            "Scripts may print on purpose.",
        ],
    );
    assert_eq!(drafted["state"], "success", "{drafted}");
    let read = || {
        let book: Value = serde_json::from_slice(
            &std::fs::read(root.join("whetstone/rulebook.json")).expect("rulebook"),
        )
        .expect("JSON");
        book["rules"][0].clone()
    };
    let rule = read();
    let flagged = &rule["when_flagged"];
    assert_eq!(flagged["agents_may"], "discuss", "{rule}");
    assert_eq!(flagged["priority"], 1);
    assert_eq!(flagged["unsure"][0]["paths"], json!(["scripts/**"]));
    // A person widens it with the same fields the flags send; nothing else moves.
    let widened = CommandService.execute(ServiceRequest::Change(ChangeRequest {
        project_dir: root.to_path_buf(),
        actor: ActorKind::Person,
        kind: Some(ChangeKind::Rule),
        record_id: Some("rule.print".into()),
        rule: Some(Box::new(
            serde_json::from_value(json!({"agents_may": "draft_pr"})).expect("fields"),
        )),
        ..ChangeRequest::default()
    }));
    assert_eq!(widened.state, ServiceState::Success, "{}", widened.summary);
    let mut expected = rule.clone();
    expected["when_flagged"]["agents_may"] = json!("draft_pr");
    assert_eq!(read(), expected);
    // `default` drops the rule's own value, and the block goes with its last
    // member.
    for flag in ["--agents-may", "--priority"] {
        let cleared = CommandService.execute(ServiceRequest::Change(ChangeRequest {
            project_dir: root.to_path_buf(),
            actor: ActorKind::Person,
            kind: Some(ChangeKind::Rule),
            record_id: Some("rule.print".into()),
            rule: Some(Box::new(
                serde_json::from_value(
                    json!({flag.trim_start_matches("--").replace('-', "_"): "default"}),
                )
                .expect("fields"),
            )),
            ..ChangeRequest::default()
        }));
        assert_eq!(cleared.state, ServiceState::Success, "{}", cleared.summary);
    }
    let cleared = read();
    assert!(
        cleared["when_flagged"].get("agents_may").is_none(),
        "{cleared}"
    );
    assert!(
        cleared["when_flagged"].get("priority").is_none(),
        "{cleared}"
    );
    assert_eq!(cleared["when_flagged"]["unsure"], flagged["unsure"]);
}

#[test]
fn edit_budget_enforces_person_only_widening_projects_everywhere_and_rejects_rubrics() {
    let temp = repository();
    let root = temp.path();
    let mission = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "mission",
            "--content",
            "Ship.",
        ],
    );
    assert_eq!(mission["state"], "success", "{mission}");

    // An agent cannot widen edit_budget above flagged_lines_only on a new rule.
    let widened_by_agent = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            "rule.print",
            "--content",
            "Prefer logging to print.",
            "--rationale",
            "Routable output.",
            "--strength",
            "should",
            "--ast",
            PRINT,
            "--language",
            "python",
            "--edit-budget",
            "same_file_mechanical",
        ],
    );
    assert_ne!(widened_by_agent["state"], "success", "{widened_by_agent}");
    assert!(
        widened_by_agent["blocking_questions"]
            .to_string()
            .contains("cannot widen"),
        "{widened_by_agent}"
    );

    // An agent CAN set flagged_lines_only (the default narrowest budget).
    let narrow = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            "rule.print",
            "--content",
            "Prefer logging to print.",
            "--rationale",
            "Routable output.",
            "--strength",
            "should",
            "--ast",
            PRINT,
            "--language",
            "python",
            "--edit-budget",
            "flagged_lines_only",
        ],
    );
    assert_eq!(narrow["state"], "success", "{narrow}");

    // A person widens edit_budget to delete_symbol; rulebook stores it canonically.
    let person_widen = CommandService.execute(ServiceRequest::Change(ChangeRequest {
        project_dir: root.to_path_buf(),
        actor: ActorKind::Person,
        kind: Some(ChangeKind::Rule),
        record_id: Some("rule.print".into()),
        rule: Some(Box::new(
            serde_json::from_value(json!({"edit_budget": "delete_symbol"})).expect("fields"),
        )),
        ..ChangeRequest::default()
    }));
    assert_eq!(
        person_widen.state,
        ServiceState::Success,
        "{}",
        person_widen.summary
    );

    // An agent can keep or narrow edit_budget (delete_symbol -> same_file_mechanical),
    // and is refused if trying to widen (same_file_mechanical -> cross_file).
    let narrowed_by_agent = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            "rule.print",
            "--edit-budget",
            "same_file_mechanical",
        ],
    );
    assert_eq!(narrowed_by_agent["state"], "success", "{narrowed_by_agent}");

    let widened_again = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            "rule.print",
            "--edit-budget",
            "cross_file",
        ],
    );
    assert_ne!(widened_again["state"], "success", "{widened_again}");
    assert!(
        widened_again["blocking_questions"]
            .to_string()
            .contains("cannot widen"),
        "{widened_again}"
    );

    // PageView (wh dash --json), wh dash --format markdown, wh explain <rule>,
    // and wh dash --export all reflect edit_budget.
    let dash = wh(root, &["dash", "--json"]);
    let groups = dash["data"]["current"]["groups"]
        .as_array()
        .expect("groups");
    let rule_view = groups
        .iter()
        .flat_map(|g| g["rules"].as_array().expect("rules"))
        .find(|r| r["id"] == "rule.print")
        .expect("rule.print in PageView");
    assert_eq!(
        rule_view["agents_may"]["edit_budget"],
        "same_file_mechanical"
    );
    assert_eq!(
        rule_view["agents_may"]["edit_budget_label"],
        "Make mechanical edits within the flagged file"
    );
    assert_eq!(rule_view["sweep"]["scope"], "same_file_mechanical");

    let md = run(root, &["dash", "--format", "markdown"]);
    assert!(md.status.success());
    let md_text = String::from_utf8_lossy(&md.stdout);
    assert!(
        md_text.contains("Edit budget: `same_file_mechanical`"),
        "wh dash --format markdown must show edit_budget:\n{md_text}"
    );

    let explained = wh(root, &["explain", "rule.print", "--json"]);
    assert_eq!(
        explained["data"]["rule"]["agents_may"]["edit_budget"],
        "same_file_mechanical"
    );
    assert_eq!(
        explained["data"]["rule"]["sweep"]["scope"],
        "same_file_mechanical"
    );
    assert!(
        explained["data"]["text"]
            .as_str()
            .expect("text")
            .contains("edit budget same_file_mechanical"),
        "{explained}"
    );

    // Accept the draft so wh dash --export (which renders the last committed
    // rulebook) includes rule.print and its edit_budget.
    let accepted = wh(
        root,
        &[
            "change",
            "--json",
            "--accept",
            "--rationale",
            "Accept rule.print with an edit budget.",
        ],
    );
    assert_eq!(accepted["state"], "success", "{accepted}");

    let export_dir = TempDir::new().expect("export dir");
    let exported = wh(
        root,
        &[
            "dash",
            "--json",
            "--export",
            export_dir.path().to_str().expect("utf8"),
        ],
    );
    assert_eq!(exported["state"], "success", "{exported}");
    let html = std::fs::read_to_string(export_dir.path().join("index.html")).expect("html");
    assert!(
        html.contains("same_file_mechanical"),
        "wh dash --export HTML must show edit_budget:\n{html}"
    );

    // A rubric rule refuses edit_budget even when authored by a person.
    let rubric_def = json!({
        "type": "rule",
        "strength": "should",
        "edit_budget": "flagged_lines_only",
        "enforcer": {
            "kind": "rubric",
            "scope": "the diff",
            "criteria": [
                {
                    "question": "Q1?",
                    "examples": [
                        {"input": "ok", "expected": "pass", "reason": "good"},
                        {"input": "bad", "expected": "flag", "reason": "bad"}
                    ]
                },
                {
                    "question": "Q2?",
                    "examples": [
                        {"input": "ok", "expected": "pass", "reason": "good"},
                        {"input": "bad", "expected": "flag", "reason": "bad"}
                    ]
                },
                {
                    "question": "Q3?",
                    "examples": [
                        {"input": "ok", "expected": "pass", "reason": "good"},
                        {"input": "bad", "expected": "flag", "reason": "bad"}
                    ]
                }
            ]
        }
    });
    let rubric_refused = CommandService.execute(ServiceRequest::Change(ChangeRequest {
        project_dir: root.to_path_buf(),
        actor: ActorKind::Person,
        kind: Some(ChangeKind::Rule),
        record_id: Some("rule.rubric-bad".into()),
        content: Some("Rubric.".into()),
        rationale: Some("Judgment.".into()),
        definition: Some(Box::new(
            serde_json::from_value(rubric_def).expect("rubric def"),
        )),
        ..ChangeRequest::default()
    }));
    assert_ne!(rubric_refused.state, ServiceState::Success);
    assert!(
        rubric_refused
            .blocking_questions
            .join(" ")
            .contains("edit_budget")
            || rubric_refused.summary.contains("edit_budget"),
        "{rubric_refused:?}"
    );
}

#[test]
fn the_old_names_still_read_from_flags_requests_and_the_file_and_the_writer_writes_the_new_ones() {
    let temp = repository();
    let root = temp.path();
    let mission = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "mission",
            "--content",
            "Ship.",
        ],
    );
    assert_eq!(mission["state"], "success", "{mission}");
    let rulebook = || -> Value {
        serde_json::from_slice(
            &std::fs::read(root.join("whetstone/rulebook.json")).expect("rulebook"),
        )
        .expect("JSON")
    };
    let rule_in_file = |id: &str| {
        rulebook()["rules"]
            .as_array()
            .and_then(|rules| rules.iter().find(|rule| rule["id"] == id).cloned())
            .expect("the rule is in the file")
    };

    // `--help` shows the new flags; the old ones still work, hidden.
    let help = run(root, &["change", "--help"]);
    let help = String::from_utf8_lossy(&help.stdout);
    assert!(
        help.contains("--agents-may") && help.contains("--edit-budget"),
        "{help}"
    );
    assert!(
        !help.contains("--sweep-class") && !help.contains("--sweep-scope"),
        "{help}"
    );
    let flagged = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            "rule.print",
            "--content",
            "Prefer logging to print.",
            "--rationale",
            "Routable output.",
            "--strength",
            "should",
            "--ast",
            PRINT,
            "--language",
            "python",
            "--sweep-class",
            "discuss",
            "--sweep-scope",
            "flagged_lines_only",
        ],
    );
    assert_eq!(flagged["state"], "success", "{flagged}");
    assert!(
        flagged["data"]["command"].as_str().is_some_and(
            |command| command.contains("--agents-may discuss --edit-budget flagged_lines_only")
        ),
        "the equivalent command says the new flags: {flagged}"
    );
    let written = rule_in_file("rule.print");
    assert_eq!(
        written["when_flagged"],
        json!({"agents_may": "discuss", "edit_budget": "flagged_lines_only"}),
        "{written}"
    );
    assert!(
        written.get("sweep").is_none() && written.get("agents_may").is_none(),
        "{written}"
    );

    // A request and a definition that say `sweep` and `sweep_scope` read the same.
    let by_person = CommandService.execute(ServiceRequest::Change(ChangeRequest {
        project_dir: root.to_path_buf(),
        actor: ActorKind::Person,
        kind: Some(ChangeKind::Rule),
        record_id: Some("rule.print".into()),
        rule: Some(Box::new(
            serde_json::from_value(json!({"sweep": "draft_pr", "sweep_scope": "delete_symbol"}))
                .expect("fields"),
        )),
        ..ChangeRequest::default()
    }));
    assert_eq!(
        by_person.state,
        ServiceState::Success,
        "{}",
        by_person.summary
    );
    let written = rule_in_file("rule.print");
    assert_eq!(
        written["when_flagged"]["agents_may"], "draft_pr",
        "{written}"
    );
    assert_eq!(
        written["when_flagged"]["edit_budget"], "delete_symbol",
        "{written}"
    );
    let definition = json!({
        "type": "rule",
        "strength": "should",
        "enforcer": {
            "kind": "ast",
            "language": "python",
            "query": "((call function: (identifier) @f) @match (#eq? @f \"open\"))",
        },
        "sweep": "discuss",
        "sweep_scope": "flagged_lines_only",
    });
    let defined = draft_rule(
        root,
        "rule.no-bare-open",
        "Open files in a with.",
        definition,
    );
    assert_eq!(defined["state"], "success", "{defined}");
    let written = rule_in_file("rule.no-bare-open");
    assert_eq!(
        written["when_flagged"]["agents_may"], "discuss",
        "{written}"
    );
    assert_eq!(
        written["when_flagged"]["edit_budget"], "flagged_lines_only",
        "{written}"
    );

    // A file that says the flat names 0.27 wrote reads the same, and the
    // next change writes the block.
    let mut old = rulebook();
    for rule in old["rules"].as_array_mut().expect("rules") {
        let rule = rule.as_object_mut().expect("rule");
        if let Some(Value::Object(block)) = rule.remove("when_flagged") {
            for (member, value) in block {
                let name = match member.as_str() {
                    "agents_may" => "sweep",
                    "edit_budget" => "sweep_scope",
                    "priority" => "sweep_priority",
                    "unsure" => "sweep_unsure",
                    other => other,
                };
                rule.insert(name.to_string(), value);
            }
        }
    }
    let old = serde_json::to_string_pretty(&old).expect("JSON");
    assert!(old.contains("\"sweep\":") && !old.contains("when_flagged"));
    std::fs::write(root.join("whetstone/rulebook.json"), &old).expect("write");
    let dash = wh(root, &["dash", "--json"]);
    assert_eq!(dash["state"], "success", "{dash}");
    let rule_view = dash["data"]["current"]["groups"]
        .as_array()
        .expect("groups")
        .iter()
        .flat_map(|group| group["rules"].as_array().expect("rules"))
        .find(|rule| rule["id"] == "rule.print")
        .cloned()
        .expect("rule.print in the page");
    // What describes the rule carries the new names and the old beside them.
    assert_eq!(
        rule_view["agents_may"],
        json!({
            "class": "draft_pr",
            "label": "Open the fix as a draft PR",
            "edit_budget": "delete_symbol",
            "edit_budget_label": "Delete the flagged symbol and its local bindings",
        })
    );
    assert_eq!(rule_view["sweep"]["class"], "draft_pr");
    assert_eq!(rule_view["sweep"]["scope"], "delete_symbol");
    assert_eq!(rule_view["when_flagged"]["agents_may"], "draft_pr");
    assert_eq!(rule_view["when_flagged"]["edit_budget"], "delete_symbol");
    assert_eq!(
        rule_view["when_flagged"]["from"],
        json!({"agents_may": "rule", "edit_budget": "rule", "priority": "built_in"})
    );
    // What is fed back to `wh change --definition` carries only the block.
    let definition = &rule_view["edit"]["definition"];
    assert_eq!(
        definition["when_flagged"],
        json!({"agents_may": "draft_pr", "edit_budget": "delete_symbol"}),
        "{definition}"
    );
    for flat in ["sweep", "sweep_scope", "agents_may", "edit_budget", "batch"] {
        assert!(definition.get(flat).is_none(), "{flat}: {definition}");
    }
    let explained = wh(root, &["explain", "rule.print", "--json"]);
    assert_eq!(
        explained["data"]["rule"]["agents_may"],
        rule_view["agents_may"]
    );
    assert_eq!(explained["data"]["rule"]["sweep"]["class"], "draft_pr");
    assert_eq!(explained["data"]["rule"]["sweep"]["scope"], "delete_symbol");
    let brief = wh(root, &["explain", "--for", "src/config.py", "--json"]);
    let briefed = brief["data"]["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .find(|rule| rule["id"] == "rule.print")
        .cloned()
        .expect("rule.print covers src/config.py");
    assert_eq!(briefed["edit_budget"], "delete_symbol", "{briefed}");
    assert_eq!(briefed["sweep_scope"], "delete_symbol", "{briefed}");

    let changed = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            "rule.print",
            "--sweep-priority",
            "3",
        ],
    );
    assert_eq!(changed["state"], "success", "{changed}");
    let rewritten = std::fs::read_to_string(root.join("whetstone/rulebook.json")).expect("file");
    assert!(
        !rewritten.contains("\"sweep\":") && !rewritten.contains("\"sweep_scope\":"),
        "{rewritten}"
    );
    let written = rule_in_file("rule.print");
    assert_eq!(
        written["when_flagged"],
        json!({"agents_may": "draft_pr", "edit_budget": "delete_symbol", "priority": 3}),
        "{written}"
    );
    let untouched = rule_in_file("rule.no-bare-open");
    assert_eq!(
        untouched["when_flagged"]["agents_may"], "discuss",
        "the first change rewrites every rule's flat fields: {untouched}"
    );
}

#[test]
fn rulebook_defaults_are_set_and_cleared_through_change_and_no_agent_widens_through_them() {
    let temp = repository();
    let root = temp.path();
    let mission = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "mission",
            "--content",
            "Ship.",
        ],
    );
    assert_eq!(mission["state"], "success", "{mission}");
    let help = run(root, &["change", "--help"]);
    let help = String::from_utf8_lossy(&help.stdout);
    assert!(
        help.contains("defaults") && help.contains("--priority"),
        "{help}"
    );
    assert!(!help.contains("--sweep-priority"), "{help}");
    let rulebook = || -> Value {
        serde_json::from_slice(
            &std::fs::read(root.join("whetstone/rulebook.json")).expect("rulebook"),
        )
        .expect("JSON")
    };
    let defaults = |args: &[&str]| {
        let mut all = vec!["change", "--json", "--kind", "defaults"];
        all.extend_from_slice(args);
        wh(root, &all)
    };

    // Nothing to set, or a field defaults do not hold, is refused.
    for args in [&[][..], &["--batch", "by-file"][..]] {
        let refused = defaults(args);
        assert_ne!(refused["state"], "success", "{refused}");
    }
    // An agent may set a value no wider than the built-in one.
    let set = defaults(&["--priority", "3", "--agents-may", "discuss"]);
    assert_eq!(set["state"], "success", "{set}");
    assert_eq!(
        rulebook()["defaults"],
        json!({"when_flagged": {"agents_may": "discuss", "priority": 3}})
    );
    assert!(
        set["data"]["command"]
            .as_str()
            .is_some_and(|command| command.contains("--kind defaults")),
        "{set}"
    );
    // It cannot widen what every rule inherits.
    let widened = defaults(&["--agents-may", "draft_pr"]);
    assert_ne!(widened["state"], "success", "{widened}");
    assert!(
        widened["blocking_questions"]
            .to_string()
            .contains("cannot widen"),
        "{widened}"
    );
    let widened = defaults(&["--edit-budget", "cross_file"]);
    assert_ne!(widened["state"], "success", "{widened}");

    // A person can; then a rule that inherits draft_pr shows it.
    let by_person = CommandService.execute(ServiceRequest::Change(ChangeRequest {
        project_dir: root.to_path_buf(),
        actor: ActorKind::Person,
        kind: Some(ChangeKind::Defaults),
        rule: Some(Box::new(
            serde_json::from_value(
                json!({"agents_may": "draft_pr", "edit_budget": "same_file_mechanical"}),
            )
            .expect("fields"),
        )),
        ..ChangeRequest::default()
    }));
    assert_eq!(
        by_person.state,
        ServiceState::Success,
        "{}",
        by_person.summary
    );
    let drafted = draft_rule(
        root,
        "rule.print",
        "Prefer logging to print.",
        print_rule("should"),
    );
    assert_eq!(drafted["state"], "success", "{drafted}");
    let explained = wh(root, &["explain", "rule.print", "--json"]);
    let flagged = &explained["data"]["rule"]["when_flagged"];
    assert_eq!(flagged["agents_may"], "draft_pr", "{flagged}");
    assert_eq!(flagged["edit_budget"], "same_file_mechanical", "{flagged}");
    assert_eq!(flagged["priority"], 3, "{flagged}");
    assert_eq!(
        flagged["from"],
        json!({"agents_may": "defaults", "edit_budget": "defaults", "priority": "defaults"})
    );
    assert_eq!(explained["data"]["rule"]["agents_may"]["class"], "draft_pr");
    let dash = wh(root, &["dash", "--json"]);
    assert_eq!(
        dash["data"]["current"]["defaults"]["when_flagged"]["from"],
        json!({"agents_may": "defaults", "edit_budget": "defaults", "priority": "defaults"})
    );

    // An agent narrows the rule; clearing its own value back to the wider
    // default is widening, so only a person does it.
    let narrowed = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            "rule.print",
            "--agents-may",
            "discuss",
        ],
    );
    assert_eq!(narrowed["state"], "success", "{narrowed}");
    let cleared = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            "rule.print",
            "--agents-may",
            "default",
        ],
    );
    assert_ne!(cleared["state"], "success", "{cleared}");
    assert!(
        cleared["blocking_questions"]
            .to_string()
            .contains("cannot widen"),
        "{cleared}"
    );
    // Clearing a priority widens nothing.
    let own = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            "rule.print",
            "--priority",
            "0",
        ],
    );
    assert_eq!(own["state"], "success", "{own}");
    let cleared = wh(
        root,
        &[
            "change",
            "--json",
            "--kind",
            "rule",
            "--record-id",
            "rule.print",
            "--priority",
            "default",
        ],
    );
    assert_eq!(cleared["state"], "success", "{cleared}");
    let rule = rulebook()["rules"][0].clone();
    assert_eq!(
        rule["when_flagged"],
        json!({"agents_may": "discuss"}),
        "{rule}"
    );

    // `default` on the defaults falls back to the built-in value, and the
    // block goes with its last member.
    let by_person = CommandService.execute(ServiceRequest::Change(ChangeRequest {
        project_dir: root.to_path_buf(),
        actor: ActorKind::Person,
        kind: Some(ChangeKind::Defaults),
        rule: Some(Box::new(
            serde_json::from_value(json!({
                "agents_may": "default",
                "edit_budget": "default",
                "priority": "default"
            }))
            .expect("fields"),
        )),
        ..ChangeRequest::default()
    }));
    assert_eq!(
        by_person.state,
        ServiceState::Success,
        "{}",
        by_person.summary
    );
    assert!(rulebook().get("defaults").is_none(), "{}", rulebook());
}
