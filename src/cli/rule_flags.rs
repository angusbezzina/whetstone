//! `wh change --kind rule` with plain flags: the whole rule shape without a
//! JSON object. The flags become the request's `rule` fields, which the page
//! sends too; an edit to an existing rule changes only the fields given.

use std::path::Path;

use clap::{Args, ValueEnum};

use crate::domain::{
    Enforcer, ExampleVerdict, RuleExample, RuleMode, Strength, SweepClass, SweepUnsure,
};
use crate::service::{BatchField, RuleFields};

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum StrengthArg {
    Must,
    Should,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum ModeArg {
    Tree,
    Change,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum BatchArg {
    ByFile,
    ByCrate,
    None,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum SweepArg {
    Discuss,
    #[value(name = "confirm_first")]
    ConfirmFirst,
    #[value(name = "draft_pr")]
    DraftPr,
}

#[derive(Debug, Default, Args)]
pub(super) struct RuleFlags {
    /// must blocks the gate; should reports and never blocks.
    #[arg(long, value_enum, help_heading = "Rule shape")]
    strength: Option<StrengthArg>,
    /// Enforcer: a tree-sitter query with an @match capture.
    #[arg(long, value_name = "QUERY", help_heading = "Rule shape", conflicts_with_all = ["lint", "formatter", "test", "validator"])]
    ast: Option<String>,
    /// With --ast: rust, typescript or python.
    #[arg(long, requires = "ast", help_heading = "Rule shape")]
    language: Option<String>,
    /// Enforcer: a linter command; give the code it reports with --code.
    #[arg(long, value_name = "COMMAND", requires = "code", help_heading = "Rule shape", conflicts_with_all = ["formatter", "test", "validator"])]
    lint: Option<String>,
    /// With --lint: the lint code the rule holds (F401, dead_code, ...).
    #[arg(long, requires = "lint", help_heading = "Rule shape")]
    code: Option<String>,
    /// Enforcer: a formatter in check mode.
    #[arg(long, value_name = "COMMAND", help_heading = "Rule shape", conflicts_with_all = ["test", "validator"])]
    formatter: Option<String>,
    /// Enforcer: a test command, run without a shell.
    #[arg(
        long,
        value_name = "COMMAND",
        help_heading = "Rule shape",
        conflicts_with = "validator"
    )]
    test: Option<String>,
    /// Enforcer: a validator command (a script under whetstone/checks/
    /// reads $WH_PATHS).
    #[arg(long, value_name = "COMMAND", help_heading = "Rule shape")]
    validator: Option<String>,
    /// A path or glob the rule applies to (repeatable); none means every
    /// file.
    #[arg(long = "path", value_name = "GLOB", help_heading = "Rule shape")]
    paths: Vec<String>,
    /// A path or glob the rule never applies to (repeatable); `none`
    /// excludes nothing, generated code included.
    #[arg(long = "exclude", value_name = "GLOB", help_heading = "Rule shape")]
    exclude: Vec<String>,
    /// tree checks every file in scope; change checks only a change against
    /// a base.
    #[arg(long, value_enum, help_heading = "Rule shape")]
    mode: Option<ModeArg>,
    /// How a sweep groups the rule's flags: by-file, by-crate or none.
    #[arg(long, value_enum, help_heading = "Rule shape")]
    batch: Option<BatchArg>,
    /// How far a host may go with a finding; only a person widens it.
    #[arg(long = "sweep-class", value_enum, help_heading = "Rule shape")]
    sweep: Option<SweepArg>,
    /// How urgent the rule's sweep findings are, 0 (most) to 4.
    #[arg(long, value_name = "0-4", help_heading = "Rule shape")]
    sweep_priority: Option<u8>,
    /// Where the rule's flags are doubtful: a path or glob (repeatable);
    /// needs --unsure-reason.
    #[arg(
        long = "unsure-path",
        value_name = "GLOB",
        requires = "unsure_reason",
        help_heading = "Rule shape"
    )]
    unsure_paths: Vec<String>,
    /// Where the rule's flags are doubtful: a pattern over the flagged line;
    /// needs --unsure-reason.
    #[arg(
        long,
        value_name = "REGEX",
        requires = "unsure_reason",
        help_heading = "Rule shape"
    )]
    unsure_matching: Option<String>,
    /// Why such a flag is doubtful, in one line.
    #[arg(long, value_name = "TEXT", help_heading = "Rule shape")]
    unsure_reason: Option<String>,

    /// An input the rule must flag: text, or @file to read it (repeatable).
    /// The examples given replace the rule's examples.
    #[arg(
        long = "flag-example",
        value_name = "TEXT|@FILE",
        help_heading = "Examples"
    )]
    flag_examples: Vec<String>,
    /// The file a flag example stands for, in order (one path applies to
    /// every flag example). It picks the language, and a path outside the
    /// rule's paths proves scope.
    #[arg(long = "flag-path", value_name = "PATH", help_heading = "Examples")]
    flag_paths: Vec<String>,
    /// Why a flag example breaks the rule, in order.
    #[arg(long = "flag-reason", value_name = "TEXT", help_heading = "Examples")]
    flag_reasons: Vec<String>,
    /// An input the rule must pass: text, or @file (repeatable).
    #[arg(
        long = "pass-example",
        value_name = "TEXT|@FILE",
        help_heading = "Examples"
    )]
    pass_examples: Vec<String>,
    /// The file a pass example stands for, in order.
    #[arg(long = "pass-path", value_name = "PATH", help_heading = "Examples")]
    pass_paths: Vec<String>,
    /// Why a pass example holds, in order.
    #[arg(long = "pass-reason", value_name = "TEXT", help_heading = "Examples")]
    pass_reasons: Vec<String>,
    /// For a command rule: a repository directory holding a small project
    /// the command must flag (repeatable).
    #[arg(long = "flag-fixture", value_name = "DIR", help_heading = "Examples")]
    flag_fixtures: Vec<String>,
    /// Seed the examples from a reviewer's correction: a commit, a range
    /// (a..b) or a patch file. Each hunk's before becomes a flag example and
    /// its after a pass example (only files under --path, when given). With
    /// an enforcer or a template the rule is drafted and proven; without
    /// one, the candidate comes back.
    #[arg(long, value_name = "COMMIT|A..B|PATCH", help_heading = "Examples")]
    pub(super) from_diff: Option<String>,
    /// Draft the rule from a template (`list` lists them with their
    /// parameters). A template rule starts as should.
    #[arg(long, value_name = "NAME", help_heading = "Templates")]
    pub(super) template: Option<String>,
    /// A template parameter as name=value (repeatable).
    #[arg(
        long = "param",
        value_name = "NAME=VALUE",
        requires = "template",
        help_heading = "Templates"
    )]
    pub(super) params: Vec<String>,
    /// For a command rule: a directory the command must pass (repeatable).
    #[arg(long = "pass-fixture", value_name = "DIR", help_heading = "Examples")]
    pass_fixtures: Vec<String>,
}

fn text_or_file(value: &str) -> Result<String, String> {
    match value.strip_prefix('@') {
        Some(path) => std::fs::read_to_string(Path::new(path))
            .map_err(|error| format!("{path} could not be read: {error}")),
        None => Ok(value.to_string()),
    }
}

/// Examples of one kind: each input with its path and reason, in order.
fn examples(
    verdict: ExampleVerdict,
    inputs: &[String],
    paths: &[String],
    reasons: &[String],
    fixtures: &[String],
) -> Result<Vec<RuleExample>, String> {
    let (kind, default_reason) = match verdict {
        ExampleVerdict::Flag => ("flag", "The rule must flag it."),
        ExampleVerdict::Pass => ("pass", "The rule must pass it."),
    };
    if paths.len() > 1 && paths.len() != inputs.len() {
        return Err(format!(
            "{} --{kind}-path values for {} --{kind}-example values: give one path for all, or one per example.",
            paths.len(),
            inputs.len()
        ));
    }
    let mut out = Vec::new();
    for (index, input) in inputs.iter().enumerate() {
        out.push(RuleExample {
            input: text_or_file(input)?,
            expected: verdict,
            reason: reasons
                .get(index)
                .cloned()
                .unwrap_or_else(|| default_reason.into()),
            path: paths.get(index).or(paths.first()).cloned(),
            fixture: None,
        });
    }
    for (offset, fixture) in fixtures.iter().enumerate() {
        out.push(RuleExample {
            input: format!("The project in {fixture}."),
            expected: verdict,
            reason: reasons
                .get(inputs.len() + offset)
                .cloned()
                .unwrap_or_else(|| default_reason.into()),
            path: None,
            fixture: Some(fixture.trim_end_matches('/').to_string()),
        });
    }
    Ok(out)
}

impl RuleFlags {
    /// The template and its parameters, taken out of the flags.
    pub(super) fn take_template(&mut self) -> (Option<String>, Vec<String>, Option<String>) {
        (
            self.template.take(),
            std::mem::take(&mut self.params),
            self.from_diff.take(),
        )
    }

    /// The rule fields these flags give, or none.
    pub(super) fn into_fields(self) -> Result<Option<RuleFields>, String> {
        let enforcer = if let Some(query) = self.ast {
            Some(Enforcer::Ast {
                query,
                language: self.language,
            })
        } else if let Some(tool) = self.lint {
            Some(Enforcer::Lint {
                tool,
                code: self.code.unwrap_or_default(),
            })
        } else if let Some(tool) = self.formatter {
            Some(Enforcer::Formatter { tool })
        } else if let Some(command) = self.test {
            Some(Enforcer::Test { command })
        } else {
            self.validator
                .map(|command| Enforcer::Validator { command })
        };
        let mut all = examples(
            ExampleVerdict::Flag,
            &self.flag_examples,
            &self.flag_paths,
            &self.flag_reasons,
            &self.flag_fixtures,
        )?;
        all.extend(examples(
            ExampleVerdict::Pass,
            &self.pass_examples,
            &self.pass_paths,
            &self.pass_reasons,
            &self.pass_fixtures,
        )?);
        let unsure = (!self.unsure_paths.is_empty() || self.unsure_matching.is_some()).then(|| {
            vec![SweepUnsure {
                paths: self.unsure_paths.clone(),
                exclude: Vec::new(),
                matching: self.unsure_matching.clone(),
                reason: self.unsure_reason.clone().unwrap_or_default(),
            }]
        });
        let fields = RuleFields {
            strength: self.strength.map(|strength| match strength {
                StrengthArg::Must => Strength::Must,
                StrengthArg::Should => Strength::Should,
            }),
            enforcer,
            paths: (!self.paths.is_empty()).then_some(self.paths),
            exclude: match self.exclude.as_slice() {
                [] => None,
                [none] if none == "none" => Some(Vec::new()),
                _ => Some(self.exclude),
            },
            mode: self.mode.map(|mode| match mode {
                ModeArg::Tree => RuleMode::Tree,
                ModeArg::Change => RuleMode::Change,
            }),
            batch: self.batch.map(|batch| match batch {
                BatchArg::ByFile => BatchField::ByFile,
                BatchArg::ByCrate => BatchField::ByCrate,
                BatchArg::None => BatchField::None,
            }),
            sweep: self.sweep.map(|sweep| match sweep {
                SweepArg::Discuss => SweepClass::Discuss,
                SweepArg::ConfirmFirst => SweepClass::ConfirmFirst,
                SweepArg::DraftPr => SweepClass::DraftPr,
            }),
            sweep_priority: self.sweep_priority,
            sweep_unsure: unsure,
            examples: (!all.is_empty()).then_some(all),
        };
        Ok((!fields.is_empty()).then_some(fields))
    }
}
