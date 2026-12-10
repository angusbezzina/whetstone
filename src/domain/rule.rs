//! Rule v2 (`whetstone.rule.v2`): one statement, one strength, exactly one
//! enforcer, labelled examples and a source.

use serde::{Deserialize, Serialize};

use super::{require_text, safe_relative_path, DomainError};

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
    /// Flags, never blocks the gate, and becomes a sweep finding.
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

/// The most criteria a rubric holds, and the fewest.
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
            Self::Rubric { scope, criteria } => {
                require_text(scope)?;
                if scope.chars().count() > MAX_RUBRIC_SCOPE {
                    return Err(DomainError::InvalidField(
                        "a rubric scope is at most 200 characters",
                    ));
                }
                if !RUBRIC_CRITERIA.contains(&criteria.len()) {
                    return Err(DomainError::InvalidField(
                        "a rubric has three to seven criteria",
                    ));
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

/// How urgent a rule's sweep findings are when it names none: the middle of
/// 0 (most urgent) to 4.
pub const DEFAULT_SWEEP_PRIORITY: u8 = 2;
pub const MAX_SWEEP_PRIORITY: u8 = 4;
const MAX_SWEEP_UNSURE: usize = 16;

/// Where a rule's own flags are doubtful: a flag on one of `paths` (globs),
/// or whose flagged text matches `matching`, is reported `unsure` with the
/// reason, so a sweep parks it until a person raises it, unless the flag is
/// on one of `exclude` (globs). It never covers every flag; a rule that
/// doubts all its flags is a rule to demote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SweepUnsure {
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

impl SweepUnsure {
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
    /// Every check runs the rule, and its sweep flags become findings.
    #[default]
    Tree,
    /// Only a check against a base (pre-push, `wh check --ci --base`) runs
    /// the rule; a sweep counts its flags and files no finding.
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

/// How a sweep groups a rule's flags into findings: one per file, or one per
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

/// Rule record v2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
    pub exclude: Option<Vec<String>>,
    /// Whether the rule checks the tree or only a change; absent means tree.
    #[serde(default, skip_serializing_if = "RuleMode::is_tree")]
    pub mode: RuleMode,
    /// How a sweep groups this rule's flags into findings; absent means one
    /// finding per flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<Batch>,
    /// What an agent may do with this rule's flags; absent means discuss.
    /// Written as `agents_may`; `sweep`, its old name, reads the same.
    #[serde(default, alias = "sweep", skip_serializing_if = "Option::is_none")]
    pub agents_may: Option<AgentReach>,
    /// How urgent this rule's sweep findings are, 0 (most) to 4; absent
    /// means 2. A person's priority on the task downstream still wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep_priority: Option<u8>,
    /// How far an agent's fix may edit; absent means `flagged_lines_only`.
    /// Only a person widens it; invalid on a rubric. Written as
    /// `edit_budget`; `sweep_scope`, its old name, reads the same.
    #[serde(
        default,
        alias = "sweep_scope",
        skip_serializing_if = "Option::is_none"
    )]
    pub edit_budget: Option<EditBudget>,
    /// Where this rule's own flags are doubtful (see [`SweepUnsure`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sweep_unsure: Vec<SweepUnsure>,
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
            if self.batch.is_some() || !self.sweep_unsure.is_empty() {
                return Err(DomainError::InvalidField(
                    "a rubric rule files no flags, so it has no batch and no unsure entries",
                ));
            }
            if self.agents_may() == AgentReach::Merge {
                return Err(DomainError::InvalidField(
                    "a rubric rule cannot take agents_may merge: no tool proves its fix",
                ));
            }
            if self.edit_budget.is_some() {
                return Err(DomainError::InvalidField(
                    "a rubric rule files no sweep findings, so it cannot take an edit_budget",
                ));
            }
        }
        if self.examples.len() > MAX_RULE_EXAMPLES {
            return Err(DomainError::InvalidField("a rule has at most 32 examples"));
        }
        for example in &self.examples {
            require_text(&example.input)?;
            require_text(&example.reason)?;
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
            bounded_paths(exclude)?;
            if covers_everything(exclude) {
                return Err(DomainError::InvalidField(
                    "an exclude path covers every file; a rule that applies nowhere is a rule to retire",
                ));
            }
        }
        if let Some(reference) = &self.source.reference {
            require_text(reference)?;
        }
        if self
            .sweep_priority
            .is_some_and(|priority| priority > MAX_SWEEP_PRIORITY)
        {
            return Err(DomainError::InvalidField(
                "a sweep priority is a whole number from 0 (most urgent) to 4",
            ));
        }
        if self.sweep_unsure.len() > MAX_SWEEP_UNSURE {
            return Err(DomainError::InvalidField(
                "a rule has at most 16 unsure entries",
            ));
        }
        for unsure in &self.sweep_unsure {
            unsure.validate()?;
        }
        Ok(())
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
            Some(exclude) => exclude.iter().map(String::as_str).collect(),
            None => DEFAULT_EXCLUDE.to_vec(),
        }
    }

    /// Whether `path` is one this rule's exclusions take out of scope.
    pub fn excludes(&self, path: &str) -> bool {
        self.exclusions()
            .into_iter()
            .any(|pattern| super::entry_point_matches(pattern.trim_start_matches("./"), path))
    }

    /// What an agent may do with this rule's flags (discuss when unset).
    pub fn agents_may(&self) -> AgentReach {
        self.agents_may.unwrap_or_default()
    }

    /// How urgent this rule's sweep findings are (2 when unset).
    pub fn sweep_priority(&self) -> u8 {
        self.sweep_priority.unwrap_or(DEFAULT_SWEEP_PRIORITY)
    }

    /// How far an agent's fix may edit (`flagged_lines_only` when unset).
    pub fn edit_budget(&self) -> EditBudget {
        self.edit_budget.unwrap_or_default()
    }

    /// Why a flag on `path` with `text` is doubtful, when the rule says so.
    pub fn sweep_unsure_for(&self, path: Option<&str>, text: &str) -> Option<&str> {
        self.sweep_unsure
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
