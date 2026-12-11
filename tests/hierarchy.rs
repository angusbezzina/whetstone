//! The rulebook's hierarchy end to end: a purpose (and `mission`, its old
//! name), campaigns, categorised principles that yield to each other, rules
//! of strength must, should or tolerate, rubric rules a host judges, and
//! `wh explain --for <paths>`, the brief for files in hand.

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
    fn new(book: &Value, main: &str) -> Self {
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
        repo.write_book(book);
        repo.write_main(main);
        fs::write(repo.root.join("README.md"), "# Project\n").expect("readme");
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

    fn write_main(&self, body: &str) {
        fs::write(self.root.join("src/main.rs"), body).expect("source");
    }

    fn wh(&self, args: &[&str]) -> Value {
        let mut args = args.to_vec();
        args.insert(args.len().min(1), "--json");
        let output = Command::new(env!("CARGO_BIN_EXE_whetstone"))
            .args(&args)
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("run whetstone");
        serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!(
                "expected JSON ({error})\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        })
    }

    fn rulebook(&self) -> Value {
        serde_json::from_slice(&fs::read(self.root.join(RULEBOOK)).expect("read")).expect("JSON")
    }
}

fn dbg_lines(count: usize) -> String {
    let body = (1..=count)
        .map(|index| format!("    dbg!({index});\n"))
        .collect::<String>();
    format!("fn main() {{\n{body}}}\n")
}

fn tolerate_rule(tolerated: u32) -> Value {
    json!({
        "id": "rule.no-dbg",
        "statement": "No dbg! is left in the source.",
        "rationale": "Debug output is unfinished work.",
        "strength": "tolerate",
        "tolerated": tolerated,
        "enforcer": {"kind": "ast", "query": DBG_QUERY, "language": "rust"},
        "examples": [
            {"input": "fn f() { dbg!(1); }", "expected": "flag", "reason": "a dbg!", "path": "src/a.rs"},
            {"input": "fn f() {}", "expected": "pass", "reason": "none", "path": "src/a.rs"}
        ],
        "source": {"kind": "principle", "reference": "principle.finish"},
        "paths": ["src/**"]
    })
}

fn criterion(question: &str) -> Value {
    json!({"question": question, "examples": [
        {"input": "yes case", "expected": "pass", "reason": "The answer is yes."},
        {"input": "no case", "expected": "flag", "reason": "The answer is no."}
    ]})
}

fn rubric_rule() -> Value {
    json!({
        "id": "rule.small-functions",
        "statement": "A function reads in one screen.",
        "rationale": "Readers hold one screen at a time.",
        "strength": "should",
        "enforcer": {"kind": "rubric", "scope": "the diff", "criteria": [
            criterion("Is each new function under 40 lines?"),
            criterion("Does each function do one thing?"),
            criterion("Does each name say what the function does?")
        ]},
        "source": {"kind": "principle", "reference": "principle.finish"},
        "paths": ["src/**"]
    })
}

/// A rulebook holding `rules`; the campaign measures `rule.no-dbg` only
/// when the rulebook holds it.
fn book(rules: Vec<Value>) -> Value {
    let measured = rules.iter().any(|rule| rule["id"] == "rule.no-dbg");
    let mut book = json!({
        "schema": "whetstone.rulebook.v1",
        "purpose": {"statement": "Ship finished code."},
        "campaigns": [
            {"id": "campaign.no-debug", "statement": "No debug output in the tree.", "why": "It is noise.",
             "measures": [{"rule": "rule.no-dbg", "target": 0}]},
            {"id": "campaign.docs", "statement": "Every module documented.", "why": "Readers.", "status": "retired"}
        ],
        "categories": [{"id": "quality", "owner": "@team-quality"}],
        "principles": [
            {"id": "principle.finish", "statement": "Finish the work.", "source": {"kind": "custom"},
             "category": "quality", "campaign": "campaign.no-debug",
             "yields_to": [{"principle": "principle.ship", "reason": "A release outranks polish."}]},
            {"id": "principle.ship", "statement": "Ship.", "source": {"kind": "custom"}}
        ],
        "rules": rules
    });
    if !measured {
        book["campaigns"][0]
            .as_object_mut()
            .expect("campaign")
            .remove("measures");
    }
    book
}

fn gate<'a>(response: &'a Value, id: &str) -> &'a Value {
    response["data"]["gates"]
        .as_array()
        .expect("gates")
        .iter()
        .find(|gate| gate["id"] == id)
        .unwrap_or_else(|| panic!("no gate {id} in {response}"))
}

#[test]
fn a_tolerate_rule_fails_only_when_its_count_rises() {
    let repo = Repo::new(&book(vec![tolerate_rule(2)]), &dbg_lines(2));

    let unchanged = repo.wh(&["check"]);
    assert_eq!(unchanged["state"], "success", "{unchanged}");
    assert_eq!(gate(&unchanged, "rule.no-dbg")["state"], "pass");

    repo.write_main(&dbg_lines(3));
    let risen = repo.wh(&["check"]);
    assert_eq!(risen["state"], "violated", "{risen}");
    let failed = gate(&risen, "rule.no-dbg");
    assert_eq!(failed["state"], "fail");
    assert_eq!(failed["count"], 3);
    assert_eq!(failed["tolerated"], 2);

    repo.write_main(&dbg_lines(1));
    let fallen = repo.wh(&["check"]);
    assert_eq!(fallen["state"], "success", "{fallen}");
    assert!(
        fallen["summary"]
            .as_str()
            .is_some_and(|summary| summary.contains("--tolerate 1")),
        "a fall suggests the lower count: {fallen}"
    );
}

#[test]
fn pre_commit_leaves_a_tolerate_rule_to_pre_push_and_ci() {
    let repo = Repo::new(&book(vec![tolerate_rule(2)]), &dbg_lines(2));
    repo.write_main(&dbg_lines(5));
    repo.git(&["add", "-A"]);
    let staged = repo.wh(&["check", "--staged"]);
    assert_eq!(staged["state"], "success", "{staged}");
    assert!(
        staged["summary"]
            .as_str()
            .is_some_and(|summary| summary.contains("rule.no-dbg")),
        "the summary names the rule it leaves: {staged}"
    );
    assert_eq!(repo.wh(&["check"])["state"], "violated");
}

#[test]
fn a_tolerate_rule_sweeps_to_one_finding_that_carries_the_hierarchy() {
    let repo = Repo::new(&book(vec![tolerate_rule(3)]), &dbg_lines(2));
    let sweep = repo.wh(&["check", "--sweep"]);
    let findings: Value =
        serde_json::from_str(sweep["data"]["findings_json"].as_str().expect("findings"))
            .expect("array");
    let findings = findings.as_array().expect("array");
    assert_eq!(findings.len(), 1, "{findings:?}");
    let finding = &findings[0];
    assert_eq!(finding["responsibility"], "rule.no-dbg");
    assert_eq!(finding["count"], 2);
    assert_eq!(finding["tolerated"], 3);
    assert_eq!(finding["campaign"], "campaign.no-debug");
    assert_eq!(finding["category"], "quality");
    assert_eq!(finding["owner"], "@team-quality");
    assert_eq!(finding["sites"].as_array().expect("sites").len(), 2);

    let explained = repo.wh(&[
        "explain",
        finding["fingerprint"].as_str().expect("fingerprint"),
    ]);
    assert_eq!(explained["state"], "success", "{explained}");
}

#[test]
fn a_tolerate_rule_is_proven_by_its_examples() {
    let repo = Repo::new(&book(vec![tolerate_rule(2)]), &dbg_lines(2));
    let fixtures = repo.wh(&["check", "--fixtures"]);
    assert_eq!(fixtures["state"], "success", "{fixtures}");
    assert_eq!(gate(&fixtures, "rule.no-dbg")["proof"], "proven");
}

#[test]
fn a_tolerated_count_only_falls_and_at_zero_the_rule_is_must() {
    let repo = Repo::new(&book(vec![tolerate_rule(2)]), &dbg_lines(0));
    let raised = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.no-dbg",
        "--tolerate",
        "5",
    ]);
    assert_ne!(raised["state"], "success", "{raised}");
    assert_eq!(
        repo.rulebook()["rules"][0]["tolerated"],
        2,
        "nothing written"
    );

    let lowered = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.no-dbg",
        "--tolerate",
        "0",
    ]);
    assert_eq!(lowered["state"], "success", "{lowered}");
    let rule = &repo.rulebook()["rules"][0];
    assert_eq!(rule["strength"], "must", "{rule}");
    assert!(rule.get("tolerated").is_none(), "{rule}");
}

#[test]
fn a_rubric_is_handed_to_the_host_and_never_changes_the_verdict() {
    // The verdict is the one the rulebook gives without the rubric.
    let repo = Repo::new(&book(vec![tolerate_rule(1)]), &dbg_lines(2));
    let without = repo.wh(&["check"]);
    assert_eq!(without["state"], "violated", "{without}");
    repo.write_book(&book(vec![tolerate_rule(1), rubric_rule()]));
    assert_eq!(repo.wh(&["check"])["state"], "violated");
    repo.write_main(&dbg_lines(0));
    let check = repo.wh(&["check"]);
    assert_eq!(check["state"], "success", "{check}");
    let judgement = check["data"]["judgement"].as_array().expect("judgement");
    assert_eq!(judgement.len(), 1);
    assert_eq!(judgement[0]["id"], "rule.small-functions");
    assert_eq!(judgement[0]["state"], "needs_judgement");
    assert_eq!(
        judgement[0]["criteria"].as_array().expect("criteria").len(),
        3
    );
    assert_eq!(judgement[0]["campaign"], "campaign.no-debug");
    assert!(
        check["data"]["gates"].as_array().is_none_or(|gates| gates
            .iter()
            .all(|gate| gate["id"] != "rule.small-functions")),
        "a rubric never runs as a gate: {check}"
    );

    let fixtures = repo.wh(&["check", "--fixtures"]);
    assert_eq!(
        gate(&fixtures, "rule.small-functions")["proof"],
        "judged_by_host",
        "{fixtures}"
    );
    assert_ne!(fixtures["state"], "violated", "{fixtures}");
}

#[test]
fn a_rubric_is_should_and_each_criterion_has_a_pass_and_a_flag() {
    let mut must = rubric_rule();
    must["strength"] = json!("must");
    let repo = Repo::new(&book(vec![tolerate_rule(2)]), "fn main() {}\n");
    repo.write_book(&book(vec![must]));
    assert_eq!(repo.wh(&["check"])["state"], "unknown");

    let mut bare = rubric_rule();
    bare["enforcer"]["criteria"][0]["examples"] = json!([]);
    repo.write_book(&book(vec![bare]));
    assert_eq!(repo.wh(&["check"])["state"], "unknown");

    let mut two = rubric_rule();
    two["enforcer"]["criteria"]
        .as_array_mut()
        .expect("criteria")
        .truncate(2);
    repo.write_book(&book(vec![two]));
    assert_eq!(repo.wh(&["check"])["state"], "unknown");
}

#[test]
fn a_campaign_lists_what_serves_it_and_its_measured_count() {
    let repo = Repo::new(&book(vec![tolerate_rule(2), rubric_rule()]), &dbg_lines(2));
    let explained = repo.wh(&["explain", "campaign.no-debug"]);
    assert_eq!(explained["state"], "success", "{explained}");
    assert_eq!(explained["data"]["resolved"]["kind"], "campaign");
    assert_eq!(explained["data"]["principles"][0]["id"], "principle.finish");
    assert_eq!(
        explained["data"]["rules"].as_array().expect("rules").len(),
        2
    );
    assert_eq!(
        explained["data"]["measures"][0],
        json!({"rule": "rule.no-dbg", "target": 0, "count": 2, "met": false})
    );

    let retired = repo.wh(&["explain", "campaign.docs"]);
    assert_eq!(
        retired["data"]["campaign"]["status"], "retired",
        "{retired}"
    );
    assert_eq!(
        retired["data"]["idle"], false,
        "a retired campaign is never idle"
    );

    let current = &repo.wh(&[])["data"]["current"];
    assert_eq!(current["campaigns"].as_array().expect("campaigns").len(), 2);
    assert_eq!(current["purpose"]["statement"], "Ship finished code.");
    assert_eq!(current["mission"], current["purpose"]);
    assert_eq!(current["principles"][0]["owner"], "@team-quality");
}

#[test]
fn a_principle_names_its_category_owner_and_what_it_yields_to() {
    let repo = Repo::new(&book(vec![tolerate_rule(2)]), &dbg_lines(0));
    let explained = repo.wh(&["explain", "principle.finish"]);
    assert_eq!(
        explained["data"]["category"]["id"], "quality",
        "{explained}"
    );
    assert_eq!(explained["data"]["owner"], "@team-quality");
    assert_eq!(
        explained["data"]["yields_to"][0]["principle"],
        "principle.ship"
    );
    let shipped = repo.wh(&["explain", "principle.ship"]);
    assert_eq!(shipped["data"]["yielded_by"], json!(["principle.finish"]));

    let rule = repo.wh(&["explain", "rule.no-dbg"]);
    let chain = &rule["data"]["chain"];
    assert_eq!(chain["category"]["owner"], "@team-quality", "{rule}");
    assert_eq!(chain["campaign"]["id"], "campaign.no-debug");
    assert_eq!(chain["purpose"]["statement"], "Ship finished code.");
}

#[test]
fn principles_that_yield_to_each_other_are_refused_naming_both() {
    let mut cyclic = book(vec![tolerate_rule(2)]);
    cyclic["principles"][1]["yields_to"] =
        json!([{"principle": "principle.finish", "reason": "Polish first."}]);
    let repo = Repo::new(&book(vec![tolerate_rule(2)]), &dbg_lines(0));
    repo.write_book(&cyclic);
    let refused = repo.wh(&["check"]);
    assert_eq!(refused["state"], "unknown", "{refused}");
    let summary = refused["summary"].as_str().expect("summary");
    assert!(
        summary.contains("principle.finish") && summary.contains("principle.ship"),
        "{summary}"
    );
}

#[test]
fn a_rulebook_that_says_mission_reads_as_its_purpose() {
    let mut old = book(vec![tolerate_rule(2)]);
    let purpose = old
        .as_object_mut()
        .expect("object")
        .remove("purpose")
        .expect("purpose");
    old["mission"] = purpose;
    let repo = Repo::new(&old, &dbg_lines(2));
    for target in ["purpose", "mission"] {
        let explained = repo.wh(&["explain", target]);
        assert_eq!(explained["state"], "success", "{explained}");
        assert_eq!(
            explained["data"]["purpose"]["statement"],
            "Ship finished code."
        );
    }
    assert_eq!(repo.wh(&["check"])["state"], "success");
}

#[test]
fn explain_for_names_the_rules_a_check_of_the_same_paths_selects() {
    let mut scoped = tolerate_rule(2);
    scoped["id"] = json!("rule.docs-only");
    scoped["paths"] = json!(["docs/**"]);
    let repo = Repo::new(
        &book(vec![tolerate_rule(2), rubric_rule(), scoped]),
        &dbg_lines(0),
    );
    repo.write_main("fn main() {\n    run();\n}\n");
    repo.git(&["add", "-A"]);

    let brief = repo.wh(&["explain", "--for", "src/main.rs", "README.md"]);
    assert_eq!(brief["state"], "success", "{brief}");
    let ids = brief["data"]["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .map(|rule| rule["id"].as_str().expect("id").to_string())
        .collect::<Vec<_>>();
    assert_eq!(ids, ["rule.no-dbg", "rule.small-functions"]);
    assert_eq!(brief["data"]["unread"], json!(["README.md"]));
    let rubric = &brief["data"]["rules"][1];
    assert_eq!(rubric["validation"], "soft");
    assert_eq!(rubric["proof"], "judged_by_host");
    assert_eq!(
        rubric["rubric"]["criteria"]
            .as_array()
            .expect("criteria")
            .len(),
        3
    );
    assert_eq!(brief["data"]["rules"][0]["strength"], "tolerate");
    assert_eq!(brief["data"]["rules"][0]["tolerated"], 2);

    let check = repo.wh(&["check", "--staged"]);
    assert_eq!(
        check["data"]["selection"]["in_scope"],
        json!(["rule.no-dbg", "rule.small-functions"]),
        "{check}"
    );
}

/// `wh change` as a person: only a person may widen what agents may do.
fn person_sets_agents_may(repo: &Repo, id: &str, class: &str) -> Value {
    use whetstone::service::{ChangeKind, ChangeRequest, CommandService, ServiceRequest};
    let request = ChangeRequest {
        project_dir: repo.root.clone(),
        kind: Some(ChangeKind::Rule),
        record_id: Some(id.into()),
        rule: Some(Box::new(
            serde_json::from_value(json!({ "agents_may": class })).expect("fields"),
        )),
        actor: whetstone::domain::ActorKind::Person,
        ..ChangeRequest::default()
    };
    serde_json::to_value(CommandService.execute(ServiceRequest::Change(request))).expect("envelope")
}

fn should_dbg_rule() -> Value {
    let mut rule = tolerate_rule(1);
    rule["strength"] = json!("should");
    rule.as_object_mut().expect("rule").remove("tolerated");
    rule
}

#[test]
fn a_proven_rule_may_take_the_merge_class_and_its_findings_carry_it() {
    let repo = Repo::new(&book(vec![should_dbg_rule()]), &dbg_lines(1));
    let widened = person_sets_agents_may(&repo, "rule.no-dbg", "merge");
    assert_eq!(widened["state"], "success", "{widened}");
    assert_eq!(
        repo.rulebook()["rules"][0]["when_flagged"]["agents_may"],
        "merge"
    );

    let sweep = repo.wh(&["check", "--sweep"]);
    let findings: Value =
        serde_json::from_str(sweep["data"]["findings_json"].as_str().expect("findings"))
            .expect("array");
    assert_eq!(findings[0]["class"], "merge", "{findings}");

    // An agent may keep or narrow the class, never widen to it.
    let mut narrow = repo.rulebook();
    narrow["rules"][0]["when_flagged"]["agents_may"] = json!("discuss");
    repo.write_book(&narrow);
    let agent = repo.wh(&[
        "change",
        "--kind",
        "rule",
        "--record-id",
        "rule.no-dbg",
        "--agents-may",
        "merge",
    ]);
    assert_eq!(agent["state"], "needs_input", "{agent}");
}

#[test]
fn an_unproven_rule_cannot_take_the_merge_class() {
    let mut bare = should_dbg_rule();
    bare["examples"] = json!([]);
    let repo = Repo::new(&book(vec![bare]), &dbg_lines(1));
    let refused = person_sets_agents_may(&repo, "rule.no-dbg", "merge");
    assert_eq!(refused["state"], "needs_input", "{refused}");
    assert!(
        refused["summary"]
            .as_str()
            .is_some_and(|summary| summary.contains("merge")),
        "{refused}"
    );
    assert!(repo.rulebook()["rules"][0].get("agents_may").is_none());
}

#[test]
fn a_rubric_rule_cannot_take_the_merge_class() {
    let mut rubric = rubric_rule();
    rubric["agents_may"] = json!("merge");
    let repo = Repo::new(&book(vec![tolerate_rule(2)]), "fn main() {}\n");
    repo.write_book(&book(vec![rubric]));
    let refused = repo.wh(&["check"]);
    assert_eq!(refused["state"], "unknown", "{refused}");
    assert!(
        refused["summary"]
            .as_str()
            .is_some_and(|summary| summary.contains("merge")),
        "{refused}"
    );
}

#[test]
fn a_merge_rule_whose_proof_lapsed_sweeps_as_draft_pr() {
    let mut lapsed = should_dbg_rule();
    lapsed["agents_may"] = json!("merge");
    // The flag example no longer flags: the rule's proof is failing.
    lapsed["examples"][0]["input"] = json!("fn f() {}");
    let repo = Repo::new(&book(vec![lapsed]), &dbg_lines(1));
    let sweep = repo.wh(&["check", "--sweep"]);
    let findings: Value =
        serde_json::from_str(sweep["data"]["findings_json"].as_str().expect("findings"))
            .expect("array");
    assert_eq!(findings[0]["class"], "draft_pr", "{findings}");
}

#[test]
fn a_campaign_only_measured_is_not_idle_and_one_with_nothing_is() {
    let mut measured = book(vec![tolerate_rule(2)]);
    measured["principles"][0]
        .as_object_mut()
        .expect("principle")
        .remove("campaign");
    measured["rules"][0]
        .as_object_mut()
        .expect("rule")
        .remove("campaign");
    let repo = Repo::new(&measured, &dbg_lines(2));
    let explained = repo.wh(&["explain", "campaign.no-debug"]);
    assert_eq!(explained["data"]["idle"], false, "{explained}");

    measured["campaigns"][0]
        .as_object_mut()
        .expect("campaign")
        .remove("measures");
    let repo = Repo::new(&measured, &dbg_lines(2));
    let explained = repo.wh(&["explain", "campaign.no-debug"]);
    assert_eq!(explained["data"]["idle"], true, "{explained}");
}

#[test]
fn category_owner_flag_is_repeatable_replaces_clears_and_refuses_bad_input() {
    let repo = Repo::new(&book(vec![tolerate_rule(2)]), &dbg_lines(0));

    // Setting two owners writes "owners": ["@a", "@b"].
    let two = repo.wh(&[
        "change",
        "--kind",
        "category",
        "--record-id",
        "quality",
        "--owner",
        "@a",
        "--owner",
        "@b",
    ]);
    assert_eq!(two["state"], "success", "{two}");
    let cat = &repo.rulebook()["categories"][0];
    assert_eq!(cat["id"], "quality");
    assert_eq!(cat["owners"], json!(["@a", "@b"]));
    assert!(cat.get("owner").is_none(), "{cat}");

    // Editing statement without --owner keeps ["@a", "@b"].
    let keep = repo.wh(&[
        "change",
        "--kind",
        "category",
        "--record-id",
        "quality",
        "--content",
        "New statement",
    ]);
    assert_eq!(keep["state"], "success", "{keep}");
    let cat = &repo.rulebook()["categories"][0];
    assert_eq!(cat["owners"], json!(["@a", "@b"]));
    assert_eq!(cat["statement"], "New statement");

    // Commit so we can check git diff stays empty on refused commands.
    let accept = repo.wh(&["change", "--accept", "--rationale", "Set two owners."]);
    assert_eq!(accept["state"], "success", "{accept}");

    // Duplicate handle exits non-zero, rulebook unchanged, error names --owner and duplicate.
    let dup_out = Command::new(env!("CARGO_BIN_EXE_whetstone"))
        .args([
            "change",
            "--kind",
            "category",
            "--record-id",
            "quality",
            "--owner",
            "@a",
            "--owner",
            "@a",
        ])
        .current_dir(&repo.root)
        .env("HOME", &repo.home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run wh");
    assert!(!dup_out.status.success(), "duplicate must fail");
    let dup_msg = format!(
        "{}{}",
        String::from_utf8_lossy(&dup_out.stdout),
        String::from_utf8_lossy(&dup_out.stderr)
    );
    assert!(
        dup_msg.contains("--owner") && dup_msg.contains("@a"),
        "{dup_msg}"
    );
    assert!(repo.git(&["diff"]).is_empty(), "rulebook must be unchanged");

    // `none` combined with another handle exits non-zero and names `none`.
    let none_mix_out = Command::new(env!("CARGO_BIN_EXE_whetstone"))
        .args([
            "change",
            "--kind",
            "category",
            "--record-id",
            "quality",
            "--owner",
            "none",
            "--owner",
            "@a",
        ])
        .current_dir(&repo.root)
        .env("HOME", &repo.home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run wh");
    assert!(!none_mix_out.status.success(), "none + handle must fail");
    let none_mix_msg = format!(
        "{}{}",
        String::from_utf8_lossy(&none_mix_out.stdout),
        String::from_utf8_lossy(&none_mix_out.stderr)
    );
    assert!(none_mix_msg.contains("none"), "{none_mix_msg}");
    assert!(repo.git(&["diff"]).is_empty(), "rulebook must be unchanged");

    // Single owner replaces the list and writes "owner": "@c" (no "owners").
    let one = repo.wh(&[
        "change",
        "--kind",
        "category",
        "--record-id",
        "quality",
        "--owner",
        "@c",
    ]);
    assert_eq!(one["state"], "success", "{one}");
    let cat = &repo.rulebook()["categories"][0];
    assert_eq!(cat["owner"], "@c");
    assert!(cat.get("owners").is_none(), "{cat}");

    // `--owner none` leaves neither owner nor owners key.
    let cleared = repo.wh(&[
        "change",
        "--kind",
        "category",
        "--record-id",
        "quality",
        "--owner",
        "none",
    ]);
    assert_eq!(cleared["state"], "success", "{cleared}");
    let cat = &repo.rulebook()["categories"][0];
    assert!(cat.get("owner").is_none(), "{cat}");
    assert!(cat.get("owners").is_none(), "{cat}");

    // `wh change --help` documents --owner as repeatable.
    let help = Command::new(env!("CARGO_BIN_EXE_whetstone"))
        .args(["change", "--help"])
        .output()
        .expect("help");
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    assert!(
        help_text.contains("--owner <HANDLE>")
            && help_text.contains("repeatable")
            && help_text.contains("any one may answer"),
        "{help_text}"
    );
}

#[test]
fn emitted_json_carries_owners_beside_owner_for_multi_single_and_unowned_categories() {
    let findings_schema: Value =
        serde_json::from_str(include_str!("../references/findings-v1.schema.json"))
            .expect("findings schema");
    let schema_props = findings_schema["items"]["properties"]
        .as_object()
        .expect("schema properties");

    // 1. Two-owner category: owners == ["@a", "@b"], owner == "@a".
    let mut multi = book(vec![tolerate_rule(3)]);
    multi["categories"] = json!([
        {"id": "quality", "owners": ["@a", "@b"], "statement": "How the code holds up."}
    ]);
    let repo = Repo::new(&multi, &dbg_lines(2));

    let sweep = repo.wh(&["check", "--sweep"]);
    let findings: Value =
        serde_json::from_str(sweep["data"]["findings_json"].as_str().expect("findings"))
            .expect("array");
    let finding = &findings[0];
    assert_eq!(finding["owner"], "@a");
    assert_eq!(finding["owners"], json!(["@a", "@b"]));
    for key in finding.as_object().expect("finding object").keys() {
        assert!(
            schema_props.contains_key(key),
            "finding key `{key}` is missing from findings-v1.schema.json"
        );
    }

    let dash = repo.wh(&["dash"]);
    let current = &dash["data"]["current"];
    assert_eq!(current["categories"][0]["owner"], "@a");
    assert_eq!(current["categories"][0]["owners"], json!(["@a", "@b"]));
    assert_eq!(current["principles"][0]["owner"], "@a");
    assert_eq!(current["principles"][0]["owners"], json!(["@a", "@b"]));

    let explained = repo.wh(&["explain", "principle.finish"]);
    assert_eq!(explained["data"]["owner"], "@a");
    assert_eq!(explained["data"]["owners"], json!(["@a", "@b"]));
    assert_eq!(explained["data"]["category"]["owner"], "@a");
    assert_eq!(explained["data"]["category"]["owners"], json!(["@a", "@b"]));
    assert_eq!(explained["data"]["chain"]["category"]["owner"], "@a");
    assert_eq!(
        explained["data"]["chain"]["category"]["owners"],
        json!(["@a", "@b"])
    );

    let rule_explained = repo.wh(&["explain", "rule.no-dbg"]);
    assert_eq!(rule_explained["data"]["chain"]["category"]["owner"], "@a");
    assert_eq!(
        rule_explained["data"]["chain"]["category"]["owners"],
        json!(["@a", "@b"])
    );

    let brief = repo.wh(&["explain", "--for", "src/main.rs"]);
    assert_eq!(brief["data"]["principles"][0]["owner"], "@a");
    assert_eq!(
        brief["data"]["principles"][0]["owners"],
        json!(["@a", "@b"])
    );
    assert_eq!(
        brief["data"]["rules"][0]["chain"]["category"]["owners"],
        json!(["@a", "@b"])
    );

    // 2. Single-owner category: owner == "@a", owners == ["@a"].
    let mut single = book(vec![tolerate_rule(3)]);
    single["categories"] = json!([
        {"id": "quality", "owner": "@a", "statement": "How the code holds up."}
    ]);
    let single_repo = Repo::new(&single, &dbg_lines(2));
    let single_sweep = single_repo.wh(&["check", "--sweep"]);
    let single_findings: Value = serde_json::from_str(
        single_sweep["data"]["findings_json"]
            .as_str()
            .expect("findings"),
    )
    .expect("array");
    assert_eq!(single_findings[0]["owner"], "@a");
    assert_eq!(single_findings[0]["owners"], json!(["@a"]));
    let single_brief = single_repo.wh(&["explain", "--for", "src/main.rs"]);
    assert_eq!(single_brief["data"]["principles"][0]["owner"], "@a");
    assert_eq!(
        single_brief["data"]["principles"][0]["owners"],
        json!(["@a"])
    );

    // 3. Unowned category: neither owner nor owners present in findings.json or brief principle.
    let mut unowned = book(vec![tolerate_rule(3)]);
    unowned["categories"] = json!([
        {"id": "quality", "statement": "How the code holds up."}
    ]);
    let unowned_repo = Repo::new(&unowned, &dbg_lines(2));
    let unowned_sweep = unowned_repo.wh(&["check", "--sweep"]);
    let unowned_findings: Value = serde_json::from_str(
        unowned_sweep["data"]["findings_json"]
            .as_str()
            .expect("findings"),
    )
    .expect("array");
    assert!(unowned_findings[0].get("owner").is_none());
    assert!(unowned_findings[0].get("owners").is_none());
    let unowned_brief = unowned_repo.wh(&["explain", "--for", "src/main.rs"]);
    assert!(unowned_brief["data"]["principles"][0]
        .get("owner")
        .is_none());
    assert!(unowned_brief["data"]["principles"][0]
        .get("owners")
        .is_none());
}
