//! The rules owed a person's decision: a should or tolerate rule is a trial,
//! and past its review date someone promotes, tightens, extends or retires
//! it; an exclusion of any rule past its last day is renewed or dropped.
//! [`owed`] is the list every surface shares, read from the rulebook
//! alone; [`DecisionsView`] adds, for `wh explain decisions`, the raw facts
//! to decide on. Nothing here is a score, and nothing decides.

use std::fmt::Write as _;

use serde::Serialize;

use super::trajectory::RuleTrajectory;
use crate::date::Date;
use crate::domain::{Enforcer, Exclusion, Rule, Strength};
use crate::rulebook::Rulebook;
use crate::service::check::history::{HistoryReport, LastFlaggedNote};
use crate::service::quote;

/// How many commits the tighten command replays.
const TIGHTEN_WINDOW: usize = 50;

/// Why a rule is owed a decision, as a stable word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionReason {
    /// Its review date is past.
    ReviewDate,
    /// One of its exclusions is past its last day, and still excludes.
    ExpiredExclusion,
}

/// When a should or tolerate rule is to be decided by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Review {
    pub review_by: Date,
    /// Why the date was last moved later.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_note: Option<String>,
    /// Days since the date, once it is past.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days_overdue: Option<i64>,
}

impl Review {
    pub fn of(rule: &Rule, today: Date) -> Option<Self> {
        Some(Self {
            review_by: rule.review_by?,
            review_note: rule.review_note.clone(),
            days_overdue: rule.review_overdue(today),
        })
    }

    /// The date as a line, marked when a decision is owed, with why it last
    /// moved.
    pub fn line(&self) -> String {
        let note = self
            .review_note
            .as_ref()
            .map(|note| format!(" (moved later: {note})"))
            .unwrap_or_default();
        match self.days_overdue {
            Some(days) => format!(
                "Decision owed: review date {}, {days} {} ago{note}",
                self.review_by,
                if days == 1 { "day" } else { "days" }
            ),
            None => format!("Decide by {}{note}", self.review_by),
        }
    }
}

/// One complete command for each outcome; what only a person can say is a
/// quoted `<placeholder>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionCommands {
    /// Null for a must rule, which blocks already, and for a rubric rule,
    /// which never blocks.
    pub promote: Option<String>,
    pub tighten: String,
    /// Null when the review date is not past.
    pub extend: Option<String>,
    pub retire: String,
    /// Give every expired exclusion a later last day, keeping its reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub renew_exclusions: Option<String>,
    /// Take every expired exclusion off the rule and keep the others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_exclusions: Option<String>,
}

/// A rule owed a decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Decision {
    pub id: String,
    pub strength: &'static str,
    /// The enforcer's kind.
    pub enforcer: &'static str,
    pub reasons: Vec<DecisionReason>,
    pub review_by: Option<Date>,
    pub days_overdue: Option<i64>,
    /// The exclusions past their last day.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub expired_exclusions: Vec<Exclusion>,
    /// The date the extend command moves the review to, and the renew
    /// command the exclusions.
    pub extend_to: Date,
    pub commands: DecisionCommands,
    /// What the tighten command can narrow.
    pub tighten_note: &'static str,
}

/// The rules in `book` owed a decision on `today`, by id.
pub fn owed(book: &Rulebook, today: Date) -> Vec<Decision> {
    let extend_to = today.plus_days(book.review_period());
    let mut owed = book
        .rules
        .iter()
        .filter_map(|entry| {
            let rule = &entry.rule;
            let days_overdue = rule.review_overdue(today);
            let expired = expired(rule, today);
            let reasons = days_overdue
                .map(|_| DecisionReason::ReviewDate)
                .into_iter()
                .chain((!expired.is_empty()).then_some(DecisionReason::ExpiredExclusion))
                .collect::<Vec<_>>();
            (!reasons.is_empty()).then(|| Decision {
                id: entry.id.as_str().to_string(),
                strength: rule.strength.label(),
                enforcer: rule.enforcer.kind(),
                reasons,
                review_by: rule.review_by,
                days_overdue,
                extend_to,
                commands: commands(entry.id.as_str(), rule, today, extend_to),
                expired_exclusions: expired,
                tighten_note: tighten_note(rule),
            })
        })
        .collect::<Vec<_>>();
    owed.sort_by(|left, right| left.id.cmp(&right.id));
    owed
}

/// The rule's exclusions past their last day on `today`.
pub fn expired(rule: &Rule, today: Date) -> Vec<Exclusion> {
    rule.expired_exclusions(today)
        .into_iter()
        .cloned()
        .collect()
}

/// The expired exclusions as a line; none for an empty list.
pub fn expired_line(expired: &[Exclusion]) -> Option<String> {
    let named = expired.iter().map(Exclusion::line).collect::<Vec<_>>();
    (!named.is_empty()).then(|| {
        format!(
            "Decision owed: {} past {} last day: {}",
            if named.len() == 1 {
                "1 exclusion is".to_string()
            } else {
                format!("{} exclusions are", named.len())
            },
            if named.len() == 1 { "its" } else { "their" },
            named.join(", ")
        )
    })
}

/// The command that takes these globs off the rule and keeps its other
/// exclusions, each with its reason and date.
pub fn drop_exclusions(id: &str, rule: &Rule, globs: &[&str]) -> String {
    let kept = rule
        .exclusions()
        .into_iter()
        .filter(|held| !globs.contains(held))
        .map(|held| format!(" --exclude {}", quote(held)))
        .collect::<String>();
    format!(
        "wh change --kind rule --record-id {id}{}",
        if kept.is_empty() {
            " --exclude none"
        } else {
            &kept
        }
    )
}

fn commands(id: &str, rule: &Rule, today: Date, extended: Date) -> DecisionCommands {
    let expired = rule
        .expired_exclusions(today)
        .into_iter()
        .map(|entry| entry.glob.as_str())
        .collect::<Vec<_>>();
    let edit = format!("wh change --kind rule --record-id {id}");
    let promoted = Rule {
        strength: Strength::Must,
        ..rule.clone()
    };
    // `--exclude` replaces the rule's list, so what it holds is said again.
    let held = rule
        .exclusions()
        .into_iter()
        .map(|glob| format!("--exclude {} ", quote(glob)))
        .collect::<String>();
    DecisionCommands {
        promote: (!rule.enforcer.is_rubric() && rule.strength != Strength::Must).then(|| {
            let proof = if promoted.lacks_proof() {
                format!(" {}", crate::proof::example_flags(&promoted, true))
            } else {
                String::new()
            };
            format!("{edit} --strength must{proof}")
        }),
        tighten: format!(
            "{edit} {held}--exclude '<glob>' --preview{}",
            if rule.enforcer.runs_staged() {
                format!(" --history {TIGHTEN_WINDOW}")
            } else {
                String::new()
            }
        ),
        extend: rule
            .review_overdue(today)
            .map(|_| format!("{edit} --review-by {extended} --review-reason '<why>'")),
        retire: format!("wh change --retire {id} --rationale '<why>'"),
        renew_exclusions: (!expired.is_empty()).then(|| {
            let renewed = expired
                .iter()
                .map(|glob| format!("--renew-exclude {} ", quote(glob)))
                .collect::<String>();
            format!("{edit} {renewed}--exclude-until {extended}")
        }),
        drop_exclusions: (!expired.is_empty()).then(|| drop_exclusions(id, rule, &expired)),
    }
}

fn tighten_note(rule: &Rule) -> &'static str {
    match &rule.enforcer {
        Enforcer::Ast { .. } => "leave out paths it should not read (--exclude), read fewer (--path) or narrow the pattern (--ast)",
        Enforcer::Rubric { .. } => "leave out paths it should not read (--exclude), read fewer (--path), reword the criteria hosts misjudge (--rubric-scope with every --criterion) or move one into a hard rule (--graduate)",
        _ => "leave out paths it should not read (--exclude), read fewer (--path) or narrow what its command reports",
    }
}

/// A rule owed a decision, with the facts to decide on: raw numbers from Git
/// and the repository, each null when it cannot be read.
#[derive(Debug, Clone, Serialize)]
pub struct DecisionFacts {
    #[serde(flatten)]
    pub decision: Decision,
    pub statement: String,
    pub review_note: Option<String>,
    /// Days since the commit that first held the rule.
    pub age_days: Option<i64>,
    pub trajectory: RuleTrajectory,
    /// True for a tolerate rule past its review date whose count has not
    /// fallen since `stalled_since`; absent otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stalled: bool,
    /// The day the review date was last set or, when no commit says, the
    /// day one review period before today.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stalled_since: Option<Date>,
    pub last_flagged: Option<LastFlaggedNote>,
    /// Why the rule is worth retiring, when it is.
    pub retire_candidate: Option<crate::retire::Candidate>,
    /// For a rubric rule: each criterion's anchors and calibration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rubric: Option<super::rubric::RubricFacts>,
    /// The replay `--history` asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<HistoryReport>,
}

/// What `wh explain decisions` shows.
#[derive(Debug, Clone, Serialize)]
pub struct DecisionsView {
    pub today: Date,
    pub decisions: Vec<DecisionFacts>,
}

impl DecisionFacts {
    /// The facts as lines, in the order every rendering shows them.
    fn lines(&self) -> Vec<String> {
        let decision = &self.decision;
        let mut lines = Vec::new();
        if let Some(review_by) = decision.review_by {
            lines.push(
                Review {
                    review_by,
                    review_note: self.review_note.clone(),
                    days_overdue: decision.days_overdue,
                }
                .line(),
            );
        }
        lines.extend(expired_line(&decision.expired_exclusions));
        lines.push(match self.age_days {
            Some(1) => "Age: 1 day".into(),
            Some(days) => format!("Age: {days} days"),
            None => "Age: not committed yet".into(),
        });
        lines.push(format!("Trajectory: {}", self.trajectory.summary_line()));
        if let Some(since) = self.stalled_since {
            lines.push(format!(
                "Stalled: the tolerated count has not fallen since {since}"
            ));
        }
        if let Some(note) = &self.last_flagged {
            lines.push(note.line());
        }
        if let Some(rubric) = &self.rubric {
            lines.extend(rubric.lines());
        }
        if let Some(candidate) = &self.retire_candidate {
            lines.push(format!("Worth retiring: {}", candidate.why));
        }
        if let Some(history) = &self.history {
            lines.push(format!("History: {}", history.summary_line()));
        }
        lines
    }

    /// Each outcome with its command.
    fn outcomes(&self) -> Vec<(&'static str, &str)> {
        let commands = &self.decision.commands;
        [
            ("Promote", commands.promote.as_deref()),
            ("Tighten", Some(commands.tighten.as_str())),
            ("Extend", commands.extend.as_deref()),
            ("Renew the exclusions", commands.renew_exclusions.as_deref()),
            ("Drop the exclusions", commands.drop_exclusions.as_deref()),
            ("Retire", Some(commands.retire.as_str())),
        ]
        .into_iter()
        .filter_map(|(outcome, command)| Some((outcome, command?)))
        .collect()
    }
}

impl DecisionsView {
    pub fn summary(&self) -> String {
        match self.decisions.len() {
            0 => format!("No rule is owed a decision on {}.", self.today),
            1 => format!("1 rule is owed a decision on {}.", self.today),
            count => format!("{count} rules are owed a decision on {}.", self.today),
        }
    }

    pub fn text(&self) -> String {
        let mut out = format!("{}\n", self.summary());
        for facts in &self.decisions {
            let decision = &facts.decision;
            let _ = writeln!(
                out,
                "\n{} ({}, {}): {}",
                decision.id, decision.strength, decision.enforcer, facts.statement
            );
            for line in facts.lines() {
                let _ = writeln!(out, "  {line}");
            }
            for (outcome, command) in facts.outcomes() {
                let _ = writeln!(out, "  {outcome}: {command}");
                if outcome == "Tighten" {
                    let _ = writeln!(out, "    ({})", decision.tighten_note);
                }
            }
        }
        out
    }

    pub fn markdown(&self) -> String {
        let mut out = format!("# Decisions owed\n\n{}\n", self.summary());
        for facts in &self.decisions {
            let decision = &facts.decision;
            let _ = writeln!(
                out,
                "\n## `{}`\n\n{} (`{}`, `{}`)\n",
                decision.id, facts.statement, decision.strength, decision.enforcer
            );
            for line in facts.lines() {
                let _ = writeln!(out, "- {line}");
            }
            for (outcome, command) in facts.outcomes() {
                let _ = writeln!(out, "- {outcome}: `{command}`");
                if outcome == "Tighten" {
                    let _ = writeln!(out, "  - To narrow it, {}.", decision.tighten_note);
                }
            }
        }
        out
    }
}
