//! The rules worth retiring, each named with one mechanical reason and the
//! evidence for it, never a score:
//!
//! - **duplicate**: it runs the same check as another rule (the same
//!   enforcer over the same files in the same mode), so every break is
//!   reported twice. Of the two, the one later in the rulebook is named. A
//!   `whetstone/checks/` script that reads `$WH_RULE` runs a different
//!   check for each rule that names it, so rules sharing one are not
//!   duplicates.
//! - **scope rot**: it reads no file in the repository, so it cannot flag.
//! - **fought, not followed**: a lint rule whose exact-code inline
//!   suppressions in scope outnumber the files in scope that hold it with
//!   none, so the code turns it off more often than it keeps it. An AST rule
//!   or a `whetstone/checks/` script rule has no inline suppression; it is
//!   named when it was narrowed in at least [`NARROWED_AGAIN`] commits after
//!   it was written and the exclusions added since take more files out of
//!   its scope than it still reads.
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
    /// A rule excused in more places than it is held.
    FoughtNotFollowed(Fought),
}

/// The evidence that a rule is fought, in raw counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Fought {
    /// A lint rule: its `suppressions` in scope outnumber the `held` files
    /// in scope that carry none.
    Suppressed { suppressions: usize, held: usize },
    /// An AST or script rule: the `exclusions` added since it was written,
    /// which narrowed it in `narrowing_edits` commits, take the `excluded`
    /// files out of its scope, more than the `held` files it still reads.
    Narrowed {
        exclusions: usize,
        narrowing_edits: usize,
        excluded: usize,
        held: usize,
    },
}

impl Fought {
    /// The counts as a clause: `is suppressed 3 times and held in 1 file`.
    pub fn clause(&self) -> String {
        let (excused, held) = match self {
            Self::Suppressed { suppressions, held } => (
                format!("is suppressed {}", counted(*suppressions, "time", "times")),
                held,
            ),
            Self::Narrowed { excluded, held, .. } => (
                format!("excludes {}", counted(*excluded, "file", "files")),
                held,
            ),
        };
        format!("{excused} and held in {}", counted(*held, "file", "files"))
    }

    fn why(&self) -> String {
        match self {
            Self::Suppressed { suppressions, held } => format!(
                "the code suppresses it inline {suppressions} {} and holds it in only {held} {} in scope with no suppression, so it is fought more than followed",
                if *suppressions == 1 { "time" } else { "times" },
                if *held == 1 { "file" } else { "files" }
            ),
            Self::Narrowed { exclusions, narrowing_edits, excluded, held } => format!(
                "{narrowing_edits} commits narrowed it after it was written, and the {} added since {} {} out of its scope against {held} it still reads, so it is fought more than followed",
                counted(*exclusions, "exclusion", "exclusions"),
                if *exclusions == 1 { "takes" } else { "take" },
                counted(*excluded, "file", "files")
            ),
        }
    }
}

/// The fewest commits that narrow an AST or script rule after it was written
/// for it to be called fought: one is a scope set right.
pub const NARROWED_AGAIN: usize = 2;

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
    same_enforcer(&a.enforcer, &b.enforcer)
        && a.mode == b.mode
        && sorted(a.paths.iter().map(String::as_str).collect())
            == sorted(b.paths.iter().map(String::as_str).collect())
        && sorted(a.exclusions()) == sorted(b.exclusions())
        && !a.enforcer.script().is_some_and(reads_rule_id)
}

/// Whether two enforcers run the same check: equal, or commands that differ
/// only in how a script is invoked (`sh x.sh`, `bash x.sh`, `./x.sh`).
pub fn same_enforcer(a: &crate::domain::Enforcer, b: &crate::domain::Enforcer) -> bool {
    use crate::domain::Enforcer;
    match (a, b) {
        (
            Enforcer::Test { command: a } | Enforcer::Validator { command: a },
            Enforcer::Test { command: b } | Enforcer::Validator { command: b },
        ) => a == b || invocation(a) == invocation(b),
        _ => a == b,
    }
}

/// A command with a shell prefix and a leading `./` dropped from a script.
fn invocation(command: &str) -> String {
    let mut words = command.split_whitespace().collect::<Vec<_>>();
    if words.len() > 1 && matches!(words[0], "sh" | "bash" | "zsh") && !words[1].starts_with('-') {
        words.remove(0);
    }
    if let Some(first) = words.first_mut() {
        *first = first.trim_start_matches("./");
    }
    words.join(" ")
}

/// Whether the script at `script` (a repository path under `project_root`)
/// reads `$WH_RULE`. A script that cannot be read tells no rule apart.
pub fn script_reads_rule_id(project_root: &Path, script: &str) -> bool {
    std::fs::read_to_string(project_root.join(script)).is_ok_and(|text| text.contains("WH_RULE"))
}

/// A lint rule's exact-code inline suppressions in scope and the files in
/// scope that carry none, when the suppressions outnumber those files; `None`
/// for any other rule.
fn suppressed(rule: &Rule, files: &crate::gates::FileSet) -> Option<Fought> {
    let crate::domain::Enforcer::Lint { code, .. } = &rule.enforcer else {
        return None;
    };
    let code = code.trim();
    if code.is_empty() {
        return None;
    }
    let (mut suppressions, mut held) = (0usize, 0usize);
    for path in files.paths() {
        if crate::wire::is_generated(path) || !crate::coverage::in_scope(rule, path) {
            continue;
        }
        let found = files
            .contents(path)
            .and_then(|bytes| {
                std::str::from_utf8(bytes.as_ref())
                    .ok()
                    .map(|text| crate::suppressions::count_in_text(path, text, code))
            })
            .unwrap_or(0);
        suppressions += found;
        if found == 0 {
            held += 1;
        }
    }
    (suppressions > held).then_some(Fought::Suppressed { suppressions, held })
}

/// How an AST or script rule's exclusions excuse more than it holds, when
/// they do (see [`Fought::Narrowed`]); `None` for any other rule. `history`
/// is read only once the files alone could name the rule.
fn narrowed<'a>(
    id: &str,
    rule: &Rule,
    files: &crate::gates::FileSet,
    history: impl FnOnce() -> &'a [Option<Value>],
) -> Option<Fought> {
    let exclude = rule.exclude.as_deref().unwrap_or_default();
    if !rule.enforcer.runs_staged() || exclude.is_empty() {
        return None;
    }
    let whole = Rule {
        exclude: Some(Vec::new()),
        ..rule.clone()
    };
    let covered = files
        .paths()
        .filter(|path| !crate::wire::is_generated(path) && crate::coverage::in_scope(&whole, path))
        .collect::<Vec<_>>();
    let (excluded, held): (Vec<_>, Vec<_>) =
        covered.into_iter().partition(|path| rule.excludes(path));
    if excluded.len() <= held.len() {
        return None;
    }
    let narrowing = crate::projection::trajectory::Narrowing::read(id, history())?;
    let (first, added): (Vec<_>, Vec<_>) = exclude
        .iter()
        .map(|entry| entry.glob.as_str())
        .partition(|glob| narrowing.at_first.iter().any(|held| held == glob));
    let first = crate::domain::PathPatterns::new(first);
    let excluded = excluded.iter().filter(|path| !first.matches(path)).count();
    (narrowing.edits >= NARROWED_AGAIN && excluded > held.len()).then_some(Fought::Narrowed {
        exclusions: added.len(),
        narrowing_edits: narrowing.edits,
        excluded,
        held: held.len(),
    })
}

/// The evidence that each rule is fought, if it is, read from `files` and,
/// for a rule whose exclusions could name it, the rulebook's commits.
pub fn fought_in<'a>(
    project_root: &'a Path,
    files: &'a crate::gates::FileSet,
) -> impl Fn(&RuleEntry) -> Option<Fought> + 'a {
    let versions = std::cell::OnceCell::new();
    move |entry| {
        suppressed(&entry.rule, files).or_else(|| {
            narrowed(entry.id.as_str(), &entry.rule, files, || {
                versions
                    .get_or_init(|| crate::service::rulebook_versions(project_root))
                    .as_slice()
            })
        })
    }
}

/// The rules in `book` worth retiring, in rulebook order. `reads_files` says
/// whether a rule reads at least one repository file, and `fought` gives the
/// evidence that a rule is fought, when it is (see [`fought_in`]).
pub fn candidates(
    book: &Rulebook,
    reads_files: &dyn Fn(&RuleEntry) -> bool,
    fought: &dyn Fn(&RuleEntry) -> Option<Fought>,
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
            continue;
        }
        if let Some(evidence) = fought(entry) {
            let narrowed = matches!(evidence, Fought::Narrowed { .. });
            named.push(Candidate {
                rule: id.to_string(),
                why: evidence.why(),
                reason: Reason::FoughtNotFollowed(evidence),
                retire,
                instead: if narrowed {
                    format!("wh change --kind rule --record-id {id} --path <glob> (name only where it holds)")
                } else {
                    format!(
                        "wh change --kind rule --record-id {id} --exclude <glob> (narrow it to where it holds)"
                    )
                },
            });
        }
    }
    named
}

/// The rules worth retiring in the repository at `project_root`, read from
/// its working tree.
pub fn for_repository(project_root: &Path, book: &Rulebook) -> Vec<Candidate> {
    let files = crate::gates::FileSet::repository(project_root).unwrap_or_default();
    in_files(project_root, book, &files)
}

/// The rules worth retiring, read from `files` (the repository's files).
pub fn in_files(
    project_root: &Path,
    book: &Rulebook,
    files: &crate::gates::FileSet,
) -> Vec<Candidate> {
    candidates(
        book,
        &|entry| {
            files.paths().any(|path| {
                !crate::wire::is_generated(path) && crate::coverage::in_scope(&entry.rule, path)
            })
        },
        &fought_in(project_root, files),
        &|script| script_reads_rule_id(project_root, script),
    )
}

/// The rules worth retiring, given the coverage already computed for the
/// repository (its `files_in_scope` counts), so the tree is walked once.
pub fn from_coverage(
    project_root: &Path,
    book: &Rulebook,
    coverage: &Value,
    files: &crate::gates::FileSet,
) -> Vec<Candidate> {
    candidates(
        book,
        &|entry| {
            coverage["files_in_scope"][entry.id.as_str()]
                .as_u64()
                .map_or(true, |count| count > 0)
        },
        &fought_in(project_root, files),
        &|script| script_reads_rule_id(project_root, script),
    )
}

/// `count` with the word for it.
pub fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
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
            Reason::FoughtNotFollowed(Fought::Suppressed { suppressions, held }) => format!(
                "{} (suppressed {}, held in {})",
                candidate.rule,
                counted(*suppressions, "time", "times"),
                counted(*held, "file", "files")
            ),
            Reason::FoughtNotFollowed(Fought::Narrowed { excluded, held, .. }) => format!(
                "{} (excludes {}, held in {})",
                candidate.rule,
                counted(*excluded, "file", "files"),
                counted(*held, "file", "files")
            ),
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "Worth retiring: {listed}. A person decides: {} (wh explain {} for the reason).",
        first.retire, first.rule
    ))
}

#[cfg(test)]
mod same_check_tests {
    use super::invocation;

    #[test]
    fn a_script_is_one_check_however_it_is_invoked() {
        for command in [
            "sh whetstone/checks/a.sh",
            "bash whetstone/checks/a.sh",
            "./whetstone/checks/a.sh",
            "whetstone/checks/a.sh",
        ] {
            assert_eq!(invocation(command), "whetstone/checks/a.sh", "{command}");
        }
        assert_eq!(invocation("sh -c 'x'"), "sh -c 'x'");
        assert_eq!(invocation("cargo test"), "cargo test");
    }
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
        candidates(
            book,
            &|entry| !empty.contains(&entry.id.as_str()),
            &|_| None,
            &|_| dispatching,
        )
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
        let found = candidates(&book, &|_| true, &|_| None, &|_| false);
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
        let found = candidates(
            &book,
            &|entry| entry.id.as_str() != "rule.a",
            &|_| None,
            &|_| false,
        );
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
        let found = candidates(&book, &|_| true, &|_| None, &|_| false);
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
        let found = candidates(
            &book,
            &|entry| entry.id.as_str() != "rule.c",
            &|_| None,
            &|_| false,
        );
        let line = sentence(&found).expect("a sentence");
        assert!(line.contains("rule.b (duplicates rule.a)"), "{line}");
        assert!(line.contains("rule.c (reads no file)"), "{line}");
        assert!(
            line.contains("wh change --retire rule.b --rationale"),
            "{line}"
        );
    }

    #[test]
    fn a_lint_rule_suppressed_more_often_than_held_is_fought_not_followed() {
        let lint = |id: &str| {
            rule(
                id,
                json!({"kind": "lint", "tool": "cargo clippy", "code": "dead_code"}),
                &["src/**"],
            )
        };
        let book = book(json!([lint("rule.fought"), lint("rule.kept")]));
        // rule.kept repeats rule.fought's check and is named for that first.
        let found = candidates(
            &book,
            &|_| true,
            &|entry| {
                (entry.id.as_str() == "rule.fought").then_some(Fought::Suppressed {
                    suppressions: 3,
                    held: 1,
                })
            },
            &|_| false,
        );
        assert_eq!(
            found[0].reason,
            Reason::FoughtNotFollowed(Fought::Suppressed {
                suppressions: 3,
                held: 1
            })
        );
        assert!(found[0].why.contains("3 times"), "{}", found[0].why);
        assert_eq!(to_json(&found)[0]["reason"], "fought_not_followed");
        assert_eq!(to_json(&found)[0]["suppressions"], 3);
        assert!(sentence(&found)
            .expect("a sentence")
            .contains("rule.fought (suppressed 3 times, held in 1 file)"));
    }

    #[test]
    fn suppressions_are_weighed_against_the_files_that_carry_none() {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path();
        std::fs::create_dir_all(root.join("src")).expect("src");
        let write = |name: &str, text: &str| std::fs::write(root.join(name), text).expect("write");
        write(
            "src/a.rs",
            "#[allow(dead_code)]\nfn a() {}\n#[allow(dead_code)]\nfn b() {}\n",
        );
        write("src/b.rs", "#[allow(dead_code)]\nfn c() {}\n");
        write("src/c.rs", "fn d() {}\n");
        let names = ["src/a.rs", "src/b.rs", "src/c.rs"].map(String::from);
        let files = crate::gates::FileSet::working(root, &names);
        let lint: Rule = serde_json::from_value(json!({
            "schema": "whetstone.rule.v2",
            "statement": "s",
            "rationale": "r",
            "strength": "must",
            "enforcer": {"kind": "lint", "tool": "cargo clippy", "code": "dead_code"},
            "source": {"kind": "owner"},
            "paths": ["src/**"],
        }))
        .expect("rule");
        assert_eq!(
            suppressed(&lint, &files),
            Some(Fought::Suppressed {
                suppressions: 3,
                held: 1
            })
        );
        write("src/d.rs", "fn e() {}\n");
        write("src/e.rs", "fn f() {}\n");
        let more = ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs", "src/e.rs"].map(String::from);
        assert_eq!(
            suppressed(&lint, &crate::gates::FileSet::working(root, &more)),
            None
        );
    }
}
