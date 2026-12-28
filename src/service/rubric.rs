//! What `wh change` writes on a rubric besides its criteria: a criterion
//! that graduates into a hard rule (`--graduate`) and a calibration a host
//! measured (`--calibration`). Whetstone judges nothing here: a hard rule
//! takes a criterion only when its own examples prove it.

use std::path::Path;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::date::Date;
use crate::domain::{
    ActorKind, Calibration, CriterionCalibration, Enforcer, ExampleVerdict, Graduated, RecordId,
    Rule, RuleExample, MAX_RULE_EXAMPLES, RUBRIC_CRITERIA,
};
use crate::layout::ProjectLayout;
use crate::proof::{Actual, ProofState};
use crate::rulebook::{self, RetiredEntry, RuleEntry, Rulebook, RULEBOOK_PATH};

use super::ChangeRequest;

/// Why a request that gives `--graduate` or `--calibration` cannot be read.
pub(super) fn misused(request: &ChangeRequest) -> Option<&'static str> {
    let names_a_rule = request.kind == Some(super::ChangeKind::Rule) && request.record_id.is_some();
    if request.graduate.is_some() && !names_a_rule {
        return Some(
            "--graduate moves a criterion into the hard rule --record-id names: wh change --kind rule --record-id <hard rule id> --graduate <rubric rule id>=<N>.",
        );
    }
    let alone = names_a_rule
        && request.content.is_none()
        && request.rationale.is_none()
        && request.definition.is_none()
        && request.rule.is_none()
        && request.hierarchy.is_none()
        && request.serves.is_none()
        && request.source_prose.is_none()
        && request.from_diff.is_none()
        && request.template.is_none();
    (request.calibration.is_some() && !alone).then_some(
        "--calibration is recorded on its own: wh change --kind rule --record-id <rubric rule id> --calibration <file>; make any other edit in its own request.",
    )
}

/// The rubric an edit writes: what graduated and the calibration stay as
/// `current` has them, since only `--graduate` and `--calibration` write
/// them, and only `--graduate` leaves fewer than three criteria.
pub(super) fn kept(enforcer: &mut Enforcer, current: Option<&Rule>) -> Result<(), String> {
    let Enforcer::Rubric {
        criteria,
        graduated,
        calibration,
        ..
    } = enforcer
    else {
        return Ok(());
    };
    let (mut fewest, mut left, mut held) = (*RUBRIC_CRITERIA.start(), Vec::new(), None);
    if let Some(Enforcer::Rubric {
        criteria,
        graduated,
        calibration,
        ..
    }) = current.map(|rule| &rule.enforcer)
    {
        fewest = fewest.min(criteria.len());
        left.clone_from(graduated);
        held.clone_from(calibration);
    }
    if !graduated.is_empty() && *graduated != left {
        return Err(
            "A rubric's graduated criteria are written by --graduate <rubric rule id>=<N>; leave graduated as the rule has it."
                .into(),
        );
    }
    if calibration.is_some() && *calibration != held {
        return Err(
            "A rubric's calibration is written by --calibration <file>; leave calibration as the rule has it."
                .into(),
        );
    }
    if !left.is_empty() && criteria.len() < fewest {
        return Err(format!(
            "An edit leaves this rubric at least {}: graduate one into a hard rule (--graduate), or retire the rubric.",
            crate::retire::counted(fewest, "criterion", "criteria")
        ));
    }
    if criteria
        .iter()
        .flat_map(|criterion| &criterion.examples)
        .filter_map(|anchor| anchor.path.as_deref())
        .any(|path| !crate::domain::safe_relative_path(path))
    {
        return Err("A rubric example's path is repository-relative, as src/lib.rs is.".into());
    }
    *graduated = left;
    *calibration = held;
    Ok(())
}

/// A criterion on its way into a hard rule.
pub(super) struct Graduation {
    rubric: RecordId,
    criterion: usize,
    question: String,
    carried: Vec<Value>,
    not_carried: Vec<Value>,
    before: Value,
    after: After,
}

/// What becomes of a rubric when a criterion leaves it.
enum After {
    /// It holds the criteria that stay.
    Kept(Box<RuleEntry>),
    /// The criterion was its last, so it is retired for this reason.
    Retired(String),
}

/// `<rubric rule id>=<N>`.
fn named(spec: &str) -> Option<(&str, usize)> {
    let (rubric, number) = spec.trim().rsplit_once('=')?;
    let number = number.trim().parse().ok().filter(|number| *number > 0)?;
    Some((rubric.trim(), number))
}

fn verdict(expected: ExampleVerdict) -> &'static str {
    crate::proof::verdict_label(expected)
}

/// Move the criterion `spec` names into `rule`, the hard rule `id` as the
/// request leaves it: the rule with the anchors it carries, proven by its
/// examples, and what becomes of the rubric. With no anchor carried nothing
/// ties the rule to the criterion, so only a person can say that it does.
pub(super) fn graduate(
    layout: &ProjectLayout,
    book: &Rulebook,
    id: &RecordId,
    rule: Rule,
    spec: &str,
    request: &ChangeRequest,
) -> Result<(Rule, Graduation), String> {
    let hard = id.as_str();
    let Some((rubric_id, number)) = named(spec) else {
        return Err(format!(
            "--graduate {spec}: give it as <rubric rule id>=<N>, N the criterion's number from 1."
        ));
    };
    if rule.enforcer.is_rubric() {
        return Err(format!(
            "{hard} is a rubric, and a criterion graduates into a rule a tool checks: name that rule with --record-id."
        ));
    }
    let Some(entry) = book
        .rules
        .iter()
        .find(|entry| entry.id.as_str() == rubric_id)
    else {
        return Err(format!("{rubric_id} is not a rule in {RULEBOOK_PATH}."));
    };
    let Enforcer::Rubric { criteria, .. } = &entry.rule.enforcer else {
        return Err(format!(
            "{rubric_id} is not a rubric, so it has no criterion to graduate."
        ));
    };
    let count = criteria.len();
    let Some(criterion) = criteria.get(number - 1) else {
        return Err(format!(
            "{rubric_id} has {}, numbered from 1; --graduate {spec} names none of them (wh explain {rubric_id}).",
            crate::retire::counted(count, "criterion", "criteria")
        ));
    };

    let (carried, not_carried) = carry(layout, id, &rule, &criterion.examples)?;
    let mut rule = rule;
    for (_, anchor) in &carried {
        let held = rule.examples.iter().any(|example| {
            (&example.input, example.expected, &example.path)
                == (&anchor.input, anchor.expected, &anchor.path)
        });
        if !held {
            rule.examples.push(anchor.clone());
        }
    }
    if rule.examples.len() > MAX_RULE_EXAMPLES {
        return Err(format!(
            "{hard} would hold {} examples with the anchors it takes over, and a rule holds at most {MAX_RULE_EXAMPLES}; trim its older examples first.",
            rule.examples.len()
        ));
    }
    // An allowance is for a rule without proof, which the anchors may give.
    if !rule.lacks_proof() {
        rule.proof_allowance = None;
    }
    let proven = RuleEntry::new(id.clone(), rule).map_err(|error| error.to_string())?;
    let report = crate::proof::run(layout, id, &proven.rule, proven.digest.as_str());
    if report.state != ProofState::Proven {
        let exists = book.rules.iter().any(|entry| entry.id == *id);
        return Err(format!(
            "{hard} is {}, and a criterion graduates only into a rule its examples prove: {} {}",
            report.state.label(),
            report.summary,
            if report.state == ProofState::NoEvidence {
                format!(
                    "Repeat the request with {}",
                    crate::proof::example_flags(&proven.rule, exists)
                )
            } else {
                "Correct the enforcer or the example, then repeat the request.".to_string()
            }
        ));
    }

    if carried.is_empty() && request.actor != ActorKind::Person {
        return Err(format!(
            "{hard} can take no anchor of criterion {number} of {rubric_id}, so nothing shows that it replaces the criterion, and only a person can say that it does: a person must run this. Or give the criterion an anchor {hard} can run (--from-diff <commit> --append-criterion {number}). {}",
            crate::service::agent_note(request.agent_reason.as_deref())
        ));
    }

    let graduation = Graduation {
        rubric: entry.id.clone(),
        criterion: number,
        question: criterion.question.clone(),
        carried: carried
            .iter()
            .map(|(number, anchor)| anchor_json(*number, anchor))
            .collect(),
        not_carried: not_carried
            .iter()
            .map(|(number, anchor, why)| {
                let mut value = anchor_json(*number, anchor);
                value["why"] = json!(why);
                value
            })
            .collect(),
        after: without(entry, number, id, carried.len())?,
        before: rulebook::rule_value(entry),
    };
    Ok((proven.rule, graduation))
}

/// An anchor with its number in the criterion.
type Numbered = (usize, RuleExample);
/// One the hard rule does not take, with why.
type LeftOut = (usize, RuleExample, String);

/// The anchors the hard rule can run, each with its number, and the others
/// with why. An anchor the rule judges the other way refuses the request.
fn carry(
    layout: &ProjectLayout,
    id: &RecordId,
    rule: &Rule,
    anchors: &[RuleExample],
) -> Result<(Vec<Numbered>, Vec<LeftOut>), String> {
    let mut runnable = Vec::new();
    let mut left = Vec::new();
    for (index, anchor) in anchors.iter().enumerate() {
        let why = match &anchor.path {
            None => "It names no path, so it is prose and no tool can read it.",
            Some(path) if !crate::domain::safe_relative_path(path) => {
                "Its path is not repository-relative."
            }
            Some(_) if !rule.can_run(anchor) => {
                "The rule runs a command that reads a project, not a single file."
            }
            Some(_) => {
                runnable.push((index + 1, anchor.clone()));
                continue;
            }
        };
        left.push((index + 1, anchor.clone(), why.to_string()));
    }
    if runnable.is_empty() {
        return Ok((runnable, left));
    }
    let trial = RuleEntry::new(
        id.clone(),
        Rule {
            examples: runnable.iter().map(|(_, anchor)| anchor.clone()).collect(),
            ..rule.clone()
        },
    )
    .map_err(|error| error.to_string())?;
    let report = crate::proof::run(layout, id, &trial.rule, trial.digest.as_str());
    let mut carried = Vec::new();
    for ((number, anchor), run) in runnable.into_iter().zip(&report.examples) {
        if run.holds {
            carried.push((number, anchor));
        } else if run.actual == Actual::Unknown {
            left.push((number, anchor, run.detail.clone()));
        } else {
            return Err(format!(
                "Anchor {number} of the criterion ({}) is to {}, and {} says {}: {} Correct the rule, or the anchor when it is wrong, then repeat the request.",
                anchor.path.as_deref().unwrap_or_default(),
                verdict(anchor.expected),
                id.as_str(),
                run.actual.label(),
                run.detail
            ));
        }
    }
    left.sort_by_key(|(number, _, _)| *number);
    Ok((carried, left))
}

fn anchor_json(number: usize, anchor: &RuleExample) -> Value {
    let mut value = json!(anchor);
    value["anchor"] = json!(number);
    value
}

/// The rubric without criterion `number`, which `hard` took, its
/// calibration renumbered with the criteria that stay; or, when none stays,
/// why the rubric is retired.
fn without(
    entry: &RuleEntry,
    number: usize,
    hard: &RecordId,
    carried: usize,
) -> Result<After, String> {
    let mut rule = entry.rule.clone();
    let Enforcer::Rubric {
        criteria,
        graduated,
        calibration,
        ..
    } = &mut rule.enforcer
    else {
        return Err(format!("{} is not a rubric.", entry.id.as_str()));
    };
    graduated.push(Graduated {
        question: criteria.remove(number - 1).question,
        rule: hard.clone(),
        anchors_carried: u32::try_from(carried).ok(),
    });
    if criteria.is_empty() {
        let mut rules = Vec::new();
        for left in graduated.iter() {
            if !rules.contains(&left.rule.as_str()) {
                rules.push(left.rule.as_str());
            }
        }
        let vouched = graduated
            .iter()
            .filter(|left| left.anchors_carried == Some(0))
            .map(|left| format!("\"{}\"", left.question))
            .collect::<Vec<_>>();
        let vouched = if vouched.is_empty() {
            String::new()
        } else {
            format!(
                " With no anchor carried, on a person's word: {}.",
                vouched.join(", ")
            )
        };
        return Ok(After::Retired(format!(
            "Every criterion graduated into a hard rule: {}.{vouched}",
            rules.join(", ")
        )));
    }
    if let Some(held) = calibration {
        held.criteria.retain(|counted| counted.criterion != number);
        for counted in &mut held.criteria {
            if counted.criterion > number {
                counted.criterion -= 1;
            }
        }
        if held.criteria.is_empty() {
            *calibration = None;
        }
    }
    RuleEntry::new(entry.id.clone(), rule)
        .map(|entry| After::Kept(Box::new(entry)))
        .map_err(|error| error.to_string())
}

impl Graduation {
    pub(super) fn rubric(&self) -> &str {
        self.rubric.as_str()
    }

    /// Write the rubric's side of it into `book`.
    pub(super) fn apply(&self, book: &mut Rulebook) {
        book.rules.retain(|entry| entry.id != self.rubric);
        match &self.after {
            After::Kept(entry) => book.rules.push(entry.as_ref().clone()),
            After::Retired(reason) => book.retired.push(RetiredEntry {
                id: self.rubric.clone(),
                reason: reason.clone(),
            }),
        }
    }

    pub(super) fn line(&self, hard: &str) -> String {
        format!(
            "Criterion {} of {} ({}) graduates into {hard}: {} carried, {} not carried.{}{}",
            self.criterion,
            self.rubric(),
            self.question,
            crate::retire::counted(self.carried.len(), "anchor", "anchors"),
            self.not_carried.len(),
            if self.carried.is_empty() {
                format!(" No anchor was carried, so {hard} is held to be the criterion's replacement on your word.")
            } else {
                String::new()
            },
            if matches!(self.after, After::Retired(_)) {
                " It was the last, so the rubric is retired."
            } else {
                ""
            }
        )
    }

    /// `data.graduation`.
    pub(super) fn data(&self, hard: &str) -> Value {
        let (after, retired_reason) = match &self.after {
            After::Kept(entry) => (rulebook::rule_value(entry), None),
            After::Retired(reason) => (Value::Null, Some(reason)),
        };
        let mut data = json!({
            "rule": hard,
            "rubric": self.rubric(),
            "criterion": self.criterion,
            "question": self.question,
            "carried": self.carried,
            "not_carried": self.not_carried,
            "rubric_retired": retired_reason.is_some(),
            "diff": {"before": self.before, "after": after},
        });
        if let Some(reason) = retired_reason {
            data["retired_reason"] = json!(reason);
        }
        data
    }
}

/// A calibration as a host hands it over.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CalibrationFile {
    #[serde(default)]
    date: Option<Date>,
    judge: String,
    samples: u32,
    criteria: Vec<CriterionCalibration>,
    /// The rule's digest when it was judged.
    #[serde(default)]
    rule_digest: Option<String>,
    /// The digest of the scope and criteria when they were judged.
    #[serde(default)]
    criteria_digest: Option<String>,
}

/// The rubric with the calibration `file` holds. `held` is the rule as the
/// rulebook has it.
pub(super) fn calibrated(
    file: &Path,
    id: &str,
    held: Option<&RuleEntry>,
    today: Date,
) -> Result<Rule, String> {
    let Some(held) = held else {
        return Err(format!("{id} is not a rule in {RULEBOOK_PATH}."));
    };
    let shown = file.display();
    let mut rule = held.rule.clone();
    let Enforcer::Rubric {
        scope,
        criteria,
        calibration,
        ..
    } = &mut rule.enforcer
    else {
        return Err(format!(
            "{id} is not a rubric: its examples prove it, so it needs no calibration (wh check --fixtures --rule {id})."
        ));
    };
    let text = std::fs::read_to_string(file)
        .map_err(|error| format!("--calibration {shown} could not be read: {error}."))?;
    let given: CalibrationFile = serde_json::from_str(&text).map_err(|error| {
        format!("--calibration {shown} is not a calibration: {error}. It holds judge, samples and criteria ({{criterion, agree, disagree, flags, flags_confirmed, unsure}}, whole numbers), and optionally date, rule_digest and criteria_digest.")
    })?;
    let asked = rulebook::criteria_digest(scope, criteria);
    if let Some(digest) = given
        .criteria_digest
        .as_ref()
        .filter(|digest| **digest != asked)
    {
        return Err(format!(
            "--calibration {shown} judged other criteria than {id} asks now: its criteria_digest is {digest} and the rubric's is {asked}. Calibrate the rubric as it is now."
        ));
    }
    if let Some(digest) = &given.rule_digest {
        if digest != held.digest.as_str() {
            return Err(format!(
                "--calibration {shown} judged another revision of {id}: its rule_digest is {digest} and the rule's is {}. When only something other than its scope and criteria changed since, give the criteria_digest handed out with the rubric instead of rule_digest; otherwise calibrate the rubric as it is now.",
                held.digest.as_str()
            ));
        }
    }
    if let Some(counted) = given
        .criteria
        .iter()
        .find(|counted| !(1..=criteria.len()).contains(&counted.criterion))
    {
        return Err(format!(
            "--calibration {shown} counts criterion {}, and {id} has {}, numbered from 1.",
            counted.criterion,
            crate::retire::counted(criteria.len(), "criterion", "criteria")
        ));
    }
    *calibration = Some(Box::new(Calibration {
        date: given.date.unwrap_or(today),
        criteria_digest: asked,
        judge: given.judge.trim().to_string(),
        samples: given.samples,
        criteria: given.criteria,
    }));
    rule.validate()
        .map_err(|error| format!("--calibration {shown}: {error}."))?;
    Ok(rule)
}
