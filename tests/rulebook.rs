//! The rulebook file: Whetstone's own `whetstone/rulebook.json` loads, the
//! published schema matches the reader, and the revision follows Git.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};
use whetstone::domain::{Enforcer, Strength};
use whetstone::rulebook::{self, Revision, RulebookError, RULEBOOK_PATH, RULEBOOK_SCHEMA};

fn schema() -> Value {
    serde_json::from_str(include_str!("../references/rulebook.schema.json"))
        .expect("valid rulebook schema")
}

fn keys(value: &Value) -> BTreeSet<String> {
    value.as_object().expect("object").keys().cloned().collect()
}

#[test]
fn whetstones_own_rulebook_holds_its_owners_judgment() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join(RULEBOOK_PATH)).expect("rulebook");
    let book = rulebook::parse(&text, Revision::Uncommitted).expect("Whetstone's rulebook loads");
    assert_eq!(
        book.purpose.statement,
        "Ensure your team and their agents make decisions as you would — without you in the room."
    );
    assert!(book.purpose.rationale.is_some());
    let principles = book
        .principles
        .iter()
        .map(|entry| entry.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        principles,
        [
            "principle.minimize-reader-load",
            "principle.prove-it-works",
            "principle.simple",
            "principle.subtract-before-you-add",
            "principle.versatile"
        ]
    );
    // The trade-offs planning/direction.md settles, each with its reason.
    let pairs = book
        .principles
        .iter()
        .flat_map(|entry| {
            entry.principle.yields_to.iter().map(move |yielded| {
                assert!(!yielded.reason.trim().is_empty());
                (entry.id.as_str(), yielded.principle.as_str())
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(
        pairs,
        [
            ("principle.minimize-reader-load", "principle.prove-it-works"),
            ("principle.versatile", "principle.simple"),
            ("principle.versatile", "principle.subtract-before-you-add")
        ]
    );
    assert_eq!(book.campaigns.len(), 1);
    assert!(book.campaigns[0].campaign.status.is_active());
    // The repository holds the chain it enforces: every principle is served
    // and every rule serves one.
    for entry in &book.rules {
        assert!(
            book.principle_for(&entry.rule).is_some(),
            "{} serves a principle",
            entry.id.as_str()
        );
    }
    let coverage = book.coverage();
    assert!(coverage.unserved.is_empty(), "{:?}", coverage.unserved);
    assert!(coverage.unanchored.is_empty(), "{:?}", coverage.unanchored);
    assert!(
        coverage.idle_campaigns.is_empty(),
        "{:?}",
        coverage.idle_campaigns
    );
    let ids = book
        .rules
        .iter()
        .map(|entry| entry.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        [
            "rule.contracts-hold",
            "rule.contracts-only-added-to",
            "rule.five-command-surface",
            "rule.host-neutral-code",
            "rule.no-network-or-store-crate",
            "rule.rust-formatted",
            "rule.rust-no-dead-code",
            "rule.rust-no-debug-macros"
        ]
    );
    let rule = |id: &str| {
        &book
            .rules
            .iter()
            .find(|entry| entry.id.as_str() == id)
            .expect("rule")
            .rule
    };
    for entry in &book.rules {
        let paths = match entry.id.as_str() {
            "rule.contracts-only-added-to" => ["references/*.schema.json"],
            "rule.five-command-surface" => ["src/cli/mod.rs"],
            _ => ["src/**"],
        };
        assert_eq!(entry.rule.paths, paths, "{}", entry.id.as_str());
        let expected = if entry.rule.enforcer.is_rubric() {
            Strength::Should
        } else {
            Strength::Must
        };
        assert_eq!(entry.rule.strength, expected, "{}", entry.id.as_str());
    }
    assert!(matches!(
        &rule("rule.rust-formatted").enforcer,
        Enforcer::Formatter { tool } if tool == "cargo fmt --all --check"
    ));
    assert!(matches!(
        &rule("rule.rust-no-dead-code").enforcer,
        Enforcer::Lint { code, .. } if code == "dead_code"
    ));
    for id in [
        "rule.rust-no-debug-macros",
        "rule.no-network-or-store-crate",
        "rule.five-command-surface",
        "rule.host-neutral-code",
    ] {
        assert!(matches!(
            &rule(id).enforcer,
            Enforcer::Ast { language: Some(language), .. } if language == "rust"
        ));
    }
    assert_eq!(
        rule("rule.contracts-only-added-to").enforcer.script(),
        Some("whetstone/checks/contracts-only-added-to.sh")
    );
    assert!(matches!(
        &rule("rule.contracts-hold").enforcer,
        Enforcer::Rubric { criteria, graduated, .. }
            if criteria.len() == 1
                && graduated.iter().map(|left| left.rule.as_str()).eq([
                    "rule.five-command-surface",
                    "rule.contracts-only-added-to",
                    "rule.host-neutral-code",
                ])
    ));
    let digests = book
        .rules
        .iter()
        .map(|entry| entry.digest.clone())
        .collect::<BTreeSet<_>>();
    assert_eq!(digests.len(), 8, "each rule has its own digest");
}

#[test]
fn the_published_schema_names_exactly_the_fields_the_reader_accepts() {
    let schema = schema();
    assert_eq!(schema["properties"]["schema"]["const"], RULEBOOK_SCHEMA);
    assert_eq!(schema["additionalProperties"], false);
    let full_rule = json!({
        "id": "rule.full",
        "statement": "Every field is set.",
        "rationale": "The schema and the reader agree.",
        "strength": "tolerate",
        "tolerated": 3,
        "enforcer": {"kind": "test", "command": "cargo test"},
        "examples": [{"input": "x", "expected": "flag", "reason": "an example", "path": "src/x.rs"}],
        "source": {"kind": "principle", "reference": "principle.prove-it-works", "provenance": [
            {"system": "git", "locator": "README.md"}
        ]},
        "campaign": "campaign.green",
        "paths": ["src/**"],
        "exclude": ["src/vendor/**"],
        "mode": "change",
        "when_flagged": {
            "agents_may": "draft_pr",
            "edit_budget": "same_file_mechanical",
            "priority": 0,
            "batch": "by-crate",
            "unsure": [{"paths": ["tests/**"], "exclude": ["tests/golden/**"], "matching": "fixture", "reason": "fixtures may flag"}]
        },
        "review_by": "2027-01-31",
        "review_note": "The count is still falling."
    });
    // Only a must rule holds an allowance, and only a tolerate rule a count.
    let unproven_rule = json!({
        "id": "rule.unproven",
        "statement": "It blocks before it is proven.",
        "rationale": "The schema and the reader agree.",
        "strength": "must",
        "enforcer": {"kind": "test", "command": "cargo test"},
        "proof_allowance": {"until": "2027-01-31", "reason": "Fixtures follow."},
        "source": {"kind": "owner"}
    });
    let full_principle = json!({
        "id": "principle.prove-it-works",
        "statement": "Prove it works.",
        "source": {"kind": "pstack", "id": "prove-it-works", "version": "0.15.5"},
        "rationale": "Evidence over claims.",
        "category": "quality",
        "campaign": "campaign.green",
        "yields_to": [{"principle": "principle.ship", "reason": "Shipping comes first."}]
    });
    let ship = json!({
        "id": "principle.ship",
        "statement": "Ship.",
        "source": {"kind": "custom"}
    });
    let book = json!({
        "schema": RULEBOOK_SCHEMA,
        "purpose": {"statement": "Ship code people can trust.", "rationale": "Trust is the product."},
        "defaults": {"when_flagged": {"agents_may": "confirm_first", "edit_budget": "flagged_lines_only", "priority": 3}, "review_days": 14},
        "campaigns": [{"id": "campaign.green", "statement": "A green tree.", "why": "Red hides news.",
            "status": "retired", "measures": [{"rule": "rule.full", "target": 0}]}],
        "categories": [
            {"id": "quality", "owner": "@quality", "statement": "How the code holds up."},
            {"id": "security", "owners": ["@sec-a", "@sec-b"], "statement": "How the code stays safe."}
        ],
        "principles": [full_principle, ship],
        "rules": [full_rule, unproven_rule],
        "retired": [{"id": "rule.retired", "reason": "Superseded by rule.full."}],
        "require_served": true
    });
    rulebook::parse(&book.to_string(), Revision::Uncommitted).expect("every field parses");
    // `mission` is the purpose's old name: the schema lists it, a file
    // holds one or the other.
    let mut properties = keys(&schema["properties"]);
    properties.retain(|key| key != "mission");
    assert_eq!(properties, keys(&book));
    assert_eq!(
        keys(&schema["properties"]["purpose"]["properties"]),
        keys(&book["purpose"])
    );
    let defs = &schema["$defs"];
    assert_eq!(
        keys(&defs["campaign"]["properties"]),
        keys(&book["campaigns"][0])
    );
    // A category holds either `owner` or `owners`, not both; together the two
    // fixture categories cover every property the schema lists.
    let category_keys: BTreeSet<String> = keys(&book["categories"][0])
        .into_iter()
        .chain(keys(&book["categories"][1]))
        .collect();
    assert_eq!(keys(&defs["category"]["properties"]), category_keys);
    assert_eq!(
        keys(&schema["properties"]["defaults"]["properties"]),
        keys(&book["defaults"])
    );
    assert_eq!(
        keys(&schema["properties"]["defaults"]["properties"]["when_flagged"]["properties"]),
        keys(&book["defaults"]["when_flagged"])
    );
    // The flat names 0.27 and 0.28 wrote are listed beside `when_flagged`:
    // each reads as its member, and a value stated twice is refused.
    let flat = [
        ("batch", "batch"),
        ("agents_may", "agents_may"),
        ("sweep", "agents_may"),
        ("sweep_priority", "priority"),
        ("edit_budget", "edit_budget"),
        ("sweep_scope", "edit_budget"),
        ("sweep_unsure", "unsure"),
    ];
    let mut rule_properties = keys(&defs["rule"]["properties"]);
    rule_properties.retain(|key| !flat.iter().any(|(name, _)| name == key));
    assert_eq!(
        rule_properties,
        &keys(&book["rules"][0]) | &keys(&book["rules"][1])
    );
    assert_eq!(
        keys(&defs["proof_allowance"]["properties"]),
        keys(&book["rules"][1]["proof_allowance"])
    );
    assert_eq!(
        keys(&defs["when_flagged"]["properties"]),
        keys(&book["rules"][0]["when_flagged"])
    );
    let nested =
        rulebook::parse(&book.to_string(), Revision::Uncommitted).expect("the block reads");
    for (name, member) in flat {
        assert_eq!(
            defs["rule"]["properties"][name]["$ref"],
            format!("#/$defs/when_flagged/properties/{member}")
        );
        let mut renamed = book.clone();
        let rule = renamed["rules"][0].as_object_mut().expect("rule");
        let value = rule["when_flagged"]
            .as_object_mut()
            .expect("block")
            .remove(member)
            .expect("the member");
        rule.insert(name.into(), value.clone());
        assert_eq!(
            rulebook::parse(&renamed.to_string(), Revision::Uncommitted)
                .expect("the flat name reads"),
            nested,
            "{name}"
        );
        renamed["rules"][0]["when_flagged"][member] = value;
        assert!(
            rulebook::parse(&renamed.to_string(), Revision::Uncommitted).is_err(),
            "{name} beside when_flagged.{member}"
        );
    }
    assert_eq!(
        keys(&defs["unsure"]["properties"]),
        keys(&book["rules"][0]["when_flagged"]["unsure"][0])
    );
    assert_eq!(
        keys(&defs["retired"]["properties"]),
        keys(&book["retired"][0])
    );
    for name in [
        "retired",
        "rule",
        "principle",
        "when_flagged",
        "unsure",
        "rule_example",
        "rule_source",
    ] {
        assert_eq!(defs[name]["additionalProperties"], false, "{name}");
    }
    let required = |value: &Value| {
        value["required"]
            .as_array()
            .expect("required")
            .iter()
            .map(|field| field.as_str().expect("field").to_string())
            .collect::<Vec<_>>()
    };
    for field in required(&defs["rule"]) {
        let mut missing = book.clone();
        missing["rules"][0]
            .as_object_mut()
            .expect("rule")
            .remove(&field);
        let error = rulebook::parse(&missing.to_string(), Revision::Uncommitted)
            .expect_err("a required field is missing");
        assert!(
            error
                .to_string()
                .contains(&format!("missing field `{field}`")),
            "{error}"
        );
    }
    let kinds = defs["enforcer"]["oneOf"]
        .as_array()
        .expect("enforcers")
        .iter()
        .map(|option| {
            option["properties"]["kind"]["const"]
                .as_str()
                .expect("kind")
        })
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        ["ast", "lint", "formatter", "test", "validator", "rubric"]
    );
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(args)
        .output()
        .expect("git");
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn the_revision_is_the_last_commit_to_touch_the_file_or_uncommitted() {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path();
    assert_eq!(rulebook::load(root), Err(RulebookError::Missing));
    git(root, &["init", "-q"]);
    std::fs::create_dir(root.join("whetstone")).expect("dir");
    let text = include_str!("../whetstone/rulebook.json");
    std::fs::write(root.join(RULEBOOK_PATH), text).expect("write");
    assert_eq!(
        rulebook::load(root).expect("untracked").revision,
        Revision::Uncommitted
    );
    git(root, &["add", RULEBOOK_PATH]);
    assert_eq!(
        rulebook::load(root).expect("staged").revision,
        Revision::Uncommitted
    );
    git(root, &["commit", "-q", "-m", "Add the rulebook"]);
    let touched = git(root, &["rev-parse", "HEAD"]);
    std::fs::write(root.join("README.md"), "elsewhere\n").expect("write");
    git(root, &["add", "README.md"]);
    git(root, &["commit", "-q", "-m", "Touch something else"]);
    let book = rulebook::load(root).expect("committed");
    assert_eq!(book.revision, Revision::Commit(touched.clone()));
    assert_eq!(
        serde_json::to_value(&book.revision).expect("encode"),
        json!(touched)
    );
    std::fs::write(root.join(RULEBOOK_PATH), text.replace("\n", "\n\n")).expect("edit");
    let edited = rulebook::load(root).expect("edited");
    assert_eq!(edited.revision, Revision::Uncommitted);
    assert_eq!(
        edited
            .rules
            .iter()
            .map(|entry| &entry.digest)
            .collect::<Vec<_>>(),
        book.rules
            .iter()
            .map(|entry| &entry.digest)
            .collect::<Vec<_>>(),
        "whitespace leaves every digest alone"
    );
}

#[test]
fn outside_git_the_revision_is_uncommitted() {
    let temp = tempfile::tempdir().expect("temp");
    std::fs::create_dir(temp.path().join("whetstone")).expect("dir");
    std::fs::write(
        temp.path().join(RULEBOOK_PATH),
        include_str!("../whetstone/rulebook.json"),
    )
    .expect("write");
    assert_eq!(
        rulebook::load(temp.path()).expect("loads").revision,
        Revision::Uncommitted
    );
}
