//! Rule v2 (`whetstone.rule.v2`): one statement, one strength, exactly one
//! enforcer, labelled examples and a source.

use serde::{Deserialize, Serialize};

use super::{require_text, safe_relative_path, DomainError, RecordId};
use crate::date::Date;

pub const RULE_SCHEMA_V2: &str = "whetstone.rule.v2";
pub const MAX_RULE_EXAMPLES: usize = 32;
pub const MAX_RULE_LIST_ITEMS: usize = 32;
/// Where a repository keeps its script enforcers.
pub const SCRIPTS_DIR: &str = "whetstone/checks/";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    /// Blocks the commit, push or CI check: nothing but a mechanical pass
    /// passes it.
    Must,
    /// Flags, never blocks the gate, and becomes a scan finding.
    Should,
    /// Arrives on code that already breaks it: the rule holds its
    /// tolerated count of breaks, and blocks only a rise above it.
    Tolerate,
}

impl Strength {
    pub fn label(self) -> &'static str {
        match self {
            Self::Must => "must",
            Self::Should => "should",
            Self::Tolerate => "tolerate",
        }
    }

    /// Whether a failure blocks the gate: must always, tolerate above its
    /// count.
    pub fn blocks(self) -> bool {
        matches!(self, Self::Must | Self::Tolerate)
    }
}

/// The most criteria a rubric is written with, and the fewest. One whose
/// criteria graduated into hard rules holds fewer.
pub const RUBRIC_CRITERIA: std::ops::RangeInclusive<usize> = 3..=7;
const MAX_RUBRIC_SCOPE: usize = 200;
const MAX_RUBRIC_QUESTION: usize = 300;
const MAX_RUBRIC_UNSURE: usize = 300;
const MAX_RUBRIC_EXAMPLE_INPUT: usize = 1500;
const MAX_RUBRIC_EXAMPLE_REASON: usize = 300;

/// One question of a rubric, answered yes, no or unsure, with examples of
/// a change that passes it and one that it flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Criterion {
    pub question: String,
    /// When the judge answers unsure rather than yes or no.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsure: Option<String>,
    pub examples: Vec<RuleExample>,
}

/// A question that left the rubric, and the hard rule that took it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graduated {
    pub question: String,
    pub rule: RecordId,
    /// How many of its anchors the hard rule took as examples. With none,
    /// only the person who graduated it holds that the rule replaces it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchors_carried: Option<u32>,
}

/// How a host's judge compared with people on a set of changes: whole
/// numbers a person commits, measured outside Whetstone, which ran no judge
/// and holds no single verdict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calibration {
    pub date: Date,
    /// The digest of the scope and criteria that were judged
    /// ([`crate::rulebook::criteria_digest`]); once the rubric's own differs,
    /// the calibration is stale.
    pub criteria_digest: String,
    /// The judge that was measured, by the name the host gives it.
    pub judge: String,
    /// The changes judged.
    pub samples: u32,
    pub criteria: Vec<CriterionCalibration>,
}

/// One criterion's counts in a [`Calibration`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CriterionCalibration {
    /// The criterion's number in the rubric, from 1.
    pub criterion: usize,
    /// The changes on which the judge and the person agreed.
    pub agree: u32,
    pub disagree: u32,
    /// The changes the judge flagged, and those of them a person confirmed.
    pub flags: u32,
    pub flags_confirmed: u32,
    /// The changes the judge gave no answer for.
    pub unsure: u32,
}

impl Calibration {
    fn validate(&self) -> Result<(), DomainError> {
        if !one_line(&self.judge) {
            return Err(DomainError::InvalidField(
                "a rubric calibration names its judge in one line of at most 200 bytes",
            ));
        }
        super::ContentDigest::new(self.criteria_digest.as_str())?;
        if self.samples == 0 || self.criteria.is_empty() {
            return Err(DomainError::InvalidField(
                "a rubric calibration counts at least one sample of at least one criterion",
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for counted in &self.criteria {
            if !(1..=*RUBRIC_CRITERIA.end()).contains(&counted.criterion)
                || !seen.insert(counted.criterion)
            {
                return Err(DomainError::InvalidField(
                    "a rubric calibration counts each criterion once, by its number",
                ));
            }
            let counts = [
                counted.agree,
                counted.disagree,
                counted.flags,
                counted.unsure,
            ];
            if counts.iter().any(|count| *count > self.samples) {
                return Err(DomainError::InvalidField(
                    "no count of a rubric calibration is over its samples",
                ));
            }
            if counted.flags_confirmed > counted.flags {
                return Err(DomainError::InvalidField(
                    "a rubric calibration confirms at most the flags it counts",
                ));
            }
        }
        Ok(())
    }
}

/// The one mechanical check that holds a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Enforcer {
    /// A tree-sitter query; a match is a violation.
    Ast {
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
    },
    /// A native linter code, read from the linter's structured output.
    Lint { tool: String, code: String },
    /// A formatter in check mode.
    Formatter { tool: String },
    /// A test command, run without a shell.
    Test { command: String },
    /// A validator command, run without a shell.
    Validator { command: String },
    /// Soft validation: a rubric a host judges. Whetstone runs nothing for
    /// it, keeps no verdict, never passes it and never blocks on it.
    Rubric {
        /// What of a change the rubric judges.
        scope: String,
        criteria: Vec<Criterion>,
        /// The criteria a hard rule took over, in the order they left.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        graduated: Vec<Graduated>,
        /// The last calibration recorded.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        calibration: Option<Box<Calibration>>,
    },
}

impl Enforcer {
    /// The command line it starts: every enforcer but an AST query.
    pub fn command(&self) -> Option<&str> {
        match self {
            Self::Ast { .. } | Self::Rubric { .. } => None,
            Self::Lint { tool, .. } | Self::Formatter { tool } => Some(tool),
            Self::Test { command } | Self::Validator { command } => Some(command),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Ast { .. } => "ast",
            Self::Lint { .. } => "lint",
            Self::Formatter { .. } => "formatter",
            Self::Test { .. } => "test",
            Self::Validator { .. } => "validator",
            Self::Rubric { .. } => "rubric",
        }
    }

    /// Whether this is soft validation, judged by a host.
    pub fn is_rubric(&self) -> bool {
        matches!(self, Self::Rubric { .. })
    }

    /// The enforcer as a host reads it before it judges: a rubric without
    /// the criteria that left it and without what its judge was measured at.
    pub fn as_judged(&self) -> Self {
        match self {
            Self::Rubric {
                scope, criteria, ..
            } => Self::Rubric {
                scope: scope.clone(),
                criteria: criteria.clone(),
                graduated: Vec::new(),
                calibration: None,
            },
            other => other.clone(),
        }
    }

    /// Whether pre-commit runs the enforcer on the staged index: an AST
    /// query reads only file contents, and a script reads only the staged
    /// files it is given.
    pub fn runs_staged(&self) -> bool {
        matches!(self, Self::Ast { .. }) || self.is_script()
    }

    /// Whether this is a repository script under `whetstone/checks/`: a
    /// validator or test command that names one. Scripts read the in-scope
    /// file list (`WH_PATHS`).
    pub fn is_script(&self) -> bool {
        self.script().is_some()
    }

    /// The repository path of the `whetstone/checks/` script a validator or
    /// test command names first, when it names one.
    pub fn script(&self) -> Option<&str> {
        match self {
            Self::Validator { command } | Self::Test { command } => command
                .split(|character: char| character.is_whitespace() || character == '&')
                .map(|token| {
                    token
                        .trim_matches(|character| character == '\'' || character == '"')
                        .trim_start_matches("./")
                })
                .find(|token| token.starts_with(SCRIPTS_DIR)),
            _ => None,
        }
    }

    fn validate(&self) -> Result<(), DomainError> {
        match self {
            Self::Ast { query, language } => {
                require_text(query)?;
                if let Some(language) = language {
                    require_text(language)?;
                }
                Ok(())
            }
            Self::Lint { tool, code } => {
                require_text(tool)?;
                require_text(code)
            }
            Self::Formatter { tool } => require_text(tool),
            Self::Test { command } | Self::Validator { command } => require_text(command),
            Self::Rubric {
                scope,
                criteria,
                graduated,
                calibration,
            } => {
                require_text(scope)?;
                if scope.chars().count() > MAX_RUBRIC_SCOPE {
                    return Err(DomainError::InvalidField(
                        "a rubric scope is at most 200 characters",
                    ));
                }
                if criteria.is_empty()
                    || criteria.len() > *RUBRIC_CRITERIA.end()
                    || criteria.len() + graduated.len() < *RUBRIC_CRITERIA.start()
                {
                    return Err(DomainError::InvalidField(
                        "a rubric has three to seven criteria, less those that graduated",
                    ));
                }
                for left in graduated {
                    require_text(&left.question)?;
                }
                if let Some(calibration) = calibration {
                    calibration.validate()?;
                }
                for criterion in criteria {
                    require_text(&criterion.question)?;
                    if criterion.question.chars().count() > MAX_RUBRIC_QUESTION {
                        return Err(DomainError::InvalidField(
                            "a rubric criterion question is at most 300 characters",
                        ));
                    }
                    if let Some(unsure) = &criterion.unsure {
                        require_text(unsure)?;
                        if unsure.chars().count() > MAX_RUBRIC_UNSURE {
                            return Err(DomainError::InvalidField(
                                "a rubric unsure note is at most 300 characters",
                            ));
                        }
                    }
                    let has = |verdict| {
                        criterion
                            .examples
                            .iter()
                            .any(|example| example.expected == verdict)
                    };
                    if !has(ExampleVerdict::Pass) || !has(ExampleVerdict::Flag) {
                        return Err(DomainError::InvalidField(
                            "every rubric criterion has a pass example and a flag example",
                        ));
                    }
                    for example in &criterion.examples {
                        require_text(&example.input)?;
                        require_text(&example.reason)?;
                        example.validate_escaped()?;
                        if example.input.chars().count() > MAX_RUBRIC_EXAMPLE_INPUT {
                            return Err(DomainError::InvalidField(
                                "a rubric example input is at most 1500 characters",
                            ));
                        }
                        if example.reason.chars().count() > MAX_RUBRIC_EXAMPLE_REASON {
                            return Err(DomainError::InvalidField(
                                "a rubric example reason is at most 300 characters",
                            ));
                        }
                        if example.fixture.is_some() {
                            return Err(DomainError::InvalidField(
                                "a rubric example is its input; a fixture directory is for a command enforcer",
                            ));
                        }
                    }
                }
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExampleVerdict {
    /// The rule holds for this input.
    Pass,
    /// The rule is broken by this input.
    Flag,
}

/// A labelled example that defines the rule: an input the enforcer should
/// flag or pass, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleExample {
    pub input: String,
    pub expected: ExampleVerdict,
    pub reason: String,
    /// The file name the input stands for (it picks the language and the
    /// token or surface parser), for example `src/app.css`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// For a command enforcer: a repository directory holding a small
    /// project the rule's command runs in (by convention
    /// `whetstone/fixtures/<rule>/<name>/`). The command's verdict there is
    /// the example's actual verdict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixture: Option<String>,
    /// For an example a correction added, because the rule had missed what
    /// a reviewer corrected: the commit it came from (its full id), or
    /// [`ESCAPED_IN_A_PATCH`] for a patch file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escaped: Option<String>,
}

const MAX_REASON: usize = 200;

/// Days from the day a should or tolerate rule is written to the day it is
/// to be decided by, when the rulebook names none.
pub const DEFAULT_REVIEW_DAYS: u32 = 30;
pub const MAX_REVIEW_DAYS: u32 = 365;

/// Whether `reason` is one line of text, at most 200 bytes.
fn one_line(reason: &str) -> bool {
    !reason.trim().is_empty() && reason.len() <= MAX_REASON && !reason.contains(['\n', '\r'])
}

/// What an example's `escaped` says when the correction was a patch file,
/// which names no commit.
pub const ESCAPED_IN_A_PATCH: &str = "patch";

impl RuleExample {
    fn validate_escaped(&self) -> Result<(), DomainError> {
        let commit = |text: &str| {
            matches!(text.len(), 40 | 64)
                && text
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        };
        match self.escaped.as_deref() {
            Some(text) if text != ESCAPED_IN_A_PATCH && !commit(text) => {
                Err(DomainError::InvalidField(
                    "an example's escaped is the full id of the commit its correction came from, or the word patch",
                ))
            }
            _ => Ok(()),
        }
    }
}

/// A path or glob a rule never applies to and, when someone said so, why
/// and until when. One with neither is written as the plain glob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exclusion {
    pub glob: String,
    /// One line: why the rule does not apply there.
    pub reason: Option<String>,
    /// The last day it is meant to hold; only with a reason. After it the
    /// exclusion is named as expired and still excludes.
    pub until: Option<Date>,
}

impl Exclusion {
    pub fn expired(&self, today: Date) -> bool {
        self.until.is_some_and(|until| until < today)
    }

    /// The glob with its reason and date, when it has them.
    pub fn line(&self) -> String {
        match (&self.reason, self.until) {
            (Some(reason), Some(until)) => format!("{} (until {until}: {reason})", self.glob),
            (Some(reason), None) => format!("{} ({reason})", self.glob),
            (None, _) => self.glob.clone(),
        }
    }

    fn validate(&self) -> Result<(), DomainError> {
        if self.reason.is_none() && self.until.is_some() {
            return Err(DomainError::InvalidField(
                "an exclusion with an until date gives its reason",
            ));
        }
        if self
            .reason
            .as_deref()
            .is_some_and(|reason| !one_line(reason))
        {
            return Err(DomainError::InvalidField(
                "an exclusion's reason is one line of at most 200 bytes",
            ));
        }
        Ok(())
    }
}

impl From<String> for Exclusion {
    fn from(glob: String) -> Self {
        Self {
            glob,
            reason: None,
            until: None,
        }
    }
}

impl From<&str> for Exclusion {
    fn from(glob: &str) -> Self {
        Self::from(glob.to_string())
    }
}

/// An exclusion's object form in the file.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReasonedExclusion {
    glob: String,
    reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    until: Option<Date>,
}

impl Serialize for Exclusion {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.reason {
            None => serializer.serialize_str(&self.glob),
            Some(reason) => ReasonedExclusion {
                glob: self.glob.clone(),
                reason: reason.clone(),
                until: self.until,
            }
            .serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Exclusion {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Exclusion;
            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a glob, or an object with a glob, a reason and an until date")
            }
            fn visit_str<E>(self, glob: &str) -> Result<Exclusion, E> {
                Ok(glob.into())
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                map: A,
            ) -> Result<Exclusion, A::Error> {
                let given = ReasonedExclusion::deserialize(
                    serde::de::value::MapAccessDeserializer::new(map),
                )?;
                Ok(Exclusion {
                    glob: given.glob,
                    reason: Some(given.reason),
                    until: given.until,
                })
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// A must rule's leave to block without proof: until when, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProofAllowance {
    /// The last day it holds.
    pub until: Date,
    /// One line: why the rule blocks before its examples prove it.
    pub reason: String,
}

impl ProofAllowance {
    /// The allowance in words.
    pub fn line(&self) -> String {
        format!("May block unproven until {}: {}", self.until, self.reason)
    }

    pub fn expired(&self, today: Date) -> bool {
        self.until < today
    }

    pub(crate) fn validate(&self) -> Result<(), DomainError> {
        if !one_line(&self.reason) {
            return Err(DomainError::InvalidField(
                "a proof_allowance reason is one line of at most 200 bytes",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleSourceKind {
    /// Derived from the mission.
    Mission,
    /// Derived from a principle record.
    Principle,
    /// Written by the owner.
    Owner,
    /// One of Whetstone's starter rules.
    Starter,
    /// Compiled from prose guidance (the reference is `file:line`).
    Prose,
    /// Drafted from a finding that keeps coming back (the reference is
    /// `rule@location`).
    Finding,
    /// Imported from a rule pack (the reference is `pack@version`).
    Pack,
}

impl RuleSourceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mission => "mission",
            Self::Principle => "principle",
            Self::Owner => "owner",
            Self::Starter => "starter",
            Self::Prose => "prose",
            Self::Finding => "finding",
            Self::Pack => "pack",
        }
    }
}

/// Where a rule came from, with provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleSource {
    pub kind: RuleSourceKind,
    /// The principle id, starter id or other reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Exact files or commits read to derive the rule (never executed).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provenance: Vec<super::EvidenceRef>,
    /// The guidance sentence the rule was drafted from: where it was and
    /// what it said, so the prose it replaces can be named once the rule is
    /// proven. Independent of `kind`: a rule may serve a principle and still
    /// come from a sentence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prose: Option<Box<ProseSource>>,
}

/// Where in a repository's prose a rule came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProseSource {
    /// The repository-relative file.
    pub path: String,
    /// The 1-based line the sentence starts on.
    pub line: usize,
    /// The 1-based line it ends on, when that is a later line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<usize>,
    /// The sentence as written (list markers and emphasis removed).
    pub text: String,
}

impl ProseSource {
    /// The last line the sentence is on.
    pub fn last_line(&self) -> usize {
        self.end_line.unwrap_or(self.line).max(self.line)
    }

    /// `path:line` or `path:line-end`.
    pub fn reference(&self) -> String {
        if self.last_line() > self.line {
            format!("{}:{}-{}", self.path, self.line, self.last_line())
        } else {
            format!("{}:{}", self.path, self.line)
        }
    }
}

impl RuleSource {
    pub fn owner() -> Self {
        Self {
            kind: RuleSourceKind::Owner,
            reference: None,
            provenance: Vec::new(),
            prose: None,
        }
    }
}

/// What an agent may do with a below-must rule's flags, narrowest first.
/// Narrowest is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentReach {
    /// The agent only posts and asks.
    #[default]
    Discuss,
    /// A person approves the exact plan first.
    ConfirmFirst,
    /// A mechanical fix the agent may open as a draft PR.
    DraftPr,
    /// The widest: the host may open the fix and hand it to its own merge
    /// gate with no person, when its own guards pass. Only a proven rule
    /// with a mechanical enforcer takes it.
    Merge,
}

impl AgentReach {
    pub fn label(self) -> &'static str {
        match self {
            Self::Discuss => "discuss",
            Self::ConfirmFirst => "confirm_first",
            Self::DraftPr => "draft_pr",
            Self::Merge => "merge",
        }
    }

    /// The agent's reach, narrowest first.
    pub fn reach(self) -> u8 {
        match self {
            Self::Discuss => 0,
            Self::ConfirmFirst => 1,
            Self::DraftPr => 2,
            Self::Merge => 3,
        }
    }
}

/// How far an agent's fix of a rule's flag may edit, narrowest first.
/// Absent on a rule means `flagged_lines_only`. Only a person widens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditBudget {
    /// Only the flagged lines themselves may be edited.
    #[default]
    FlaggedLinesOnly,
    /// Mechanical edits confined to the same file.
    SameFileMechanical,
    /// Deleting an unused or prohibited symbol and its local bindings.
    DeleteSymbol,
    /// Edits that may span multiple files.
    CrossFile,
}

impl EditBudget {
    pub fn label(self) -> &'static str {
        match self {
            Self::FlaggedLinesOnly => "flagged_lines_only",
            Self::SameFileMechanical => "same_file_mechanical",
            Self::DeleteSymbol => "delete_symbol",
            Self::CrossFile => "cross_file",
        }
    }

    /// The edit budget's reach, narrowest first.
    pub fn reach(self) -> u8 {
        match self {
            Self::FlaggedLinesOnly => 0,
            Self::SameFileMechanical => 1,
            Self::DeleteSymbol => 2,
            Self::CrossFile => 3,
        }
    }
}

/// How urgent a rule's findings are when neither it nor the rulebook's
/// defaults name a priority: the middle of 0 (most urgent) to 4.
pub const DEFAULT_PRIORITY: u8 = 2;
pub const MAX_PRIORITY: u8 = 4;
const MAX_UNSURE: usize = 16;

/// Where a rule's own flags are doubtful: a flag on one of `paths` (globs),
/// or whose flagged text matches `matching`, is reported `unsure` with the
/// reason, so a scan parks it until a person raises it, unless the flag is
/// on one of `exclude` (globs). It never covers every flag; a rule that
/// doubts all its flags is a rule to demote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unsure {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// Paths (globs) the entry never covers, whatever `paths` or `matching`
    /// say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<String>,
    /// A regular expression over the flagged line (or the failure message).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matching: Option<String>,
    /// One line: why the check cannot tell whether such a flag is real.
    pub reason: String,
}

impl Unsure {
    fn validate(&self) -> Result<(), DomainError> {
        let reason = self.reason.trim();
        if reason.is_empty() || reason.len() > 200 || reason.contains('\n') {
            return Err(DomainError::InvalidField(
                "an unsure reason is one line of at most 200 bytes",
            ));
        }
        if self.paths.is_empty() && self.matching.is_none() {
            return Err(DomainError::InvalidField(
                "an unsure entry names paths or a matching pattern; one that covers every flag is a rule to demote",
            ));
        }
        bounded_paths(&self.paths)?;
        bounded_paths(&self.exclude)?;
        if covers_everything(&self.paths) {
            return Err(DomainError::InvalidField(
                "an unsure path covers every flag; a rule that doubts all its flags is a rule to demote",
            ));
        }
        if let Some(pattern) = &self.matching {
            let regex = regex::Regex::new(pattern).map_err(|_| {
                DomainError::InvalidField("an unsure pattern is not a valid regular expression")
            })?;
            if regex.is_match("") {
                return Err(DomainError::InvalidField(
                    "an unsure pattern matches every flag; a rule that doubts all its flags is a rule to demote",
                ));
            }
        }
        Ok(())
    }

    /// Whether a flag on `path` (when it names one) with `text` is doubtful.
    pub fn covers(&self, path: Option<&str>, text: &str) -> bool {
        if path.is_some_and(|path| any_matches(&self.exclude, path)) {
            return false;
        }
        let on_path = path.is_some_and(|path| any_matches(&self.paths, path));
        let matched = self
            .matching
            .as_deref()
            .and_then(|pattern| regex::Regex::new(pattern).ok())
            .is_some_and(|regex| regex.is_match(text));
        on_path || matched
    }
}

/// What a rule's `exclude` is when the rule has none: generated code, which no
/// person edits, is out of scope unless the rule says `exclude: []`.
pub const DEFAULT_EXCLUDE: &[&str] = &["**/generated/**"];

/// What a rule checks: the whole tree it applies to, or only what a change
/// touched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleMode {
    /// Every check runs the rule, and its flags in a scan become findings.
    #[default]
    Tree,
    /// Only a check against a base (pre-push, `wh check --ci --base`) runs
    /// the rule; a scan counts its flags and files no finding.
    Change,
}

impl RuleMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Change => "change",
        }
    }

    pub fn is_tree(&self) -> bool {
        *self == Self::Tree
    }
}

/// How a scan groups a rule's flags into findings: one per file, or one per
/// crate or package (the nearest directory above the file holding a
/// `Cargo.toml` or a `package.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Batch {
    ByFile,
    ByCrate,
}

impl Batch {
    pub fn label(self) -> &'static str {
        match self {
            Self::ByFile => "by-file",
            Self::ByCrate => "by-crate",
        }
    }
}

/// What happens to a rule's flags: what an agent may do with them, how far
/// its fix may edit, how urgent they are, how they are grouped and where
/// they are doubtful. An absent member inherits ([`Rule::resolved`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WhenFlagged {
    /// Only a person widens it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents_may: Option<AgentReach>,
    /// Only a person widens it; invalid on a rubric.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_budget: Option<EditBudget>,
    /// 0 (most urgent) to 4. A person's priority downstream still wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
    /// Absent means one finding per flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<Batch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsure: Vec<Unsure>,
}

impl WhenFlagged {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn validate(&self) -> Result<(), DomainError> {
        if self
            .priority
            .is_some_and(|priority| priority > MAX_PRIORITY)
        {
            return Err(DomainError::InvalidField(
                "when_flagged.priority is a whole number from 0 (most urgent) to 4",
            ));
        }
        if self.unsure.len() > MAX_UNSURE {
            return Err(DomainError::InvalidField(
                "a rule has at most 16 when_flagged.unsure entries",
            ));
        }
        for unsure in &self.unsure {
            unsure.validate()?;
        }
        Ok(())
    }
}

/// Each member of `when_flagged` and the flat names earlier files gave it,
/// newest first.
pub const WHEN_FLAGGED_FLAT_NAMES: [(&str, &[&str]); 5] = [
    ("agents_may", &["agents_may", "sweep"]),
    ("edit_budget", &["edit_budget", "sweep_scope"]),
    ("priority", &["sweep_priority"]),
    ("batch", &["batch"]),
    ("unsure", &["sweep_unsure"]),
];

/// A JSON value read as `serde_json::Value` is, except that an object that
/// names a key twice is refused: reading through a `Value` would otherwise
/// keep the last silently, where reading straight into a struct refuses it.
pub struct UniqueKeys(pub serde_json::Value);

impl<'de> Deserialize<'de> for UniqueKeys {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = serde_json::Value;
            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a JSON value")
            }
            fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
                Ok(value.into())
            }
            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
                Ok(value.into())
            }
            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
                Ok(value.into())
            }
            fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E> {
                Ok(value.into())
            }
            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
                Ok(value.into())
            }
            fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
                Ok(value.into())
            }
            fn visit_none<E>(self) -> Result<Self::Value, E> {
                Ok(serde_json::Value::Null)
            }
            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(serde_json::Value::Null)
            }
            fn visit_some<D: serde::Deserializer<'de>>(
                self,
                deserializer: D,
            ) -> Result<Self::Value, D::Error> {
                UniqueKeys::deserialize(deserializer).map(|value| value.0)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut items = Vec::new();
                while let Some(UniqueKeys(item)) = seq.next_element()? {
                    items.push(item);
                }
                Ok(items.into())
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut object = serde_json::Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if object.contains_key(&key) {
                        return Err(serde::de::Error::custom(format!("duplicate field `{key}`")));
                    }
                    let UniqueKeys(value) = map.next_value()?;
                    object.insert(key, value);
                }
                Ok(object.into())
            }
        }
        deserializer.deserialize_any(Visitor).map(UniqueKeys)
    }
}

/// Move a rule object's flat fields under `when_flagged`. A member stated
/// twice, under any two of its names, is refused naming both.
pub fn nest_when_flagged(
    rule: &mut serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    use serde_json::Value;
    let given = |value: Option<&Value>| value.is_some_and(|value| !value.is_null());
    let mut moved = Vec::new();
    for (member, flat) in WHEN_FLAGGED_FLAT_NAMES {
        let mut names = Vec::new();
        if given(rule.get("when_flagged").and_then(|block| block.get(member))) {
            names.push(format!("when_flagged.{member}"));
        }
        names.extend(
            flat.iter()
                .filter(|name| given(rule.get(**name)))
                .map(|name| (*name).to_string()),
        );
        if let [first, second, ..] = names.as_slice() {
            return Err(format!(
                "states when_flagged.{member} twice, as `{first}` and `{second}`; keep `when_flagged.{member}`"
            ));
        }
        for name in flat {
            if let Some(value) = rule.remove(*name) {
                if !value.is_null() {
                    moved.push((member, value));
                }
            }
        }
    }
    if moved.is_empty() {
        return Ok(());
    }
    let block = rule
        .entry("when_flagged")
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if block.is_null() {
        *block = Value::Object(serde_json::Map::new());
    }
    if let Some(block) = block.as_object_mut() {
        for (member, value) in moved {
            block.insert(member.to_string(), value);
        }
    }
    Ok(())
}

/// The rulebook's own `defaults.when_flagged`: what a rule that names none
/// of these inherits before the built-in values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlagDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents_may: Option<AgentReach>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_budget: Option<EditBudget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
}

impl FlagDefaults {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if self
            .priority
            .is_some_and(|priority| priority > MAX_PRIORITY)
        {
            return Err(DomainError::InvalidField(
                "defaults.when_flagged.priority is a whole number from 0 (most urgent) to 4",
            ));
        }
        Ok(())
    }
}

/// An edit's value for a `when_flagged` member: a value, or `default` to
/// drop the one held so it inherits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OrDefault<T> {
    Value(T),
    Default(DefaultWord),
}

/// The word `default` in an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultWord {
    Default,
}

impl<T: Copy> OrDefault<T> {
    pub const DEFAULT: Self = Self::Default(DefaultWord::Default);

    /// The value an edit leaves held: `None` for `default`.
    pub fn held(self) -> Option<T> {
        match self {
            Self::Value(value) => Some(value),
            Self::Default(_) => None,
        }
    }
}

/// Where a resolved value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Rule,
    Defaults,
    BuiltIn,
}

impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Defaults => "defaults",
            Self::BuiltIn => "built_in",
        }
    }

    /// Whether the rule states the value itself.
    pub fn is_own(self) -> bool {
        self == Self::Rule
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Origins {
    pub agents_may: Origin,
    pub edit_budget: Origin,
    pub priority: Origin,
}

/// What happens to a rule's flags once its own values, the rulebook's
/// defaults and the built-in values are read in that order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolved {
    pub agents_may: AgentReach,
    pub edit_budget: EditBudget,
    pub priority: u8,
    pub from: Origins,
}

/// Rule record v2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct Rule {
    pub schema: String,
    pub statement: String,
    pub rationale: String,
    pub strength: Strength,
    /// For a tolerate rule: the count of breaks it holds, which only falls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerated: Option<u32>,
    pub enforcer: Enforcer,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<RuleExample>,
    /// For a must rule: how long it may block before its examples prove it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof_allowance: Option<ProofAllowance>,
    /// For a should or tolerate rule: the last day before a person owes it a
    /// decision (promote, tighten, extend or retire).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_by: Option<Date>,
    /// Why `review_by` was last moved later, in one line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_note: Option<String>,
    pub source: RuleSource,
    /// The campaign the rule serves: one the rulebook holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign: Option<super::RecordId>,
    /// Repository paths or globs the rule applies to; empty means everywhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// Repository paths or globs the rule never applies to, whatever `paths`
    /// says. Absent means [`DEFAULT_EXCLUDE`]; an empty list excludes
    /// nothing, so the file keeps the difference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude: Option<Vec<Exclusion>>,
    /// Whether the rule checks the tree or only a change; absent means tree.
    #[serde(default, skip_serializing_if = "RuleMode::is_tree")]
    pub mode: RuleMode,
    /// What happens to the rule's flags; absent members inherit.
    #[serde(default, skip_serializing_if = "WhenFlagged::is_empty")]
    pub when_flagged: WhenFlagged,
}

impl<'de> Deserialize<'de> for Rule {
    /// Reads the flat names earlier files gave `when_flagged`'s members.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let UniqueKeys(mut value) = UniqueKeys::deserialize(deserializer)?;
        if let Some(object) = value.as_object_mut() {
            nest_when_flagged(object).map_err(serde::de::Error::custom)?;
        }
        Rule::deserialize(value).map_err(serde::de::Error::custom)
    }
}

impl Serialize for Rule {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Rule::serialize(self, serializer)
    }
}

impl Rule {
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.schema != RULE_SCHEMA_V2 {
            return Err(DomainError::InvalidField(
                "rule schema must be whetstone.rule.v2",
            ));
        }
        require_text(&self.statement)?;
        require_text(&self.rationale)?;
        self.enforcer.validate()?;
        match (self.strength, self.tolerated) {
            (Strength::Tolerate, None) => {
                return Err(DomainError::InvalidField(
                    "a tolerate rule carries its tolerated count",
                ))
            }
            (Strength::Must | Strength::Should, Some(_)) => {
                return Err(DomainError::InvalidField(
                    "only a tolerate rule carries a tolerated count",
                ))
            }
            _ => {}
        }
        if self.enforcer.is_rubric() {
            if self.strength != Strength::Should {
                return Err(DomainError::InvalidField(
                    "a rubric rule is should: a host judges it, so it never blocks and has no count",
                ));
            }
            if !self.examples.is_empty() {
                return Err(DomainError::InvalidField(
                    "a rubric rule's examples are its criteria's",
                ));
            }
            let flagged = &self.when_flagged;
            if flagged.batch.is_some() || !flagged.unsure.is_empty() {
                return Err(DomainError::InvalidField(
                    "a rubric rule files no flags, so it has no when_flagged.batch and no when_flagged.unsure",
                ));
            }
            if flagged.agents_may == Some(AgentReach::Merge) {
                return Err(DomainError::InvalidField(
                    "a rubric rule cannot take when_flagged.agents_may merge: no tool proves its fix",
                ));
            }
            if flagged.edit_budget.is_some() {
                return Err(DomainError::InvalidField(
                    "a rubric rule files no findings, so it cannot take a when_flagged.edit_budget",
                ));
            }
        }
        if let Some(allowance) = &self.proof_allowance {
            if self.strength != Strength::Must {
                return Err(DomainError::InvalidField(
                    "only a must rule carries a proof_allowance",
                ));
            }
            allowance.validate()?;
        }
        if self.strength == Strength::Must
            && (self.review_by.is_some() || self.review_note.is_some())
        {
            return Err(DomainError::InvalidField(
                "a must rule carries no review_by and no review_note",
            ));
        }
        if self
            .review_note
            .as_deref()
            .is_some_and(|note| !one_line(note))
        {
            return Err(DomainError::InvalidField(
                "a review_note is one line of at most 200 bytes",
            ));
        }
        if self.examples.len() > MAX_RULE_EXAMPLES {
            return Err(DomainError::InvalidField("a rule has at most 32 examples"));
        }
        for example in &self.examples {
            require_text(&example.input)?;
            require_text(&example.reason)?;
            example.validate_escaped()?;
            if let Some(path) = &example.path {
                if !safe_relative_path(path) {
                    return Err(DomainError::InvalidField(
                        "example paths must be repository-relative",
                    ));
                }
            }
            if let Some(fixture) = &example.fixture {
                if !safe_relative_path(fixture.trim_end_matches('/')) || fixture.contains('\\') {
                    return Err(DomainError::InvalidField(
                        "an example's fixture is a directory inside the repository",
                    ));
                }
                if matches!(self.enforcer, Enforcer::Ast { .. }) {
                    return Err(DomainError::InvalidField(
                        "an AST rule's example is its input; a fixture directory is for a command enforcer",
                    ));
                }
            }
        }
        bounded_paths(&self.paths)?;
        if let Some(exclude) = &self.exclude {
            let globs = self
                .exclusions()
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>();
            bounded_paths(&globs)?;
            exclude.iter().try_for_each(Exclusion::validate)?;
            if covers_everything(&globs) {
                return Err(DomainError::InvalidField(
                    "an exclude path covers every file; a rule that applies nowhere is a rule to retire",
                ));
            }
        }
        if let Some(reference) = &self.source.reference {
            require_text(reference)?;
        }
        self.when_flagged.validate()
    }

    /// Whether the rule blocks with nothing to show that it can tell a break
    /// from its absence: a must rule a tool checks, without both a flag and a
    /// pass example its enforcer can run. Whether the examples it has behave
    /// is [`crate::proof`]'s to say.
    pub fn lacks_proof(&self) -> bool {
        self.strength == Strength::Must
            && !self.enforcer.is_rubric()
            && !self.missing_examples().is_empty()
    }

    /// The rule's examples: its own, or a rubric's criteria's.
    pub fn all_examples(&self) -> impl Iterator<Item = &RuleExample> {
        let criteria = match &self.enforcer {
            Enforcer::Rubric { criteria, .. } => criteria.as_slice(),
            _ => &[],
        };
        self.examples
            .iter()
            .chain(criteria.iter().flat_map(|criterion| &criterion.examples))
    }

    /// [`Rule::all_examples`], to change.
    pub fn all_examples_mut(&mut self) -> impl Iterator<Item = &mut RuleExample> {
        let criteria = match &mut self.enforcer {
            Enforcer::Rubric { criteria, .. } => criteria.as_mut_slice(),
            _ => &mut [],
        };
        self.examples.iter_mut().chain(
            criteria
                .iter_mut()
                .flat_map(|criterion| &mut criterion.examples),
        )
    }

    /// Whether the rule's enforcer can run `example`: every AST example is
    /// source text it reads; a command rule's example needs a fixture
    /// directory, or a path for a script that reads `WH_PATHS`. An example
    /// it cannot run is prose for a reader, and proves nothing.
    pub fn can_run(&self, example: &RuleExample) -> bool {
        match self.enforcer {
            Enforcer::Ast { .. } => true,
            _ => example.fixture.is_some() || (self.enforcer.is_script() && example.path.is_some()),
        }
    }

    /// The kinds of example the rule has none of that its enforcer can run.
    pub fn missing_examples(&self) -> Vec<ExampleVerdict> {
        [ExampleVerdict::Flag, ExampleVerdict::Pass]
            .into_iter()
            .filter(|kind| {
                !self
                    .examples
                    .iter()
                    .any(|example| example.expected == *kind && self.can_run(example))
            })
            .collect()
    }

    /// [`Rule::missing_examples`] in words: a flag example, a pass example or
    /// both, and that the enforcer has to run it when the rule holds one of
    /// that kind it cannot.
    pub fn missing_proof(&self) -> String {
        let missing = self.missing_examples();
        let kinds = match missing.as_slice() {
            [ExampleVerdict::Flag] => "a flag example",
            [ExampleVerdict::Pass] => "a pass example",
            _ => "a flag and a pass example",
        };
        let prose = self
            .examples
            .iter()
            .any(|example| missing.contains(&example.expected));
        format!(
            "{kinds}{}",
            if prose { " its enforcer can run" } else { "" }
        )
    }

    /// This rule, allowed to block unproven until `until` for `reason` when
    /// it lacks proof and holds no allowance.
    pub fn allowed_until(mut self, until: Date, reason: &str) -> Self {
        if self.lacks_proof() {
            self.proof_allowance.get_or_insert_with(|| ProofAllowance {
                until,
                reason: reason.into(),
            });
        }
        self
    }

    /// Whether the rule lacks proof and no allowance covers it on `today`.
    pub fn owes_proof(&self, today: Date) -> bool {
        self.lacks_proof()
            && self
                .proof_allowance
                .as_ref()
                .map_or(true, |allowance| allowance.expired(today))
    }

    /// This rule, to be decided by `date` unless it is must or already has
    /// a date.
    pub fn to_decide_by(mut self, date: Date) -> Self {
        if self.strength != Strength::Must {
            self.review_by.get_or_insert(date);
        }
        self
    }

    /// Days since the rule's review date, when that day is past.
    pub fn review_overdue(&self, today: Date) -> Option<i64> {
        self.review_by
            .map(|date| today.days_since(date))
            .filter(|days| *days > 0)
    }

    /// Whether this rule applies to a repository-relative path: one its
    /// `paths` cover (all, when it names none) and its exclusions do not.
    pub fn applies_to(&self, path: &str) -> bool {
        (self.paths.is_empty() || any_matches(&self.paths, path)) && !self.excludes(path)
    }

    /// This rule's paths and exclusions compiled once, for asking
    /// [`RuleScope::applies_to`] of many paths.
    pub fn scope(&self) -> RuleScope {
        RuleScope {
            paths: (!self.paths.is_empty())
                .then(|| super::PathPatterns::new(self.paths.iter().map(String::as_str))),
            exclude: super::PathPatterns::new(self.exclusions()),
        }
    }

    /// The paths this rule never applies to: its `exclude`, or
    /// [`DEFAULT_EXCLUDE`] when it has none.
    pub fn exclusions(&self) -> Vec<&str> {
        match &self.exclude {
            Some(exclude) => exclude.iter().map(|entry| entry.glob.as_str()).collect(),
            None => DEFAULT_EXCLUDE.to_vec(),
        }
    }

    /// This rule's own exclusions that say why they are there.
    pub fn reasoned_exclusions(&self) -> Vec<Exclusion> {
        self.exclude
            .iter()
            .flatten()
            .filter(|entry| entry.reason.is_some())
            .cloned()
            .collect()
    }

    /// This rule's exclusions whose last day is before `today`, in the
    /// rule's order. They still exclude.
    pub fn expired_exclusions(&self, today: Date) -> Vec<&Exclusion> {
        self.exclude
            .iter()
            .flatten()
            .filter(|entry| entry.expired(today))
            .collect()
    }

    /// Whether `path` is one this rule's exclusions take out of scope.
    pub fn excludes(&self, path: &str) -> bool {
        self.exclusions()
            .into_iter()
            .any(|pattern| super::entry_point_matches(pattern.trim_start_matches("./"), path))
    }

    /// What happens to this rule's flags: its own values, else the
    /// rulebook's `defaults`, else the built-in ones, never one its kind
    /// cannot take.
    pub fn resolved(&self, defaults: &FlagDefaults) -> Resolved {
        let own = &self.when_flagged;
        let rubric = self.enforcer.is_rubric();
        let (agents_may, agents_may_from) = match (own.agents_may, defaults.agents_may) {
            (Some(value), _) => (value, Origin::Rule),
            // A rubric may take draft_pr but never merge: no tool proves its fix.
            (None, Some(AgentReach::Merge)) if rubric => (AgentReach::DraftPr, Origin::Defaults),
            (None, Some(value)) => (value, Origin::Defaults),
            (None, None) => (AgentReach::default(), Origin::BuiltIn),
        };
        let (edit_budget, edit_budget_from) = match (own.edit_budget, defaults.edit_budget) {
            (Some(value), _) => (value, Origin::Rule),
            (None, Some(value)) if !rubric => (value, Origin::Defaults),
            _ => (EditBudget::default(), Origin::BuiltIn),
        };
        let (priority, priority_from) = match (own.priority, defaults.priority) {
            (Some(value), _) => (value, Origin::Rule),
            (None, Some(value)) => (value, Origin::Defaults),
            (None, None) => (DEFAULT_PRIORITY, Origin::BuiltIn),
        };
        Resolved {
            agents_may,
            edit_budget,
            priority,
            from: Origins {
                agents_may: agents_may_from,
                edit_budget: edit_budget_from,
                priority: priority_from,
            },
        }
    }

    /// Why a flag on `path` with `text` is doubtful, when the rule says so.
    pub fn unsure_for(&self, path: Option<&str>, text: &str) -> Option<&str> {
        self.when_flagged
            .unsure
            .iter()
            .find(|unsure| unsure.covers(path, text))
            .map(|unsure| unsure.reason.trim())
    }
}

/// A rule's paths and exclusions, compiled ([`Rule::scope`]).
#[derive(Debug, Clone)]
pub struct RuleScope {
    /// `None` when the rule names no paths and so applies everywhere.
    paths: Option<super::PathPatterns>,
    exclude: super::PathPatterns,
}

impl RuleScope {
    /// What [`Rule::applies_to`] answers, without compiling the patterns again.
    pub fn applies_to(&self, path: &str) -> bool {
        self.paths
            .as_ref()
            .map_or(true, |paths| paths.matches(path))
            && !self.exclude.matches(path)
    }
}

fn any_matches(patterns: &[String], path: &str) -> bool {
    patterns
        .iter()
        .any(|pattern| super::entry_point_matches(pattern.trim_start_matches("./"), path))
}

/// Whether a path list names every path in the repository.
fn covers_everything(paths: &[String]) -> bool {
    let everything = ["*", "**", "**/*", ".", "./", "./**"];
    paths.iter().any(|path| everything.contains(&path.trim()))
}

fn bounded_paths(paths: &[String]) -> Result<(), DomainError> {
    if paths.len() > MAX_RULE_LIST_ITEMS {
        return Err(DomainError::InvalidField("a rule lists at most 32 paths"));
    }
    for path in paths {
        if !safe_relative_path(path.trim_start_matches("./")) || path.contains('\\') {
            return Err(DomainError::InvalidField(
                "rule paths must be repository-relative",
            ));
        }
    }
    Ok(())
}
