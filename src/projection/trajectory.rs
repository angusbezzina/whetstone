//! Pure Git-derived over-time trajectory for each rule: `tolerate` burn-down,
//! `exclude` / `when_flagged.unsure` narrowing churn, strength promotions/demotions,
//! proof depth, and live scope & inline suppression counts.
//!
//! Computed strictly from committed `whetstone/rulebook.json` snapshots and the
//! live repository tree—zero database, zero daemon, zero blended health score.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use crate::date::Date;
use crate::domain::{Enforcer, Rule, RuleExample, DEFAULT_EXCLUDE};
use crate::service::check::history::Caught;
use crate::service::RulebookCommit;

/// One point in a `tolerate` rule's burn-down history.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ToleratePoint {
    pub count: u32,
    pub at: String,
    pub commit: String,
    /// True when this commit raised the count, which `wh change` refuses: the
    /// commit bypassed it. Absent otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rose: bool,
}

/// One strength transition in a rule's Git history (e.g., `should -> must`).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StrengthChange {
    pub from: String,
    pub to: String,
    pub at: String,
    pub commit: String,
}

/// Example corpus depth distinguishing starter snippets from hardened regressions.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProofDepth {
    pub total_examples: usize,
    pub added_post_creation: usize,
    pub cited_examples: usize,
}

/// Raw, verifiable over-time facts for one rule (never a composite score).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RuleTrajectory {
    /// Live count of repository files matching this rule's scope (`0` = scope rot).
    pub files_in_scope: usize,
    /// True when `files_in_scope == 0`.
    pub scope_rot: bool,
    /// Live count of exact-code inline suppressions in scope (`None` for non-lint rules).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suppression_count: Option<usize>,
    /// Chronological `tolerate` counts (oldest -> newest).
    pub tolerate_history: Vec<ToleratePoint>,
    /// Commits that added or modified `exclude` or `when_flagged.unsure` on this rule.
    pub narrowing_churn: usize,
    /// Chronological strength transitions (oldest -> newest).
    pub strength_trajectory: Vec<StrengthChange>,
    /// Current example count, examples added after creation, and non-boilerplate cited examples.
    pub proof_depth: ProofDepth,
    /// The commits the rule flagged that a later commit fixed. Absent when
    /// no replay was run for this view, and null when one cannot say
    /// ([`crate::service::check::history::recent`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caught: Option<Option<Caught>>,
    /// How often the rule was excused instead of followed.
    pub fought: Fought,
    /// What the rule missed until a correction added an example.
    pub escapes: Escapes,
}

/// The ways a rule was excused, side by side. An exclusion added after the
/// rule was written is in the first two counts, so they never add up.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Fought {
    /// The exclusions the rule names now.
    pub exclusions: usize,
    /// The commits since the rule was written that added an exclusion or a
    /// place its flags are doubtful.
    pub narrowing_edits: usize,
    /// The inline suppressions of its code in scope; null for an enforcer
    /// that has none to count.
    pub suppressions: Option<usize>,
}

/// The rule's examples that carry `escaped`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Escapes {
    pub count: usize,
    /// For a rubric, the same count for each criterion in order.
    pub by_criterion: Option<Vec<usize>>,
}

impl Escapes {
    pub fn of(rule: &Rule) -> Self {
        let escaped = |examples: &[RuleExample]| {
            examples
                .iter()
                .filter(|example| example.escaped.is_some())
                .count()
        };
        Self {
            count: rule
                .all_examples()
                .filter(|example| example.escaped.is_some())
                .count(),
            by_criterion: match &rule.enforcer {
                Enforcer::Rubric { criteria, .. } => Some(
                    criteria
                        .iter()
                        .map(|criterion| escaped(&criterion.examples))
                        .collect(),
                ),
                _ => None,
            },
        }
    }
}

/// What the rulebook's history says of a rule's narrowing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Narrowing {
    /// The commits since the rule was written that added an exclusion or a
    /// place its flags are doubtful.
    pub edits: usize,
    /// The globs the rule excluded when it was first committed.
    pub at_first: Vec<String>,
}

impl Narrowing {
    /// Read from newest-first `versions` of the rulebook; `None` for a rule
    /// no version holds.
    pub fn read(rule_id: &str, versions: &[Option<Value>]) -> Option<Self> {
        let mut found: Option<(Self, Vec<String>, Vec<Value>)> = None;
        for rule in versions
            .iter()
            .rev()
            .flatten()
            .filter_map(|book| find_rule(book, rule_id))
        {
            let globs = excluded_globs(rule);
            // Rewording why a place is doubtful narrows nothing.
            let mut unsure = unsure_entries(rule);
            for entry in unsure.iter_mut().filter_map(Value::as_object_mut) {
                entry.remove("reason");
            }
            found = Some(match found {
                None => (
                    Self {
                        edits: 0,
                        at_first: globs.clone(),
                    },
                    globs,
                    unsure,
                ),
                Some((mut narrowing, globs_before, unsure_before)) => {
                    let narrower = globs.iter().any(|glob| !globs_before.contains(glob))
                        || unsure.iter().any(|entry| !unsure_before.contains(entry));
                    narrowing.edits += usize::from(narrower);
                    (narrowing, globs, unsure)
                }
            });
        }
        found.map(|(narrowing, _, _)| narrowing)
    }
}

/// The globs a rule in the file excludes, without their reasons and dates:
/// its own, or the default.
fn excluded_globs(rule: &Value) -> Vec<String> {
    let Some(own) = rule.get("exclude") else {
        return DEFAULT_EXCLUDE.iter().map(ToString::to_string).collect();
    };
    own.as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            entry
                .as_str()
                .or_else(|| entry.get("glob").and_then(Value::as_str))
        })
        .map(str::to_string)
        .collect()
}

fn unsure_entries(rule: &Value) -> Vec<Value> {
    rule.get("when_flagged")
        .and_then(|block| block.get("unsure"))
        .or_else(|| rule.get("sweep_unsure"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

const DEFAULT_REASONS: &[&str] = &[
    "The rule must flag it.",
    "The rule must pass it.",
    "The answer is yes.",
    "The answer is no.",
];

impl RuleTrajectory {
    /// Compute trajectory for `rule_id` from newest-first `log` and parsed `versions`
    /// (matching `log` order), combined with live `files_in_scope` and `suppression_count`.
    pub fn compute(
        rule_id: &str,
        current: &Rule,
        log: &[RulebookCommit],
        versions: &[Option<Value>],
        files_in_scope: usize,
        suppression_count: Option<usize>,
    ) -> Self {
        let mut tolerate_history: Vec<ToleratePoint> = Vec::new();
        let mut strength_trajectory: Vec<StrengthChange> = Vec::new();
        let mut narrowing_churn = 0usize;
        let mut initial_examples: Option<usize> = None;

        let mut prev_strength: Option<String> = None;
        let mut prev_tolerated: Option<u32> = None;
        let mut prev_exclude: Option<Value> = None;
        let mut prev_unsure: Option<Value> = None;
        // The count the previous readable revision held for the rule: none
        // when it was not a tolerate rule there, or not in the rulebook.
        let mut held: Option<u32> = None;

        // Walk oldest -> newest across committed snapshots.
        for (commit, version) in log.iter().zip(versions.iter()).rev() {
            let Some(book) = version.as_ref() else {
                continue;
            };
            let Some(rule_val) = find_rule(book, rule_id) else {
                held = None;
                continue;
            };
            let short = commit.commit[..commit.commit.len().min(12)].to_string();
            let curr_strength = rule_val["strength"]
                .as_str()
                .unwrap_or("should")
                .to_string();
            let curr_tolerated = rule_val["tolerated"].as_u64().map(|n| n as u32);
            // A reason or a date given to an exclusion narrows nothing.
            let curr_exclude = match rule_val.get("exclude") {
                None => Value::Null,
                Some(_) => Value::from(excluded_globs(rule_val)),
            };
            let curr_unsure = Value::from(unsure_entries(rule_val));

            if initial_examples.is_none() {
                initial_examples = Some(json_example_count(rule_val));
                if curr_strength == "tolerate" {
                    if let Some(count) = curr_tolerated {
                        tolerate_history.push(ToleratePoint {
                            count,
                            at: commit.date.clone(),
                            commit: short.clone(),
                            rose: false,
                        });
                    }
                }
            } else {
                if let Some(prev) = &prev_strength {
                    if prev != &curr_strength {
                        strength_trajectory.push(StrengthChange {
                            from: prev.clone(),
                            to: curr_strength.clone(),
                            at: commit.date.clone(),
                            commit: short.clone(),
                        });
                        if prev == "tolerate" && curr_strength == "must" {
                            tolerate_history.push(ToleratePoint {
                                count: 0,
                                at: commit.date.clone(),
                                commit: short.clone(),
                                rose: false,
                            });
                        }
                    }
                }
                if curr_strength == "tolerate" {
                    if let Some(count) = curr_tolerated {
                        if prev_tolerated != Some(count) {
                            tolerate_history.push(ToleratePoint {
                                count,
                                at: commit.date.clone(),
                                commit: short.clone(),
                                rose: held.is_some_and(|held| count > held),
                            });
                        }
                    }
                }
                let exclude_changed = prev_exclude.as_ref() != Some(&curr_exclude);
                let unsure_changed = prev_unsure.as_ref() != Some(&curr_unsure);
                if exclude_changed || unsure_changed {
                    narrowing_churn += 1;
                }
            }

            held = json_tolerated(rule_val);
            prev_strength = Some(curr_strength);
            prev_tolerated = curr_tolerated;
            prev_exclude = Some(curr_exclude);
            prev_unsure = Some(curr_unsure);
        }

        let (total_examples, cited_examples) = current_example_counts(current);
        let added_post_creation = initial_examples
            .map(|initial| total_examples.saturating_sub(initial))
            .unwrap_or(0);

        Self {
            files_in_scope,
            scope_rot: files_in_scope == 0,
            suppression_count,
            tolerate_history,
            narrowing_churn,
            strength_trajectory,
            proof_depth: ProofDepth {
                total_examples,
                added_post_creation,
                cited_examples,
            },
            caught: None,
            fought: Fought {
                exclusions: current.exclude.as_ref().map_or(0, Vec::len),
                narrowing_edits: Narrowing::read(rule_id, versions)
                    .map_or(0, |narrowing| narrowing.edits),
                suppressions: suppression_count,
            },
            escapes: Escapes::of(current),
        }
    }

    /// Keep `rose` only where a parent of the commit held a lower count. The
    /// log lists the commits of merged branches one after another, so a
    /// commit made on a branch from before a count fell follows the fall
    /// without having raised anything.
    pub fn confirm_rises(&mut self, rule_id: &str, project_root: &std::path::Path) {
        for point in self.tolerate_history.iter_mut().filter(|point| point.rose) {
            let parents = [1, 2].map(|parent| format!("{}^{parent}", point.commit));
            let texts = crate::service::rulebook_texts(
                project_root,
                &parents.iter().map(String::as_str).collect::<Vec<_>>(),
            )
            .unwrap_or_default();
            point.rose = texts
                .into_iter()
                .flatten()
                .filter_map(|text| serde_json::from_str::<Value>(&text).ok())
                .filter_map(|book| json_tolerated(find_rule(&book, rule_id)?))
                .any(|held| held < point.count);
        }
    }

    /// One concise, honest summary line for `wh explain`, `wh dash` (`D Metadata`),
    /// and `wh dash --format markdown`.
    pub fn summary_line(&self) -> String {
        let mut parts = Vec::new();
        if self.scope_rot {
            parts.push("0 files in scope (scope rot)".to_string());
        } else {
            parts.push(format!(
                "{} {} in scope",
                self.files_in_scope,
                if self.files_in_scope == 1 {
                    "file"
                } else {
                    "files"
                }
            ));
        }
        if let Some(suppressions) = self.suppression_count {
            parts.push(format!(
                "{suppressions} inline {}",
                if suppressions == 1 {
                    "suppression"
                } else {
                    "suppressions"
                }
            ));
        }
        if !self.tolerate_history.is_empty() {
            let seq = self
                .tolerate_history
                .iter()
                .map(|p| p.count.to_string())
                .collect::<Vec<_>>()
                .join(" -> ");
            if self.tolerate_history.len() == 1 {
                parts.push(format!(
                    "tolerate: {seq} (unchanged since {})",
                    short_date(&self.tolerate_history[0].at)
                ));
            } else {
                parts.push(format!("tolerate: {seq}"));
            }
        }
        if !self.strength_trajectory.is_empty() {
            let mut chain = vec![self.strength_trajectory[0].from.clone()];
            for step in &self.strength_trajectory {
                chain.push(step.to.clone());
            }
            parts.push(format!("strength: {}", chain.join(" -> ")));
        }
        if self.narrowing_churn > 0 {
            parts.push(format!(
                "narrowed {} {}",
                self.narrowing_churn,
                if self.narrowing_churn == 1 {
                    "time"
                } else {
                    "times"
                }
            ));
        }
        let pd = &self.proof_depth;
        if pd.added_post_creation > 0 {
            parts.push(format!(
                "examples: {} (+{} post-creation, {} cited)",
                pd.total_examples, pd.added_post_creation, pd.cited_examples
            ));
        } else {
            parts.push(format!(
                "examples: {} ({} cited)",
                pd.total_examples, pd.cited_examples
            ));
        }
        if let Some(Some(caught)) = &self.caught {
            if caught.count > 0 {
                parts.push(format!(
                    "caught {} in the last {} commits",
                    caught.count, caught.commits_inspected
                ));
            }
        }
        if self.fought.exclusions > 0 {
            parts.push(crate::retire::counted(
                self.fought.exclusions,
                "exclusion",
                "exclusions",
            ));
        }
        if self.escapes.count > 0 {
            parts.push(crate::retire::counted(
                self.escapes.count,
                "example from a correction",
                "examples from corrections",
            ));
        }
        parts.join(" · ")
    }
}

/// Compute trajectories for every rule in `book` in one pass over `versions` and `files`.
pub fn compute_all(
    book: &crate::rulebook::Rulebook,
    log: &[RulebookCommit],
    versions: &[Option<Value>],
    files: &crate::gates::FileSet,
) -> BTreeMap<String, RuleTrajectory> {
    book.rules
        .iter()
        .map(|entry| {
            let id = entry.id.as_str().to_string();
            let in_scope = crate::coverage::files_in_scope_in_fileset(&entry.rule, files);
            let suppressions = crate::suppressions::count_in_fileset(&entry.rule, files);
            let trajectory =
                RuleTrajectory::compute(&id, &entry.rule, log, versions, in_scope, suppressions);
            (id, trajectory)
        })
        .collect()
}

/// How many of a criterion's `anchors` were added after a version of the
/// rulebook first held its question; `None` when no version does. A
/// reworded question counts as a new criterion.
pub fn added_since_asked(
    rule_id: &str,
    question: &str,
    anchors: &[RuleExample],
    versions: &[Option<Value>],
) -> Option<usize> {
    let first = versions.iter().rev().flatten().find_map(|book| {
        find_rule(book, rule_id)?
            .pointer("/enforcer/criteria")?
            .as_array()?
            .iter()
            .find(|criterion| criterion["question"] == question)
    })?;
    let first = first["examples"].as_array().cloned().unwrap_or_default();
    let count = anchors
        .iter()
        .filter(|anchor| {
            !first.iter().any(|held| {
                held["input"] == anchor.input
                    && serde_json::to_value(anchor.expected)
                        .is_ok_and(|expected| held["expected"] == expected)
            })
        })
        .count();
    Some(count)
}

/// The day since when a tolerate rule's count has not fallen: the day of the
/// commit that last set its review date or, when no commit holds that date,
/// `period_start`. `None` when the count has fallen since, when the rule is
/// not a tolerate rule, or when it held no count that early.
pub fn stalled_since(
    rule_id: &str,
    current: &Rule,
    log: &[RulebookCommit],
    versions: &[Option<Value>],
    period_start: Date,
) -> Option<Date> {
    let count = current.tolerated?;
    let review_by = current.review_by?.to_string();
    let day = |commit: &RulebookCommit| commit.date.get(..10)?.parse::<Date>().ok();
    // Newest first, each commit with the rule as it left it.
    let revisions = log
        .iter()
        .zip(versions)
        .filter_map(|(commit, version)| Some((commit, find_rule(version.as_ref()?, rule_id)?)))
        .collect::<Vec<_>>();
    let dated = revisions
        .iter()
        .take_while(|(_, rule)| rule["review_by"].as_str() == Some(&review_by))
        .last();
    let (since, held) = match dated {
        Some((commit, rule)) => (day(commit)?, json_tolerated(rule)?),
        None => {
            let (_, rule) = revisions
                .iter()
                .find(|(commit, _)| day(commit).is_some_and(|day| day <= period_start))?;
            (period_start, json_tolerated(rule)?)
        }
    };
    (count >= held).then_some(since)
}

/// The oldest commit in newest-first `log` whose version of the rulebook
/// holds the rule.
pub fn first_commit<'a>(
    rule_id: &str,
    log: &'a [RulebookCommit],
    versions: &[Option<Value>],
) -> Option<&'a RulebookCommit> {
    log.iter()
        .zip(versions)
        .rev()
        .find(|(_, version)| {
            version
                .as_ref()
                .is_some_and(|book| find_rule(book, rule_id).is_some())
        })
        .map(|(commit, _)| commit)
}

fn find_rule<'a>(book: &'a Value, id: &str) -> Option<&'a Value> {
    book.get("rules")?
        .as_array()?
        .iter()
        .find(|rule| rule.get("id").and_then(Value::as_str) == Some(id))
}

/// The count a tolerate rule holds in a committed rulebook.
fn json_tolerated(rule: &Value) -> Option<u32> {
    (rule["strength"] == "tolerate")
        .then(|| rule["tolerated"].as_u64())
        .flatten()
        .map(|count| count as u32)
}

fn json_example_count(rule: &Value) -> usize {
    if rule.pointer("/enforcer/kind").and_then(Value::as_str) == Some("rubric") {
        rule.pointer("/enforcer/criteria")
            .and_then(Value::as_array)
            .map(|criteria| {
                criteria
                    .iter()
                    .map(|c| {
                        c.get("examples")
                            .and_then(Value::as_array)
                            .map_or(0, Vec::len)
                    })
                    .sum()
            })
            .unwrap_or(0)
    } else {
        rule.get("examples")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    }
}

fn is_cited(example: &RuleExample) -> bool {
    let reason = example.reason.trim();
    !reason.is_empty() && !DEFAULT_REASONS.contains(&reason)
}

fn current_example_counts(rule: &Rule) -> (usize, usize) {
    match &rule.enforcer {
        Enforcer::Rubric { criteria, .. } => {
            let total = criteria.iter().map(|c| c.examples.len()).sum();
            let cited = criteria
                .iter()
                .flat_map(|c| c.examples.iter())
                .filter(|e| is_cited(e))
                .count();
            (total, cited)
        }
        _ => {
            let total = rule.examples.len();
            let cited = rule.examples.iter().filter(|e| is_cited(e)).count();
            (total, cited)
        }
    }
}

fn short_date(iso: &str) -> &str {
    iso.get(..10).unwrap_or(iso)
}
