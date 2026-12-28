//! Shared command services used by the CLI and the dashboard: one typed
//! request and one versioned response envelope per workflow.
//!
//! Each workflow lives in its own module: `init`, `dash`, `change`, `check`
//! and `explain`; `snapshot` binds a check's report to what it read, and `trail`
//! reads the rulebook's Git log.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::domain::{
    ActorKind, AgentReach, EditBudget, Enforcer, Exclusion, OrDefault, ProofAllowance, RuleExample,
    RuleSource, Strength, WhenFlagged,
};
use crate::layout::{LayoutError, ProjectLayout};

mod change;
pub(crate) mod check;
pub(crate) mod command_line;
mod compile;
mod dash;
mod explain;
pub(crate) mod export;
mod init;
mod pack_export;
mod pack_files;
mod pack_import;
mod packs;
mod ratchet;
mod rubric;
mod snapshot;
mod trail;

pub use command_line::{change_command, quote};
pub use dash::load_page;
pub use explain::{explain_markdown, ExplainRequest};
pub use pack_export::{pack_plan, pack_text, PackChoice};
pub use packs::RulePack;
pub use trail::{
    decision_trail, rulebook_log, rulebook_texts, rulebook_versions, RulebookCommit, TRAIL_HEADER,
};

/// Environment variables agent hosts set in the shells they run. Any of them
/// makes the caller an agent, whatever else is true.
pub const AGENT_MARKERS: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CODEX_SANDBOX",
    "CODEX_THREAD_ID",
    "CURSOR_AGENT",
    "GEMINI_CLI",
];

/// Who is calling: a person at a terminal, or an agent. Anything that is not
/// clearly a person (no terminal on stdin, or an agent host's marker in the
/// environment) is an agent, so an agent can never pass as a person by
/// leaving something out.
pub fn detect_actor() -> ActorKind {
    if agent_reason().is_none() {
        ActorKind::Person
    } else {
        ActorKind::Agent
    }
}

/// Why `detect_actor` treats the caller as an agent, in words a refusal can
/// quote; `None` for a person at a terminal. It names an agent host's marker
/// variable, never its value.
pub fn agent_reason() -> Option<String> {
    use std::io::IsTerminal;
    if let Some(name) = AGENT_MARKERS
        .iter()
        .find(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
    {
        return Some(format!(
            "{name} is set in its environment, as an agent host sets it in the shells it runs"
        ));
    }
    if !std::io::stdin().is_terminal() {
        return Some("its standard input is not a terminal".into());
    }
    None
}

/// What a person-only refusal says about who asked: why the caller counts
/// as an agent, and where a person runs the command instead. The refusal
/// itself is as strict whatever this says.
pub fn agent_note(reason: Option<&str>) -> String {
    let why = reason.map_or_else(
        || "This request was made for an agent.".to_string(),
        |reason| format!("This caller counts as an agent because {reason}."),
    );
    format!(
        "{why} A person runs the same command in their own terminal, outside any agent's session."
    )
}

pub const RESPONSE_SCHEMA: &str = "whetstone.command-response.v1";

// A request lives for one call, so its size does not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum ServiceRequest {
    /// Bare `wh`: the rulebook map in a repository that has one, and the
    /// commands otherwise. Read-only.
    Orientation(PathBuf),
    Init(InitRequest),
    Dash(DashRequest),
    Change(ChangeRequest),
    Check(CheckRequest),
    Explain(ExplainRequest),
}

#[derive(Debug, Clone)]
pub struct DashRequest {
    pub project_dir: PathBuf,
    pub request_id: Option<String>,
    pub search: Option<String>,
    pub as_of: Option<String>,
    pub page_size: usize,
    /// Include the show-me-your-work TSV decision trail as `data.trail`.
    pub trail: bool,
    /// Include the deterministic lossless Markdown projection as `data.markdown`.
    pub markdown: bool,
    /// Expand examples and rubric criterion anchors inside `data.markdown`.
    pub detail: bool,
}

impl DashRequest {
    pub fn basic(project_dir: PathBuf, request_id: Option<String>) -> Self {
        Self {
            project_dir,
            request_id,
            search: None,
            as_of: None,
            page_size: 100,
            trail: false,
            markdown: false,
            detail: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InitAction {
    #[default]
    Inspect,
    /// Draft the owner's mission, principles and accepted starter rules
    /// into the rulebook.
    Agree,
    Cancel,
    /// Install the Git hooks or scaffold CI, as asked.
    Wire,
    /// Install the Git hooks and scaffold CI.
    Setup,
}

#[derive(Debug, Clone, Default)]
pub struct InitRequest {
    pub project_dir: PathBuf,
    pub request_id: Option<String>,
    pub action: InitAction,
    pub mission: Option<String>,
    /// Catalogue principle ids the owner picked (agree).
    pub principles: Vec<String>,
    /// The owner's own principles, in their words (agree).
    pub custom_principles: Vec<String>,
    /// Starter rule ids the owner accepts, or `all` (agree).
    pub starters: Vec<String>,
    /// Report exact writes without performing them.
    pub dry_run: bool,
    /// Install the Git pre-commit and pre-push hooks (wire).
    pub hooks: bool,
    /// Scaffold the workflow that runs the required whetstone/policy check (wire).
    pub ci: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// The purpose (`mission` is its old name).
    Purpose,
    Campaign,
    Category,
    Principle,
    Rule,
    /// The rulebook's `defaults.when_flagged`.
    Defaults,
}

/// The links of the rulebook's hierarchy, given one by one (`wh change
/// --campaign ... --category ... --owner ...`, or the page's form): what a
/// rule or principle serves, a principle's category and what it yields to,
/// a category's owners and a campaign's status and measures. An edit changes
/// only the fields given; `none` clears a campaign, a category or a
/// category's owners.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct HierarchyFields {
    /// The campaign a rule or principle serves, or `none`.
    pub campaign: Option<String>,
    /// A principle's category, or `none`.
    pub category: Option<String>,
    /// A category's owners (ordered opaque handles), replacing the ones it
    /// has; `Some(vec![])` clears them.
    pub owners: Option<Vec<String>>,
    /// The principles a principle yields to, replacing the ones it has.
    pub yields_to: Option<Vec<crate::domain::YieldsTo>>,
    /// A campaign's status.
    pub status: Option<crate::domain::CampaignStatus>,
    /// The rules a campaign is measured by, replacing the ones it has.
    pub measures: Option<Vec<crate::domain::Measure>>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawHierarchyFields {
    campaign: Option<String>,
    category: Option<String>,
    owner: Option<String>,
    owners: Option<Vec<String>>,
    yields_to: Option<Vec<crate::domain::YieldsTo>>,
    status: Option<crate::domain::CampaignStatus>,
    measures: Option<Vec<crate::domain::Measure>>,
}

impl<'de> Deserialize<'de> for HierarchyFields {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawHierarchyFields::deserialize(deserializer)?;
        let owners = match (raw.owner, raw.owners) {
            (Some(_), Some(_)) => {
                return Err(serde::de::Error::custom(
                    "hierarchy has either `owner` or `owners`, not both",
                ));
            }
            (Some(owner), None) => {
                let trimmed = owner.trim();
                if trimmed.is_empty() || trimmed == "none" {
                    Some(Vec::new())
                } else {
                    Some(vec![trimmed.to_string()])
                }
            }
            (None, Some(owners)) => Some(owners),
            (None, None) => None,
        };
        Ok(Self {
            campaign: raw.campaign,
            category: raw.category,
            owners,
            yields_to: raw.yields_to,
            status: raw.status,
            measures: raw.measures,
        })
    }
}

impl HierarchyFields {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A single example to append onto an existing soft rubric's criterion `N` (1-based).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CriterionExampleAppend {
    pub criterion: usize,
    pub example: RuleExample,
}

/// A rule's fields given one by one (`wh change --strength ... --ast ...`,
/// or the page's rule form): a new rule needs a strength and an enforcer;
/// an edit to an existing rule changes only the fields given.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuleFields {
    pub strength: Option<Strength>,
    /// A tolerate rule's count of breaks; it only falls, and at zero the
    /// rule is written as must.
    pub tolerated: Option<u32>,
    pub enforcer: Option<Enforcer>,
    pub paths: Option<Vec<String>>,
    /// The paths the rule never applies to; an empty list excludes nothing.
    /// One given with no reason keeps the reason and date the rule already
    /// holds for its glob.
    pub exclude: Option<Vec<Exclusion>>,
    /// A later last day for exclusions the rule holds, leaving the others.
    pub renew_exclude: Option<RenewedExclusions>,
    pub mode: Option<crate::domain::RuleMode>,
    /// `when_flagged.batch`.
    pub batch: Option<BatchField>,
    /// `when_flagged.agents_may`, or `default` to inherit; `sweep`, its
    /// old name, reads the same. With `--kind defaults`, the rulebook's.
    #[serde(alias = "sweep")]
    pub agents_may: Option<OrDefault<AgentReach>>,
    /// `when_flagged.priority`, or `default` to inherit; `sweep_priority`,
    /// its old name, reads the same. With `--kind defaults`, the rulebook's.
    #[serde(alias = "sweep_priority")]
    pub priority: Option<OrDefault<u8>>,
    /// `when_flagged.edit_budget`, or `default` to inherit; `sweep_scope`,
    /// its old name, reads the same. With `--kind defaults`, the rulebook's.
    #[serde(alias = "sweep_scope")]
    pub edit_budget: Option<OrDefault<EditBudget>>,
    /// `when_flagged.unsure`; `sweep_unsure`, its old name, reads the same.
    #[serde(alias = "sweep_unsure")]
    pub unsure: Option<Vec<crate::domain::Unsure>>,
    /// The rule's examples, replacing the ones it has.
    pub examples: Option<Vec<RuleExample>>,
    /// Examples to append onto an existing hard rule without replacing prior ones.
    pub add_examples: Option<Vec<RuleExample>>,
    /// Examples to append onto specific criteria of an existing soft rubric.
    pub add_criterion_examples: Option<Vec<CriterionExampleAppend>>,
    /// How long a must rule may block without proof, or `none` to clear it.
    /// Alone, with no rule named, it goes to every must rule that lacks
    /// proof and has none.
    pub proof_allowance: Option<AllowanceField>,
    /// The last day before a should or tolerate rule is owed a decision.
    pub review_by: Option<crate::date::Date>,
    /// Why `review_by` moves later than the date the rule holds.
    pub review_note: Option<String>,
    /// With `--kind defaults` only: the days a new should or tolerate rule
    /// has before a decision is owed, or `default` for the built-in period.
    pub review_days: Option<OrDefault<u32>>,
}

/// The exclusions an edit gives a later last day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenewedExclusions {
    /// Each a glob the rule excludes.
    pub globs: Vec<String>,
    pub until: crate::date::Date,
    /// Replaces the reason each one holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// An edit's proof allowance: one to hold, or `none` to clear the one held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AllowanceField {
    Given(ProofAllowance),
    Cleared(NoneWord),
}

/// The word `none` in an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoneWord {
    None,
}

impl AllowanceField {
    pub const CLEARED: Self = Self::Cleared(NoneWord::None);
}

impl RuleFields {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// `when_flagged` with the members these fields name changed, and
    /// those given as `default` dropped.
    pub fn applied_to(&self, mut when_flagged: WhenFlagged) -> WhenFlagged {
        if let Some(batch) = self.batch {
            when_flagged.batch = batch.batch();
        }
        if let Some(agents_may) = self.agents_may {
            when_flagged.agents_may = agents_may.held();
        }
        if let Some(edit_budget) = self.edit_budget {
            when_flagged.edit_budget = edit_budget.held();
        }
        if let Some(priority) = self.priority {
            when_flagged.priority = priority.held();
        }
        if let Some(unsure) = &self.unsure {
            when_flagged.unsure = unsure.clone();
        }
        when_flagged
    }
}

/// How a scan groups a rule's flags, or `none` for one finding per flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BatchField {
    ByFile,
    ByCrate,
    None,
}

impl BatchField {
    pub fn batch(self) -> Option<crate::domain::Batch> {
        match self {
            Self::ByFile => Some(crate::domain::Batch::ByFile),
            Self::ByCrate => Some(crate::domain::Batch::ByCrate),
            Self::None => None,
        }
    }
}

/// Always stored boxed (`Option<Box<ChangeDefinition>>`), so the rule
/// variant's size never inflates the requests that carry it. Written with
/// `when_flagged`; a rule definition's flat names read the same.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    remote = "Self",
    tag = "type",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ChangeDefinition {
    Rule {
        strength: Strength,
        /// A tolerate rule's count of breaks.
        #[serde(default)]
        tolerated: Option<u32>,
        enforcer: Enforcer,
        #[serde(default)]
        examples: Vec<RuleExample>,
        #[serde(default)]
        source: Option<RuleSource>,
        #[serde(default)]
        paths: Vec<String>,
        /// Paths the rule never applies to; absent (or null) means generated
        /// code, and an empty list excludes nothing.
        #[serde(default)]
        exclude: Option<Vec<Exclusion>>,
        /// `tree` (the default) or `change`: checked only against a base.
        #[serde(default)]
        mode: crate::domain::RuleMode,
        /// What happens to its flags; an absent member inherits.
        #[serde(default, skip_serializing_if = "WhenFlagged::is_empty")]
        when_flagged: WhenFlagged,
    },
    Principle {
        /// A principle id from the default pack, pstack.
        #[serde(default)]
        pstack: Option<String>,
        /// A principle from any loaded pack: `<id>` or `<pack>/<id>`. With
        /// neither this nor `pstack`, the principle is the owner's own.
        #[serde(default)]
        principle: Option<String>,
        #[serde(default)]
        rationale: Option<String>,
    },
}

impl<'de> Deserialize<'de> for ChangeDefinition {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let crate::domain::UniqueKeys(mut value) =
            crate::domain::UniqueKeys::deserialize(deserializer)?;
        if let Some(object) = value
            .as_object_mut()
            .filter(|object| object.get("type").and_then(Value::as_str) == Some("rule"))
        {
            crate::domain::nest_when_flagged(object).map_err(serde::de::Error::custom)?;
        }
        ChangeDefinition::deserialize(value).map_err(serde::de::Error::custom)
    }
}

impl Serialize for ChangeDefinition {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        ChangeDefinition::serialize(self, serializer)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ChangeRequest {
    pub project_dir: PathBuf,
    pub request_id: Option<String>,
    pub kind: Option<ChangeKind>,
    pub record_id: Option<String>,
    pub content: Option<String>,
    pub definition: Option<Box<ChangeDefinition>>,
    /// A rule's fields one by one; with `definition`, they must agree.
    pub rule: Option<Box<RuleFields>>,
    /// The hierarchy's links: campaign, category, owner, yields-to, a
    /// campaign's status and measures.
    pub hierarchy: Option<Box<HierarchyFields>>,
    /// Seed a rule's examples from a reviewer's correction: a commit, a
    /// range (`a..b`) or a patch file; each hunk's before is a flag example
    /// and its after a pass example.
    pub from_diff: Option<String>,
    /// With `from_diff`: append the extracted examples onto an existing rule
    /// instead of replacing its examples.
    pub append_examples: bool,
    /// With `from_diff`: append the changed lines onto criterion N (1-based)
    /// of an existing rubric rule, the before as a flag anchor and the after
    /// as a pass anchor, with the reviewer's reason (`rationale`).
    pub append_criterion: Option<usize>,
    /// Move a rubric's criterion into the hard rule `record_id` names:
    /// `<rubric rule id>=<N>`, N from 1.
    pub graduate: Option<String>,
    /// Record on the rubric `record_id` names the calibration this JSON
    /// file holds.
    pub calibration: Option<PathBuf>,
    /// Draft a rule from a template (`list` lists them), with `params`.
    pub template: Option<String>,
    /// With `template`: its parameters as `name=value`.
    pub params: Vec<String>,
    /// The rule's or principle's rationale, the reason for a retirement, or
    /// the body of the commit that accepts the drafted edits.
    pub rationale: Option<String>,
    /// Show the exact effect without writing or committing anything.
    pub preview: bool,
    /// Commit the rulebook's drafted edits.
    pub accept: bool,
    /// Restore the rulebook to its last commit.
    pub withdraw: bool,
    /// Take a rule or principle out of the rulebook, recording why.
    pub retire: Option<String>,
    /// Who is asking: a person, or an agent (the default, so nothing passes
    /// as a person by omission).
    pub actor: ActorKind,
    /// Why the caller was taken for an agent, when the command line decided
    /// it (`agent_reason`); a refusal quotes it.
    pub agent_reason: Option<String>,
    /// Write a rule even when its probe says the enforcer cannot be checked
    /// on this repository. It never waives a must rule's proof.
    pub allow_unvalidated: bool,
    /// The principle the rule serves, by a principle id held in the
    /// rulebook; written as the rule's source.
    pub serves: Option<String>,
    /// Compile rules from this prose: probed drafts for what names an
    /// enforcer, and the rest returned as needing one.
    pub from_text: Option<String>,
    /// Compile rules from these files, in order: paths, or globs matched
    /// against the repository's tracked files.
    pub from_file: Vec<String>,
    /// With `from_text` or `from_file`: begin at this candidate (1-based),
    /// to continue a compile that had more candidates than one request takes.
    pub start_at: Option<usize>,
    /// The guidance a hand-drafted rule replaces, as `path:line` or
    /// `path:line-end`: written as the rule's prose source.
    pub source_prose: Option<String>,
    /// Draft a rule from a finding: its fingerprint, or `<rule id>@<path[:line]>`.
    pub from_finding: Option<String>,
    /// With `from_finding`: the scan's findings file.
    pub findings: Option<PathBuf>,
    /// Write the committed rulebook's rules and principles as a rule pack to
    /// this file, for another repository to import as drafts.
    pub export_pack: Option<String>,
    /// With `export_pack`: keep each rule's repository paths.
    pub include_paths: bool,
    /// With `export_pack`: write the rulebook's own principles as a
    /// principle pack instead of a rule pack.
    pub principles: bool,
    /// Import a rule pack's rules and principles as drafts, or install a
    /// principle pack: a file, an https URL or a built-in pack name.
    pub import_pack: Option<String>,
    /// A pack's text, handed over by the dashboard instead of `import_pack`.
    pub import_text: Option<String>,
    /// With a pack: only these rule or principle ids, and the principles
    /// the rules serve.
    pub only: Vec<String>,
    /// With `export_pack`: the rules that keep their repository paths.
    pub keep_paths: Vec<String>,
    /// With `export_pack`: carry the script and fixture files the rules need;
    /// without it those rules are left out.
    pub with_scripts: bool,
    /// With `export_pack`: tracked files to carry beyond those a command names.
    pub with_files: Vec<String>,
    /// With `export_pack`: the pack's name.
    pub pack_name: Option<String>,
    /// With `export_pack`: the pack's version.
    pub pack_version: Option<String>,
    /// With an import: `<from>=<to>` path prefix rewrites.
    pub map_paths: Vec<String>,
    /// With an import: a person's consent for the pack's commands to run
    /// and its files to be written.
    pub allow_commands: bool,
    /// Draft the rulebook's strict mode (`require_served`) on or off.
    pub require_served: Option<bool>,
    /// With `preview`: replay the candidate rule across the last `N` commits on HEAD.
    pub history: Option<usize>,
    /// Lower the count of every tolerate rule (or of the one `record_id`
    /// names) to the breaks its enforcer finds over the tree.
    pub ratchet: bool,
}

/// Which in-force rules a check runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GateMode {
    /// Every in-force rule (or those named by `rules`).
    #[default]
    All,
    /// Rules that apply to what changed.
    Changed,
    /// Pre-commit: mechanical content checks on the staged index only.
    Staged,
    /// Every rule below must, each flag reported as a finding.
    Scan,
}

#[derive(Debug, Clone, Default)]
pub struct CheckRequest {
    pub project_dir: PathBuf,
    pub request_id: Option<String>,
    pub rules: Vec<String>,
    /// Rules to omit from this check (cannot overlap with `rules`).
    pub exclude_rules: Vec<String>,
    pub gate_mode: GateMode,
    pub timeout_seconds: Option<u64>,
    /// How many rules run at once; `None` is one per core, at most eight.
    pub jobs: Option<usize>,
    /// Report the selection and exact commands without executing anything.
    pub dry_run: bool,
    /// The required CI check: enforce the committed rulebook only, refusing
    /// one with uncommitted changes.
    pub ci: bool,
    /// Include paths changed since this revision (a committed change), not
    /// only the working tree.
    pub base: Option<String>,
    /// The commit a push sends (pre-push). The check reads the working tree,
    /// so it refuses unless that commit is checked out with no uncommitted
    /// tracked changes; changed paths then come from commits only.
    pub pushed: Option<String>,
    /// Run the selected rules' fixtures (their examples) instead of the
    /// tree.
    pub fixtures: bool,
    /// Replay the selected rule(s) across the last `N` commits on HEAD
    /// (content-pure AST and `whetstone/checks/` scripts only).
    pub history: Option<usize>,
}

impl CheckRequest {
    /// Whether `--rule` and `--exclude-rule` leave this rule in the check.
    pub(crate) fn names(&self, id: &str) -> bool {
        let listed = |ids: &[String]| ids.iter().any(|listed| listed == id);
        (self.rules.is_empty() || listed(&self.rules)) && !listed(&self.exclude_rules)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    Success,
    Violated,
    Unknown,
    Unavailable,
    NeedsDecision,
    NeedsInput,
    Stale,
    Conflict,
}

impl ServiceState {
    /// The envelope's own word for the state.
    pub fn label(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Violated => "violated",
            Self::Unknown => "unknown",
            Self::Unavailable => "unavailable",
            Self::NeedsDecision => "needs_decision",
            Self::NeedsInput => "needs_input",
            Self::Stale => "stale",
            Self::Conflict => "conflict",
        }
    }

    pub fn exit_code(self) -> i32 {
        match self {
            Self::Success => 0,
            Self::Violated => 1,
            Self::Unknown => 3,
            Self::Unavailable => 4,
            Self::NeedsDecision => 5,
            Self::NeedsInput => 6,
            Self::Stale => 7,
            Self::Conflict => 8,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceEvidence {
    pub kind: String,
    pub locator: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequiredSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checker_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust_digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceResponse {
    pub schema: String,
    pub schema_version: u16,
    pub request_id: String,
    pub workflow: String,
    pub state: ServiceState,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_snapshot: Option<RequiredSnapshot>,
    #[serde(default)]
    pub evidence: Vec<ServiceEvidence>,
    #[serde(default)]
    pub blocking_questions: Vec<String>,
    #[serde(default)]
    pub permitted_actions: Vec<String>,
    pub data: Value,
}

impl ServiceResponse {
    /// Construct an envelope for workflows implemented outside this module.
    pub fn new_public(
        request_id: String,
        workflow: &str,
        state: ServiceState,
        summary: impl Into<String>,
    ) -> Self {
        Self::new(request_id, workflow, state, summary)
    }

    pub(crate) fn new(
        request_id: String,
        workflow: &str,
        state: ServiceState,
        summary: impl Into<String>,
    ) -> Self {
        Self {
            schema: RESPONSE_SCHEMA.into(),
            schema_version: 1,
            request_id,
            workflow: workflow.into(),
            state,
            summary: summary.into(),
            required_snapshot: None,
            evidence: Vec::new(),
            blocking_questions: Vec::new(),
            permitted_actions: Vec::new(),
            data: json!({}),
        }
    }
}

#[derive(Debug, Default)]
pub struct CommandService;

impl CommandService {
    pub fn execute(&self, request: ServiceRequest) -> ServiceResponse {
        match request {
            ServiceRequest::Orientation(project_dir) => orientation(&project_dir),
            ServiceRequest::Init(request) => init::init(request),
            ServiceRequest::Dash(request) => dash::dash(request),
            ServiceRequest::Change(request) => change::change(request),
            ServiceRequest::Check(request) => check::check(request),
            ServiceRequest::Explain(request) => explain::explain(request),
        }
    }
}

/// Bare `wh`: honest, read-only orientation.
fn orientation(project_dir: &std::path::Path) -> ServiceResponse {
    if let Some(map) = rulebook_map(project_dir) {
        return map;
    }
    let mut response = ServiceResponse::new(
        "orientation".into(),
        "orientation",
        ServiceState::Success,
        "Whetstone keeps the rulebook in whetstone/rulebook.json and checks every rule at pre-commit, pre-push and CI.",
    );
    response.permitted_actions = vec![
        "wh init".into(),
        "wh dash".into(),
        "wh change".into(),
        "wh check".into(),
        "wh explain".into(),
    ];
    response.data = json!({
        "workflows": ["init", "dash", "change", "check", "explain"],
        "available_now": ["init", "dash", "change", "check", "explain"],
        "rulebook": crate::rulebook::RULEBOOK_PATH,
        "read_only": true,
    });
    response
}

/// Bare `wh` in a repository with a rulebook: the map, from the same
/// projection `wh dash --json` reads (`data.current`).
fn rulebook_map(project_dir: &std::path::Path) -> Option<ServiceResponse> {
    let layout = ProjectLayout::resolve(project_dir).ok()?;
    let book = crate::rulebook::load(layout.project_root()).ok()?;
    let today = match crate::date::Date::today() {
        Ok(today) => today,
        Err(error) => return Some(unknown_response("orientation", "orientation".into(), error)),
    };
    let log = rulebook_log(layout.project_root());
    let current = dash::current(&layout, Some(&book), &log, today);
    let header = &current["header"];
    let mut response = ServiceResponse::new(
        "orientation".into(),
        "orientation",
        ServiceState::Success,
        format!(
            "The rulebook: {}",
            header["summary"].as_str().unwrap_or_default()
        ),
    );
    response.permitted_actions = vec![
        "wh explain --for <paths>".into(),
        "wh explain <id> (or purpose)".into(),
        "wh change".into(),
        "wh check".into(),
        "wh check --fixtures".into(),
        "wh dash".into(),
    ];
    response.data = json!({
        "workflows": ["init", "dash", "change", "check", "explain"],
        "rulebook": crate::rulebook::RULEBOOK_PATH,
        "current": current,
        "read_only": true,
    });
    Some(response)
}

/// Current UTC time in RFC 3339 form, second precision.
pub(crate) fn utc_now() -> String {
    Command::new("date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim().to_string())
        .filter(|value| value.ends_with('Z'))
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".into())
}

pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

pub(crate) fn bounded_input(
    value: Option<String>,
    name: &str,
    maximum: usize,
) -> Result<String, String> {
    let value = value.ok_or_else(|| format!("Provide {name}."))?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(format!("Provide non-empty {name}."))
    } else if trimmed.len() > maximum {
        Err(format!("{name} exceeds the {maximum}-byte limit."))
    } else {
        Ok(trimmed.to_string())
    }
}

pub(crate) fn bounded_request_id(
    value: Option<String>,
    fallback: String,
) -> Result<String, String> {
    let value = value.unwrap_or(fallback);
    if value.is_empty()
        || value.len() > 128
        || !value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | ':')
        })
    {
        Err("Request ID must be 1-128 ASCII letters, digits, dots, colons, underscores, or hyphens."
            .into())
    } else {
        Ok(value)
    }
}

pub(crate) fn unknown_response(
    workflow: &str,
    request_id: String,
    summary: String,
) -> ServiceResponse {
    let mut response = ServiceResponse::new(request_id, workflow, ServiceState::Unknown, summary);
    response.permitted_actions = vec![format!(
        "repair the input or environment, then wh {workflow}"
    )];
    response
}

pub(crate) fn project_error(
    workflow: &str,
    request_id: Option<String>,
    error: LayoutError,
) -> ServiceResponse {
    unknown_response(
        workflow,
        request_id.unwrap_or_else(|| workflow.into()),
        format!("Project identity could not be resolved: {error}"),
    )
}

pub(crate) fn project_label(root: &Path) -> String {
    root.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "project".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_states_have_stable_distinct_exit_codes() {
        let codes = [
            ServiceState::Success,
            ServiceState::Violated,
            ServiceState::Unknown,
            ServiceState::Unavailable,
            ServiceState::NeedsDecision,
            ServiceState::NeedsInput,
            ServiceState::Stale,
            ServiceState::Conflict,
        ]
        .map(ServiceState::exit_code);
        let unique = codes.into_iter().collect::<std::collections::BTreeSet<_>>();
        assert_eq!(unique.len(), codes.len());
    }
}
