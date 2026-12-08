//! The rules worth retiring, each named with one mechanical reason and the
//! evidence for it, never a score:
//!
//! - **duplicate**: it runs the same check as another rule (the same
//!   enforcer over the same files in the same mode), so every break is
//!   reported twice. Of the two, the one later in the rulebook is named. A `whetstone/checks/` script that reads
//!   `$WH_RULE` runs a different check for each rule that names it, so rules
//!   sharing one are not duplicates.
//! - **scope rot**: it reads no file in the repository, so it cannot flag.
//!
//! A rule drafted into the working rulebook and not yet accepted is judged
//! like any other, and `wh change` refuses a draft that would repeat a held
//! rule's check before it is written. Only a person retires a rule; a
//! candidate never changes a check's verdict and never enters findings.json.

use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use crate::domain::Rule;
use crate::rulebook::{RuleEntry, Rulebook};

/// Why a rule is named as worth retiring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Reason {
    /// It runs the same check as `of`, a rule earlier in the rulebook.
    Duplicate { of: String },
    /// It reads no file in the repository.
    ScopeRot,
}

/// One rule worth retiring, with its reason and what to run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub rule: String,
    #[serde(flatten)]
    pub reason: Reason,
    /// The reason as a sentence, with its evidence.
    pub why: String,
    /// The command that retires it (a person runs it).
    pub retire: String,
    /// The command that keeps it by changing it instead.
    pub instead: String,
}

fn sorted(mut items: Vec<&str>) -> Vec<&str> {
    items.sort_unstable();
    items.dedup();
    items
}

/// Whether two rules run the same check: the same enforcer over the same
/// files (paths and exclusions, in any order) in the same mode, unless the
/// enforcer is a script that reads `$WH_RULE` and so checks each rule apart.
/// `reads_rule_id` says whether the script at a repository path reads it.
pub fn same_check(a: &Rule, b: &Rule, reads_rule_id: &dyn Fn(&str) -> bool) -> bool {
    a.enforcer == b.enforcer
        && a.mode == b.mode
        && sorted(a.paths.iter().map(String::as_str).collect())
            == sorted(b.paths.iter().map(String::as_str).collect())
        && sorted(a.exclusions()) == sorted(b.exclusions())
        && !a.enforcer.script().is_some_and(reads_rule_id)
}

/// Whether the script at `script` (a repository path under `project_root`)
/// reads `$WH_RULE`. A script that cannot be read tells no rule apart.
pub fn script_reads_rule_id(project_root: &Path, script: &str) -> bool {
    std::fs::read_to_string(project_root.join(script)).is_ok_and(|text| text.contains("WH_RULE"))
}

/// The rules in `book` worth retiring, in rulebook order. `reads_files` says
/// whether a rule reads at least one repository file.
pub fn candidates(
    book: &Rulebook,
    reads_files: &dyn Fn(&RuleEntry) -> bool,
    reads_rule_id: &dyn Fn(&str) -> bool,
) -> Vec<Candidate> {
    let mut named = Vec::new();
    for (index, entry) in book.rules.iter().enumerate() {
        let id = entry.id.as_str();
        let retire = format!("wh change --retire {id} --rationale \"<why>\"");
        if let Some(held) = book.rules[..index]
            .iter()
            .find(|held| same_check(&held.rule, &entry.rule, reads_rule_id))
        {
            let of = held.id.as_str();
            named.push(Candidate {
                rule: id.to_string(),
                reason: Reason::Duplicate { of: of.to_string() },
                why: format!(
                    "it runs the same check as {of} (the same {} over the same files), so every break is reported twice",
                    entry.rule.enforcer.kind()
                ),
                retire,
                instead: match entry.rule.enforcer.script() {
                    Some(script) => format!(
                        "have {script} read $WH_RULE and check only {id}'s part"
                    ),
                    None => format!("wh change --kind rule --record-id {id} --path <glob>"),
                },
            });
            continue;
        }
        if !reads_files(entry) {
            named.push(Candidate {
                rule: id.to_string(),
                reason: Reason::ScopeRot,
                why: if entry.rule.paths.is_empty() {
                    "it reads no file in this repository (its enforcer reads no file of a kind the repository has), so it cannot flag".to_string()
                } else {
                    "its paths match no file in this repository (scope rot), so it cannot flag"
                        .to_string()
                },
                retire,
                instead: format!("wh change --kind rule --record-id {id} --path <glob>"),
            });
        }
    }
    named
}

/// The rules worth retiring in the repository at `project_root`, read from
/// its working tree.
pub fn for_repository(project_root: &Path, book: &Rulebook) -> Vec<Candidate> {
    let files = crate::gates::FileSet::repository(project_root).unwrap_or_default();
    candidates(
        book,
        &|entry| {
            files.paths().any(|path| {
                !crate::wire::is_generated(path) && crate::coverage::in_scope(&entry.rule, path)
            })
        },
        &|script| script_reads_rule_id(project_root, script),
    )
}

/// The rules worth retiring, given the coverage already computed for the
/// repository (its `files_in_scope` counts), so the tree is walked once.
pub fn from_coverage(project_root: &Path, book: &Rulebook, coverage: &Value) -> Vec<Candidate> {
    candidates(
        book,
        &|entry| {
            coverage["files_in_scope"][entry.id.as_str()]
                .as_u64()
                .map_or(true, |count| count > 0)
        },
        &|script| script_reads_rule_id(project_root, script),
    )
}

/// The candidates as the envelope carries them (`data.retire_candidates`).
pub fn to_json(candidates: &[Candidate]) -> Value {
    serde_json::to_value(candidates).unwrap_or(Value::Array(Vec::new()))
}

/// One line naming the candidates, for a terminal summary; `None` when there
/// are none, so the summary stays silent.
pub fn sentence(candidates: &[Candidate]) -> Option<String> {
    let first = candidates.first()?;
    let listed = candidates
        .iter()
        .map(|candidate| match &candidate.reason {
            Reason::Duplicate { of } => format!("{} (duplicates {of})", candidate.rule),
            Reason::ScopeRot => format!("{} (reads no file)", candidate.rule),
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "Worth retiring: {listed}. A person decides: {} (wh explain {} for the reason).",
        first.retire, first.rule
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn book(rules: Value) -> Rulebook {
        let text = json!({
            "schema": "whetstone.rulebook.v1",
            "purpose": {"statement": "p", "rationale": "r"},
            "principles": [],
            "rules": rules,
        });
        crate::rulebook::parse(&text.to_string(), crate::rulebook::Revision::Uncommitted)
            .expect("rulebook")
    }

    fn rule(id: &str, enforcer: Value, paths: &[&str]) -> Value {
        json!({
            "id": id,
            "statement": format!("statement of {id}"),
            "rationale": "r",
            "strength": "must",
            "enforcer": enforcer,
            "source": {"kind": "owner"},
            "paths": paths,
        })
    }

    fn named(book: &Rulebook, empty: &[&str], dispatching: bool) -> Vec<(String, Reason)> {
        candidates(book, &|entry| !empty.contains(&entry.id.as_str()), &|_| {
            dispatching
        })
        .into_iter()
        .map(|candidate| (candidate.rule, candidate.reason))
        .collect()
    }

    #[test]
    fn a_rule_that_repeats_an_earlier_rules_check_is_named_with_the_rule_it_repeats() {
        let fmt = json!({"kind": "formatter", "tool": "cargo fmt --check"});
        let book = book(json!([
            rule("rule.a", fmt.clone(), &["src/**", "tests/**"]),
            rule("rule.b", fmt.clone(), &["tests/**", "src/**"]),
            rule("rule.c", fmt, &["src/**"]),
        ]));
        assert_eq!(
            named(&book, &[], false),
            vec![(
                "rule.b".to_string(),
                Reason::Duplicate {
                    of: "rule.a".to_string()
                }
            )]
        );
    }

    #[test]
    fn rules_sharing_a_script_that_reads_the_rule_id_are_not_duplicates() {
        let script = json!({"kind": "validator", "command": "./whetstone/checks/comments.sh"});
        let book = book(json!([
            rule("rule.a", script.clone(), &["src/**"]),
            rule("rule.b", script, &["src/**"]),
        ]));
        assert!(named(&book, &[], true).is_empty());
        let found = candidates(&book, &|_| true, &|_| false);
        assert_eq!(
            found[0].instead,
            "have whetstone/checks/comments.sh read $WH_RULE and check only rule.b's part"
        );
        assert_eq!(
            named(&book, &[], false),
            vec![(
                "rule.b".to_string(),
                Reason::Duplicate {
                    of: "rule.a".to_string()
                }
            )]
        );
    }

    #[test]
    fn a_default_exclusion_and_the_same_exclusion_written_out_are_the_same_files() {
        let fmt = json!({"kind": "formatter", "tool": "cargo fmt --check"});
        let mut written = rule("rule.b", fmt.clone(), &["src/**"]);
        written["exclude"] = json!(crate::domain::DEFAULT_EXCLUDE);
        let mut none = rule("rule.c", fmt.clone(), &["src/**"]);
        none["exclude"] = json!([]);
        let book = book(json!([rule("rule.a", fmt, &["src/**"]), written, none]));
        assert_eq!(
            named(&book, &[], false),
            vec![(
                "rule.b".to_string(),
                Reason::Duplicate {
                    of: "rule.a".to_string()
                }
            )]
        );
    }

    #[test]
    fn a_rule_that_reads_no_file_is_named_for_scope_rot() {
        let book = book(json!([
            rule(
                "rule.a",
                json!({"kind": "formatter", "tool": "cargo fmt --check"}),
                &["lib/**"]
            ),
            rule(
                "rule.b",
                json!({"kind": "test", "command": "cargo test"}),
                &[]
            ),
        ]));
        let found = candidates(&book, &|entry| entry.id.as_str() != "rule.a", &|_| false);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, "rule.a");
        assert_eq!(found[0].reason, Reason::ScopeRot);
        assert!(found[0].why.contains("scope rot"), "{}", found[0].why);
        assert_eq!(
            found[0].retire,
            "wh change --retire rule.a --rationale \"<why>\""
        );
        let value = to_json(&found);
        assert_eq!(value[0]["reason"], "scope_rot");
        assert_eq!(value[0]["rule"], "rule.a");
    }

    #[test]
    fn a_rulebook_with_nothing_to_retire_names_nothing_and_says_nothing() {
        let book = book(json!([
            rule(
                "rule.a",
                json!({"kind": "formatter", "tool": "cargo fmt --check"}),
                &["src/**"]
            ),
            rule(
                "rule.b",
                json!({"kind": "test", "command": "cargo test"}),
                &["src/**"]
            ),
        ]));
        let found = candidates(&book, &|_| true, &|_| false);
        assert!(found.is_empty());
        assert_eq!(sentence(&found), None);
        assert_eq!(to_json(&found), json!([]));
    }

    #[test]
    fn the_sentence_names_each_candidate_its_reason_and_the_retire_command() {
        let fmt = json!({"kind": "formatter", "tool": "cargo fmt --check"});
        let book = book(json!([
            rule("rule.a", fmt.clone(), &["src/**"]),
            rule("rule.b", fmt, &["src/**"]),
            rule(
                "rule.c",
                json!({"kind": "test", "command": "cargo test"}),
                &["lib/**"]
            ),
        ]));
        let found = candidates(&book, &|entry| entry.id.as_str() != "rule.c", &|_| false);
        let line = sentence(&found).expect("a sentence");
        assert!(line.contains("rule.b (duplicates rule.a)"), "{line}");
        assert!(line.contains("rule.c (reads no file)"), "{line}");
        assert!(
            line.contains("wh change --retire rule.b --rationale"),
            "{line}"
        );
    }
}
