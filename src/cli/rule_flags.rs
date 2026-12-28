//! `wh change --kind rule` with plain flags: the whole rule shape without a
//! JSON object. The flags become the request's `rule` fields, which the page
//! sends too; an edit to an existing rule changes only the fields given.

use std::path::Path;

use clap::{Args, ValueEnum};

use crate::date::Date;
use crate::domain::{
    AgentReach, CampaignStatus, Criterion, EditBudget, Enforcer, ExampleVerdict, Exclusion,
    Measure, OrDefault, ProofAllowance, RecordId, RuleExample, RuleMode, Strength, Unsure,
    YieldsTo, MAX_REVIEW_DAYS,
};
use crate::service::{
    AllowanceField, BatchField, CriterionExampleAppend, HierarchyFields, RenewedExclusions,
    RuleFields,
};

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
/// a principle's category and what it yields to, a category's owners, a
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
    /// under it (an opaque handle a host reads; repeatable, any one may
    /// answer; the ones given replace the ones it has; none clears them).
    #[arg(long = "owner", value_name = "HANDLE", help_heading = "Hierarchy")]
    owners: Vec<String>,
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
        let owners = match self.owners.as_slice() {
            [] => None,
            [single] if matches!(single.trim(), "" | "none") => Some(Vec::new()),
            given => {
                let mut seen = std::collections::BTreeSet::new();
                let mut owners = Vec::with_capacity(given.len());
                for raw in given {
                    let trimmed = raw.trim();
                    if trimmed == "none" {
                        return Err(
                            "--owner: `none` clears owners and cannot be combined with another handle."
                                .into(),
                        );
                    }
                    if trimmed.is_empty() {
                        return Err(
                            "--owner: an owner handle cannot be empty; pass `--owner none` to clear."
                                .into(),
                        );
                    }
                    if !seen.insert(trimmed.to_string()) {
                        return Err(format!(
                            "--owner: duplicate handle `{trimmed}`; a category's owners are unique."
                        ));
                    }
                    owners.push(trimmed.to_string());
                }
                if owners.len() > 16 {
                    return Err("--owner: a category has at most 16 owners.".into());
                }
                Some(owners)
            }
        };
        let fields = HierarchyFields {
            campaign: self.campaign,
            category: self.category,
            owners,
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
pub(super) enum AgentsMayArg {
    Discuss,
    #[value(name = "confirm_first")]
    ConfirmFirst,
    #[value(name = "draft_pr")]
    DraftPr,
    Merge,
    /// Drop the rule's own value so it inherits.
    Default,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum EditBudgetArg {
    #[value(name = "flagged_lines_only")]
    FlaggedLinesOnly,
    #[value(name = "same_file_mechanical")]
    SameFileMechanical,
    #[value(name = "delete_symbol")]
    DeleteSymbol,
    #[value(name = "cross_file")]
    CrossFile,
    /// Drop the rule's own value so it inherits.
    Default,
}

/// `0` to `4`, or `default`.
fn parse_priority(value: &str) -> Result<OrDefault<u8>, String> {
    if value == "default" {
        return Ok(OrDefault::DEFAULT);
    }
    value
        .parse::<u8>()
        .ok()
        .filter(|priority| *priority <= crate::domain::MAX_PRIORITY)
        .map(OrDefault::Value)
        .ok_or_else(|| "a priority is a whole number from 0 (most urgent) to 4, or default".into())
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
    /// Move criterion N (1-based) of a rubric rule into the hard rule
    /// --record-id names, which exists or is drafted by the same request.
    /// The criterion's anchors that are source text (they name a path) join
    /// the hard rule's examples, which must then prove it. The criterion
    /// leaves the rubric, whose remaining ones are renumbered; the last one
    /// to leave retires it.
    #[arg(
        long,
        value_name = "RUBRIC=N",
        conflicts_with_all = ["calibration", "append_examples", "append_criterion", "rubric_scope"],
        help_heading = "Rubric"
    )]
    graduate: Option<String>,
    /// Record how a judge compared with people on this rubric, from a JSON
    /// file: judge, samples, criteria ({criterion, agree, disagree, flags,
    /// flags_confirmed, unsure}, whole numbers) and optionally date and the
    /// criteria_digest or rule_digest that was judged. The host measures it; wh runs no judge.
    #[arg(long, value_name = "FILE", help_heading = "Rubric")]
    calibration: Option<std::path::PathBuf>,
    /// Append a pass example onto criterion N of an existing soft rubric, as
    /// `N=<input>` or `N=<input> — <reason>` (repeatable). Preserves existing
    /// criteria and examples.
    #[arg(
        long = "add-criterion-pass",
        value_name = "N=TEXT",
        conflicts_with = "rubric_scope",
        help_heading = "Rubric"
    )]
    add_criterion_passes: Vec<String>,
    /// Append a flag example onto criterion N of an existing soft rubric, as
    /// `N=<input>` or `N=<input> — <reason>` (repeatable). Preserves existing
    /// criteria and examples.
    #[arg(
        long = "add-criterion-flag",
        value_name = "N=TEXT",
        conflicts_with = "rubric_scope",
        help_heading = "Rubric"
    )]
    add_criterion_flags: Vec<String>,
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
    /// How a scan groups the rule's flags: by-file, by-crate or none.
    #[arg(long, value_enum, help_heading = "When flagged")]
    batch: Option<BatchArg>,
    /// What an agent may do with the rule's flags, narrowest first: discuss
    /// (post and ask), confirm_first (fix once a person approves the plan),
    /// draft_pr (open the fix as a draft PR) or merge (hand a proven rule's
    /// fix to the host's merge gate with no person); `default` drops the
    /// rule's own so it inherits the rulebook's. With --kind defaults, the
    /// rulebook's. Only a person widens it.
    #[arg(
        long = "agents-may",
        alias = "sweep-class",
        value_enum,
        help_heading = "When flagged"
    )]
    agents_may: Option<AgentsMayArg>,
    /// How urgent the rule's findings are, 0 (most) to 4, or `default`.
    /// With --kind defaults, the rulebook's.
    #[arg(
        long,
        alias = "sweep-priority",
        value_name = "0-4|default",
        value_parser = parse_priority,
        help_heading = "When flagged"
    )]
    priority: Option<OrDefault<u8>>,
    /// How far an agent's fix may edit, narrowest first
    /// (`flagged_lines_only` when nothing names one), or `default`. With
    /// --kind defaults, the rulebook's. Only a person widens it; invalid on
    /// a rubric rule.
    #[arg(
        long = "edit-budget",
        alias = "sweep-scope",
        value_enum,
        help_heading = "When flagged"
    )]
    edit_budget: Option<EditBudgetArg>,
    /// Where the rule's flags are doubtful: a path or glob (repeatable);
    /// needs --unsure-reason.
    #[arg(
        long = "unsure-path",
        value_name = "GLOB",
        requires = "unsure_reason",
        help_heading = "When flagged"
    )]
    unsure_paths: Vec<String>,
    /// Where the rule's flags are doubtful: a pattern over the flagged line;
    /// needs --unsure-reason.
    #[arg(
        long,
        value_name = "REGEX",
        requires = "unsure_reason",
        help_heading = "When flagged"
    )]
    unsure_matching: Option<String>,
    /// Why such a flag is doubtful, in one line.
    #[arg(long, value_name = "TEXT", help_heading = "When flagged")]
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
    /// Append an input an existing hard rule must flag (text or @file;
    /// repeatable) without replacing prior examples. Pairs with --flag-path
    /// and --flag-reason.
    #[arg(
        long = "add-flag-example",
        value_name = "TEXT|@FILE",
        conflicts_with_all = ["flag_examples", "pass_examples"],
        help_heading = "Examples"
    )]
    add_flag_examples: Vec<String>,
    /// Append an input an existing hard rule must pass (text or @file;
    /// repeatable) without replacing prior examples. Pairs with --pass-path
    /// and --pass-reason.
    #[arg(
        long = "add-pass-example",
        value_name = "TEXT|@FILE",
        conflicts_with_all = ["flag_examples", "pass_examples"],
        help_heading = "Examples"
    )]
    add_pass_examples: Vec<String>,
    /// With --from-diff: append extracted before/after hunks onto an existing
    /// rule's examples instead of replacing them.
    #[arg(
        long = "append-examples",
        requires = "from_diff",
        help_heading = "Examples"
    )]
    pub(super) append_examples: bool,
    /// With --from-diff: append the diff's changed lines onto criterion N
    /// (1-based) of an existing soft rubric, the before as a flag anchor and
    /// the after as a pass anchor. Needs --record-id and --rationale (the
    /// reviewer's reason).
    #[arg(
        long = "append-criterion",
        value_name = "N",
        requires = "from_diff",
        conflicts_with = "append_examples",
        help_heading = "Examples"
    )]
    pub(super) append_criterion: Option<usize>,
    /// For a command rule: a directory the command must pass (repeatable).
    #[arg(long = "pass-fixture", value_name = "DIR", help_heading = "Examples")]
    pass_fixtures: Vec<String>,
    /// The last day a must rule may block without a flag and a pass example
    /// (YYYY-MM-DD, in the future), with the reason in --unproven-reason;
    /// `none` clears the one the rule holds. With no --kind and no
    /// --record-id, it goes to every must rule that lacks proof and has no
    /// allowance.
    #[arg(
        long,
        value_name = "DATE|none",
        conflicts_with_all = ["accept", "withdraw", "retire", "export_pack", "require_served"],
        help_heading = "Examples"
    )]
    unproven_until: Option<String>,
    /// With --unproven-until: why, in one line, the rule blocks before its
    /// examples prove it.
    #[arg(
        long,
        value_name = "TEXT",
        requires = "unproven_until",
        help_heading = "Examples"
    )]
    unproven_reason: Option<String>,
    /// The day by which a should or tolerate rule is to be promoted,
    /// tightened, extended or retired (YYYY-MM-DD). A new one gets the
    /// rulebook's period from today without it. Moving a held date later
    /// needs --review-reason.
    #[arg(
        long,
        value_name = "DATE",
        value_parser = parse_date,
        conflicts_with_all = ["accept", "withdraw", "retire", "export_pack", "import_pack", "require_served", "from_text", "from_file", "from_finding"],
        help_heading = "Review"
    )]
    review_by: Option<Date>,
    /// With --review-by: why the date moves later, in one line.
    #[arg(
        long,
        value_name = "TEXT",
        requires = "review_by",
        help_heading = "Review"
    )]
    review_reason: Option<String>,
    /// With --kind defaults: the days a new should or tolerate rule has
    /// before a decision is owed, 1 to 365 (30 when the rulebook names
    /// none), or `default`.
    #[arg(
        long,
        value_name = "1-365|default",
        value_parser = parse_review_days,
        help_heading = "Review"
    )]
    review_days: Option<OrDefault<u32>>,
    /// With --exclude-until: give this exclusion of the rule a later last
    /// day (repeatable). It keeps its reason unless --exclude-reason gives
    /// another, and the rule's other exclusions stay as they are.
    #[arg(
        long,
        value_name = "GLOB",
        requires = "exclude_until",
        conflicts_with = "exclude",
        help_heading = "Rule shape"
    )]
    renew_exclude: Vec<String>,
    /// With --exclude: why the rule does not apply there, in one line,
    /// written on every --exclude given. A glob given again with no reason
    /// keeps the one it had.
    #[arg(long, value_name = "TEXT", help_heading = "Rule shape")]
    exclude_reason: Option<String>,
    /// With --exclude-reason or --renew-exclude: the last day the exclusion
    /// is meant to hold (YYYY-MM-DD). After it wh check names the exclusion,
    /// which still excludes, and a decision is owed.
    #[arg(long, value_name = "DATE", help_heading = "Rule shape")]
    exclude_until: Option<String>,
}

/// The exclusions `--exclude` or `--renew-exclude`, `--exclude-reason` and
/// `--exclude-until` give; `none` excludes nothing.
fn exclusions(
    globs: Vec<String>,
    renewed: Vec<String>,
    reason: Option<String>,
    until: Option<String>,
) -> Result<(Option<Vec<Exclusion>>, Option<RenewedExclusions>), String> {
    let until = until
        .map(|until| until.trim().parse::<Date>())
        .transpose()
        .map_err(|error| format!("--exclude-until: {error}."))?;
    let reason = reason.map(|reason| reason.trim().to_string());
    if let (false, Some(until)) = (renewed.is_empty(), until) {
        return Ok((
            None,
            Some(RenewedExclusions {
                globs: renewed,
                until,
                reason,
            }),
        ));
    }
    if reason.is_some() && globs.is_empty() {
        return Err("--exclude-reason needs --exclude <GLOB>, the paths it is about.".into());
    }
    if reason.is_none() && until.is_some() {
        return Err(
            "--exclude-until needs --exclude-reason <TEXT>, or --renew-exclude <GLOB> for an exclusion the rule holds."
                .into(),
        );
    }
    let given = match globs.as_slice() {
        [] => None,
        [none] if none == "none" => {
            if reason.is_some() {
                return Err(
                    "--exclude none excludes nothing, so it takes no --exclude-reason.".into(),
                );
            }
            Some(Vec::new())
        }
        _ => Some(
            globs
                .into_iter()
                .map(|glob| Exclusion {
                    glob,
                    reason: reason.clone(),
                    until,
                })
                .collect(),
        ),
    };
    Ok((given, None))
}

fn parse_date(value: &str) -> Result<Date, String> {
    value.trim().parse()
}

fn parse_review_days(value: &str) -> Result<OrDefault<u32>, String> {
    if value == "default" {
        return Ok(OrDefault::DEFAULT);
    }
    value
        .parse()
        .ok()
        .filter(|days| (1..=MAX_REVIEW_DAYS).contains(days))
        .map(OrDefault::Value)
        .ok_or_else(|| {
            format!(
                "a review period is a whole number of days from 1 to {MAX_REVIEW_DAYS}, or default"
            )
        })
}

/// The proof allowance `--unproven-until` and `--unproven-reason` give.
fn allowance(
    until: Option<&str>,
    reason: Option<String>,
) -> Result<Option<AllowanceField>, String> {
    match (until.map(str::trim), reason) {
        (None, _) => Ok(None),
        (Some("none"), None) => Ok(Some(AllowanceField::CLEARED)),
        (Some("none"), Some(_)) => Err(
            "--unproven-until none clears the allowance, so it takes no --unproven-reason.".into(),
        ),
        (Some(_), None) => Err(
            "--unproven-until needs --unproven-reason <TEXT>: why the rule blocks before its examples prove it."
                .into(),
        ),
        (Some(until), Some(reason)) => Ok(Some(AllowanceField::Given(ProofAllowance {
            until: until
                .parse()
                .map_err(|error| format!("--unproven-until: {error}."))?,
            reason: reason.trim().to_string(),
        }))),
    }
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
            escaped: None,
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
            escaped: None,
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
                escaped: None,
            });
        }
    }
    for value in unsure {
        let (index, text) = numbered(value, count, "criterion-unsure")?;
        criteria[index].unsure = Some(text);
    }
    Ok(Enforcer::Rubric {
        scope,
        criteria,
        graduated: Vec::new(),
        calibration: None,
    })
}

/// Parse `N=<input>` or `N=<input> — <reason>` for appending onto an existing rubric's criterion N.
fn parse_criterion_append(
    value: &str,
    verdict: ExampleVerdict,
    flag: &str,
    default_reason: &str,
    explicit_reason: Option<&String>,
) -> Result<CriterionExampleAppend, String> {
    let (number, rest) = value.split_once('=').ok_or_else(|| {
        format!("--{flag} {value}: give it as N=<text> or N=<text> — <reason>, N the criterion's 1-based number.")
    })?;
    let criterion = number
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|n| *n >= 1)
        .ok_or_else(|| {
            format!("--{flag} {value}: N must be a 1-based criterion number (1, 2, ...).")
        })?;
    let (raw_input, inline_reason) = match rest.split_once(" — ") {
        Some((input, reason)) => (input.trim(), Some(reason.trim().to_string())),
        None => (rest, None),
    };
    let input = text_or_file(raw_input)?;
    let reason = explicit_reason
        .cloned()
        .or(inline_reason)
        .unwrap_or_else(|| default_reason.to_string());
    Ok(CriterionExampleAppend {
        criterion,
        example: RuleExample {
            input,
            expected: verdict,
            reason,
            path: None,
            fixture: None,
            escaped: None,
        },
    })
}

/// The flags that steer a change rather than describe a rule.
pub(super) struct TakenFlags {
    pub(super) template: Option<String>,
    pub(super) params: Vec<String>,
    pub(super) from_diff: Option<String>,
    pub(super) append_examples: bool,
    pub(super) append_criterion: Option<usize>,
    pub(super) graduate: Option<String>,
    pub(super) calibration: Option<std::path::PathBuf>,
}

impl RuleFlags {
    /// The template, its parameters, `from_diff`, `append_examples`,
    /// `append_criterion`, `graduate` and `calibration`, taken out of the
    /// flags.
    pub(super) fn take_template(&mut self) -> TakenFlags {
        TakenFlags {
            template: self.template.take(),
            params: std::mem::take(&mut self.params),
            from_diff: self.from_diff.take(),
            append_examples: std::mem::take(&mut self.append_examples),
            append_criterion: self.append_criterion.take(),
            graduate: self.graduate.take(),
            calibration: self.calibration.take(),
        }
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
        let is_append_hard =
            !self.add_flag_examples.is_empty() || !self.add_pass_examples.is_empty();
        let (replace_examples, add_examples) = if is_append_hard {
            let mut added = examples(
                ExampleVerdict::Flag,
                &self.add_flag_examples,
                &self.flag_paths,
                &self.flag_reasons,
                &self.flag_fixtures,
            )?;
            added.extend(examples(
                ExampleVerdict::Pass,
                &self.add_pass_examples,
                &self.pass_paths,
                &self.pass_reasons,
                &self.pass_fixtures,
            )?);
            (None, (!added.is_empty()).then_some(added))
        } else {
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
            ((!all.is_empty()).then_some(all), None)
        };
        let mut add_criterion_examples = Vec::new();
        for (idx, value) in self.add_criterion_flags.iter().enumerate() {
            add_criterion_examples.push(parse_criterion_append(
                value,
                ExampleVerdict::Flag,
                "add-criterion-flag",
                "The answer is no.",
                self.flag_reasons.get(idx),
            )?);
        }
        for (idx, value) in self.add_criterion_passes.iter().enumerate() {
            add_criterion_examples.push(parse_criterion_append(
                value,
                ExampleVerdict::Pass,
                "add-criterion-pass",
                "The answer is yes.",
                self.pass_reasons.get(idx),
            )?);
        }
        let unsure = (!self.unsure_paths.is_empty() || self.unsure_matching.is_some()).then(|| {
            vec![Unsure {
                paths: self.unsure_paths.clone(),
                exclude: Vec::new(),
                matching: self.unsure_matching.clone(),
                reason: self.unsure_reason.clone().unwrap_or_default(),
            }]
        });
        let proof_allowance = allowance(self.unproven_until.as_deref(), self.unproven_reason)?;
        let (exclude, renew_exclude) = exclusions(
            self.exclude,
            self.renew_exclude,
            self.exclude_reason,
            self.exclude_until,
        )?;
        let fields = RuleFields {
            strength: self.strength.map(|strength| match strength {
                StrengthArg::Must => Strength::Must,
                StrengthArg::Should => Strength::Should,
                StrengthArg::Tolerate => Strength::Tolerate,
            }),
            tolerated: self.tolerate,
            enforcer,
            paths: (!self.paths.is_empty()).then_some(self.paths),
            exclude,
            renew_exclude,
            mode: self.mode.map(|mode| match mode {
                ModeArg::Tree => RuleMode::Tree,
                ModeArg::Change => RuleMode::Change,
            }),
            batch: self.batch.map(|batch| match batch {
                BatchArg::ByFile => BatchField::ByFile,
                BatchArg::ByCrate => BatchField::ByCrate,
                BatchArg::None => BatchField::None,
            }),
            agents_may: self.agents_may.map(|class| match class {
                AgentsMayArg::Discuss => OrDefault::Value(AgentReach::Discuss),
                AgentsMayArg::ConfirmFirst => OrDefault::Value(AgentReach::ConfirmFirst),
                AgentsMayArg::DraftPr => OrDefault::Value(AgentReach::DraftPr),
                AgentsMayArg::Merge => OrDefault::Value(AgentReach::Merge),
                AgentsMayArg::Default => OrDefault::DEFAULT,
            }),
            priority: self.priority,
            edit_budget: self.edit_budget.map(|budget| match budget {
                EditBudgetArg::FlaggedLinesOnly => OrDefault::Value(EditBudget::FlaggedLinesOnly),
                EditBudgetArg::SameFileMechanical => {
                    OrDefault::Value(EditBudget::SameFileMechanical)
                }
                EditBudgetArg::DeleteSymbol => OrDefault::Value(EditBudget::DeleteSymbol),
                EditBudgetArg::CrossFile => OrDefault::Value(EditBudget::CrossFile),
                EditBudgetArg::Default => OrDefault::DEFAULT,
            }),
            unsure,
            examples: replace_examples,
            add_examples,
            add_criterion_examples: (!add_criterion_examples.is_empty())
                .then_some(add_criterion_examples),
            proof_allowance,
            review_by: self.review_by,
            review_note: self.review_reason,
            review_days: self.review_days,
        };
        Ok((!fields.is_empty()).then_some(fields))
    }
}
