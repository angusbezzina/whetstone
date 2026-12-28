//! The one-page dashboard's view model: a header line, the pending changes,
//! one health line, the rulebook (mission, then rules that block and rules
//! that report), suggestions for Add rule, History, and, before a mission
//! and a rule are committed, the guided setup.
//!
//! Every label is plain words the browser shows as is; ids and digests ride
//! along for the details toggle and for the edit forms.

use serde::Serialize;
use serde_json::{json, Value};

use super::diff::{self, EntryChange, FieldChange};
use super::{examples, rule_edit, starter_view, EditBase, StarterView};
use crate::domain::{
    AgentReach, Batch, EditBudget, Enforcer, FlagDefaults, Origin, Origins, PrincipleSource,
    Resolved, Rule, RuleMode, Strength, Unsure, DEFAULT_PRIORITY,
};
use crate::rulebook::{self, Rulebook};

/// One commit that touched the rulebook, with what it changed.
#[derive(Debug, Clone, Serialize)]
pub struct HistoryEntry {
    pub commit: String,
    pub short: String,
    pub author: String,
    pub at: String,
    pub subject: String,
    pub body: String,
    /// `added rule.x, changed strength of rule.y, edited the mission`.
    pub summary: String,
    pub changes: Vec<EntryChange>,
    /// False when the file at this commit was not JSON, so nothing was
    /// compared.
    pub readable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LastChange {
    pub commit: String,
    pub author: String,
    pub at: String,
    pub subject: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Counts {
    pub rules: usize,
    pub blocks: usize,
    pub reports: usize,
    pub principles: usize,
    /// Retired entries: rules and principles.
    pub retired: usize,
    /// Must rules without both a flag and a pass example their enforcers can
    /// run, whether or not an allowance covers them.
    pub unproven_must: usize,
    /// Should and tolerate rules past their review date.
    pub past_review: usize,
    /// The criteria of every rubric together.
    pub rubric_criteria: usize,
}

impl Counts {
    /// What the rulebook still owes and has let go: up to four counts side
    /// by side, none of them zero, which no reader is to add up.
    pub fn upkeep(&self) -> Vec<String> {
        [
            (
                self.unproven_must,
                format!(
                    "{} without proof",
                    plural(self.unproven_must, "must rule", "must rules")
                ),
            ),
            (
                self.past_review,
                format!(
                    "{} past review date",
                    plural(
                        self.past_review,
                        "should or tolerate rule",
                        "should or tolerate rules"
                    )
                ),
            ),
            (self.retired, format!("{} retired", self.retired)),
            (
                self.rubric_criteria,
                plural(self.rubric_criteria, "rubric criterion", "rubric criteria"),
            ),
        ]
        .into_iter()
        .filter_map(|(count, words)| (count > 0).then_some(words))
        .collect()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PageHeader {
    pub project: String,
    pub branch: Option<String>,
    /// The commit that last touched the rulebook, when it was ever committed.
    pub revision: Option<String>,
    /// `14 rules: 7 hard, 7 soft`.
    pub summary: String,
    pub counts: Counts,
    /// The counts of what is owed and let go that are not zero, in words,
    /// never combined.
    pub upkeep: Vec<String>,
    pub last_change: Option<LastChange>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Message {
    pub subject: String,
    pub body: String,
}

/// The working tree's edits to the rulebook that are not committed yet.
#[derive(Debug, Clone, Serialize)]
pub struct Pending {
    pub count: usize,
    pub summary: String,
    pub changes: Vec<EntryChange>,
    /// The commit message accepting would use.
    pub message: Message,
    /// The principle links the drafts add, remove or re-aim, and the gaps
    /// they open.
    pub links: LinkChanges,
    /// The terminal's way to settle the drafts: `accept` and `withdraw`.
    pub commands: Commands,
}

/// The `wh` command behind each action the page offers on an entry, by the
/// action's name.
pub type Commands = std::collections::BTreeMap<&'static str, String>;

/// What a draft does to the chain from principle to rule, from
/// `Rulebook::coverage()` before and after.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct LinkChanges {
    /// `{rule, principle}`: a rule now serves a principle it did not.
    pub added: Vec<Link>,
    /// `{rule, principle}`: a rule no longer serves the principle.
    pub removed: Vec<Link>,
    /// A rule that served one principle now serves another.
    pub reaimed: Vec<Reaim>,
    /// Principles no rule serves after the drafts that one did before.
    pub unserved: Vec<String>,
    /// Rules that serve no principle after the drafts and did, or were not
    /// there, before.
    pub unlinked: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Link {
    pub rule: String,
    pub principle: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Reaim {
    pub rule: String,
    pub from: String,
    pub to: String,
}

/// The chain's changes from `before` (the last commit) to `after`.
pub fn link_changes(before: Option<&Rulebook>, after: &Rulebook) -> LinkChanges {
    let links = |book: &Rulebook| {
        book.rules
            .iter()
            .filter_map(|entry| {
                book.principle_for(&entry.rule).map(|principle| {
                    (
                        entry.id.as_str().to_string(),
                        principle.id.as_str().to_string(),
                    )
                })
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let then = before.map(links).unwrap_or_default();
    let now = links(after);
    let mut changes = LinkChanges::default();
    for (rule, principle) in &now {
        match then.get(rule) {
            None => changes.added.push(Link {
                rule: rule.clone(),
                principle: principle.clone(),
            }),
            Some(old) if old != principle => changes.reaimed.push(Reaim {
                rule: rule.clone(),
                from: old.clone(),
                to: principle.clone(),
            }),
            Some(_) => {}
        }
    }
    for (rule, principle) in &then {
        if !now.contains_key(rule) {
            changes.removed.push(Link {
                rule: rule.clone(),
                principle: principle.clone(),
            });
        }
    }
    let ids = |list: Vec<crate::domain::RecordId>| {
        list.into_iter()
            .map(|id| id.as_str().to_string())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let gaps = |book: Option<&Rulebook>| {
        book.map(|book| {
            let coverage = book.coverage();
            (ids(coverage.unserved), ids(coverage.unanchored))
        })
        .unwrap_or_default()
    };
    let (unserved_then, unanchored_then) = gaps(before);
    let (unserved_now, unanchored_now) = gaps(Some(after));
    changes.unserved = unserved_now.difference(&unserved_then).cloned().collect();
    changes.unlinked = unanchored_now
        .difference(&unanchored_then)
        .cloned()
        .collect();
    changes
}

#[derive(Debug, Clone, Serialize)]
pub struct HealthItem {
    /// `gates`, `ci`, `rulebook`, `retire`, `coverage` or `principles`.
    pub kind: &'static str,
    /// `fail` (the rulebook cannot be read) or `warn`.
    pub tone: &'static str,
    pub text: String,
    /// The exact command that fixes it, or that shows what to do.
    pub fix: Option<String>,
    pub detail: Vec<String>,
    /// The ids of the rules and principles it is about.
    pub records: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Health {
    pub items: Vec<HealthItem>,
    /// The one line shown when nothing is wrong.
    pub healthy: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MissionView {
    pub statement: String,
    pub rationale: Option<String>,
    pub lifecycle: &'static str,
    pub edit: EditBase,
    /// `explain`: the mission, its principles and their proof.
    pub commands: Commands,
}

/// A campaign under the purpose: what serves it and, when measured, each
/// rule's count as the rulebook holds it against the target.
#[derive(Debug, Clone, Serialize)]
pub struct CampaignView {
    pub id: String,
    pub statement: String,
    pub why: String,
    /// `active` or `retired`.
    pub status: &'static str,
    /// The principles and rules that serve it, by id.
    pub principles: Vec<String>,
    pub rules: Vec<String>,
    pub measures: Vec<MeasureView>,
    /// An active campaign nothing serves: a gap, never a verdict.
    pub idle: bool,
    pub lifecycle: &'static str,
    /// `explain` and `edit`.
    pub commands: Commands,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeasureView {
    pub rule: String,
    pub target: u32,
    /// The rule's count as the rulebook holds it (a tolerate rule's
    /// tolerated count; 0 for must); none for a rule that holds no count.
    pub count: Option<u32>,
    pub met: Option<bool>,
}

/// A category and who is asked about it.
#[derive(Debug, Clone, Serialize)]
pub struct CategoryView {
    pub id: String,
    pub owner: Option<String>,
    pub owners: Vec<String>,
    pub statement: Option<String>,
    /// The principles in it, by id.
    pub principles: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct YieldView {
    pub principle: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PrincipleView {
    pub id: String,
    pub statement: String,
    pub rationale: Option<String>,
    /// Its category and that category's owners, when the rulebook names one.
    pub category: Option<String>,
    pub owner: Option<String>,
    pub owners: Vec<String>,
    /// The campaign it serves.
    pub campaign: Option<String>,
    /// The principles it gives way to, with the reason.
    pub yields_to: Vec<YieldView>,
    pub source: String,
    pub lifecycle: &'static str,
    /// The principle as `wh change` takes it, for editing in place.
    pub edit: EditBase,
    /// The ids of the rules that serve it, in file order.
    pub served_by: Vec<String>,
    /// Its pack's enforcer hint (`ast`, `lint`, `formatter`, `test`,
    /// `validator` or `none`), when it came from a loaded pack.
    pub enforcer_hint: Option<String>,
    /// What kind of rule could serve it, in plain words.
    pub hint: String,
    /// `explain`, `retire` and `serve` (a rule serving it).
    pub commands: Commands,
}

/// Where the chain from principle to rule breaks (`Rulebook::coverage`).
#[derive(Debug, Clone, Default, Serialize)]
pub struct CoverageView {
    pub unserved: Vec<CoverageEntry>,
    pub unanchored: Vec<CoverageEntry>,
    /// Active campaigns nothing serves.
    pub idle_campaigns: Vec<CoverageEntry>,
    /// Whether `wh change --accept` refuses a rulebook with gaps.
    pub require_served: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CoverageEntry {
    pub id: String,
    /// The principle's or the rule's statement.
    pub statement: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    /// The enforcer kind: ast, lint, formatter, test or validator.
    pub kind: &'static str,
    /// `a lint`, `a script`, `a code pattern` and so on.
    pub label: &'static str,
    pub command: String,
    pub language: Option<String>,
    /// The repository path of the `whetstone/checks/` script the command
    /// runs, when it runs one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stage {
    /// `commit`, `push` or `ci`.
    pub key: &'static str,
    pub label: &'static str,
    pub runs: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceView {
    pub kind: &'static str,
    pub label: String,
    pub reference: Option<String>,
    /// The guidance sentence the rule came from, when it came from one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prose: Option<ProseView>,
}

/// Where a rule's guidance sentence was, and what it said.
#[derive(Debug, Clone, Serialize)]
pub struct ProseView {
    /// `path:line` or `path:line-end`.
    pub at: String,
    pub text: String,
}

/// The guidance a rule came from, as one line: `AGENTS.md:12: "..."`.
pub fn prose_origin(rule: &Rule) -> Option<ProseView> {
    rule.source.prose.as_ref().map(|prose| ProseView {
        at: prose.reference(),
        text: prose.text.clone(),
    })
}

/// How a scan files the rule's flags. `class`, `label` and `scope` say
/// what [`WhenFlaggedView`] says, under the names a host read before it.
#[derive(Debug, Clone, Serialize)]
pub struct SweepView {
    pub class: &'static str,
    pub label: &'static str,
    pub priority: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch: Option<&'static str>,
    pub unsure: Vec<Unsure>,
}

/// What an agent may do with the rule's flags.
#[derive(Debug, Clone, Serialize)]
pub struct AgentsMayView {
    /// `discuss`, `confirm_first`, `draft_pr` or `merge`.
    pub class: &'static str,
    /// The class in plain words, completing "Agents may ...".
    pub label: &'static str,
    /// The edit budget (`flagged_lines_only` when nothing names one).
    pub edit_budget: &'static str,
    /// The edit budget in plain words.
    pub edit_budget_label: &'static str,
}

/// What happens to the rule's flags, each value as resolved and where it
/// came from (`rule`, `defaults` or `built_in`).
#[derive(Debug, Clone, Serialize)]
pub struct WhenFlaggedView {
    pub agents_may: &'static str,
    pub agents_may_label: &'static str,
    pub edit_budget: &'static str,
    pub edit_budget_label: &'static str,
    pub priority: u8,
    /// `by-file` or `by-crate`; null for one finding per flag.
    pub batch: Option<&'static str>,
    pub unsure: Vec<Unsure>,
    pub from: Origins,
}

/// The rulebook's `defaults.when_flagged`: the value a rule that names none
/// inherits, and whether the rulebook (`defaults`) or Whetstone
/// (`built_in`) gives it.
#[derive(Debug, Clone, Serialize)]
pub struct DefaultsView {
    pub agents_may: &'static str,
    pub agents_may_label: &'static str,
    pub edit_budget: &'static str,
    pub edit_budget_label: &'static str,
    pub priority: u8,
    pub from: Origins,
}

/// The rulebook's defaults, as the page and `wh explain` show them.
#[derive(Debug, Clone, Serialize)]
pub struct RulebookDefaultsView {
    pub when_flagged: DefaultsView,
}

pub fn agents_may_label(reach: AgentReach) -> &'static str {
    match reach {
        AgentReach::Discuss => "Post the flag and ask; never fix it",
        AgentReach::ConfirmFirst => "Fix it once a person approves the plan",
        AgentReach::DraftPr => "Open the fix as a draft PR",
        AgentReach::Merge => "Open the fix and hand it to the host's merge gate with no person",
    }
}

pub fn edit_budget_label(budget: EditBudget) -> &'static str {
    match budget {
        EditBudget::FlaggedLinesOnly => "Edit the flagged lines only",
        EditBudget::SameFileMechanical => "Make mechanical edits within the flagged file",
        EditBudget::DeleteSymbol => "Delete the flagged symbol and its local bindings",
        EditBudget::CrossFile => "Edit across files",
    }
}

/// What an agent may do with a rule's flags, as the page and `wh explain`
/// show it.
pub fn agents_may(resolved: &Resolved) -> AgentsMayView {
    AgentsMayView {
        class: resolved.agents_may.label(),
        label: agents_may_label(resolved.agents_may),
        edit_budget: resolved.edit_budget.label(),
        edit_budget_label: edit_budget_label(resolved.edit_budget),
    }
}

/// What happens to `rule`'s flags under `resolved`.
pub fn when_flagged(rule: &Rule, resolved: &Resolved) -> WhenFlaggedView {
    WhenFlaggedView {
        agents_may: resolved.agents_may.label(),
        agents_may_label: agents_may_label(resolved.agents_may),
        edit_budget: resolved.edit_budget.label(),
        edit_budget_label: edit_budget_label(resolved.edit_budget),
        priority: resolved.priority,
        batch: rule.when_flagged.batch.map(Batch::label),
        unsure: rule.when_flagged.unsure.clone(),
        from: resolved.from,
    }
}

/// How a scan files `rule`'s flags, under the names a host read before.
pub fn sweep(rule: &Rule, resolved: &Resolved) -> SweepView {
    SweepView {
        class: resolved.agents_may.label(),
        label: sweep_label(resolved.agents_may),
        priority: resolved.priority,
        scope: (resolved.from.edit_budget != Origin::BuiltIn).then(|| resolved.edit_budget.label()),
        batch: rule.when_flagged.batch.map(Batch::label),
        unsure: rule.when_flagged.unsure.clone(),
    }
}

/// The rulebook's defaults with the built-in value where it names none.
pub fn defaults_view(defaults: &FlagDefaults) -> RulebookDefaultsView {
    let from = |given: bool| {
        if given {
            Origin::Defaults
        } else {
            Origin::BuiltIn
        }
    };
    let agents_may = defaults.agents_may.unwrap_or_default();
    let edit_budget = defaults.edit_budget.unwrap_or_default();
    RulebookDefaultsView {
        when_flagged: DefaultsView {
            agents_may: agents_may.label(),
            agents_may_label: agents_may_label(agents_may),
            edit_budget: edit_budget.label(),
            edit_budget_label: edit_budget_label(edit_budget),
            priority: defaults.priority.unwrap_or(DEFAULT_PRIORITY),
            from: Origins {
                agents_may: from(defaults.agents_may.is_some()),
                edit_budget: from(defaults.edit_budget.is_some()),
                priority: from(defaults.priority.is_some()),
            },
        },
    }
}

/// One commit in a rule's own history.
#[derive(Debug, Clone, Serialize)]
pub struct RuleEvent {
    pub commit: String,
    pub short: String,
    pub author: String,
    pub at: String,
    pub subject: String,
    pub action: &'static str,
    pub fields: Vec<FieldChange>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RubricExampleView {
    pub input: String,
    pub expected: &'static str,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RubricCriterionView {
    pub question: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsure: Option<String>,
    pub examples: Vec<RubricExampleView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RubricView {
    pub scope: String,
    pub criteria: Vec<RubricCriterionView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleView {
    pub id: String,
    pub statement: String,
    pub rationale: String,
    pub strength: &'static str,
    /// A tolerate rule's count of breaks, which only falls.
    pub tolerated: Option<u32>,
    /// `hard` (a mechanical enforcer) or `soft` (a rubric a host judges).
    pub validation: &'static str,
    /// The rubric's scope and criteria, when `validation == "soft"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rubric: Option<RubricView>,
    /// The campaign the rule (or the principle it serves) serves.
    pub campaign: Option<String>,
    pub check: Check,
    pub stages: Vec<Stage>,
    pub paths: Vec<String>,
    /// The paths the rule never applies to: its own, or generated code when
    /// it names none.
    pub exclude: Vec<String>,
    /// `tree`, or `change`: checked only against a base, counted by a scan.
    pub mode: &'static str,
    /// `by-file` or `by-crate` when a scan groups the rule's flags.
    pub batch: Option<&'static str>,
    /// Number of non-generated repository files currently matched by this rule's
    /// paths/exclusions (when computed from the live repository).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files_in_scope: Option<usize>,
    pub examples: Vec<Value>,
    pub source: SourceView,
    /// The principle the rule serves, when its source names one held here.
    pub serves: Option<ServesView>,
    pub agents_may: AgentsMayView,
    pub sweep: SweepView,
    pub when_flagged: WhenFlaggedView,
    /// `accepted` (as committed), `changed` (edited since) or `new`.
    pub lifecycle: &'static str,
    pub digest: String,
    pub history: Vec<RuleEvent>,
    pub edit: EditBase,
    /// Whether the rule's examples prove it (`crate::proof`): AST fixtures
    /// run as the page is read; a command rule's come from its last
    /// evidence and are `not_run` without it.
    pub proof: Option<crate::proof::FixtureReport>,
    /// How long the rule may block before its examples prove it, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proof_allowance: Option<crate::domain::ProofAllowance>,
    /// A should or tolerate rule's review date: `review_by`, `review_note`
    /// and, once a decision is owed, `days_overdue`.
    #[serde(flatten)]
    pub review: Option<super::decisions::Review>,
    /// Git-derived over-time movement and live scope / inline suppression facts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trajectory: Option<super::trajectory::RuleTrajectory>,
    /// Why, and until when, the rule excludes the paths it gives a reason
    /// for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub exclusion_reasons: Vec<crate::domain::Exclusion>,
    /// Those of them past their last day, so a decision is owed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub expired_exclusions: Vec<crate::domain::Exclusion>,
    /// `explain`, `fixtures` and `retire`: the terminal's way to do what the
    /// row offers.
    pub commands: Commands,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServesView {
    pub id: String,
    pub statement: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleGroup {
    pub strength: &'static str,
    /// `Hard rules` or `Soft rules`.
    pub label: &'static str,
    pub hint: &'static str,
    pub rules: Vec<RuleView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RetiredView {
    pub id: String,
    pub reason: String,
    pub retired_in: Option<LastChange>,
}

/// Something Add rule offers: a starter rule detected for this repository,
/// or a principle from a loaded pack.
#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    /// `starter` or `principle`.
    pub kind: &'static str,
    pub id: String,
    pub title: String,
    pub detail: String,
    /// `must` or `should` for a starter; none for a principle.
    pub strength: Option<&'static str>,
    /// How it would be checked, in plain words.
    pub check: String,
    pub group: Option<String>,
    /// A principle its pack offers as a starting point.
    pub starting: bool,
    pub edit: EditBase,
}

#[derive(Debug, Clone, Serialize)]
pub struct SetupStep {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    /// `done` (committed), `drafted` (in the working tree only) or `todo`.
    pub state: &'static str,
    pub command: Option<&'static str>,
}

/// The guided setup, shown only until a mission and a rule are committed.
#[derive(Debug, Clone, Serialize)]
pub struct Setup {
    pub steps: Vec<SetupStep>,
    pub starters: Vec<StarterView>,
    /// The guidance the repository already wrote, which onboarding can
    /// start from; empty when there is none.
    pub guidance: crate::guidance::Inventory,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageView {
    pub header: PageHeader,
    pub pending: Option<Pending>,
    pub health: Health,
    /// Where the work is headed.
    pub purpose: Option<MissionView>,
    /// The purpose under its old name, kept until a v2 envelope.
    pub mission: Option<MissionView>,
    pub campaigns: Vec<CampaignView>,
    pub categories: Vec<CategoryView>,
    pub principles: Vec<PrincipleView>,
    pub principle_coverage: CoverageView,
    /// What a rule that names no `when_flagged` value of its own inherits.
    pub defaults: RulebookDefaultsView,
    pub groups: Vec<RuleGroup>,
    pub retired: Vec<RetiredView>,
    /// The rules worth retiring, each with its reason (`crate::retire`);
    /// empty when none is.
    pub retire_candidates: Vec<crate::retire::Candidate>,
    /// The rules owed a decision, each with a command per outcome.
    pub decisions_owed: Vec<super::decisions::Decision>,
    pub suggestions: Vec<Suggestion>,
    pub history: Vec<HistoryEntry>,
    pub setup: Option<Setup>,
    /// The rule templates `wh change --template` drafts from.
    pub templates: Vec<crate::templates::TemplateInfo>,
    /// The terminal's way to do what the page offers beyond one entry:
    /// `principle` (write one), `rule` (write one), `strict` (turn strict
    /// mode the other way) and `map` (the same view in a terminal).
    pub commands: Commands,
}

/// What the service reads before projecting the page.
pub struct PageInput<'a> {
    pub today: crate::date::Date,
    pub project_label: String,
    pub branch: Option<String>,
    /// The rulebook as last committed, and its raw JSON.
    pub head: Option<&'a Rulebook>,
    pub head_json: Option<&'a Value>,
    /// The working tree's rulebook file as raw JSON.
    pub book_json: Option<&'a Value>,
    /// The commit message accepting the drafts would use.
    pub message: Option<(String, String)>,
    pub hooks: crate::wire::GitHooks,
    /// Whether a CI workflow runs Whetstone's check.
    pub ci_wired: bool,
    /// Uncovered files and rules that read nothing (`crate::coverage`).
    pub coverage: Option<Value>,
    /// The rules worth retiring (`crate::retire`).
    pub retire_candidates: Vec<crate::retire::Candidate>,
    pub starters: Vec<crate::starter::Starter>,
    pub catalogue: crate::catalogue::Catalogue,
    /// The rulebook's Git history, newest first.
    pub history: Vec<HistoryEntry>,
    /// Each rule's proof, by rule id, read without running a command.
    pub proofs: std::collections::BTreeMap<String, crate::proof::FixtureReport>,
    /// Each rule's Git-derived trajectory and live scope/suppression counts, by rule id.
    pub trajectories: std::collections::BTreeMap<String, super::trajectory::RuleTrajectory>,
    /// The guidance the repository already wrote (`crate::guidance`).
    pub guidance: crate::guidance::Inventory,
}

/// How a rule is checked, in plain words.
pub fn check_label(enforcer: &Enforcer) -> &'static str {
    match enforcer {
        _ if enforcer.is_script() => "a script",
        Enforcer::Ast { .. } => "a code pattern",
        Enforcer::Lint { .. } => "a lint",
        Enforcer::Formatter { .. } => "a formatter",
        Enforcer::Test { .. } => "a test",
        Enforcer::Validator { .. } => "a command",
        Enforcer::Rubric { .. } => "a rubric a host judges",
    }
}

fn sweep_label(class: AgentReach) -> &'static str {
    match class {
        AgentReach::Discuss => "Discuss before fixing",
        AgentReach::ConfirmFirst => "Fix once a person approves the plan",
        AgentReach::DraftPr => "An agent may open a fix as a draft PR",
        AgentReach::Merge => "A host may merge the fix with no person when its own guards pass",
    }
}

fn stages(rule: &Rule) -> Vec<Stage> {
    // A rubric runs at no stage: a host judges it. A tolerate rule counts
    // the whole tree, which pre-commit leaves to pre-push and CI.
    let runs = !rule.enforcer.is_rubric();
    vec![
        Stage {
            key: "commit",
            label: "commit",
            runs: runs
                && rule.enforcer.runs_staged()
                && rule.mode == RuleMode::Tree
                && rule.strength != Strength::Tolerate,
        },
        Stage {
            key: "push",
            label: "push",
            runs,
        },
        Stage {
            key: "ci",
            label: "CI",
            runs,
        },
    ]
}

fn check(rule: &Rule) -> Check {
    let (_, command) = crate::gates::mechanism_label(rule);
    Check {
        kind: rule.enforcer.kind(),
        label: check_label(&rule.enforcer),
        command,
        language: match &rule.enforcer {
            Enforcer::Ast { language, .. } => language.clone(),
            _ => None,
        },
        script: rule.enforcer.script().map(str::to_string),
    }
}

fn rubric_view(enforcer: &Enforcer) -> Option<RubricView> {
    let Enforcer::Rubric {
        scope, criteria, ..
    } = enforcer
    else {
        return None;
    };
    Some(RubricView {
        scope: scope.clone(),
        criteria: criteria
            .iter()
            .map(|criterion| RubricCriterionView {
                question: criterion.question.clone(),
                unsure: criterion.unsure.clone(),
                examples: criterion
                    .examples
                    .iter()
                    .map(|example| RubricExampleView {
                        input: example.input.clone(),
                        expected: match example.expected {
                            crate::domain::ExampleVerdict::Pass => "pass",
                            crate::domain::ExampleVerdict::Flag => "flag",
                        },
                        reason: example.reason.clone(),
                        path: example.path.clone(),
                    })
                    .collect(),
            })
            .collect(),
    })
}

fn source(rule: &Rule) -> SourceView {
    let kind = rule.source.kind.label();
    let label = match kind {
        "owner" => "Written by the owner",
        "starter" => "A Whetstone starter rule",
        "pack" => "Imported from a rule pack",
        "principle" => "Derived from a principle",
        "mission" => "Derived from the mission",
        "prose" => "Compiled from prose guidance",
        "finding" => "Drafted from a recurring finding",
        _ => kind,
    };
    SourceView {
        kind,
        label: label.into(),
        reference: rule.source.reference.clone(),
        prose: prose_origin(rule),
    }
}

fn last_change(entry: &HistoryEntry) -> LastChange {
    LastChange {
        commit: entry.commit.clone(),
        author: entry.author.clone(),
        at: entry.at.clone(),
        subject: entry.subject.clone(),
    }
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn health(input: &PageInput<'_>, book: Option<&Rulebook>) -> Health {
    let mut items = Vec::new();
    let hooks = &input.hooks;
    let missing = [
        ("pre-commit", hooks.pre_commit),
        ("pre-push", hooks.pre_push),
        ("CI", input.ci_wired),
    ]
    .into_iter()
    .filter(|(_, installed)| !installed)
    .map(|(name, _)| name)
    .collect::<Vec<_>>();
    if book.is_some() && !missing.is_empty() {
        let hooks_missing = missing.iter().any(|name| *name != "CI");
        let flags = match (hooks_missing, !input.ci_wired) {
            (true, true) => "--hooks --ci",
            (true, false) => "--hooks",
            _ => "--ci",
        };
        let listed = match missing.as_slice() {
            [only] => (*only).to_string(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
            [] => String::new(),
        };
        items.push(HealthItem {
            kind: "gates",
            tone: "warn",
            text: format!(
                "The {listed} gate{} not installed, so {}.",
                if missing.len() == 1 { " is" } else { "s are" },
                if hooks_missing {
                    "rules run only when someone runs `wh check`"
                } else {
                    "pull requests are not checked"
                }
            ),
            fix: Some(format!("wh init --action wire {flags}")),
            detail: Vec::new(),
            records: Vec::new(),
        });
    }
    if let Some(first) = input.retire_candidates.first() {
        let candidates = &input.retire_candidates;
        items.push(HealthItem {
            kind: "retire",
            tone: "warn",
            text: format!(
                "{} worth retiring: {}. Only a person retires a rule.",
                plural(candidates.len(), "rule is", "rules are"),
                candidates
                    .iter()
                    .map(|candidate| match &candidate.reason {
                        crate::retire::Reason::Duplicate { of } => {
                            format!("{} repeats {of}", candidate.rule)
                        }
                        crate::retire::Reason::ScopeRot => {
                            format!("{} reads no file", candidate.rule)
                        }
                        crate::retire::Reason::FoughtNotFollowed(fought) => {
                            format!("{} {}", candidate.rule, fought.clause())
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            fix: Some(format!("{}  (or {})", first.retire, first.instead)),
            detail: candidates
                .iter()
                .map(|candidate| format!("{}: {}", candidate.rule, candidate.why))
                .collect(),
            records: candidates
                .iter()
                .map(|candidate| candidate.rule.clone())
                .collect(),
        });
    }
    if let Some(coverage) = &input.coverage {
        let uncovered = coverage["uncovered"]
            .as_array()
            .map(|groups| {
                groups
                    .iter()
                    .filter(|group| group["language"] != "other")
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let files = uncovered
            .iter()
            .filter_map(|group| group["files"].as_u64())
            .sum::<u64>() as usize;
        if files > 0 {
            items.push(HealthItem {
                kind: "coverage",
                tone: "warn",
                text: format!(
                    "{} across {} are not covered by any rule.",
                    plural(files, "source file", "source files"),
                    plural(uncovered.len(), "directory", "directories")
                ),
                fix: uncovered.first().map(|group| {
                    format!(
                        "wh change --from-text \"Code under {}/ must ...\" --preview",
                        group["directory"]
                            .as_str()
                            .unwrap_or(".")
                            .trim_end_matches('/')
                    )
                }),
                records: Vec::new(),
                detail: uncovered
                    .iter()
                    .map(|group| {
                        format!(
                            "{} ({}): {}",
                            group["directory"].as_str().unwrap_or_default(),
                            group["language"].as_str().unwrap_or_default(),
                            plural(
                                group["files"].as_u64().unwrap_or_default() as usize,
                                "file",
                                "files"
                            )
                        )
                    })
                    .collect(),
            });
        }
    }
    if let Some(book) = book {
        let coverage = book.coverage();
        if let Some(sentence) = coverage.sentence() {
            let fix = match (coverage.unanchored.first(), coverage.unserved.first()) {
                (Some(rule), Some(principle)) => format!(
                    "wh change --kind rule --record-id {} --serves {}",
                    rule.as_str(),
                    principle.as_str()
                ),
                (Some(rule), None) => format!(
                    "wh change --kind rule --record-id {} --serves <principle id>",
                    rule.as_str()
                ),
                (None, Some(principle)) => format!("wh explain {}", principle.as_str()),
                (None, None) => coverage.idle_campaigns.first().map_or_else(
                    || "wh explain purpose".into(),
                    |id| format!("wh explain {}", id.as_str()),
                ),
            };
            items.push(HealthItem {
                kind: "principles",
                tone: "warn",
                text: format!("{sentence}."),
                fix: Some(fix),
                detail: coverage
                    .unserved
                    .iter()
                    .map(|id| format!("{}: no rule serves it", id.as_str()))
                    .chain(
                        coverage
                            .unanchored
                            .iter()
                            .map(|id| format!("{}: serves no principle", id.as_str())),
                    )
                    .chain(
                        coverage
                            .idle_campaigns
                            .iter()
                            .map(|id| format!("{}: nothing serves this campaign", id.as_str())),
                    )
                    .collect(),
                records: coverage
                    .unserved
                    .iter()
                    .chain(&coverage.unanchored)
                    .chain(&coverage.idle_campaigns)
                    .map(|id| id.as_str().to_string())
                    .collect(),
            });
        }
        // A must rule nothing proves can be green and catch nothing.
        let unproven = book
            .rules
            .iter()
            .filter(|entry| entry.rule.strength.blocks())
            .filter_map(|entry| {
                let proof = input.proofs.get(entry.id.as_str())?;
                matches!(
                    proof.state,
                    crate::proof::ProofState::Failing
                        | crate::proof::ProofState::NoEvidence
                        | crate::proof::ProofState::Unknown
                        | crate::proof::ProofState::NotRun
                )
                .then_some((entry.id.as_str(), proof))
            })
            .collect::<Vec<_>>();
        if !unproven.is_empty() {
            let failing = unproven
                .iter()
                .any(|(_, proof)| proof.state == crate::proof::ProofState::Failing);
            items.push(HealthItem {
                kind: "proof",
                tone: if failing { "fail" } else { "warn" },
                text: format!(
                    "{} not proven by {} examples.",
                    plural(unproven.len(), "must rule is", "must rules are"),
                    if unproven.len() == 1 { "its" } else { "their" }
                ),
                fix: unproven.first().map(|(_, proof)| proof.command.clone()),
                detail: unproven
                    .iter()
                    .map(|(id, proof)| {
                        format!("{id} is {}: {}", proof.state.label(), proof.summary)
                    })
                    .collect(),
                records: unproven.iter().map(|(id, _)| (*id).to_string()).collect(),
            });
        }
    }
    let healthy = (book.is_some() && items.is_empty()).then(|| {
        "Gates installed at commit, push and CI; every rule reads files here.".to_string()
    });
    Health { items, healthy }
}

/// The enforcer hint a held principle's pack gives it, when the pack is
/// loaded.
fn pack_hint(input: &PageInput<'_>, source: &PrincipleSource) -> Option<String> {
    let (pack, id) = match source {
        PrincipleSource::Pstack { id, .. } => (crate::catalogue::DEFAULT_PACK, id.as_str()),
        PrincipleSource::Pack { pack, id, .. } => (pack.as_str(), id.as_str()),
        PrincipleSource::Custom => return None,
    };
    input
        .catalogue
        .principles
        .iter()
        .find(|entry| entry.pack == pack && entry.id == id)
        .map(|entry| entry.enforcer_hint.clone())
}

/// What kind of rule could serve a principle with this enforcer hint.
fn hint_text(hint: &str) -> String {
    match hint {
        "none" => {
            "No tool checks this; keep it as a principle, or write a rule that serves it".into()
        }
        hint => format!(
            "Could become a rule checked by {}",
            match hint {
                "lint" => "a lint",
                "test" => "a test",
                "ast" => "a code pattern",
                "formatter" => "a formatter",
                _ => "a script",
            }
        ),
    }
}

/// The chain from principle to rule as the page shows it.
fn coverage_view(book: Option<&Rulebook>) -> CoverageView {
    let Some(book) = book else {
        return CoverageView::default();
    };
    let coverage = book.coverage();
    let principle = |id: &crate::domain::RecordId| CoverageEntry {
        id: id.as_str().into(),
        statement: book
            .principles
            .iter()
            .find(|entry| &entry.id == id)
            .map(|entry| entry.principle.statement.clone())
            .unwrap_or_default(),
    };
    let rule = |id: &crate::domain::RecordId| CoverageEntry {
        id: id.as_str().into(),
        statement: book
            .rules
            .iter()
            .find(|entry| &entry.id == id)
            .map(|entry| entry.rule.statement.clone())
            .unwrap_or_default(),
    };
    let campaign = |id: &crate::domain::RecordId| CoverageEntry {
        id: id.as_str().into(),
        statement: book
            .campaign(id.as_str())
            .map(|entry| entry.campaign.statement.clone())
            .unwrap_or_default(),
    };
    CoverageView {
        unserved: coverage.unserved.iter().map(principle).collect(),
        unanchored: coverage.unanchored.iter().map(rule).collect(),
        idle_campaigns: coverage.idle_campaigns.iter().map(campaign).collect(),
        require_served: book.require_served,
    }
}

fn suggestions(input: &PageInput<'_>, book: Option<&Rulebook>) -> Vec<Suggestion> {
    let held = |id: &str| {
        book.is_some_and(|book| {
            book.rules.iter().any(|entry| entry.id.as_str() == id)
                || book.principles.iter().any(|entry| entry.id.as_str() == id)
        })
    };
    let starters = input
        .starters
        .iter()
        .filter(|starter| !held(starter.id))
        .map(|starter| Suggestion {
            kind: "starter",
            id: starter.id.into(),
            title: starter.title.into(),
            detail: starter.detected.clone(),
            strength: Some(starter.rule.strength.label()),
            check: format!("Checked by {}", check_label(&starter.rule.enforcer)),
            group: None,
            starting: false,
            edit: rule_edit(starter.id, &starter.rule),
        });
    let principles = input
        .catalogue
        .principles
        .iter()
        .filter(|entry| !held(&entry.record_id()))
        .map(|entry| Suggestion {
            kind: "principle",
            id: entry.record_id(),
            title: entry.text.clone(),
            detail: format!("{} {}", entry.pack, entry.pack_version),
            strength: None,
            check: hint_text(&entry.enforcer_hint),
            group: Some(entry.group.clone()),
            starting: entry.starting,
            edit: EditBase {
                kind: "principle",
                record_id: None,
                content: entry.text.clone(),
                rationale: entry.rationale.clone(),
                definition: json!({"type": "principle", "principle": entry.spec}),
            },
        });
    starters.chain(principles).collect()
}

/// Project the page from the working tree's rulebook (absent before one is
/// written).
pub fn page_view(book: Option<&Rulebook>, input: PageInput<'_>) -> PageView {
    let lifecycle = |id: &str| -> &'static str {
        let now = book.and_then(|book| rulebook::entry(book, id));
        match input.head.and_then(|head| rulebook::entry(head, id)) {
            None => "new",
            Some(then) if Some(&then) == now.as_ref() => "accepted",
            Some(_) => "changed",
        }
    };
    let events = |id: &str| -> Vec<RuleEvent> {
        input
            .history
            .iter()
            .filter_map(|entry| {
                let change = entry.changes.iter().find(|change| change.id == id)?;
                Some(RuleEvent {
                    commit: entry.commit.clone(),
                    short: entry.short.clone(),
                    author: entry.author.clone(),
                    at: entry.at.clone(),
                    subject: entry.subject.clone(),
                    action: change.action,
                    fields: change.fields.clone(),
                })
            })
            .collect()
    };
    let mission = book
        .filter(|book| !book.purpose.statement.trim().is_empty())
        .map(|book| MissionView {
            statement: book.purpose.statement.clone(),
            rationale: book.purpose.rationale.clone(),
            lifecycle: match input.head.map(|head| &head.purpose) {
                Some(then) if *then == book.purpose => "accepted",
                Some(then) if !then.statement.trim().is_empty() => "changed",
                _ => "new",
            },
            edit: EditBase {
                kind: "purpose",
                record_id: None,
                content: book.purpose.statement.clone(),
                rationale: book.purpose.rationale.clone(),
                definition: Value::Null,
            },
            commands: Commands::from([("explain", "wh explain purpose".to_string())]),
        });
    let campaigns = book
        .map(|book| {
            book.campaigns
                .iter()
                .map(|entry| {
                    let id = entry.id.as_str();
                    let servers = book.serving_campaign(&entry.id);
                    let principles = servers
                        .principles
                        .iter()
                        .map(|principle| principle.id.as_str().to_string())
                        .collect::<Vec<_>>();
                    let rules = servers
                        .rules
                        .iter()
                        .map(|rule| rule.id.as_str().to_string())
                        .collect::<Vec<_>>();
                    CampaignView {
                        id: id.into(),
                        statement: entry.campaign.statement.clone(),
                        why: entry.campaign.why.clone(),
                        status: entry.campaign.status.label(),
                        measures: entry
                            .campaign
                            .measures
                            .iter()
                            .map(|measure| {
                                let count = book
                                    .rules
                                    .iter()
                                    .find(|rule| rule.id == measure.rule)
                                    .and_then(|rule| Rulebook::held_count(&rule.rule));
                                MeasureView {
                                    rule: measure.rule.as_str().into(),
                                    target: measure.target,
                                    count,
                                    met: count.map(|count| count <= measure.target),
                                }
                            })
                            .collect(),
                        idle: entry.campaign.status.is_active()
                            && principles.is_empty()
                            && rules.is_empty()
                            && entry.campaign.measures.is_empty(),
                        principles,
                        rules,
                        lifecycle: lifecycle(id),
                        commands: Commands::from([
                            ("explain", format!("wh explain {id}")),
                            (
                                "edit",
                                format!("wh change --kind campaign --record-id {id} --content <target> --rationale <why>"),
                            ),
                        ]),
                    }
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let categories = book
        .map(|book| {
            book.categories
                .iter()
                .map(|category| CategoryView {
                    id: category.id.clone(),
                    owner: category.first_owner().map(str::to_string),
                    owners: category.owners.clone(),
                    statement: category.statement.clone(),
                    principles: book
                        .principles
                        .iter()
                        .filter(|entry| entry.principle.category.as_ref() == Some(&category.id))
                        .map(|entry| entry.id.as_str().to_string())
                        .collect(),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let principles = book
        .map(|book| book.principles.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|entry| PrincipleView {
            id: entry.id.as_str().into(),
            statement: entry.principle.statement.clone(),
            rationale: entry.principle.rationale.clone(),
            category: entry.principle.category.clone(),
            owner: book
                .and_then(|book| book.category(entry.principle.category.as_deref()?))
                .and_then(|category| category.first_owner().map(str::to_string)),
            owners: book
                .and_then(|book| book.category(entry.principle.category.as_deref()?))
                .map(|category| category.owners.clone())
                .unwrap_or_default(),
            campaign: entry
                .principle
                .campaign
                .as_ref()
                .map(|campaign| campaign.as_str().to_string()),
            yields_to: entry
                .principle
                .yields_to
                .iter()
                .map(|yielded| YieldView {
                    principle: yielded.principle.as_str().into(),
                    reason: yielded.reason.clone(),
                })
                .collect(),
            source: match &entry.principle.source {
                PrincipleSource::Pstack { version, .. } => format!("pstack {version}"),
                PrincipleSource::Pack { pack, version, .. } => format!("{pack} {version}"),
                PrincipleSource::Custom => "the owner's own".into(),
            },
            lifecycle: lifecycle(entry.id.as_str()),
            edit: EditBase {
                kind: "principle",
                record_id: Some(entry.id.as_str().into()),
                content: entry.principle.statement.clone(),
                rationale: entry.principle.rationale.clone(),
                definition: json!({
                    "type": "principle",
                    "principle": match &entry.principle.source {
                        PrincipleSource::Pstack { id, .. } => Some(id.clone()),
                        PrincipleSource::Pack { pack, id, .. } => Some(format!("{pack}/{id}")),
                        PrincipleSource::Custom => None,
                    },
                    "rationale": entry.principle.rationale,
                }),
            },
            served_by: book
                .map(|book| book.served_by(&entry.id))
                .unwrap_or_default()
                .iter()
                .map(|rule| rule.id.as_str().to_string())
                .collect(),
            enforcer_hint: pack_hint(&input, &entry.principle.source),
            // A pack's hint says what kind of rule could serve it; the
            // owner's own principle has none, so the page says what any
            // narrow rule could do.
            hint: pack_hint(&input, &entry.principle.source).map_or_else(
                || {
                    "A narrow rule can check part of it: a code pattern, a lint, a test or a script"
                        .to_string()
                },
                |hint| hint_text(&hint),
            ),
            commands: Commands::from([
                ("explain", format!("wh explain {}", entry.id.as_str())),
                (
                    "retire",
                    format!("wh change --retire {} --rationale <why>", entry.id.as_str()),
                ),
                (
                    "serve",
                    format!(
                        "wh change --kind rule --record-id <rule id> ... --serves {}",
                        entry.id.as_str()
                    ),
                ),
            ]),
        })
        .collect::<Vec<_>>();
    let mut rules = book
        .map(|book| book.rules.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            let id = entry.id.as_str();
            let rule = &entry.rule;
            let resolved = rule.resolved(&book.map(|book| book.defaults).unwrap_or_default());
            RuleView {
                id: id.into(),
                statement: rule.statement.clone(),
                rationale: rule.rationale.clone(),
                strength: rule.strength.label(),
                tolerated: rule.tolerated,
                validation: if rule.enforcer.is_rubric() {
                    "soft"
                } else {
                    "hard"
                },
                rubric: rubric_view(&rule.enforcer),
                campaign: book
                    .and_then(|book| book.campaign_for(rule))
                    .map(|entry| entry.id.as_str().to_string()),
                check: check(rule),
                stages: stages(rule),
                paths: rule.paths.clone(),
                exclude: rule.exclusions().into_iter().map(str::to_owned).collect(),
                mode: rule.mode.label(),
                batch: rule.when_flagged.batch.map(Batch::label),
                files_in_scope: input.trajectories.get(id).map(|t| t.files_in_scope),
                examples: examples(rule),
                source: source(rule),
                serves: book
                    .and_then(|book| book.principle_for(rule))
                    .map(|entry| ServesView {
                        id: entry.id.as_str().into(),
                        statement: entry.principle.statement.clone(),
                    }),
                agents_may: agents_may(&resolved),
                sweep: sweep(rule, &resolved),
                when_flagged: when_flagged(rule, &resolved),
                lifecycle: lifecycle(id),
                digest: entry.digest.as_str().into(),
                history: events(id),
                edit: rule_edit(id, rule),
                proof: input.proofs.get(id).cloned(),
                proof_allowance: rule.proof_allowance.clone(),
                review: super::decisions::Review::of(rule, input.today),
                trajectory: input.trajectories.get(id).cloned(),
                exclusion_reasons: rule.reasoned_exclusions(),
                expired_exclusions: super::decisions::expired(rule, input.today),
                commands: Commands::from([
                    ("explain", format!("wh explain {id}")),
                    ("fixtures", crate::proof::rerun_command(id)),
                    (
                        "retire",
                        format!("wh change --retire {id} --rationale <why>"),
                    ),
                ]),
            }
        })
        .collect::<Vec<_>>();
    rules.sort_by(|left, right| left.id.cmp(&right.id));
    let (blocks, reports): (Vec<_>, Vec<_>) = rules
        .into_iter()
        .partition(|rule| rule.strength != Strength::Should.label());
    let held = || book.into_iter().flat_map(|book| &book.rules);
    let counts = Counts {
        rules: blocks.len() + reports.len(),
        blocks: blocks.len(),
        reports: reports.len(),
        principles: principles.len(),
        retired: book.map_or(0, |book| book.retired.len()),
        unproven_must: held().filter(|entry| entry.rule.lacks_proof()).count(),
        past_review: held()
            .filter(|entry| entry.rule.review_overdue(input.today).is_some())
            .count(),
        rubric_criteria: held()
            .map(|entry| match &entry.rule.enforcer {
                Enforcer::Rubric { criteria, .. } => criteria.len(),
                _ => 0,
            })
            .sum(),
    };
    let groups = vec![
        RuleGroup {
            strength: "must",
            label: "Hard rules",
            hint: "Must hold. A violation fails the commit, the push or the CI check; a tolerate rule fails only when the breaks rise above the count it holds.",
            rules: blocks,
        },
        RuleGroup {
            strength: "should",
            label: "Soft rules",
            hint: "Should hold. A violation is reported as a finding and never blocks; a rubric rule is judged by the host.",
            rules: reports,
        },
    ];
    let pending = match (input.book_json, &input.message) {
        (Some(after), Some((subject, body))) => {
            let changes = diff::diff(input.head_json, after);
            (!changes.is_empty()).then(|| Pending {
                count: changes.len(),
                summary: diff::summary(&changes),
                changes,
                message: Message {
                    subject: subject.clone(),
                    body: body.clone(),
                },
                links: book
                    .map(|book| link_changes(input.head, book))
                    .unwrap_or_default(),
                commands: Commands::from([
                    ("accept", "wh change --accept --rationale <why>".to_string()),
                    ("withdraw", "wh change --withdraw".to_string()),
                ]),
            })
        }
        _ => None,
    };
    let retired =
        book.map(|book| book.retired.as_slice())
            .unwrap_or_default()
            .iter()
            .map(|entry| RetiredView {
                id: entry.id.as_str().into(),
                reason: entry.reason.clone(),
                retired_in: input
                    .history
                    .iter()
                    .find(|history| {
                        history.changes.iter().any(|change| {
                            change.id == entry.id.as_str() && change.action == "retired"
                        })
                    })
                    .map(last_change),
            })
            .collect();
    let committed = input
        .head
        .is_some_and(|head| !head.purpose.statement.trim().is_empty() && !head.rules.is_empty());
    let step_state = |done: bool, drafted: bool| match (done, drafted) {
        (true, _) => "done",
        (false, true) => "drafted",
        _ => "todo",
    };
    let setup = (!committed).then(|| Setup {
        steps: vec![
            SetupStep {
                key: "mission",
                label: "Mission",
                hint: "What this project exists to do, in one sentence.",
                state: step_state(
                    input
                        .head
                        .is_some_and(|head| !head.purpose.statement.trim().is_empty()),
                    mission.is_some(),
                ),
                command: None,
            },
            SetupStep {
                key: "rules",
                label: "Rules",
                hint: "Adopt the starter rules detected here, or write your own.",
                state: step_state(
                    input.head.is_some_and(|head| !head.rules.is_empty()),
                    counts.rules > 0,
                ),
                command: None,
            },
            SetupStep {
                key: "gates",
                label: "Gates",
                hint: "Install the pre-commit and pre-push hooks that run the rules.",
                state: step_state(input.hooks.pre_commit && input.hooks.pre_push, false),
                command: Some("wh init --action wire --hooks"),
            },
        ],
        starters: input
            .starters
            .iter()
            .map(|starter| {
                starter_view(
                    starter,
                    book.is_some_and(|book| {
                        book.rules
                            .iter()
                            .any(|entry| entry.id.as_str() == starter.id)
                    }),
                )
            })
            .collect(),
        guidance: input.guidance.clone(),
    });
    let summary = format!(
        "{}: {} hard, {} soft",
        plural(counts.rules, "rule", "rules"),
        counts.blocks,
        counts.reports
    );
    PageView {
        header: PageHeader {
            project: input.project_label.clone(),
            branch: input.branch.clone(),
            revision: input.history.first().map(|entry| entry.commit.clone()),
            summary,
            upkeep: counts.upkeep(),
            counts,
            last_change: input.history.first().map(last_change),
        },
        pending,
        health: health(&input, book),
        purpose: mission.clone(),
        mission,
        campaigns,
        categories,
        principles,
        principle_coverage: coverage_view(book),
        defaults: defaults_view(&book.map(|book| book.defaults).unwrap_or_default()),
        groups,
        retired,
        retire_candidates: input.retire_candidates.clone(),
        decisions_owed: book
            .map(|book| super::decisions::owed(book, input.today))
            .unwrap_or_default(),
        suggestions: suggestions(&input, book),
        history: input.history.clone(),
        setup,
        templates: crate::templates::list(),
        commands: Commands::from([
            (
                "principle",
                "wh change --kind principle --record-id principle.<name> --content <principle> --rationale <why>".to_string(),
            ),
            (
                "rule",
                "wh change --kind rule --record-id rule.<name> --content <rule> --rationale <why> --strength should --ast <query> --language <language> --flag-example <code> --pass-example <code> --preview".to_string(),
            ),
            (
                "strict",
                format!(
                    "wh change --require-served {}",
                    !book.is_some_and(|book| book.require_served)
                ),
            ),
            ("map", "wh".to_string()),
        ]),
    }
}
