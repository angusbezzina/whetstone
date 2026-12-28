//! A must rule blocks only with a flag and a pass example, or with a dated
//! allowance: what `wh change` writes, what `wh check` names and fails, and
//! what each says to run next. `WH_TODAY` sets the date of each command.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};

const TODAY: &str = "2026-12-28";
const QUERY: &str = r#"((macro_invocation macro: (identifier) @name) @match (#eq? @name "dbg"))"#;

struct Repo {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("git");
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

impl Repo {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().join("project");
        std::fs::create_dir_all(root.join("src")).expect("project");
        git(&root, &["init", "--quiet", "-b", "main"]);
        git(&root, &["config", "user.name", "Owner"]);
        git(&root, &["config", "user.email", "owner@example.invalid"]);
        git(&root, &["config", "commit.gpgsign", "false"]);
        std::fs::write(root.join("src/lib.rs"), "pub fn run() {}\n").expect("source");
        let repo = Self { _temp: temp, root };
        repo.ok(&["change", "--kind", "mission", "--content", "Ship."]);
        repo.commit("base");
        repo
    }

    fn commit(&self, message: &str) {
        git(&self.root, &["add", "-A"]);
        git(&self.root, &["commit", "--quiet", "-m", message]);
    }

    fn run_on(&self, today: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(args)
            .current_dir(&self.root)
            .env("WH_TODAY", today)
            .output()
            .expect("whetstone")
    }

    fn on(&self, today: &str, args: &[&str]) -> (Option<i32>, Value) {
        let output = self.run_on(today, &[args, &["--json"]].concat());
        let value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{args:?}: {error}: {output:?}"));
        (output.status.code(), value)
    }

    fn wh(&self, args: &[&str]) -> Value {
        self.on(TODAY, args).1
    }

    fn ok(&self, args: &[&str]) -> Value {
        let response = self.wh(args);
        assert_eq!(response["state"], "success", "{args:?}: {response:#}");
        response
    }

    /// Run a command line the product printed, through a shell.
    fn shell(&self, line: &str) -> Value {
        let line = line.replacen("wh ", "\"$WH\" ", 1);
        let output = Command::new("sh")
            .args(["-c", &format!("{line} --json")])
            .current_dir(&self.root)
            .env("WH", env!("CARGO_BIN_EXE_whetstone"))
            .env("WH_TODAY", TODAY)
            .output()
            .expect("sh");
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{line}: {error}: {output:?}"))
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.root.join("whetstone/rulebook.json")).expect("rulebook")
    }

    fn book(&self) -> Value {
        serde_json::from_str(&self.text()).expect("rulebook JSON")
    }

    fn rule(&self, id: &str) -> Value {
        self.book()["rules"]
            .as_array()
            .expect("rules")
            .iter()
            .find(|rule| rule["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} is not in the rulebook"))
    }

    /// Write a rule straight into the file, as a rulebook from before the
    /// requirement holds it.
    fn hand_write(&self, id: &str, fields: Value) {
        let mut rule = json!({
            "id": id,
            "statement": format!("{id} holds."),
            "rationale": "The team relies on it.",
            "strength": "must",
            "enforcer": {"kind": "ast", "query": QUERY, "language": "rust"},
            "source": {"kind": "owner"},
        });
        for (key, value) in fields.as_object().expect("fields") {
            rule[key] = value.clone();
        }
        let mut book = self.book();
        book["rules"].as_array_mut().expect("rules").push(rule);
        std::fs::write(
            self.root.join("whetstone/rulebook.json"),
            serde_json::to_vec_pretty(&book).expect("JSON"),
        )
        .expect("write");
    }

    /// Two must rules without examples, on different paths: `rule.bare`
    /// without an allowance and `rule.allowed` with one until 2027-01-31.
    fn with_unproven() -> Self {
        let repo = Self::new();
        repo.hand_write("rule.bare", json!({"paths": ["src/*.rs"]}));
        repo.hand_write(
            "rule.allowed",
            json!({"paths": ["src/**"], "proof_allowance": {"until": "2027-01-31", "reason": "Examples follow."}}),
        );
        repo.commit("rules");
        repo
    }
}

fn dbg_rule<'a>(strength: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.no-dbg",
        "--content",
        "No dbg! is left.",
        "--rationale",
        "It's unfinished work.",
        "--strength",
        strength,
        "--ast",
        QUERY,
        "--language",
        "rust",
    ];
    args.extend_from_slice(extra);
    args
}

fn edit<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    [
        &["change", "--kind", "rule", "--record-id", "rule.no-dbg"],
        extra,
    ]
    .concat()
}

const FLAG: [&str; 2] = ["--flag-example", "fn f() { dbg!(1); }"];
const ALLOWANCE: [&str; 4] = [
    "--unproven-until",
    "2027-01-31",
    "--unproven-reason",
    "Examples follow.",
];

/// A printed command with its placeholders filled in.
fn filled(command: &str) -> String {
    command
        .replace("<code it must flag>", "fn f() { dbg!(1); }")
        .replace("<code it must pass>", "fn f() {}")
}

fn summary(response: &Value) -> &str {
    response["summary"].as_str().expect("summary")
}

fn unproven_ids(response: &Value) -> Vec<&str> {
    response["data"]["unproven_must"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| entry["id"].as_str().expect("id"))
        .collect()
}

#[test]
fn a_must_rule_without_both_examples_is_refused_with_the_command_that_writes_it() {
    let repo = Repo::new();
    let before = repo.text();
    for extra in [
        &[][..],
        &["--preview"],
        &["--allow-unvalidated"],
        &FLAG,
        &["--pass-example", "fn f() {}"],
    ] {
        let refused = repo.wh(&dbg_rule("must", extra));
        assert_eq!(refused["state"], "needs_input", "{extra:?}: {refused:#}");
        assert_eq!(refused["data"]["written"], false);
        assert_eq!(unproven_ids(&refused), ["rule.no-dbg"]);
        assert_eq!(repo.text(), before);
    }
    // The command adds only the kind that is missing, and works as printed.
    let refused = repo.wh(&dbg_rule("must", &FLAG));
    let prove = refused["data"]["unproven_must"][0]["prove"]
        .as_str()
        .expect("prove");
    assert_eq!(prove.matches("--flag-example").count(), 1, "{prove}");
    assert!(refused["blocking_questions"][0]
        .as_str()
        .expect("question")
        .contains(prove));
    let written = repo.shell(&filled(prove));
    assert_eq!(written["state"], "success", "{prove}: {written:#}");
    assert_eq!(repo.rule("rule.no-dbg")["strength"], "must");
    assert_eq!(repo.rule("rule.no-dbg").get("proof_allowance"), None);
}

#[test]
fn a_promotion_and_an_edit_are_refused_and_their_commands_add_to_the_rules_examples() {
    let repo = Repo::new();
    repo.ok(&dbg_rule("should", &FLAG));
    let promoted = repo.wh(&edit(&["--strength", "must"]));
    assert_eq!(promoted["state"], "needs_input", "{promoted:#}");
    let prove = promoted["data"]["unproven_must"][0]["prove"]
        .as_str()
        .expect("prove");
    assert!(
        prove.contains("--strength must") && !prove.contains("--add-flag-example"),
        "{prove}"
    );
    let written = repo.shell(&filled(prove));
    assert_eq!(written["state"], "success", "{prove}: {written:#}");
    assert_eq!(repo.rule("rule.no-dbg")["strength"], "must");
    assert_eq!(
        repo.rule("rule.no-dbg")["examples"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );

    // A rule already in the file is left alone until it is edited.
    let repo = Repo::with_unproven();
    repo.ok(&["change", "--kind", "mission", "--content", "Ship well."]);
    let edited = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.bare",
        "--content",
        "Reworded.",
    ]);
    assert_eq!(edited["state"], "needs_input", "{edited:#}");
    let edited = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.allowed",
        "--content",
        "Reworded.",
    ]);
    assert_eq!(
        edited["state"], "success",
        "a live allowance holds: {edited:#}"
    );
    assert_eq!(
        repo.rule("rule.allowed")["proof_allowance"]["until"],
        "2027-01-31"
    );
    let (_, late) = repo.on(
        "2027-02-01",
        &[
            "change",
            "--kind",
            "rule",
            "--record-id",
            "rule.allowed",
            "--content",
            "Again.",
        ],
    );
    assert_eq!(late["state"], "needs_input", "{late:#}");
    assert_eq!(late["data"]["unproven_must"][0]["expired"], true);
}

#[test]
fn a_command_rule_is_told_to_take_fixtures() {
    let repo = Repo::new();
    let refused = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.git",
        "--content",
        "Git answers.",
        "--rationale",
        "It must.",
        "--strength",
        "must",
        "--test",
        "git --version",
    ]);
    assert_eq!(refused["state"], "needs_input", "{refused:#}");
    let prove = refused["data"]["unproven_must"][0]["prove"]
        .as_str()
        .expect("prove");
    assert!(
        prove.contains("--test 'git --version'")
            && prove.contains("--flag-fixture ")
            && prove.contains("--pass-fixture "),
        "{prove}"
    );
}

#[test]
fn an_allowance_writes_the_rule_and_goes_with_proof_or_with_must() {
    let repo = Repo::new();
    let written = repo.ok(&dbg_rule("must", &ALLOWANCE));
    assert_eq!(written["data"]["written"], true);
    let held = json!({"until": "2027-01-31", "reason": "Examples follow."});
    assert_eq!(repo.rule("rule.no-dbg")["proof_allowance"], held);

    let explained = repo.ok(&["explain", "rule.no-dbg"]);
    assert_eq!(explained["data"]["rule"]["proof_allowance"], held);
    let line = "May block unproven until 2027-01-31: Examples follow.";
    assert!(explained["data"]["text"]
        .as_str()
        .expect("text")
        .contains(line));
    let brief = repo.run_on(
        TODAY,
        &["explain", "--for", "src/lib.rs", "--format", "markdown"],
    );
    assert!(
        String::from_utf8_lossy(&brief.stdout).contains(line),
        "{brief:?}"
    );

    // It is renewed by name, and cleared by the word none.
    repo.ok(&edit(&[
        "--unproven-until",
        "2027-03-01",
        "--unproven-reason",
        "Later.",
    ]));
    assert_eq!(
        repo.rule("rule.no-dbg")["proof_allowance"]["until"],
        "2027-03-01"
    );
    repo.ok(&edit(&["--unproven-until", "none"]));
    assert_eq!(repo.rule("rule.no-dbg").get("proof_allowance"), None);

    repo.ok(&edit(&ALLOWANCE));
    repo.ok(&edit(&["--strength", "should"]));
    assert_eq!(repo.rule("rule.no-dbg").get("proof_allowance"), None);

    repo.ok(&edit(&[&["--strength", "must"], &ALLOWANCE[..]].concat()));
    repo.ok(&edit(&[
        "--add-flag-example",
        "fn f() { dbg!(1); }",
        "--add-pass-example",
        "fn f() {}",
    ]));
    assert_eq!(repo.rule("rule.no-dbg").get("proof_allowance"), None);
}

#[test]
fn an_allowance_that_cannot_hold_is_refused() {
    let repo = Repo::new();
    let before = repo.text();
    for until in [TODAY, "2026-12-27"] {
        let refused = repo.wh(&dbg_rule(
            "must",
            &["--unproven-until", until, "--unproven-reason", "Late."],
        ));
        assert_eq!(refused["state"], "needs_input", "{refused:#}");
        assert!(
            refused.to_string().contains("is not in the future"),
            "{refused:#}"
        );
    }
    // Neither flag without the other, and only a date or none.
    for extra in [
        &["--unproven-until", "2027-01-31"][..],
        &["--unproven-reason", "Why."],
        &[
            "--unproven-until",
            "2027-02-30",
            "--unproven-reason",
            "Why.",
        ],
        &["--unproven-until", "none", "--unproven-reason", "Why."],
    ] {
        let output = repo.run_on(TODAY, &dbg_rule("must", extra));
        assert_eq!(output.status.code(), Some(2), "{extra:?}: {output:?}");
    }
    let long = "x".repeat(201);
    for reason in [long.as_str(), "two\nlines", " "] {
        let refused = repo.wh(&dbg_rule(
            "must",
            &[
                "--unproven-until",
                "2027-01-31",
                "--unproven-reason",
                reason,
            ],
        ));
        assert_ne!(refused["state"], "success", "{reason:?}: {refused:#}");
    }
    // Only a must rule that lacks proof takes one.
    let should = repo.wh(&dbg_rule("should", &ALLOWANCE));
    assert_eq!(should["state"], "needs_input", "{should:#}");
    let proven = repo.wh(&dbg_rule(
        "must",
        &[&FLAG[..], &["--pass-example", "fn f() {}"], &ALLOWANCE].concat(),
    ));
    assert_eq!(proven["state"], "needs_input", "{proven:#}");
    assert_eq!(repo.text(), before);
}

#[test]
fn a_tolerate_rule_that_reaches_zero_without_proof_is_must_with_a_dated_allowance() {
    let allowance = json!({
        "until": "2027-01-27",
        "reason": "reached zero breaks; add a flag and a pass example",
    });
    let repo = Repo::new();
    repo.hand_write(
        "rule.no-dbg",
        json!({"strength": "tolerate", "tolerated": 1}),
    );
    repo.commit("rules");
    repo.ok(&edit(&["--tolerate", "0"]));
    let rule = repo.rule("rule.no-dbg");
    assert_eq!(rule["strength"], "must", "{rule}");
    assert_eq!(rule.get("tolerated"), None);
    assert_eq!(rule["proof_allowance"], allowance);
    repo.ok(&["change", "--withdraw"]);

    // Promoting it by strength is not reaching zero: that needs the proof.
    let refused = repo.wh(&edit(&["--strength", "must"]));
    assert_eq!(refused["state"], "needs_input", "{refused:#}");
    assert_eq!(unproven_ids(&refused), ["rule.no-dbg"]);

    // A count edited to zero by hand is accepted the same way.
    let by_hand = repo.text().replace("\"tolerated\": 1", "\"tolerated\": 0");
    std::fs::write(repo.root.join("whetstone/rulebook.json"), &by_hand).expect("write");
    let preview = repo.wh(&["change", "--accept", "--preview"]);
    assert_eq!(preview["state"], "needs_decision", "{preview:#}");
    assert_eq!(repo.text(), by_hand);
    let accepted = repo.ok(&["change", "--accept"]);
    assert!(summary(&accepted).contains("2027-01-27"), "{accepted:#}");
    let rule = repo.rule("rule.no-dbg");
    assert_eq!(rule["strength"], "must", "{rule}");
    assert_eq!(rule["proof_allowance"], allowance);
}

#[test]
fn a_new_rule_at_zero_is_a_must_rule_that_needs_proof() {
    let repo = Repo::new();
    let before = repo.text();
    let refused = repo.wh(&dbg_rule("tolerate", &["--tolerate", "0"]));
    assert_eq!(refused["state"], "needs_input", "{refused:#}");
    assert_eq!(unproven_ids(&refused), ["rule.no-dbg"]);
    assert_eq!(repo.text(), before);

    repo.hand_write(
        "rule.no-dbg",
        json!({"strength": "tolerate", "tolerated": 0}),
    );
    let by_hand = repo.text();
    let refused = repo.wh(&["change", "--accept"]);
    assert_eq!(refused["state"], "needs_input", "{refused:#}");
    assert_eq!(unproven_ids(&refused), ["rule.no-dbg"]);
    assert_eq!(repo.text(), by_hand);
}

#[test]
fn one_command_gives_every_unproven_must_rule_an_allowance() {
    let repo = Repo::with_unproven();
    repo.hand_write(
        "rule.soft",
        json!({"strength": "should", "paths": ["lib/**"]}),
    );
    let before = repo.text();
    let args = [
        &["change"],
        &[
            "--unproven-until",
            "2027-06-30",
            "--unproven-reason",
            "Adopting.",
        ][..],
    ]
    .concat();
    let preview = repo.wh(&[&args[..], &["--preview"]].concat());
    assert_eq!(preview["state"], "needs_decision", "{preview:#}");
    assert_eq!(preview["data"]["adopted"], json!(["rule.bare"]));
    assert_eq!(repo.text(), before);

    let adopted = repo.ok(&args);
    assert_eq!(adopted["data"]["adopted"], json!(["rule.bare"]));
    assert_eq!(
        repo.rule("rule.bare")["proof_allowance"],
        json!({"until": "2027-06-30", "reason": "Adopting."})
    );
    assert_eq!(
        repo.rule("rule.allowed")["proof_allowance"]["until"],
        "2027-01-31",
        "a rule keeps the allowance it has"
    );
    assert_eq!(repo.rule("rule.soft").get("proof_allowance"), None);

    // Again there is nothing to give, and an allowance that ended is named.
    let written = repo.text();
    let (_, again) = repo.on("2027-02-01", &args);
    assert_eq!(again["state"], "success", "{again:#}");
    assert_eq!(again["data"]["adopted"], json!([]));
    assert!(summary(&again).contains("rule.allowed"), "{again:#}");
    assert_eq!(repo.text(), written);
    let cleared = repo.wh(&["change", "--unproven-until", "none"]);
    assert_eq!(cleared["state"], "needs_input", "{cleared:#}");
}

#[test]
fn a_check_names_unproven_rules_and_only_ci_and_fixtures_fail_on_them() {
    let repo = Repo::with_unproven();
    std::fs::write(repo.root.join("src/lib.rs"), "pub fn go() {}\n").expect("edit");
    git(&repo.root, &["add", "-A"]);
    for args in [
        &["check"][..],
        &["check", "--staged"],
        &["check", "--changed"],
    ] {
        let (code, response) = repo.on(TODAY, args);
        assert_eq!(code, Some(0), "{args:?}: {response:#}");
        assert_eq!(
            response["data"]["unproven_must"],
            json!([
                {
                    "id": "rule.allowed",
                    "allowance": {"until": "2027-01-31", "reason": "Examples follow."},
                    "expired": false,
                    "prove": "wh change --kind rule --record-id rule.allowed --add-flag-example '<code it must flag>' --add-pass-example '<code it must pass>'",
                },
                {
                    "id": "rule.bare",
                    "allowance": null,
                    "expired": false,
                    "prove": "wh change --kind rule --record-id rule.bare --add-flag-example '<code it must flag>' --add-pass-example '<code it must pass>'",
                },
            ]),
            "{args:?}"
        );
        assert_eq!(
            summary(&response).matches("\nUnproven: 2 must rules block with no flag and pass example (rule.allowed until 2027-01-31, rule.bare). Prove one: wh change ").count(),
            1,
            "{response:#}"
        );
    }
    repo.commit("edit");

    for args in [&["check", "--ci"][..], &["check", "--fixtures"]] {
        let (code, response) = repo.on(TODAY, args);
        assert_eq!(code, Some(1), "{args:?}: {response:#}");
        assert_eq!(response["state"], "violated");
        let said = summary(&response);
        assert!(!said.contains("holds every"), "{said}");
        assert!(said.contains("rule.bare fails the check"), "{said}");
        assert!(!said.contains("rule.allowed fails the check"), "{said}");
        assert!(
            said.contains("--record-id rule.bare --add-flag-example")
                && said
                    .contains("wh change --unproven-until <YYYY-MM-DD> --unproven-reason '<why>'"),
            "{said}"
        );
        // A filter narrows what is judged.
        let (code, response) = repo.on(TODAY, &[args, &["--exclude-rule", "rule.bare"]].concat());
        assert_eq!(code, Some(0), "{args:?}: {response:#}");
        assert_eq!(unproven_ids(&response), ["rule.allowed"]);
    }

    // An allowance holds through its last day.
    let ci = ["check", "--ci", "--rule", "rule.allowed"];
    assert_eq!(repo.on("2027-01-31", &ci).0, Some(0));
    let (code, ended) = repo.on("2027-02-01", &ci);
    assert_eq!(code, Some(1), "{ended:#}");
    assert_eq!(ended["data"]["unproven_must"][0]["expired"], true);
    assert!(summary(&ended).contains("its allowance ended 2027-01-31"));
    assert!(!summary(&ended).contains("--unproven-until"));

    // Neither a scan, a dry run nor a replay speaks of proof.
    for args in [
        &["check", "--scan"][..],
        &["check", "--ci", "--dry-run"],
        &["check", "--history", "1"],
    ] {
        let (_, response) = repo.on(TODAY, args);
        assert_eq!(response["data"].get("unproven_must"), None, "{args:?}");
        assert!(!summary(&response).contains("Unproven"), "{args:?}");
    }
}

#[test]
fn a_rulebook_whose_must_rules_are_proven_says_nothing_of_it() {
    let repo = Repo::new();
    repo.ok(&dbg_rule(
        "must",
        &[&FLAG[..], &["--pass-example", "fn f() {}"]].concat(),
    ));
    repo.commit("rules");
    assert!(!repo.text().contains("proof_allowance"));
    for args in [&["check"][..], &["check", "--ci"], &["check", "--fixtures"]] {
        let (code, response) = repo.on(TODAY, args);
        assert_eq!(code, Some(0), "{response:#}");
        assert_eq!(response["data"].get("unproven_must"), None);
        assert!(!summary(&response).contains("Unproven"));
    }
}

#[test]
fn the_fixtures_check_fails_on_a_must_rule_whose_examples_cannot_run() {
    let repo = Repo::new();
    repo.hand_write(
        "rule.prose",
        json!({"enforcer": {"kind": "test", "command": "true"}, "examples": [
            {"input": "Words.", "expected": "flag", "reason": "No fixture."},
            {"input": "Words.", "expected": "pass", "reason": "No fixture."},
        ]}),
    );
    repo.commit("rules");
    let (code, response) = repo.on(TODAY, &["check", "--fixtures"]);
    assert_eq!(code, Some(1), "{response:#}");
    assert_eq!(response["data"]["gates"][0]["proof"], "no_evidence");
    assert_eq!(response["data"].get("unproven_must"), None);
}

#[test]
fn a_date_that_is_not_one_is_reported_not_ignored() {
    let repo = Repo::with_unproven();
    for args in [&["check"][..], &["check", "--ci"], &["change", "--accept"]] {
        let (code, response) = repo.on("soon", args);
        assert_eq!(code, Some(3), "{args:?}: {response:#}");
        assert!(summary(&response).contains("WH_TODAY"), "{response:#}");
    }
}

#[test]
fn the_hooks_name_an_unproven_rule_and_let_the_commit_through() {
    let repo = Repo::with_unproven();
    std::fs::write(repo.root.join("src/lib.rs"), "pub fn go() {}\n").expect("edit");
    git(&repo.root, &["add", "-A"]);
    let output = repo.run_on(TODAY, &["check", "--hook", "pre-commit"]);
    let said = String::from_utf8_lossy(&output.stderr).to_string();
    assert_eq!(output.status.code(), Some(0), "{said}");
    assert!(said.contains("Unproven: 2 must rules block"), "{said}");
}

#[test]
fn a_batch_leaves_out_the_must_rules_it_cannot_prove_and_says_so() {
    // Prose: the command it gives drafts the rule.
    let repo = Repo::new();
    std::fs::write(
        repo.root.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\n",
    )
    .expect("manifest");
    repo.commit("manifest");
    let compiled = repo.wh(&["change", "--from-text", "Never leave a `dbg!` in the code."]);
    assert_eq!(compiled["state"], "needs_input", "{compiled:#}");
    assert_eq!(compiled["data"]["drafts"], json!([]));
    let left = &compiled["data"]["lacks_proof"][0];
    assert!(
        summary(&compiled).contains("1 left out because"),
        "{compiled:#}"
    );
    let next = left["next"].as_str().expect("next");
    let written = repo.shell(&filled(next));
    assert_eq!(written["state"], "success", "{next}: {written:#}");
    let id = left["record_id"].as_str().expect("id").to_string();
    assert_eq!(repo.rule(&id)["strength"], "must");

    // A pack: an allowance stays with the repository that gave it.
    let source = Repo::with_unproven();
    let pack = source.root.with_file_name("pack.json");
    let pack = pack.to_str().expect("path");
    source.ok(&["change", "--export-pack", pack]);
    assert!(!std::fs::read_to_string(pack)
        .expect("pack")
        .contains("proof_allowance"));
    let target = Repo::new();
    for extra in [&["--preview"][..], &[]] {
        let review = target.wh(&[&["change", "--import-pack", pack], extra].concat());
        assert_eq!(review["data"]["drafts"], json!([]), "{review:#}");
        assert_eq!(
            review["data"]["lacks_proof"].as_array().map(Vec::len),
            Some(2),
            "{review:#}"
        );
    }
    let args = [
        &["change", "--import-pack", pack, "--only", "rule.bare"],
        &ALLOWANCE[..],
    ]
    .concat();
    target.ok(&args);
    assert_eq!(
        target.rule("rule.bare")["proof_allowance"]["reason"],
        "Examples follow."
    );
}
