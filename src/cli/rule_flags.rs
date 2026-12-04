//! `wh change --kind rule` with plain flags: the whole rule shape without a
//! JSON object. The flags become the request's `rule` fields, which the page
//! sends too; an edit to an existing rule changes only the fields given.

use std::path::Path;

use clap::{Args, ValueEnum};

use crate::domain::{
    CampaignStatus, Criterion, Enforcer, ExampleVerdict, Measure, RecordId, RuleExample, RuleMode,
    Strength, SweepClass, SweepUnsure, YieldsTo,
};
use crate::service::{BatchField, HierarchyFields, RuleFields};

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum StrengthArg {
    Must,
    Should,
    Tolerate,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum StatusArg {
    Active,
    Retired,
}

/// The hierarchy's links as plain flags: what a rule or principle serves,
/// a principle's category and what it yields to, a category's owner, a
/// campaign's status and measures.
#[derive(Debug, Default, Args)]
pub(super) struct HierarchyFlags {
    /// The campaign a rule or principle serves (a campaign id held in the
    /// rulebook), or `none`.
    #[arg(long, value_name = "CAMPAIGN ID", help_heading = "Hierarchy")]
    campaign: Option<String>,
    /// A principle's category (one the rulebook lists), or `none`.
    #[arg(long, value_name = "CATEGORY", help_heading = "Hierarchy")]
    category: Option<String>,
    /// With --kind category: who is asked about a finding or a decision
    /// under it (an opaque handle a host reads), or `none`.
    #[arg(long, value_name = "HANDLE", help_heading = "Hierarchy")]
    owner: Option<String>,
    /// With --kind principle: a principle this one gives way to when they
    /// conflict (repeatable; the ones given replace the ones it has; `none`
    /// clears them). Each needs a --yields-reason, in order.
    #[arg(
        long = "yields-to",
        value_name = "PRINCIPLE ID",
        help_heading = "Hierarchy"
    )]
    yields_to: Vec<String>,
    /// Why the principle gives way, one per --yields-to, in order.
    #[arg(
        long = "yields-reason",
        value_name = "TEXT",
        help_heading = "Hierarchy"
    )]
    yields_reasons: Vec<String>,
    /// With --kind campaign: active or retired.
    #[arg(long, value_enum, help_heading = "Hierarchy")]
    status: Option<StatusArg>,
    /// With --kind campaign: a rule it is measured by and the count it aims
    /// for, as <rule id>=<target> (repeatable; replaces the ones it has;
    /// `none` clears them).
    #[arg(
        long = "measure",
        value_name = "RULE=TARGET",
        help_heading = "Hierarchy"
    )]
    measures: Vec<String>,
}

impl HierarchyFlags {
    /// The hierarchy fields these flags give, or none.
    pub(super) fn into_fields(self) -> Result<Option<HierarchyFields>, String> {
        let yields_to = match self.yields_to.as_slice() {
            [] => None,
            [none] if none == "none" => Some(Vec::new()),
            ids => {
                if self.yields_reasons.len() != ids.len() {
                    return Err(format!(
                        "{} --yields-to values for {} --yields-reason values: give one reason per principle yielded to.",
                        ids.len(),
                        self.yields_reasons.len()
                    ));
                }
                let mut yields = Vec::new();
                for (id, reason) in ids.iter().zip(&self.yields_reasons) {
                    yields.push(YieldsTo {
                        principle: RecordId::new(id.trim())
                            .map_err(|error| format!("--yields-to: {error}"))?,
                        reason: reason.clone(),
                    });
                }
                Some(yields)
            }
        };
        let measures = match self.measures.as_slice() {
            [] => None,
            [none] if none == "none" => Some(Vec::new()),
            given => {
                let mut measures = Vec::new();
                for measure in given {
                    let (rule, target) = measure.split_once('=').ok_or_else(|| {
                        format!("--measure {measure}: give it as <rule id>=<target count>.")
                    })?;
                    measures.push(Measure {
                        rule: RecordId::new(rule.trim())
                            .map_err(|error| format!("--measure: {error}"))?,
                        target: target.trim().parse().map_err(|_| {
                            format!("--measure {measure}: the target is a whole number.")
                        })?,
                    });
                }
                Some(measures)
            }
        };
        let fields = HierarchyFields {
            campaign: self.campaign,
            category: self.category,
            owner: self.owner,
            yields_to,
            status: self.status.map(|status| match status {
                StatusArg::Active => CampaignStatus::Active,
                StatusArg::Retired => CampaignStatus::Retired,
            }),
            measures,
        };
        Ok((!fields.is_empty()).then_some(fields))
    }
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
    Merge,
}

#[derive(Debug, Default, Args)]
pub(super) struct RuleFlags {
    /// must blocks the gate; should reports and never blocks; tolerate
    /// blocks only a rise above its --tolerate count.
    #[arg(long, value_enum, help_heading = "Rule shape")]
    strength: Option<StrengthArg>,
    /// A tolerate rule's count of breaks: the ones the tree has today. It
    /// only falls, and at 0 the rule is written as must. Alone, it makes
    /// the rule tolerate.
    #[arg(long, value_name = "COUNT", help_heading = "Rule shape")]
    tolerate: Option<u32>,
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
    #[arg(
        long,
        value_name = "COMMAND",
        help_heading = "Rule shape",
        conflicts_with = "rubric_scope"
    )]
    validator: Option<String>,
    /// Soft validation in place of an enforcer: what of a change the
    /// rubric judges. A host judges it; Whetstone never passes it and
    /// never blocks on it. Give three to seven --criterion.
    #[arg(long, value_name = "TEXT", help_heading = "Rubric", conflicts_with_all = ["ast", "lint", "formatter", "test", "validator"])]
    rubric_scope: Option<String>,
    /// A rubric criterion: one question answered yes, no or unsure
    /// (repeatable, numbered 1, 2, ... in order).
    #[arg(
        long = "criterion",
        value_name = "QUESTION",
        requires = "rubric_scope",
        help_heading = "Rubric"
    )]
    criteria: Vec<String>,
    /// A change criterion N passes, as N=<text> (repeatable).
    #[arg(
        long = "criterion-pass",
        value_name = "N=TEXT",
        requires = "rubric_scope",
        help_heading = "Rubric"
    )]
    criterion_passes: Vec<String>,
    /// A change criterion N flags, as N=<text> (repeatable).
    #[arg(
        long = "criterion-flag",
        value_name = "N=TEXT",
        requires = "rubric_scope",
        help_heading = "Rubric"
    )]
    criterion_flags: Vec<String>,
    /// When the judge answers criterion N unsure, as N=<text>.
    #[arg(
        long = "criterion-unsure",
        value_name = "N=TEXT",
        requires = "rubric_scope",
        help_heading = "Rubric"
    )]
    criterion_unsure: Vec<String>,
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
    /// How far a host may go with a finding, narrowest first; merge lets the
    /// host merge a proven rule's fix through its own gate. Only a person
    /// widens it.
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

/// `N=<text>` for criterion N (1-based) of `count`.
fn numbered(value: &str, count: usize, flag: &str) -> Result<(usize, String), String> {
    let (number, text) = value.split_once('=').ok_or_else(|| {
        format!("--{flag} {value}: give it as N=<text>, N the criterion's number.")
    })?;
    let number = number
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|number| (1..=count).contains(number))
        .ok_or_else(|| format!("--{flag} {value}: N is a criterion's number, 1 to {count}."))?;
    Ok((number - 1, text.to_string()))
}

/// The rubric the rubric flags give.
fn rubric(
    scope: String,
    questions: &[String],
    passes: &[String],
    flags: &[String],
    unsure: &[String],
) -> Result<Enforcer, String> {
    let mut criteria = questions
        .iter()
        .map(|question| Criterion {
            question: question.clone(),
            unsure: None,
            examples: Vec::new(),
        })
        .collect::<Vec<_>>();
    let count = criteria.len();
    for (values, verdict, flag, reason) in [
        (
            flags,
            ExampleVerdict::Flag,
            "criterion-flag",
            "The answer is no.",
        ),
        (
            passes,
            ExampleVerdict::Pass,
            "criterion-pass",
            "The answer is yes.",
        ),
    ] {
        for value in values {
            let (index, input) = numbered(value, count, flag)?;
            criteria[index].examples.push(RuleExample {
                input: text_or_file(&input)?,
                expected: verdict,
                reason: reason.into(),
                path: None,
                fixture: None,
            });
        }
    }
    for value in unsure {
        let (index, text) = numbered(value, count, "criterion-unsure")?;
        criteria[index].unsure = Some(text);
    }
    Ok(Enforcer::Rubric { scope, criteria })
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
        } else if let Some(scope) = self.rubric_scope {
            Some(rubric(
                scope,
                &self.criteria,
                &self.criterion_passes,
                &self.criterion_flags,
                &self.criterion_unsure,
            )?)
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
                StrengthArg::Tolerate => Strength::Tolerate,
            }),
            tolerated: self.tolerate,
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
                SweepArg::Merge => SweepClass::Merge,
            }),
            sweep_priority: self.sweep_priority,
            sweep_unsure: unsure,
            examples: (!all.is_empty()).then_some(all),
        };
        Ok((!fields.is_empty()).then_some(fields))
    }
}
