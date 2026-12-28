//! What Git and the rulebook say of a rubric: the anchors of each criterion,
//! where they came from, and the last calibration a person recorded. Raw
//! counts for a person deciding whether a criterion can become a hard rule;
//! Whetstone judges nothing and scores nothing.

use serde::Serialize;
use serde_json::Value;

use super::trajectory::added_since_asked;
use crate::date::Date;
use crate::domain::{Calibration, CriterionCalibration, Enforcer, Graduated, Rule};
use crate::retire::counted;

/// The anchors from real changes at which a criterion is worth reading for
/// a pattern a hard rule could hold.
pub const ANCHORS_TO_READ: usize = 3;

/// Whether the rubric's calibration still says something about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CalibrationState {
    /// None is recorded.
    Never,
    /// The scope or the criteria changed since it was measured.
    Stale,
    Current,
}

/// A rubric's calibration, without its counts per criterion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CalibrationFacts {
    pub state: CalibrationState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<Date>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub judge: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub samples: Option<u32>,
}

/// One criterion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CriterionFacts {
    /// Its number in the rubric, from 1.
    pub criterion: usize,
    pub question: String,
    pub anchors: usize,
    /// The anchors a correction added.
    pub escaped: usize,
    /// The anchors added after the criterion was first committed; null
    /// before it is.
    pub added_later: Option<usize>,
    /// Its counts in the recorded calibration, stale or not.
    pub calibration: Option<CriterionCalibration>,
    /// True when its anchors may show a pattern a hard rule could hold:
    /// [`ANCHORS_TO_READ`] or more came from real changes, or a current
    /// calibration found no disagreement and no flag. Absent otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub read_for_pattern: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RubricFacts {
    pub calibration: CalibrationFacts,
    pub criteria: Vec<CriterionFacts>,
    /// The criteria a hard rule took over.
    pub graduated: Vec<Graduated>,
}

fn calibration_facts(calibration: Option<&Calibration>, digest: &str) -> CalibrationFacts {
    CalibrationFacts {
        state: match calibration {
            None => CalibrationState::Never,
            Some(held) if held.criteria_digest == digest => CalibrationState::Current,
            Some(_) => CalibrationState::Stale,
        },
        date: calibration.map(|held| held.date),
        judge: calibration.map(|held| held.judge.clone()),
        samples: calibration.map(|held| held.samples),
    }
}

impl RubricFacts {
    /// Read from the rule and newest-first `versions` of the rulebook;
    /// `None` for a rule that is not a rubric.
    pub fn read(rule_id: &str, rule: &Rule, versions: &[Option<Value>]) -> Option<Self> {
        let Enforcer::Rubric {
            scope,
            criteria,
            graduated,
            calibration,
        } = &rule.enforcer
        else {
            return None;
        };
        let held = calibration.as_deref();
        let calibration =
            calibration_facts(held, &crate::rulebook::criteria_digest(scope, criteria));
        let criteria = criteria
            .iter()
            .enumerate()
            .map(|(index, criterion)| {
                let escaped = criterion
                    .examples
                    .iter()
                    .filter(|anchor| anchor.escaped.is_some())
                    .count();
                let counts = held
                    .and_then(|held| {
                        held.criteria
                            .iter()
                            .find(|counted| counted.criterion == index + 1)
                    })
                    .cloned();
                let never_discriminates = calibration.state == CalibrationState::Current
                    && counts
                        .as_ref()
                        .is_some_and(|counted| counted.disagree == 0 && counted.flags == 0);
                CriterionFacts {
                    criterion: index + 1,
                    question: criterion.question.clone(),
                    anchors: criterion.examples.len(),
                    escaped,
                    added_later: added_since_asked(
                        rule_id,
                        &criterion.question,
                        &criterion.examples,
                        versions,
                    ),
                    calibration: counts,
                    read_for_pattern: escaped >= ANCHORS_TO_READ || never_discriminates,
                }
            })
            .collect();
        Some(Self {
            calibration,
            criteria,
            graduated: graduated.clone(),
        })
    }

    /// The facts as lines: the calibration, each criterion, and what
    /// graduated.
    pub fn lines(&self) -> Vec<String> {
        let measured = |facts: &CalibrationFacts| {
            format!(
                "{} judged by {} on {}",
                counted(
                    facts.samples.unwrap_or_default() as usize,
                    "sample",
                    "samples"
                ),
                facts.judge.as_deref().unwrap_or_default(),
                facts.date.map(|date| date.to_string()).unwrap_or_default()
            )
        };
        let mut lines = vec![match self.calibration.state {
            CalibrationState::Never => "Calibration: never".to_string(),
            CalibrationState::Current => {
                format!("Calibration: current, {}", measured(&self.calibration))
            }
            CalibrationState::Stale => format!(
                "Calibration: stale, {}; the rubric changed since",
                measured(&self.calibration)
            ),
        }];
        for facts in &self.criteria {
            let mut line = format!(
                "Criterion {}: {} {}, {} from corrections, {}",
                facts.criterion,
                facts.question,
                counted(facts.anchors, "anchor", "anchors"),
                facts.escaped,
                match facts.added_later {
                    Some(count) => format!("{count} added since it was written"),
                    None => "not committed yet".to_string(),
                }
            );
            if let Some(counts) = &facts.calibration {
                line.push_str(&format!(
                    "; calibration: {} agree, {} disagree, {} of {} confirmed, {} unsure",
                    counts.agree,
                    counts.disagree,
                    counts.flags_confirmed,
                    counted(counts.flags as usize, "flag", "flags"),
                    counts.unsure
                ));
            }
            if facts.read_for_pattern {
                line.push_str("; read its anchors for a pattern a hard rule could hold");
            }
            lines.push(line);
        }
        for left in &self.graduated {
            lines.push(format!(
                "Graduated to {}: {}{}",
                left.rule.as_str(),
                left.question,
                match left.anchors_carried {
                    None => String::new(),
                    Some(0) => " (no anchor carried; replaced on a person's word)".into(),
                    Some(count) => format!(
                        " ({} carried)",
                        crate::retire::counted(count as usize, "anchor", "anchors")
                    ),
                }
            ));
        }
        lines
    }
}
