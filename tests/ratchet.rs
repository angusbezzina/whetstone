//! Tolerated counts only fall: a check says when fewer breaks were found
//! than a rule holds, `wh change --ratchet` lowers the count to them, and the
//! trajectory marks a rise that bypassed `wh change`.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{json, Value};

const TODAY: &str = "2026-12-28";
const RULEBOOK: &str = "whetstone/rulebook.json";

struct Repo {
    _temp: tempfile::TempDir,
    root: PathBuf,
}

/// A tolerate rule on the macro `name`, proven by its examples.
fn tolerate(name: &str, count: u32) -> Value {
    json!({
        "id": format!("rule.no-{name}"),
        "statement": format!("No {name}! is left."),
        "rationale": "It is unfinished work.",
        "strength": "tolerate",
        "tolerated": count,
        "enforcer": {
            "kind": "ast",
            "query": format!(
                "((macro_invocation macro: (identifier) @name) @match (#eq? @name \"{name}\"))"
            ),
            "language": "rust",
        },
        "examples": [
            {"input": format!("fn f() {{ {name}!(); }}"), "expected": "flag", "reason": "Left."},
            {"input": "fn f() {}", "expected": "pass", "reason": "None."},
        ],
        "source": {"kind": "owner"},
    })
}

fn without_examples(mut rule: Value) -> Value {
    rule.as_object_mut().expect("rule").remove("examples");
    rule
}

/// A tolerate rule held by a command.
fn command(id: &str, count: u32, command: &str) -> Value {
    json!({
        "id": id,
        "statement": format!("{id} holds."),
        "rationale": "The team relies on it.",
        "strength": "tolerate",
        "tolerated": count,
        "enforcer": {"kind": "validator", "command": command},
        "source": {"kind": "owner"},
    })
}

impl Repo {
    /// A repository with `rules`, whose source has one `dbg!` and two
    /// `todo!`.
    fn new(rules: Vec<Value>) -> Self {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().join("project");
        for dir in ["src", "whetstone/checks"] {
            std::fs::create_dir_all(root.join(dir)).expect("dir");
        }
        let repo = Self { _temp: temp, root };
        repo.git(&["init", "--quiet", "-b", "main"]);
        repo.git(&["config", "user.name", "Owner"]);
        repo.git(&["config", "user.email", "owner@example.invalid"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        repo.write(
            "src/lib.rs",
            "fn a() { dbg!(); }\nfn b() { todo!(); }\nfn c() { todo!(); }\n",
        );
        repo.write_rules(rules);
        repo.commit("base");
        repo
    }

    fn git(&self, args: &[&str]) {
        let output = Command::new("git")
            .args(args)
            .current_dir(&self.root)
            .output()
            .expect("git");
        assert!(output.status.success(), "git {args:?}: {output:?}");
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
            "purpose": {"statement": "Ship finished code."},
            "principles": [],
            "rules": rules,
        });
        self.write(
            RULEBOOK,
            &serde_json::to_string_pretty(&book).expect("JSON"),
        );
    }

    fn script(&self, path: &str, body: &str) {
        self.write(path, body);
        std::fs::set_permissions(self.root.join(path), std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(args)
            .current_dir(&self.root)
            .env("WH_TODAY", TODAY)
            .output()
            .expect("whetstone")
    }

    fn wh(&self, args: &[&str]) -> Value {
        let output = self.run(&[args, &["--json"]].concat());
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{args:?}: {error}: {output:?}"))
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.root.join(RULEBOOK)).expect("rulebook")
    }

    fn rule(&self, id: &str) -> Value {
        let book: Value = serde_json::from_str(&self.text()).expect("JSON");
        book["rules"]
            .as_array()
            .expect("rules")
            .iter()
            .find(|rule| rule["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} is not in the rulebook"))
    }

    fn history(&self, id: &str) -> Value {
        self.wh(&["explain", id])["data"]["trajectory"]["tolerate_history"].clone()
    }
}

/// `wh explain decisions` on `today`, its one decision.
fn decision(repo: &Repo, today: &str) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_whetstone"))
        .args(["explain", "decisions", "--json"])
        .current_dir(&repo.root)
        .env("WH_TODAY", today)
        .output()
        .expect("whetstone");
    let view: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    view["data"]["decisions"][0].clone()
}

#[test]
fn a_tolerate_rule_past_its_date_is_stalled_until_its_count_falls() {
    let dated = |count: u32, review_by: &str| {
        let mut rule = tolerate("dbg", count);
        rule["review_by"] = json!(review_by);
        rule
    };
    let (due, late) = ("2030-01-01", "2030-01-02");
    let repo = Repo::new(vec![dated(5, "2029-01-01")]);
    let today = Command::new("git")
        .args(["log", "-1", "--format=%cs"])
        .current_dir(&repo.root)
        .output()
        .expect("git");
    let today = String::from_utf8(today.stdout).expect("utf-8");

    // The count fell before the date was last set, and not since.
    repo.write_rules(vec![dated(3, due)]);
    repo.commit("lower and extend");
    let stalled = decision(&repo, late);
    assert_eq!(stalled["stalled"], true, "{stalled:#}");
    assert_eq!(stalled["stalled_since"], today.trim());
    let counts = stalled["trajectory"]["tolerate_history"]
        .as_array()
        .expect("history")
        .iter()
        .map(|point| point["count"].clone())
        .collect::<Vec<_>>();
    assert_eq!(counts, [json!(5), json!(3)]);

    // No commit holds this date, so the last review period decides.
    repo.write_rules(vec![dated(3, "2029-12-31")]);
    let drafted = decision(&repo, late);
    assert_eq!(drafted["stalled_since"], "2029-12-03", "{drafted:#}");

    repo.write_rules(vec![dated(2, due)]);
    repo.commit("lower it");
    let moving = decision(&repo, late);
    assert_eq!(moving["id"], "rule.no-dbg", "{moving:#}");
    assert!(moving.get("stalled").is_none(), "{moving:#}");
    assert!(moving.get("stalled_since").is_none(), "{moving:#}");
}

/// The first value under `key`, however deep.
fn find<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(object) => object
            .get(key)
            .or_else(|| object.values().find_map(|inner| find(inner, key))),
        Value::Array(items) => items.iter().find_map(|inner| find(inner, key)),
        _ => None,
    }
}

fn ratchet_lines(response: &Value) -> Vec<&str> {
    response["summary"]
        .as_str()
        .expect("summary")
        .lines()
        .filter(|line| line.starts_with("Ratchet: "))
        .collect()
}

/// `(id, tolerated, measured, outcome)` of each rule a ratchet lists.
fn outcomes(response: &Value) -> Vec<(String, Value, Value, String)> {
    response["data"]["ratchet"]
        .as_array()
        .unwrap_or_else(|| panic!("no data.ratchet: {response:#}"))
        .iter()
        .map(|rule| {
            (
                rule["id"].as_str().expect("id").to_string(),
                rule["tolerated"].clone(),
                rule["measured"].clone(),
                rule["outcome"].as_str().expect("outcome").to_string(),
            )
        })
        .collect()
}

fn row(id: &str, tolerated: u32, measured: u32, outcome: &str) -> (String, Value, Value, String) {
    (id.into(), json!(tolerated), json!(measured), outcome.into())
}

#[test]
fn a_check_names_the_rules_that_hold_more_than_was_found() {
    let repo = Repo::new(vec![tolerate("dbg", 5), tolerate("todo", 2)]);
    for args in [
        &["check"][..],
        &["check", "--ci"],
        &["check", "--base", "HEAD"],
    ] {
        let check = repo.wh(args);
        assert_eq!(check["state"], "success", "{args:?}: {check:#}");
        assert_eq!(
            check["data"]["tolerate_slack"],
            json!([{"id": "rule.no-dbg", "tolerated": 5, "measured": 1}]),
            "{args:?}"
        );
        assert_eq!(
            ratchet_lines(&check),
            ["Ratchet: rule.no-dbg holds 5 and 1 was found. Lower it: wh change --ratchet"]
        );
    }
    let hook = repo.run(&["check", "--hook", "pre-push"]);
    assert!(hook.status.success(), "{hook:?}");
    assert!(
        String::from_utf8_lossy(&hook.stderr).contains("\nRatchet: rule.no-dbg holds 5"),
        "{hook:?}"
    );
    // Pre-commit does not count the tree.
    let staged = repo.wh(&["check", "--staged"]);
    assert_eq!(staged["data"].get("tolerate_slack"), None);

    repo.write_rules(vec![tolerate("dbg", 5), tolerate("todo", 4)]);
    assert_eq!(
        ratchet_lines(&repo.wh(&["check"])),
        ["Ratchet: rule.no-dbg holds 5 and 1 was found; rule.no-todo holds 4 and 2 were found. Lower them: wh change --ratchet"]
    );

    // Nothing is said when the counts match, or when the rule fails.
    for counts in [(1, 2), (1, 1)] {
        repo.write_rules(vec![tolerate("dbg", counts.0), tolerate("todo", counts.1)]);
        let check = repo.wh(&["check"]);
        assert_eq!(check["data"].get("tolerate_slack"), None, "{check:#}");
        assert!(ratchet_lines(&check).is_empty(), "{check:#}");
    }
}

#[test]
fn a_ratchet_lowers_what_fell_and_leaves_the_rest() {
    let repo = Repo::new(vec![
        tolerate("dbg", 5),
        tolerate("panic", 3),
        tolerate("todo", 1),
    ]);
    let before = repo.text();
    let expected = [
        row("rule.no-dbg", 5, 1, "lowered"),
        row("rule.no-panic", 3, 0, "written_as_must"),
        row("rule.no-todo", 1, 2, "above"),
    ];
    let preview = repo.wh(&["change", "--ratchet", "--preview"]);
    assert_eq!(preview["state"], "needs_decision", "{preview:#}");
    assert_eq!(outcomes(&preview), expected);
    assert_eq!(preview["data"]["written"], false);
    assert_eq!(preview["data"]["write_command"], "wh change --ratchet");
    assert_eq!(repo.text(), before, "a preview writes nothing");

    let lowered = repo.wh(&["change", "--ratchet"]);
    assert_eq!(lowered["state"], "success", "{lowered:#}");
    assert_eq!(outcomes(&lowered), expected);
    assert_eq!(lowered["data"]["written"], true);
    assert_eq!(repo.rule("rule.no-dbg")["tolerated"], 1);
    assert_eq!(repo.rule("rule.no-todo")["tolerated"], 1);
    // Its examples prove it, so it is must with no allowance.
    let zero = repo.rule("rule.no-panic");
    assert_eq!(zero["strength"], "must", "{zero}");
    assert_eq!(zero.get("tolerated"), None);
    assert_eq!(zero.get("proof_allowance"), None);
    let accepted = repo.wh(&["change", "--accept"]);
    assert_eq!(accepted["state"], "success", "{accepted:#}");

    // Again there is nothing to lower, and the file is left alone.
    let written = repo.text();
    let again = repo.wh(&["change", "--ratchet"]);
    assert_eq!(again["state"], "success", "{again:#}");
    assert_eq!(
        outcomes(&again),
        [
            row("rule.no-dbg", 1, 1, "held"),
            row("rule.no-todo", 1, 2, "above"),
        ]
    );
    assert_eq!(again["data"]["written"], false);
    assert_eq!(repo.text(), written);
}

#[test]
fn a_ratchet_of_one_rule_leaves_the_others() {
    let repo = Repo::new(vec![tolerate("dbg", 5), tolerate("todo", 9)]);
    let lowered = repo.wh(&["change", "--ratchet", "--record-id", "rule.no-todo"]);
    assert_eq!(
        outcomes(&lowered),
        [row("rule.no-todo", 9, 2, "lowered")],
        "{lowered:#}"
    );
    assert_eq!(repo.rule("rule.no-dbg")["tolerated"], 5);
    assert_eq!(repo.rule("rule.no-todo")["tolerated"], 2);
    let terminal = repo.run(&["change", "--ratchet", "--preview"]);
    let printed = String::from_utf8_lossy(&terminal.stdout).into_owned();
    assert!(
        printed.contains("rule.no-dbg holds 5 and 1 was found: lowered to 1."),
        "{printed}"
    );
    assert!(
        printed.contains("rule.no-todo holds 2 and 2 were found: untouched."),
        "{printed}"
    );
}

#[test]
fn a_rule_that_reaches_zero_without_proof_blocks_unproven_for_the_review_period() {
    let repo = Repo::new(vec![without_examples(tolerate("panic", 3))]);
    let lowered = repo.wh(&["change", "--ratchet"]);
    assert_eq!(lowered["state"], "success", "{lowered:#}");
    let allowance = json!({
        "until": "2027-01-27",
        "reason": "reached zero breaks; add a flag and a pass example",
    });
    assert_eq!(lowered["data"]["ratchet"][0]["proof_allowance"], allowance);
    let rule = repo.rule("rule.no-panic");
    assert_eq!(rule["strength"], "must", "{rule}");
    assert_eq!(rule["proof_allowance"], allowance);
    assert_eq!(repo.wh(&["change", "--accept"])["state"], "success");
    assert_eq!(repo.wh(&["check", "--ci"])["state"], "success");
}

#[test]
fn what_gives_no_count_is_never_lowered() {
    let mut on_change = tolerate("todo", 9);
    on_change["mode"] = json!("change");
    let mut wrong = tolerate("dbg", 5);
    wrong["examples"][1]["input"] = json!("fn f() { dbg!(); }");
    let repo = Repo::new(vec![
        command("rule.crashes", 7, "whetstone/checks/crash.sh"),
        command("rule.silent", 4, "whetstone/checks/no-verdict.sh"),
        on_change,
        wrong,
    ]);
    repo.script(
        "whetstone/checks/crash.sh",
        "#!/bin/sh\necho 'it broke'\nexit 1\n",
    );
    repo.script("whetstone/checks/no-verdict.sh", "#!/bin/sh\nexit 69\n");
    repo.commit("scripts");
    let before = repo.text();
    let response = repo.wh(&["change", "--ratchet"]);
    assert_eq!(response["state"], "unknown", "{response:#}");
    let none = |id: &str, held: u32| {
        (
            id.to_string(),
            json!(held),
            Value::Null,
            "not_measured".to_string(),
        )
    };
    assert_eq!(
        outcomes(&response),
        [
            none("rule.crashes", 7),
            row("rule.no-dbg", 5, 1, "not_lowered"),
            none("rule.no-todo", 9),
            none("rule.silent", 4),
        ]
    );
    for rule in response["data"]["ratchet"].as_array().expect("ratchet") {
        assert!(
            rule["why"].as_str().is_some_and(|why| !why.is_empty()),
            "{rule}"
        );
    }
    assert_eq!(repo.text(), before);
    // The check does not call a command's bare failure slack either.
    let check = repo.wh(&["check", "--rule", "rule.crashes"]);
    assert_eq!(check["data"].get("tolerate_slack"), None, "{check:#}");
}

#[test]
fn a_ratchet_says_what_it_cannot_do() {
    let mut must = tolerate("panic", 0);
    must["strength"] = json!("must");
    must.as_object_mut().expect("rule").remove("tolerated");
    let repo = Repo::new(vec![must]);
    let none = repo.wh(&["change", "--ratchet"]);
    assert_eq!(none["state"], "success", "{none:#}");
    assert_eq!(none["data"]["ratchet"], json!([]));
    assert!(
        none["summary"]
            .as_str()
            .is_some_and(|summary| summary.contains("holds no tolerate rule")),
        "{none:#}"
    );
    for (id, says) in [
        ("rule.no-panic", "is a must rule"),
        ("rule.absent", "is not a rule"),
    ] {
        let refused = repo.wh(&["change", "--ratchet", "--record-id", id]);
        assert_eq!(refused["state"], "needs_input", "{refused:#}");
        assert!(
            refused["blocking_questions"][0]
                .as_str()
                .is_some_and(|question| question.contains(says)),
            "{refused:#}"
        );
    }
    for other in [
        &["--accept"][..],
        &["--withdraw"],
        &["--kind", "rule"],
        &["--rationale", "Why."],
        &["--allow-unvalidated"],
        &["--tolerate", "9"],
        &["--strength", "should"],
        &["--campaign", "campaign.x"],
        &["--template", "list"],
    ] {
        let output = repo.run(&[&["change", "--ratchet"], other].concat());
        assert_eq!(output.status.code(), Some(2), "{other:?}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("cannot be used with"),
            "{other:?}: {output:?}"
        );
    }
}

#[test]
fn the_trajectory_marks_only_the_commit_that_raised_a_count() {
    let repo = Repo::new(vec![tolerate("dbg", 5)]);
    for (count, message) in [(3, "lower"), (8, "raise by hand"), (1, "lower again")] {
        repo.write_rules(vec![tolerate("dbg", count)]);
        repo.commit(message);
    }
    let history = repo.history("rule.no-dbg");
    let marks = history
        .as_array()
        .expect("history")
        .iter()
        .map(|point| (point["count"].as_u64(), point.get("rose").cloned()))
        .collect::<Vec<_>>();
    assert_eq!(
        marks,
        [
            (Some(5), None),
            (Some(3), None),
            (Some(8), Some(json!(true))),
            (Some(1), None),
        ],
        "{history:#}"
    );
    // The map carries the same history.
    let map = repo.wh(&["dash"]);
    let shown = find(&map["data"]["current"], "tolerate_history");
    assert_eq!(shown, Some(&history), "{map:#}");

    // Taking the strength away and giving it back is a decision wh change
    // takes, not a raised count.
    let mut should = tolerate("dbg", 0);
    should["strength"] = json!("should");
    should.as_object_mut().expect("rule").remove("tolerated");
    repo.write_rules(vec![should]);
    repo.commit("should");
    repo.write_rules(vec![tolerate("dbg", 4)]);
    repo.commit("tolerate again");
    let history = repo.history("rule.no-dbg");
    assert_eq!(history[4]["count"], 4, "{history:#}");
    assert_eq!(history[4].get("rose"), None, "{history:#}");
}

#[test]
fn a_branch_from_before_a_count_fell_raised_nothing() {
    let commit_on = |repo: &Repo, date: &str, message: &str| {
        repo.git(&["add", "-A"]);
        let output = Command::new("git")
            .args(["commit", "--quiet", "-m", message])
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .current_dir(&repo.root)
            .output()
            .expect("git");
        assert!(output.status.success(), "{output:?}");
    };
    let repo = Repo::new(vec![tolerate("dbg", 5), tolerate("todo", 9)]);
    repo.git(&["checkout", "--quiet", "-b", "side"]);
    repo.git(&["checkout", "--quiet", "main"]);
    repo.write_rules(vec![tolerate("dbg", 3), tolerate("todo", 9)]);
    commit_on(&repo, "2090-01-01T00:00:00Z", "lower on main");
    repo.git(&["checkout", "--quiet", "side"]);
    repo.write_rules(vec![tolerate("dbg", 5), tolerate("todo", 8)]);
    commit_on(&repo, "2090-01-02T00:00:00Z", "another rule on the branch");
    repo.git(&["checkout", "--quiet", "main"]);
    repo.git(&["merge", "--quiet", "--no-commit", "-s", "ours", "side"]);
    repo.write_rules(vec![tolerate("dbg", 3), tolerate("todo", 8)]);
    commit_on(&repo, "2090-01-03T00:00:00Z", "merge");
    let history = repo.history("rule.no-dbg");
    let counts = history
        .as_array()
        .expect("history")
        .iter()
        .map(|point| point["count"].as_u64().expect("count"))
        .collect::<Vec<_>>();
    assert_eq!(counts, [5, 3, 5, 3], "{history:#}");
    assert!(!history.to_string().contains("rose"), "{history:#}");
}

#[test]
fn a_command_that_ends_like_a_crash_gives_no_count() {
    let crash = "whetstone/checks/crash.sh";
    let repo = Repo::new(vec![command("rule.crashes", 5, crash)]);
    let ending = |end: &str| {
        repo.script(
            crash,
            &format!("#!/bin/sh\necho \"thread 'main' panicked at src/lib.rs:1:5:\"\n{end}\n"),
        );
        repo.commit(end);
    };
    for (end, why) in [
        ("exit 101", "status 101"),
        ("exit 127", "status 127"),
        ("exit 2", "status 2"),
        ("kill -9 $$", ""),
    ] {
        ending(end);
        let before = repo.text();
        let check = repo.wh(&["check"]);
        assert_eq!(
            check["data"].get("tolerate_slack"),
            None,
            "{end}: {check:#}"
        );
        let response = repo.wh(&["change", "--ratchet"]);
        let row = &response["data"]["ratchet"][0];
        assert_eq!(row["outcome"], "not_measured", "{end}: {response:#}");
        let said = row["why"].as_str().expect("why");
        assert!(!said.is_empty() && said.contains(why), "{end}: {said}");
        assert_eq!(repo.text(), before, "{end}");
    }
    // The status that says it found problems is believed.
    ending("exit 1");
    let check = repo.wh(&["check"]);
    assert!(check["data"].get("tolerate_slack").is_some(), "{check:#}");
    let response = repo.wh(&["change", "--ratchet"]);
    assert_eq!(repo.rule("rule.crashes")["tolerated"], 1, "{response:#}");
}
