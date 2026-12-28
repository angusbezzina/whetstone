//! The decision brief for a change in hand (`wh explain --for <paths>` and
//! `wh explain --base <ref>`): the rules that cover the paths, and only the
//! part of the rulebook above them that those rules lead to. The envelope's
//! JSON, the terminal text and `--format markdown` all read this one view,
//! so they cannot drift.
//!
//! Selection, not completeness: a principle is briefed when a covering rule
//! serves it; a trade-off (`yields_to`) when either of its principles is;
//! a campaign when a covering rule or a briefed principle serves it, or a
//! covering rule measures it. Paths no rule reads get a bounded fallback:
//! the purpose and at most [`FALLBACK_PRINCIPLES`] principle statements.
//! Adding to the rulebook something none of that leads to leaves the brief
//! unchanged.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde::Serialize;
use serde_json::{json, Value};

use crate::domain::{Criterion, Enforcer, ProofAllowance, Rule};
use crate::layout::ProjectLayout;
use crate::proof::ProofState;
use crate::rulebook::{PrincipleEntry, RuleEntry, Rulebook};

/// The most principle statements a fallback for unread paths carries.
pub const FALLBACK_PRINCIPLES: usize = 7;

/// What the brief is for: the paths, and the base they changed since when
/// the brief is for a branch.
#[derive(Debug, Clone, Serialize)]
pub struct BriefScope {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BriefPurpose {
    pub statement: String,
    pub rationale: Option<String>,
}

/// A rubric as a host grades a change against it.
#[derive(Debug, Clone, Serialize)]
pub struct BriefRubric {
    pub scope: String,
    pub criteria: Vec<Criterion>,
}

/// One soft rubric applicable to the briefed paths, shaped so a host can
/// grade a diff and emit a `whetstone.rubric-judgement.v1` receipt without a
/// second call.
#[derive(Debug, Clone, Serialize)]
pub struct BriefJudgement {
    pub id: String,
    pub rule: String,
    pub rule_digest: String,
    /// The digest of the scope and criteria alone, which a host records at
    /// judging time and hands back with a calibration.
    pub criteria_digest: String,
    pub statement: String,
    pub rationale: String,
    pub strength: &'static str,
    pub state: &'static str,
    pub scope: String,
    pub criteria: Vec<Criterion>,
    pub answers: [&'static str; 3],
    pub paths: Vec<String>,
    pub exclude: Vec<String>,
    pub matched_paths: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub principle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub campaign: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub owners: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub yields_to: Vec<BriefTradeoff>,
}

/// One active principle trade-off in play: `principle` yields to
/// `yields_to` for `reason`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BriefTradeoff {
    pub principle: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub principle_statement: Option<String>,
    pub yields_to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yields_to_statement: Option<String>,
    pub reason: String,
}

/// Every active `yields_to` trade-off with at least one end in `linked`,
/// sorted deterministically and deduplicated.
pub fn tradeoffs_for_principles(book: &Rulebook, linked: &BTreeSet<&str>) -> Vec<BriefTradeoff> {
    let mut out = Vec::new();
    for entry in &book.principles {
        for yielded in &entry.principle.yields_to {
            if linked.contains(entry.id.as_str()) || linked.contains(yielded.principle.as_str()) {
                out.push(BriefTradeoff {
                    principle: entry.id.as_str().to_string(),
                    principle_statement: Some(entry.principle.statement.clone()),
                    yields_to: yielded.principle.as_str().to_string(),
                    yields_to_statement: book
                        .principle_named(yielded.principle.as_str())
                        .map(|target| target.principle.statement.clone()),
                    reason: yielded.reason.clone(),
                });
            }
        }
    }
    out.sort_by(|left, right| {
        (&left.principle, &left.yields_to).cmp(&(&right.principle, &right.yields_to))
    });
    out.dedup();
    out
}

/// One rule that covers a path: what `wh check` runs on it.
#[derive(Debug, Clone, Serialize)]
pub struct BriefRule {
    pub id: String,
    pub digest: String,
    pub statement: String,
    pub rationale: String,
    pub strength: &'static str,
    pub tolerated: Option<u32>,
    /// How far an agent's fix may edit, when the rule or the rulebook's
    /// defaults name it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit_budget: Option<&'static str>,
    /// `edit_budget` under the name a host read before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sweep_scope: Option<&'static str>,
    /// What happens to the rule's flags, resolved.
    pub when_flagged: super::page::WhenFlaggedView,
    pub validation: &'static str,
    pub proof: ProofState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proof_allowance: Option<ProofAllowance>,
    pub mechanism: String,
    pub command: String,
    pub enforcer: Enforcer,
    pub runs_at: &'static str,
    pub mode: &'static str,
    pub covers: Vec<String>,
    pub chain: Value,
    pub recheck: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rubric: Option<BriefRubric>,
}

/// A trade-off a briefed principle makes: it yields to `target`.
#[derive(Debug, Clone, Serialize)]
pub struct BriefYield {
    pub target: String,
    pub target_statement: Option<String>,
    pub reason: String,
}

/// A trade-off a principle not otherwise briefed makes in favour of a
/// briefed one: `principle` yields to it.
#[derive(Debug, Clone, Serialize)]
pub struct BriefYieldedBy {
    pub principle: String,
    pub statement: String,
    pub reason: String,
}

/// A principle a covering rule serves, in full.
#[derive(Debug, Clone, Serialize)]
pub struct BriefPrinciple {
    pub id: String,
    pub statement: String,
    pub rationale: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub owners: Vec<String>,
    pub yields_to: Vec<BriefYield>,
    /// Pairs whose yielding principle is not briefed, so they are read here
    /// and nowhere else.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub yielded_by: Vec<BriefYieldedBy>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BriefMeasure {
    pub rule: String,
    pub target: u32,
    pub count: Option<u32>,
}

/// An active campaign the covering rules or briefed principles serve, or
/// a covering rule measures.
#[derive(Debug, Clone, Serialize)]
pub struct BriefCampaign {
    pub id: String,
    pub statement: String,
    pub why: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub measures: Vec<BriefMeasure>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BriefStatement {
    pub id: String,
    pub statement: String,
}

/// For paths no rule reads: principle statements (no rationale), bounded,
/// with the count of the rest.
#[derive(Debug, Clone, Serialize)]
pub struct BriefFallback {
    pub principles: Vec<BriefStatement>,
    pub more: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct BriefView {
    pub scope: BriefScope,
    pub purpose: BriefPurpose,
    pub rules: Vec<BriefRule>,
    pub rubrics: Vec<BriefJudgement>,
    pub principles: Vec<BriefPrinciple>,
    pub campaigns: Vec<BriefCampaign>,
    pub unread: Vec<String>,
    pub fallback: Option<BriefFallback>,
}

impl BriefView {
    /// The brief for normalised repository-relative paths.
    pub fn build(book: &Rulebook, layout: &ProjectLayout, scope: BriefScope) -> Self {
        let covering = crate::service::check::rules_covering(book, &scope.paths);
        let rules = covering
            .iter()
            .map(|(entry, covered)| brief_rule(book, layout, entry, covered))
            .collect::<Vec<_>>();
        let rubrics = covering
            .iter()
            .filter_map(|(entry, covered)| brief_judgement(book, entry, covered))
            .collect::<Vec<_>>();
        let linked = covering
            .iter()
            .filter_map(|(entry, _)| book.principle_for(&entry.rule))
            .map(|entry| entry.id.as_str())
            .collect::<BTreeSet<_>>();
        let principles = book
            .principles
            .iter()
            .filter(|entry| linked.contains(entry.id.as_str()))
            .map(|entry| brief_principle(book, entry, &linked))
            .collect::<Vec<_>>();
        let campaigns = book
            .campaigns
            .iter()
            .filter(|entry| entry.campaign.status.is_active())
            .filter(|entry| {
                covering.iter().any(|(rule, _)| {
                    book.campaign_for(&rule.rule)
                        .is_some_and(|served| served.id == entry.id)
                        || entry
                            .campaign
                            .measures
                            .iter()
                            .any(|measure| measure.rule == rule.id)
                }) || book.principles.iter().any(|principle| {
                    linked.contains(principle.id.as_str())
                        && principle.principle.campaign.as_ref() == Some(&entry.id)
                })
            })
            .map(|entry| BriefCampaign {
                id: entry.id.as_str().to_string(),
                statement: entry.campaign.statement.clone(),
                why: entry.campaign.why.clone(),
                measures: entry
                    .campaign
                    .measures
                    .iter()
                    .map(|measure| BriefMeasure {
                        rule: measure.rule.as_str().to_string(),
                        target: measure.target,
                        count: book
                            .rules
                            .iter()
                            .find(|rule| rule.id == measure.rule)
                            .and_then(|rule| Rulebook::held_count(&rule.rule)),
                    })
                    .collect(),
            })
            .collect::<Vec<_>>();
        let unread = scope
            .paths
            .iter()
            .filter(|path| covering.iter().all(|(_, covered)| !covered.contains(path)))
            .cloned()
            .collect::<Vec<_>>();
        let fallback = (!unread.is_empty()).then(|| {
            let held = book
                .principles
                .iter()
                .filter(|entry| !linked.contains(entry.id.as_str()))
                .collect::<Vec<_>>();
            BriefFallback {
                principles: held
                    .iter()
                    .take(FALLBACK_PRINCIPLES)
                    .map(|entry| BriefStatement {
                        id: entry.id.as_str().to_string(),
                        statement: entry.principle.statement.clone(),
                    })
                    .collect(),
                more: held.len().saturating_sub(FALLBACK_PRINCIPLES),
            }
        });
        Self {
            scope,
            purpose: BriefPurpose {
                statement: book.purpose.statement.clone(),
                rationale: book.purpose.rationale.clone(),
            },
            rules,
            rubrics,
            principles,
            campaigns,
            unread,
            fallback,
        }
    }

    /// Whether anything in the brief asks for judgement: a rubric rule, or
    /// a trade-off in play.
    pub fn owes_judgement(&self) -> bool {
        self.rules.iter().any(|rule| rule.rubric.is_some())
            || self.principles.iter().any(|principle| {
                !principle.yields_to.is_empty() || !principle.yielded_by.is_empty()
            })
    }

    /// Every trade-off in play as (yielding, yielded to, reason), each once.
    pub fn tradeoffs(&self) -> Vec<(&str, &str, &str)> {
        let mut pairs = Vec::new();
        for principle in &self.principles {
            for yielded in &principle.yields_to {
                pairs.push((
                    principle.id.as_str(),
                    yielded.target.as_str(),
                    yielded.reason.as_str(),
                ));
            }
            for yielding in &principle.yielded_by {
                pairs.push((
                    yielding.principle.as_str(),
                    principle.id.as_str(),
                    yielding.reason.as_str(),
                ));
            }
        }
        pairs
    }

    /// The scope in words: `3 path(s)` or `the change since main (3 path(s))`.
    fn scope_words(&self) -> String {
        let count = format!("{} path(s)", self.scope.paths.len());
        match &self.scope.base {
            Some(base) => format!("the change since {base} ({count})"),
            None => count,
        }
    }

    /// The terminal text: the rules first, then the decision context they
    /// lead to.
    pub fn text(&self) -> String {
        let mut text = format!(
            "Brief for {}: {} apply.\n",
            self.scope_words(),
            plural_rules(self.rules.len())
        );
        if self.scope.paths.is_empty() {
            text.push_str("Nothing changed, so nothing applies.\n");
        }
        for rule in &self.rules {
            let _ = writeln!(
                text,
                "  {} · {}{} · {}: {}\n    checked by {}: {}\n    chain: {}",
                rule.id,
                rule.strength,
                rule.tolerated
                    .map(|count| format!(" (holds {count})"))
                    .unwrap_or_default(),
                rule.proof.label(),
                rule.statement,
                rule.mechanism,
                rule.command,
                chain_line(&rule.chain)
            );
            if let Some(allowance) = &rule.proof_allowance {
                let _ = writeln!(text, "    {}", allowance.line());
            }
            if let Some(rubric) = &rule.rubric {
                for (index, criterion) in rubric.criteria.iter().enumerate() {
                    let _ = writeln!(text, "    {}. {}", index + 1, criterion.question);
                }
            }
        }
        if !self.principles.is_empty() {
            let _ = writeln!(text, "Principles these rules serve:");
            for principle in &self.principles {
                let _ = writeln!(text, "  {}: {}", principle.id, principle.statement);
                if let Some(rationale) = &principle.rationale {
                    let _ = writeln!(text, "    why: {rationale}");
                }
                for yielded in &principle.yields_to {
                    let _ = writeln!(text, "    yields to {}: {}", yielded.target, yielded.reason);
                }
                for yielding in &principle.yielded_by {
                    let _ = writeln!(
                        text,
                        "    {} yields to it: {}",
                        yielding.principle, yielding.reason
                    );
                }
            }
        }
        if !self.campaigns.is_empty() {
            let _ = writeln!(text, "Campaigns:");
            for campaign in &self.campaigns {
                let _ = writeln!(
                    text,
                    "  {}: {}{}",
                    campaign.id,
                    campaign.statement,
                    measures_words(&campaign.measures)
                );
            }
        }
        if !self.unread.is_empty() {
            let _ = writeln!(text, "No rule reads: {}", self.unread.join(", "));
        }
        if let Some(fallback) = &self.fallback {
            if !fallback.principles.is_empty() {
                let _ = writeln!(text, "Principles held (for what no rule reads):");
                for principle in &fallback.principles {
                    let _ = writeln!(text, "  {}: {}", principle.id, principle.statement);
                }
            }
            if fallback.more > 0 {
                let _ = writeln!(text, "  and {} more: wh for the map", fallback.more);
            }
        }
        let _ = writeln!(text, "Purpose: {}", self.purpose.statement);
        if self.fallback.is_some() {
            if let Some(rationale) = &self.purpose.rationale {
                let _ = writeln!(text, "  why: {rationale}");
            }
        }
        text
    }

    /// The brief as deterministic Markdown: trade-offs before principles,
    /// because they are what a reader cannot infer; each section left out
    /// when it is empty.
    pub fn markdown(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# Decision brief: {}\n", self.scope_words());
        if self.scope.paths.is_empty() {
            out.push_str("Nothing changed, so no rule applies.\n");
            return out;
        }
        let _ = writeln!(out, "## Purpose\n\n{}", inline(&self.purpose.statement));
        if let Some(rationale) = &self.purpose.rationale {
            let _ = writeln!(out, "\nWhy: {}", inline(rationale));
        }
        let tradeoffs = self.tradeoffs();
        if !tradeoffs.is_empty() {
            out.push_str("\n## Trade-offs in play\n\n");
            for (yielding, yielded, reason) in tradeoffs {
                let _ = writeln!(
                    out,
                    "- `{yielding}` yields to `{yielded}`: {}",
                    inline(reason)
                );
            }
        }
        if !self.principles.is_empty() {
            out.push_str("\n## Principles\n\n");
            for principle in &self.principles {
                let tag = match (&principle.category, principle.owners.is_empty()) {
                    (Some(category), false) => {
                        format!(" ({category}, {})", principle.owners.join(", "))
                    }
                    (Some(category), true) => format!(" ({category})"),
                    _ => String::new(),
                };
                let _ = writeln!(
                    out,
                    "- `{}`{tag}: {}",
                    principle.id,
                    inline(&principle.statement)
                );
                if let Some(rationale) = &principle.rationale {
                    let _ = writeln!(out, "  Why: {}", inline(rationale));
                }
            }
        }
        if !self.campaigns.is_empty() {
            out.push_str("\n## Campaigns\n\n");
            for campaign in &self.campaigns {
                let _ = writeln!(
                    out,
                    "- `{}`: {}{}",
                    campaign.id,
                    inline(&campaign.statement),
                    measures_words(&campaign.measures)
                );
            }
        }
        let rubrics = self
            .rules
            .iter()
            .filter_map(|rule| rule.rubric.as_ref().map(|rubric| (rule, rubric)))
            .collect::<Vec<_>>();
        if !rubrics.is_empty() {
            out.push_str(
                "\n## Judgement\n\nA host grades the change against each question (yes, no or unsure); `wh check` never passes or blocks on these.\n",
            );
            for (rule, rubric) in rubrics {
                let _ = writeln!(
                    out,
                    "\n### `{}`: {}\n\nScope: {}\n",
                    rule.id,
                    inline(&rule.statement),
                    inline(&rubric.scope)
                );
                for (index, criterion) in rubric.criteria.iter().enumerate() {
                    let _ = writeln!(out, "{}. {}", index + 1, inline(&criterion.question));
                    if let Some(unsure) = &criterion.unsure {
                        let _ = writeln!(out, "   Unsure when: {}", inline(unsure));
                    }
                }
            }
        }
        let hard = self
            .rules
            .iter()
            .filter(|rule| rule.rubric.is_none())
            .collect::<Vec<_>>();
        if !hard.is_empty() {
            out.push_str("\n## Hard checks\n\n| Rule | Strength | Enforcer | Proof | Recheck |\n| --- | --- | --- | --- | --- |\n");
            for rule in hard {
                let _ = writeln!(
                    out,
                    "| `{}` | {}{} | {} | {}{} | `{}` |",
                    rule.id,
                    rule.strength,
                    rule.tolerated
                        .map(|count| format!(" ({count})"))
                        .unwrap_or_default(),
                    cell(&rule.mechanism),
                    rule.proof.label(),
                    rule.proof_allowance
                        .as_ref()
                        .map(|allowance| format!(". {}", cell(&allowance.line())))
                        .unwrap_or_default(),
                    rule.recheck
                );
            }
        }
        if !self.unread.is_empty() {
            out.push_str("\n## Uncovered paths\n\nNo rule reads: ");
            out.push_str(
                &self
                    .unread
                    .iter()
                    .map(|path| format!("`{path}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            out.push_str(".\n");
            if let Some(fallback) = &self.fallback {
                if !fallback.principles.is_empty() {
                    out.push_str(
                        "\nHold to the purpose and the principles where no rule reaches:\n\n",
                    );
                    for principle in &fallback.principles {
                        let _ = writeln!(
                            out,
                            "- `{}`: {}",
                            principle.id,
                            inline(&principle.statement)
                        );
                    }
                }
                if fallback.more > 0 {
                    let _ = writeln!(
                        out,
                        "\n{} more principle(s): run `wh` for the map.",
                        fallback.more
                    );
                }
            }
        }
        out
    }

    /// The JSON the envelope carries: the rules as before, the briefed
    /// principles and campaigns, and the fallback only when a path is
    /// unread.
    pub fn data(&self) -> Value {
        let resolved = match &self.scope.base {
            Some(base) => json!({"kind": "base", "base": base, "paths": self.scope.paths}),
            None => json!({"kind": "paths", "paths": self.scope.paths}),
        };
        let mut data = json!({
            "target": if self.scope.base.is_some() { "base" } else { "paths" },
            "resolved": resolved,
            "purpose": self.purpose,
            "rules": self.rules,
            "rubrics": self.rubrics,
            "principles": self.principles,
            "campaigns": self.campaigns,
            "unread": self.unread,
            "text": self.text(),
        });
        if let Some(fallback) = &self.fallback {
            data["fallback"] = json!(fallback);
        }
        data
    }
}

fn brief_rule(
    book: &Rulebook,
    layout: &ProjectLayout,
    entry: &RuleEntry,
    covered: &[String],
) -> BriefRule {
    let rule = &entry.rule;
    let proof = crate::proof::read(layout, &entry.id, rule, entry.digest.as_str());
    let (mechanism, command) = crate::gates::mechanism_label(rule);
    let resolved = book.when_flagged(rule);
    let named_budget = (resolved.from.edit_budget != crate::domain::Origin::BuiltIn)
        .then(|| resolved.edit_budget.label());
    BriefRule {
        id: entry.id.as_str().to_string(),
        digest: entry.digest.as_str().to_string(),
        statement: rule.statement.clone(),
        rationale: rule.rationale.clone(),
        strength: rule.strength.label(),
        tolerated: rule.tolerated,
        edit_budget: named_budget,
        sweep_scope: named_budget,
        when_flagged: super::page::when_flagged(rule, &resolved),
        validation: if rule.enforcer.is_rubric() {
            "soft"
        } else {
            "hard"
        },
        proof: proof.state,
        proof_allowance: rule.proof_allowance.clone(),
        mechanism,
        command,
        enforcer: rule.enforcer.as_judged(),
        runs_at: super::runs_at(rule),
        mode: rule.mode.label(),
        covers: covered.to_vec(),
        chain: chain(book, rule),
        recheck: format!("wh check --rule {}", entry.id.as_str()),
        rubric: match &rule.enforcer {
            Enforcer::Rubric {
                scope, criteria, ..
            } => Some(BriefRubric {
                scope: scope.clone(),
                criteria: criteria.clone(),
            }),
            _ => None,
        },
    }
}

fn brief_judgement(
    book: &Rulebook,
    entry: &RuleEntry,
    covered: &[String],
) -> Option<BriefJudgement> {
    let rule = &entry.rule;
    let Enforcer::Rubric {
        scope, criteria, ..
    } = &rule.enforcer
    else {
        return None;
    };
    let category = book.category_for(rule);
    let principle = book.principle_for(rule);
    let yields_to = principle
        .map(|entry| {
            let set = BTreeSet::from([entry.id.as_str()]);
            tradeoffs_for_principles(book, &set)
        })
        .unwrap_or_default();
    Some(BriefJudgement {
        id: entry.id.as_str().to_string(),
        rule: entry.id.as_str().to_string(),
        rule_digest: entry.digest.as_str().to_string(),
        criteria_digest: crate::rulebook::criteria_digest(scope, criteria),
        statement: rule.statement.clone(),
        rationale: rule.rationale.clone(),
        strength: rule.strength.label(),
        state: "needs_judgement",
        scope: scope.clone(),
        criteria: criteria.clone(),
        answers: ["yes", "no", "unsure"],
        paths: rule.paths.clone(),
        exclude: rule.exclusions().into_iter().map(str::to_owned).collect(),
        matched_paths: covered.to_vec(),
        principle: principle.map(|principle| principle.id.as_str().to_string()),
        campaign: book
            .campaign_for(rule)
            .map(|campaign| campaign.id.as_str().to_string()),
        category: category.map(|category| category.id.clone()),
        owner: category.and_then(|category| category.first_owner().map(str::to_string)),
        owners: category
            .map(|category| category.owners.clone())
            .unwrap_or_default(),
        yields_to,
    })
}

fn brief_principle(
    book: &Rulebook,
    entry: &PrincipleEntry,
    linked: &BTreeSet<&str>,
) -> BriefPrinciple {
    let category = entry
        .principle
        .category
        .as_deref()
        .and_then(|id| book.category(id));
    BriefPrinciple {
        id: entry.id.as_str().to_string(),
        statement: entry.principle.statement.clone(),
        rationale: entry.principle.rationale.clone(),
        category: category.map(|category| category.id.clone()),
        owner: category.and_then(|category| category.first_owner().map(str::to_string)),
        owners: category
            .map(|category| category.owners.clone())
            .unwrap_or_default(),
        yields_to: entry
            .principle
            .yields_to
            .iter()
            .map(|yielded| BriefYield {
                target: yielded.principle.as_str().to_string(),
                target_statement: book
                    .principle_named(yielded.principle.as_str())
                    .map(|target| target.principle.statement.clone()),
                reason: yielded.reason.clone(),
            })
            .collect(),
        yielded_by: book
            .principles
            .iter()
            .filter(|other| !linked.contains(other.id.as_str()))
            .flat_map(|other| {
                other
                    .principle
                    .yields_to
                    .iter()
                    .filter(|yielded| yielded.principle == entry.id)
                    .map(|yielded| BriefYieldedBy {
                        principle: other.id.as_str().to_string(),
                        statement: other.principle.statement.clone(),
                        reason: yielded.reason.clone(),
                    })
            })
            .collect(),
    }
}

/// From a rule up to the purpose: the principle it serves, that
/// principle's category and owner, the campaign it serves, and the purpose
/// (also under `mission`, its old name).
pub fn chain(book: &Rulebook, rule: &Rule) -> Value {
    let purpose = json!({"statement": book.purpose.statement, "rationale": book.purpose.rationale});
    json!({
        "principle": book.principle_for(rule).map(|entry| json!({"id": entry.id.as_str(), "statement": entry.principle.statement})),
        "category": book.category_for(rule).map(|category| json!({"id": category.id, "owner": category.first_owner(), "owners": category.owners, "statement": category.statement})),
        "campaign": book.campaign_for(rule).map(|entry| json!({"id": entry.id.as_str(), "statement": entry.campaign.statement})),
        "purpose": purpose,
        "mission": purpose,
    })
}

/// The chain on one line: principle (category, owners), campaign.
fn chain_line(chain: &Value) -> String {
    let mut parts = Vec::new();
    match chain["principle"]["id"].as_str() {
        Some(id) => parts.push(match chain["category"]["id"].as_str() {
            Some(category) => {
                let owners = chain["category"]["owners"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .filter(|joined| !joined.is_empty())
                    .or_else(|| chain["category"]["owner"].as_str().map(str::to_string));
                format!(
                    "{id} ({category}{})",
                    owners
                        .map(|owners| format!(", {owners}"))
                        .unwrap_or_default()
                )
            }
            None => id.to_string(),
        }),
        None => parts.push("no principle".into()),
    }
    if let Some(campaign) = chain["campaign"]["id"].as_str() {
        parts.push(format!("campaign {campaign}"));
    }
    parts.join(" · ")
}

fn measures_words(measures: &[BriefMeasure]) -> String {
    if measures.is_empty() {
        return String::new();
    }
    format!(
        " ({})",
        measures
            .iter()
            .map(|measure| format!(
                "{}: {} -> {}",
                measure.rule,
                measure
                    .count
                    .map_or_else(|| "no count".to_string(), |count| count.to_string()),
                measure.target
            ))
            .collect::<Vec<_>>()
            .join("; ")
    )
}

fn plural_rules(count: usize) -> String {
    format!("{count} rule{}", if count == 1 { "" } else { "s" })
}

/// Text on one Markdown line.
fn inline(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Text in one Markdown table cell.
fn cell(text: &str) -> String {
    inline(text).replace('|', "\\|")
}
