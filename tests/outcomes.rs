//! What Git and the rulebook say became of a rule's flags: exclusions with a
//! reason and a last day, what a rule caught, how it was excused, what
//! escaped it, and the blocking rules a CI check failed on. `WH_TODAY` sets
//! the date of each command.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};

const TODAY: &str = "2026-12-28";
const LATER: &str = "2027-02-01";
const QUERY: &str = r#"((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))"#;

struct Repo {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("git");
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).expect("utf-8")
}

/// A proven must rule against `dbg!` in `src/`, with `fields` set on it.
fn no_dbg(fields: Value) -> Value {
    let mut rule = json!({
        "id": "rule.no-dbg",
        "statement": "No dbg!.",
        "rationale": "Unfinished.",
        "strength": "must",
        "enforcer": {"kind": "ast", "query": QUERY, "language": "rust"},
        "examples": [
            {"input": "fn f() { dbg!(1); }", "expected": "flag", "reason": "Left in."},
            {"input": "fn f() {}", "expected": "pass", "reason": "Clean."}
        ],
        "source": {"kind": "owner"},
        "paths": ["src/**"]
    });
    for (key, value) in fields.as_object().expect("fields") {
        rule[key] = value.clone();
    }
    rule
}

fn rubric() -> Value {
    let criterion = |question: &str| {
        json!({"question": question, "examples": [
            {"input": "good", "expected": "pass", "reason": "Yes."},
            {"input": "bad", "expected": "flag", "reason": "No."}
        ]})
    };
    json!({
        "id": "rule.names",
        "statement": "Names say what they hold.",
        "rationale": "Readers guess otherwise.",
        "strength": "should",
        "enforcer": {"kind": "rubric", "scope": "the diff",
            "criteria": [criterion("One?"), criterion("Two?"), criterion("Three?")]},
        "source": {"kind": "owner"},
        "paths": ["src/**"]
    })
}

impl Repo {
    fn new(rules: Value) -> Self {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().join("project");
        std::fs::create_dir_all(&root).expect("project");
        git(&root, &["init", "--quiet", "-b", "main"]);
        git(&root, &["config", "user.name", "Owner"]);
        git(&root, &["config", "user.email", "owner@example.invalid"]);
        git(&root, &["config", "commit.gpgsign", "false"]);
        let repo = Self { _temp: temp, root };
        repo.write("src/lib.rs", "pub fn run() {}\n");
        repo.set_rules(rules);
        repo.commit("base");
        repo
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.root.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    }

    fn script(&self, rel: &str, text: &str) {
        self.write(rel, text);
        std::fs::set_permissions(self.root.join(rel), std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
    }

    /// The rulebook as `wh` writes it, holding exactly these rules.
    fn set_rules(&self, rules: Value) {
        let book = json!({
            "schema": "whetstone.rulebook.v1",
            "purpose": {"statement": "Ship."},
            "principles": [],
            "rules": rules,
        });
        self.write("whetstone/rulebook.json", &book.to_string());
    }

    fn commit(&self, message: &str) -> String {
        git(&self.root, &["add", "-A"]);
        git(&self.root, &["commit", "--quiet", "-m", message]);
        git(&self.root, &["rev-parse", "HEAD"]).trim().to_string()
    }

    fn run_on(&self, today: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(args)
            .current_dir(&self.root)
            .env("WH_TODAY", today)
            .output()
            .expect("whetstone")
    }

    fn on(&self, today: &str, args: &[&str]) -> Value {
        let output = self.run_on(today, &[args, &["--json"]].concat());
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{args:?}: {error}: {output:?}"))
    }

    fn wh(&self, args: &[&str]) -> Value {
        self.on(TODAY, args)
    }

    fn ok(&self, args: &[&str]) -> Value {
        let response = self.wh(args);
        assert_eq!(response["state"], "success", "{args:?}: {response:#}");
        response
    }

    /// `wh change` on `rule.no-dbg`.
    fn change(&self, flags: &[&str]) -> Value {
        self.wh(&[
            &["change", "--kind", "rule", "--record-id", "rule.no-dbg"],
            flags,
        ]
        .concat())
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.root.join("whetstone/rulebook.json")).expect("rulebook")
    }

    fn rule(&self, id: &str) -> Value {
        let book: Value = serde_json::from_str(&self.text()).expect("rulebook JSON");
        book["rules"]
            .as_array()
            .expect("rules")
            .iter()
            .find(|rule| rule["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} is not in the rulebook"))
    }

    fn exclude(&self) -> Value {
        self.rule("rule.no-dbg")["exclude"].clone()
    }

    fn trajectory(&self, id: &str) -> Value {
        self.ok(&["explain", id])["data"]["trajectory"].clone()
    }
}

fn summary(response: &Value) -> &str {
    response["summary"].as_str().expect("summary")
}

#[test]
fn an_exclusion_with_a_reason_is_an_object_and_a_plain_one_stays_a_string() {
    let repo = Repo::new(json!([no_dbg(json!({"exclude": ["src/old/**"]}))]));

    // Writing something else leaves the plain string as it was.
    assert_eq!(repo.change(&["--priority", "1"])["state"], "success");
    assert_eq!(repo.exclude(), json!(["src/old/**"]));

    let written = repo.change(&[
        "--exclude",
        "src/old/**",
        "--exclude",
        "src/gen/**",
        "--exclude-reason",
        "Vendored.",
        "--exclude-until",
        "2027-01-31",
    ]);
    assert_eq!(written["state"], "success", "{written:#}");
    assert!(
        written["data"]["command"]
            .as_str()
            .expect("command")
            .contains("--exclude-reason Vendored. --exclude-until 2027-01-31"),
        "{written:#}"
    );
    let entry = |glob: &str| json!({"glob": glob, "reason": "Vendored.", "until": "2027-01-31"});
    assert_eq!(
        repo.exclude(),
        json!([entry("src/old/**"), entry("src/gen/**")])
    );

    // Given again with no reason, a glob keeps the one it had.
    repo.change(&["--exclude", "src/gen/**", "--exclude", "src/new/**"]);
    assert_eq!(repo.exclude(), json!([entry("src/gen/**"), "src/new/**"]));

    // The object form matches like the string, and explain says why.
    repo.write("src/gen/a.rs", "fn a() { dbg!(1); }\n");
    assert_eq!(repo.wh(&["check"])["state"], "success");
    let explained = repo.ok(&["explain", "rule.no-dbg"]);
    let rule = &explained["data"]["rule"];
    assert_eq!(rule["exclude"], json!(["src/gen/**", "src/new/**"]));
    assert_eq!(rule["exclusion_reasons"], json!([entry("src/gen/**")]));
    assert!(explained["data"]["text"]
        .as_str()
        .expect("text")
        .contains("Excludes: src/gen/** (until 2027-01-31: Vendored.), src/new/**"));

    // A reason alone replaces the reason and drops the date.
    repo.change(&["--exclude", "src/gen/**", "--exclude-reason", "Generated."]);
    assert_eq!(
        repo.exclude(),
        json!([{"glob": "src/gen/**", "reason": "Generated."}])
    );
}

#[test]
fn an_exclusion_is_refused_without_a_reason_for_its_date_or_with_a_past_one() {
    let repo = Repo::new(json!([no_dbg(json!({}))]));
    let before = repo.text();
    let past = repo.change(&[
        "--exclude",
        "src/old/**",
        "--exclude-reason",
        "Old.",
        "--exclude-until",
        "2026-12-27",
    ]);
    assert_eq!(past["state"], "needs_input", "{past:#}");
    assert!(past.to_string().contains("already past"), "{past:#}");
    for flags in [
        &["--exclude", "src/old/**", "--exclude-until", "2027-01-31"][..],
        &["--exclude-reason", "Old."],
        &["--exclude", "none", "--exclude-reason", "Old."],
        &[
            "--exclude",
            "a",
            "--exclude-reason",
            "b",
            "--exclude-until",
            "soon",
        ],
    ] {
        let args = [
            &["change", "--kind", "rule", "--record-id", "rule.no-dbg"],
            flags,
        ]
        .concat();
        let output = repo.run_on(TODAY, &args);
        assert!(!output.status.success(), "{flags:?}: {output:?}");
    }
    assert_eq!(repo.text(), before);

    for broken in [
        json!({"glob": "src/old/**"}),
        json!({"glob": "src/old/**", "until": "2027-01-31"}),
        json!({"glob": "src/old/**", "reason": " "}),
        json!({"glob": "src/old/**", "reason": "Old.", "owner": "me"}),
    ] {
        repo.set_rules(json!([no_dbg(json!({"exclude": [broken]}))]));
        let check = repo.wh(&["check"]);
        assert_eq!(check["state"], "unknown", "{broken}: {check:#}");
    }
}

#[test]
fn an_expired_exclusion_is_named_with_its_drop_command_and_still_excludes() {
    let repo = Repo::new(json!([no_dbg(json!({"exclude": [
        "src/kept/**",
        {"glob": "src/old/**", "reason": "Rewrite due.", "until": "2027-01-31"}
    ]}))]));
    repo.write("src/old/a.rs", "fn a() { dbg!(1); }\n");
    repo.commit("old code");

    // Its last day is still inside it.
    let held = repo.on("2027-01-31", &["check", "--ci"]);
    assert_eq!(held["state"], "success", "{held:#}");
    assert!(held["data"].get("expired_exclusions").is_none());
    assert!(!summary(&held).contains("Expired:"));

    for args in [&["check"][..], &["check", "--ci"], &["check", "--fixtures"]] {
        let check = repo.on(LATER, args);
        assert_eq!(check["state"], "success", "{check:#}");
        assert_eq!(
            check["data"]["expired_exclusions"],
            json!([{"rule": "rule.no-dbg", "glob": "src/old/**", "until": "2027-01-31", "reason": "Rewrite due."}])
        );
        assert_eq!(
            summary(&check)
                .lines()
                .filter(|line| line.starts_with("Expired:"))
                .collect::<Vec<_>>(),
            ["Expired: 1 exclusion is past its date and still excludes (rule.no-dbg for src/old/** until 2027-01-31). Drop it: wh change --kind rule --record-id rule.no-dbg --exclude 'src/kept/**'"]
        );
    }
    let other = repo.on(LATER, &["check", "--exclude-rule", "rule.no-dbg"]);
    assert!(other["data"].get("expired_exclusions").is_none());

    // The command it prints drops only that one.
    repo.change(&["--exclude", "src/kept/**"]);
    assert_eq!(repo.exclude(), json!(["src/kept/**"]));
}

/// Run a command line the product printed, through a shell.
fn shell(repo: &Repo, today: &str, line: &str) -> Value {
    let line = line.replacen("wh ", "\"$WH\" ", 1);
    let output = Command::new("sh")
        .args(["-c", &format!("{line} --json")])
        .current_dir(&repo.root)
        .env("WH", env!("CARGO_BIN_EXE_whetstone"))
        .env("WH_TODAY", today)
        .output()
        .expect("sh");
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("{line}: {error}: {output:?}"))
}

#[test]
fn a_must_rule_with_an_expired_exclusion_is_owed_a_decision_to_renew_or_drop_it() {
    let held = json!([
        {"glob": "src/kept/**", "reason": "Vendored.", "until": "2027-06-30"},
        {"glob": "src/it's old/**", "reason": "Rewrite due.", "until": "2027-01-31"},
        "src/gen/**",
        {"glob": "src/older/**", "reason": "Going.", "until": "2027-01-15"}
    ]);
    let repo = Repo::new(json!([no_dbg(json!({"exclude": held}))]));
    let on_time = repo.on("2027-01-15", &["check"]);
    assert!(on_time["data"].get("decisions_owed").is_none());

    let check = repo.on(LATER, &["check", "--ci"]);
    assert_eq!(check["state"], "success", "{check:#}");
    assert_eq!(
        summary(&check).lines().last(),
        Some("Decision owed: 1 rule has an expired exclusion. Run: wh explain decisions")
    );
    let owed = &check["data"]["decisions_owed"][0];
    assert_eq!(owed["strength"], "must");
    assert_eq!(owed["reasons"], json!(["expired_exclusion"]));
    assert_eq!(owed["expired_exclusions"], json!([held[1], held[3]]));
    assert_eq!(owed["days_overdue"], Value::Null);
    let commands = &owed["commands"];
    assert_eq!(commands["promote"], Value::Null);
    assert_eq!(commands["extend"], Value::Null);

    // Every surface carries the same list and marks the rule.
    let map = repo.on(LATER, &["dash"]);
    let current = &map["data"]["current"];
    assert_eq!(
        current["decisions_owed"], check["data"]["decisions_owed"],
        "{current:#}"
    );
    assert_eq!(current["header"]["counts"]["past_review"], 0);
    let said = "Decision owed: 2 exclusions are past their last day: src/it's old/** (until 2027-01-31: Rewrite due.), src/older/** (until 2027-01-15: Going.)";
    let page = repo.run_on(LATER, &["dash", "--format", "markdown"]);
    let page = String::from_utf8_lossy(&page.stdout).to_string();
    assert!(page.contains(&format!("  - {said}")), "{page}");
    let explained = repo.on(LATER, &["explain", "rule.no-dbg"]);
    let text = explained["data"]["text"].as_str().expect("text");
    assert!(
        text.contains(&format!("{said}\nDecide: wh explain decisions\n")),
        "{text}"
    );
    let view = repo.on(LATER, &["explain", "decisions"]);
    let text = view["data"]["text"].as_str().expect("text");
    assert!(text.contains("rule.no-dbg (must, ast): No dbg!."), "{text}");
    assert!(text.contains(said), "{text}");
    assert!(
        text.contains("\n  Renew the exclusions: wh change"),
        "{text}"
    );
    assert!(
        !text.contains("Promote") && !text.contains("Extend"),
        "{text}"
    );

    // Each command says exactly what it does to the exclusions.
    for (outcome, after) in [
        (
            "renew_exclusions",
            json!([
                held[0],
                {"glob": "src/it's old/**", "reason": "Rewrite due.", "until": "2027-03-03"},
                held[2],
                {"glob": "src/older/**", "reason": "Going.", "until": "2027-03-03"}
            ]),
        ),
        ("drop_exclusions", json!([held[0], held[2]])),
    ] {
        let line = commands[outcome].as_str().expect("command");
        let written = shell(&repo, LATER, line);
        assert_eq!(written["state"], "success", "{line}: {written:#}");
        assert_eq!(repo.exclude(), after, "{line}");
        assert_eq!(
            written["data"]["command"], *line,
            "the envelope repeats the command"
        );
        let check = repo.on(LATER, &["check"]);
        assert!(check["data"].get("decisions_owed").is_none());
        git(&repo.root, &["checkout", "--quiet", "--", "whetstone"]);
    }
}

#[test]
fn an_exclusion_is_renewed_only_when_the_rule_holds_it_with_a_reason() {
    let repo = Repo::new(json!([no_dbg(json!({"exclude": ["src/gen/**"]}))]));
    let before = repo.text();
    for (glob, until, why) in [
        ("src/other/**", "2027-01-31", "names no such exclusion"),
        ("src/gen/**", "2027-01-31", "--exclude-reason"),
        ("src/gen/**", "2026-12-27", "already past"),
    ] {
        let refused = repo.change(&["--renew-exclude", glob, "--exclude-until", until]);
        assert_eq!(refused["state"], "needs_input", "{refused:#}");
        assert!(refused.to_string().contains(why), "{refused:#}");
    }
    assert_eq!(repo.text(), before);
    repo.change(&[
        "--renew-exclude",
        "src/gen/**",
        "--exclude-reason",
        "Generated.",
        "--exclude-until",
        "2027-01-31",
    ]);
    assert_eq!(
        repo.exclude(),
        json!([{"glob": "src/gen/**", "reason": "Generated.", "until": "2027-01-31"}])
    );
}

#[test]
fn a_rule_owed_twice_is_named_once_and_shows_what_it_caught_and_missed() {
    let mut rule = no_dbg(json!({
        "strength": "should",
        "review_by": "2027-01-10",
        "exclude": [{"glob": "src/old/**", "reason": "Old.", "until": "2027-01-10"}]
    }));
    rule["examples"][0]["escaped"] = json!("patch");
    let mut other =
        no_dbg(json!({"exclude": [{"glob": "src/x/**", "reason": "X.", "until": "2027-01-10"}]}));
    other["id"] = json!("rule.other");
    other["paths"] = json!(["tests/**"]);
    let repo = Repo::new(json!([rule, other]));
    repo.write("src/bug.rs", "fn a() { dbg!(1); }\n");
    repo.commit("add a bug");
    repo.write("src/bug.rs", "fn a() {}\n");
    repo.commit("fix the bug");

    let check = repo.on(LATER, &["check"]);
    assert_eq!(
        summary(&check).lines().last(),
        Some("Decision owed: 1 rule is past its review date and 1 rule has an expired exclusion. Run: wh explain decisions")
    );
    let view = repo.on(LATER, &["explain", "decisions"]);
    let decision = &view["data"]["decisions"][0];
    assert_eq!(
        decision["reasons"],
        json!(["review_date", "expired_exclusion"])
    );
    assert!(decision["commands"]["extend"].is_string());
    let explained = repo.on(LATER, &["explain", "rule.no-dbg"]);
    assert_eq!(decision["trajectory"], explained["data"]["trajectory"]);
    let trajectory = &decision["trajectory"];
    assert_eq!(trajectory["caught"]["count"], 1, "{trajectory:#}");
    assert_eq!(trajectory["fought"]["exclusions"], 1);
    assert_eq!(trajectory["escapes"]["count"], 1);
}

#[test]
fn the_decisions_view_says_a_rule_was_excused_more_than_followed() {
    let globs = |count: usize| {
        (0..count)
            .map(|index| format!("src/{index}/**"))
            .collect::<Vec<_>>()
    };
    let due = json!({"strength": "should", "review_by": "2027-01-10"});
    let rule = |count: usize| {
        let mut rule = no_dbg(due.clone());
        rule["exclude"] = json!(globs(count));
        rule
    };
    let repo = Repo::new(json!([rule(0)]));
    for index in 0..3 {
        repo.write(&format!("src/{index}/a.rs"), "fn a() {}\n");
    }
    for count in 1..=3 {
        repo.set_rules(json!([rule(count)]));
        repo.commit("excuse another place");
    }
    let view = repo.on(LATER, &["explain", "decisions"]);
    let decision = &view["data"]["decisions"][0];
    assert_eq!(
        decision["retire_candidate"]["reason"], "fought_not_followed",
        "{decision:#}"
    );
    assert_eq!(decision["trajectory"]["fought"]["narrowing_edits"], 3);
}

#[test]
fn a_script_with_no_verdict_is_neither_a_pass_nor_a_flag() {
    let script = |name: &str| {
        json!({
            "id": format!("rule.{name}"),
            "statement": format!("{name} holds."),
            "rationale": "r",
            "strength": "should",
            "enforcer": {"kind": "validator", "command": format!("whetstone/checks/{name}.sh")},
            "source": {"kind": "owner"},
            "paths": ["src/**"]
        })
    };
    let repo = Repo::new(json!([
        script("gone"),
        {
            "id": "rule.lint", "statement": "s", "rationale": "r", "strength": "should",
            "enforcer": {"kind": "lint", "tool": "cargo clippy", "code": "dead_code"},
            "source": {"kind": "owner"}
        },
        script("needs-tags"),
        script("partial"),
        {
            "id": "rule.tool", "statement": "s", "rationale": "r", "strength": "should",
            "enforcer": {"kind": "validator", "command": "no-such-tool-here whetstone/checks/partial.sh"},
            "source": {"kind": "owner"}, "paths": ["src/**"]
        },
    ]));
    repo.script("whetstone/checks/needs-tags.sh", "#!/bin/sh\nexit 69\n");
    // No verdict on one file, a flag on another, a pass on the rest.
    repo.script(
        "whetstone/checks/partial.sh",
        "#!/bin/sh\nif grep -q odd \"$WH_PATHS\"; then exit 69; fi\nfound=0\nwhile IFS= read -r path; do\n  if grep -q 'dbg!' \"$path\"; then echo \"$path:1: dbg! left in\"; found=1; fi\ndone < \"$WH_PATHS\"\nexit $found\n",
    );
    repo.commit("scripts");
    repo.write("src/bug.rs", "fn a() { dbg!(1); }\n");
    repo.commit("add a bug");
    repo.write("src/bug.rs", "fn a() {}\n");
    repo.commit("fix the bug");
    repo.write("src/odd.rs", "fn b() {}\n");
    repo.commit("odd");
    std::fs::remove_file(repo.root.join("src/odd.rs")).expect("remove");
    repo.commit("drop odd");

    let response = repo.ok(&["check", "--history", "20"]);
    let report = |id: &str| {
        response["data"]["history"]
            .as_array()
            .expect("history")
            .iter()
            .find(|report| report["rule"] == id)
            .unwrap_or_else(|| panic!("{id}: {response:#}"))
            .clone()
    };
    for (id, why) in [
        ("rule.gone", "tool_missing"),
        ("rule.tool", "tool_missing"),
        ("rule.lint", "enforcer_kind"),
        ("rule.needs-tags", "command_not_self_contained"),
    ] {
        let report = report(id);
        assert_eq!(report["replayable"], false, "{report:#}");
        assert_eq!(report["not_replayable"], why, "{report:#}");
        assert_eq!(repo.trajectory(id)["caught"], Value::Null);
    }
    assert_eq!(report("rule.needs-tags")["commits_no_verdict"], 4);

    let partial = report("rule.partial");
    assert_eq!(partial["replayable"], true, "{partial:#}");
    assert!(partial.get("not_replayable").is_none());
    assert_eq!(partial["commits_in_scope"], 4, "{partial:#}");
    assert_eq!(partial["commits_no_verdict"], 1, "{partial:#}");
    // One of the three commits that gave a verdict.
    let rate = partial["historical_flag_rate"].as_f64().expect("rate");
    assert!((rate - 1.0 / 3.0).abs() < 1e-9, "{partial:#}");
    assert_eq!(partial["last_fixed_later"]["subject"], "add a bug");
    assert!(summary(&response).contains("1 gave no verdict"));

    let caught = &repo.trajectory("rule.partial")["caught"];
    assert_eq!(caught["count"], 1, "{caught:#}");
    assert_eq!(caught["newest"]["subject"], "add a bug", "{caught:#}");
    assert_eq!(caught["commits_inspected"], 5, "{caught:#}");
}

#[test]
fn a_flag_still_at_head_is_not_caught_and_the_map_runs_no_replay() {
    let repo = Repo::new(json!([no_dbg(json!({}))]));
    repo.write("src/lib.rs", "pub fn run() { dbg!(1); }\n");
    repo.commit("leave one in");
    let caught = &repo.trajectory("rule.no-dbg")["caught"];
    assert_eq!(
        *caught,
        json!({"count": 0, "newest": null, "commits_inspected": 2})
    );
    let map = repo.ok(&["dash"]);
    let trajectory = &map["data"]["current"]["groups"][0]["rules"][0]["trajectory"];
    assert!(trajectory.get("caught").is_none(), "{trajectory:#}");
    assert_eq!(
        trajectory["fought"],
        json!({"exclusions": 0, "narrowing_edits": 0, "suppressions": null})
    );
    assert_eq!(
        trajectory["escapes"],
        json!({"count": 0, "by_criterion": null})
    );
}

#[test]
fn an_ast_rule_narrowed_again_and_again_past_what_it_reads_is_fought() {
    let repo = Repo::new(json!([no_dbg(json!({}))]));
    for name in ["a/1", "a/2", "b/1"] {
        repo.write(&format!("src/{name}.rs"), "fn f() {}\n");
    }
    repo.commit("code");
    let candidates = || {
        let check = repo.ok(&["check"]);
        (check["data"]["retire_candidates"].clone(), check)
    };

    // One narrowing is a scope set right, whatever it takes out.
    repo.set_rules(json!([no_dbg(
        json!({"exclude": ["**/generated/**", "src/a/**", "src/b/**"]})
    )]));
    repo.commit("narrow");
    assert_eq!(candidates().0, json!([]));

    // Saying why, or dropping an exclusion, narrows nothing.
    let reasoned = json!({"glob": "src/a/**", "reason": "Old."});
    repo.set_rules(json!([no_dbg(json!({"exclude": [reasoned]}))]));
    repo.commit("widen, with a reason");
    assert_eq!(
        repo.trajectory("rule.no-dbg")["fought"]["narrowing_edits"],
        1
    );
    assert_eq!(candidates().0, json!([]));

    repo.set_rules(json!([no_dbg(json!({"exclude": [reasoned, "src/b/**"]}))]));
    repo.commit("narrow again");
    assert_eq!(
        repo.trajectory("rule.no-dbg")["fought"],
        json!({"exclusions": 2, "narrowing_edits": 2, "suppressions": null})
    );
    let (named, check) = candidates();
    assert_eq!(
        named,
        json!([{
            "rule": "rule.no-dbg",
            "reason": "fought_not_followed",
            "exclusions": 2,
            "narrowing_edits": 2,
            "excluded": 3,
            "held": 1,
            "why": "2 commits narrowed it after it was written, and the 2 exclusions added since take 3 files out of its scope against 1 it still reads, so it is fought more than followed",
            "retire": "wh change --retire rule.no-dbg --rationale \"<why>\"",
            "instead": "wh change --kind rule --record-id rule.no-dbg --path <glob> (name only where it holds)",
        }])
    );
    assert!(
        summary(&check).contains("rule.no-dbg (excludes 3 files, held in 1 file)"),
        "{check:#}"
    );
}

#[test]
fn an_exclusion_the_rule_was_written_with_is_not_evidence_of_a_fight() {
    let repo = Repo::new(json!([no_dbg(json!({"exclude": ["src/vendor/**"]}))]));
    for index in 0..5 {
        repo.write(&format!("src/vendor/{index}.rs"), "fn f() {}\n");
    }
    repo.commit("vendor");
    for exclude in [
        json!(["src/vendor/**", "src/x/**"]),
        json!(["src/vendor/**", "src/x/**", "src/y/**"]),
    ] {
        repo.set_rules(json!([no_dbg(json!({"exclude": exclude}))]));
        repo.commit("narrow");
    }
    assert_eq!(
        repo.trajectory("rule.no-dbg")["fought"]["narrowing_edits"],
        2
    );
    assert_eq!(repo.ok(&["check"])["data"]["retire_candidates"], json!([]));
}

#[test]
fn an_example_from_a_correction_names_the_commit_it_escaped_in() {
    let repo = Repo::new(json!([rubric(), no_dbg(json!({}))]));
    repo.write("src/lib.rs", "pub fn run() { dbg!(1); }\n");
    let bug = repo.commit("bug");
    repo.write("src/lib.rs", "pub fn run() { let _ = 1; }\n");
    let fix = repo.commit("fix");
    let escaped = |id: &str, pointer: &str| {
        repo.rule(id)
            .pointer(pointer)
            .and_then(Value::as_array)
            .expect("examples")
            .iter()
            .map(|example| example["escaped"].clone())
            .collect::<Vec<_>>()
    };

    let from = |spec: &str| repo.change(&["--from-diff", spec, "--append-examples"]);
    assert_eq!(from("HEAD")["state"], "success");
    assert_eq!(from(&format!("{bug}..{fix}"))["state"], "success");
    repo.write("fix.patch", &git(&repo.root, &["show", "--format=", &fix]));
    assert_eq!(from("fix.patch")["state"], "success");
    assert_eq!(
        escaped("rule.no-dbg", "/examples"),
        [
            json!(null),
            json!(null),
            json!(fix),
            json!(fix),
            json!(fix),
            json!(fix),
            json!("patch"),
            json!("patch")
        ]
    );
    let explained = repo.ok(&["explain", "rule.no-dbg"]);
    assert_eq!(
        explained["data"]["trajectory"]["escapes"],
        json!({"count": 6, "by_criterion": null})
    );
    assert!(explained["data"]["text"]
        .as_str()
        .expect("text")
        .contains("6 examples from corrections"));

    let anchored = repo.wh(&[
        "change",
        "--from-diff",
        "HEAD",
        "--append-criterion",
        "2",
        "--kind",
        "rule",
        "--record-id",
        "rule.names",
        "--rationale",
        "Say what it holds.",
    ]);
    assert_eq!(anchored["state"], "success", "{anchored:#}");
    assert_eq!(
        escaped("rule.names", "/enforcer/criteria/1/examples"),
        [json!(null), json!(null), json!(fix), json!(fix)]
    );
    assert_eq!(
        repo.trajectory("rule.names")["escapes"],
        json!({"count": 2, "by_criterion": [0, 2, 0]})
    );

    // A pack carries neither this repository's commits nor its reasons.
    repo.change(&["--exclude", "src/old/**", "--exclude-reason", "Old."]);
    repo.commit("rules");
    let pack = repo.root.join("rules.pack.json");
    let exported = repo.wh(&[
        "change",
        "--export-pack",
        "rules.pack.json",
        "--include-paths",
    ]);
    assert_eq!(exported["state"], "success", "{exported:#}");
    let pack = std::fs::read_to_string(pack).expect("pack");
    assert!(!pack.contains("escaped"), "{pack}");
    assert!(pack.contains("src/old/**"), "{pack}");
    assert!(!pack.contains("\"glob\""), "{pack}");

    // Anything but a commit id or `patch` is not a place it escaped in.
    let mut broken = no_dbg(json!({}));
    broken["examples"][0]["escaped"] = json!("last week");
    repo.set_rules(json!([broken]));
    assert_eq!(repo.wh(&["check"])["state"], "unknown");
}

#[test]
fn ci_names_the_blocking_rules_that_flagged_one_per_line() {
    let second = {
        let mut rule = no_dbg(json!({"paths": ["src/*.rs"]}));
        rule["id"] = json!("rule.a-dbg");
        rule
    };
    let advice = {
        let mut rule = no_dbg(json!({"strength": "should", "paths": ["src/lib.rs"]}));
        rule["id"] = json!("rule.advice");
        rule
    };
    let repo = Repo::new(json!([second, advice, no_dbg(json!({}))]));
    let base = git(&repo.root, &["rev-parse", "HEAD"]).trim().to_string();
    let ci = ["check", "--ci", "--base", &base];
    let annotated = |repo: &Repo| {
        let output = repo.run_on(TODAY, &[&ci[..], &["--format", "annotations"]].concat());
        String::from_utf8(output.stdout).expect("utf-8")
    };
    let failed_lines = |text: &str| {
        text.lines()
            .filter(|line| line.starts_with("whetstone/policy failed: "))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };

    repo.write("src/lib.rs", "pub fn run() { let _ = 1; }\n");
    repo.commit("clean");
    let passed = repo.ok(&ci);
    assert!(passed["data"].get("failed_must").is_none());
    assert!(failed_lines(&annotated(&repo)).is_empty());

    repo.write("src/lib.rs", "pub fn run() { dbg!(1); }\n");
    repo.commit("bug");
    let failed = repo.wh(&ci);
    assert_eq!(failed["state"], "violated", "{failed:#}");
    assert_eq!(
        failed["data"]["failed_must"],
        json!(["rule.a-dbg", "rule.no-dbg"])
    );
    let text = annotated(&repo);
    assert_eq!(
        failed_lines(&text),
        [
            "whetstone/policy failed: rule.a-dbg",
            "whetstone/policy failed: rule.no-dbg"
        ]
    );
    // Only CI's check carries it.
    assert!(repo.wh(&["check"])["data"].get("failed_must").is_none());

    // The scaffolded step writes exactly those lines to the job summary.
    let template = include_str!("../assets/ci/whetstone.yml");
    assert!(template.contains("--format annotations | tee \"$RUNNER_TEMP/whetstone-policy.txt\""));
    let step = template
        .lines()
        .find(|line| {
            line.trim_start()
                .starts_with("grep '^whetstone/policy failed: '")
        })
        .expect("the step");
    let run = |report: &str| {
        repo.write("runner/whetstone-policy.txt", report);
        let _ = std::fs::remove_file(repo.root.join("summary.md"));
        let status = Command::new("bash")
            .args(["-euo", "pipefail", "-c", step])
            .env("RUNNER_TEMP", repo.root.join("runner"))
            .env("GITHUB_STEP_SUMMARY", repo.root.join("summary.md"))
            .status()
            .expect("bash");
        assert!(status.success());
        std::fs::read_to_string(repo.root.join("summary.md")).expect("summary")
    };
    assert_eq!(
        run(&text),
        "whetstone/policy failed: rule.a-dbg\nwhetstone/policy failed: rule.no-dbg\n"
    );
    assert_eq!(run("Every applicable must rule holds.\n"), "");
}

#[test]
fn what_a_rule_caught_is_null_when_the_replay_cannot_tell() {
    let repo = Repo::new(json!([{
        "id": "rule.partial", "statement": "s", "rationale": "r", "strength": "should",
        "enforcer": {"kind": "validator", "command": "whetstone/checks/partial.sh"},
        "source": {"kind": "owner"}, "paths": ["src/**"]
    }]));
    repo.script(
        "whetstone/checks/partial.sh",
        "#!/bin/sh\nif [ -f src/odd.rs ]; then exit 69; fi\nif grep -n 'dbg!' src/bug.rs; then echo 'src/bug.rs:1: left in'; exit 1; fi\nexit 0\n",
    );
    repo.write("src/bug.rs", "fn a() { dbg!(1); }\n");
    repo.commit("add a bug");
    repo.write("src/bug.rs", "fn a() {}\n");
    repo.commit("fix the bug");
    assert_eq!(repo.trajectory("rule.partial")["caught"]["count"], 1);
    // With no verdict at HEAD, nothing says whether a flag was fixed.
    repo.write("src/odd.rs", "fn b() {}\n");
    repo.commit("odd");
    assert_eq!(repo.trajectory("rule.partial")["caught"], Value::Null);
}

#[test]
fn two_different_changes_never_share_a_request_id() {
    let repo = Repo::new(json!([no_dbg(json!({}))]));
    let requests: [&[&str]; 25] = [
        &["--exclude", "a/**"],
        &["--exclude", "a/**", "--exclude-reason", "One."],
        &["--exclude", "a/**", "--exclude-reason", "Two."],
        &[
            "--exclude",
            "a/**",
            "--exclude-reason",
            "One.",
            "--exclude-until",
            "2027-01-01",
        ],
        &[
            "--exclude",
            "a/**",
            "--exclude-reason",
            "One.",
            "--exclude-until",
            "2027-01-02",
        ],
        &["--renew-exclude", "a/**", "--exclude-until", "2027-01-01"],
        &["--renew-exclude", "a/**", "--exclude-until", "2027-09-09"],
        &["--renew-exclude", "b/**", "--exclude-until", "2027-01-01"],
        &["--from-diff", "HEAD", "--append-criterion", "1"],
        &["--from-diff", "HEAD", "--append-criterion", "2"],
        &["--from-diff", "HEAD", "--append-examples"],
        &["--graduate", "rule.names=1"],
        &["--graduate", "rule.names=2"],
        &["--calibration", "one.json"],
        &["--calibration", "two.json"],
        &["--review-by", "2027-01-01"],
        &["--review-by", "2027-01-02"],
        &["--review-by", "2027-01-02", "--review-reason", "One."],
        &["--review-by", "2027-01-02", "--review-reason", "Two."],
        &[
            "--unproven-until",
            "2027-01-01",
            "--unproven-reason",
            "One.",
        ],
        &[
            "--unproven-until",
            "2027-01-02",
            "--unproven-reason",
            "One.",
        ],
        &[
            "--unproven-until",
            "2027-01-02",
            "--unproven-reason",
            "Two.",
        ],
        &["--unproven-until", "none"],
        &["--strength", "should"],
        &["--strength", "must"],
    ];
    let mut ids = requests
        .iter()
        .map(|flags| {
            let preview = [*flags, &["--preview"]].concat();
            (
                format!("{flags:?}"),
                repo.change(&preview)["request_id"].clone(),
            )
        })
        .collect::<Vec<_>>();
    let pack = repo.root.with_file_name("pack.json");
    let pack = pack.to_str().expect("path");
    for flags in [
        &["--ratchet"][..],
        &["--ratchet", "--record-id", "rule.no-dbg"],
        &["--export-pack", pack],
        &["--export-pack", pack, "--with-scripts"],
    ] {
        let response = repo.wh(&[&["change"], flags].concat());
        ids.push((format!("{flags:?}"), response["request_id"].clone()));
    }
    let mut seen = std::collections::BTreeMap::new();
    for (request, id) in ids {
        let id = id.as_str().expect("id").to_string();
        if let Some(other) = seen.insert(id, request.clone()) {
            panic!("{request} and {other} share an id");
        }
    }
}
