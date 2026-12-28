//! `wh explain <fingerprint | rule id | principle id | campaign id |
//! purpose | decisions>`: the rule behind a finding, its proof and the chain up to the
//! purpose (its principle, the principle's category and owner, and the
//! campaign it serves), its exact enforcer, what it covers, what an agent
//! may do with its flags, and the decisions that accepted and last changed
//! it: the commits that changed the rule in `whetstone/rulebook.json`. `wh
//! explain --for <paths>` is the brief for files in hand: every rule whose
//! scope covers them. Read-only.
//!
//! A scan finding's fingerprint is resolved from a findings file when one is
//! given (or `findings.json` sits at the repository root), and otherwise by
//! recomputing fingerprints for every rule over the repository's files, so a
//! fingerprint copied from a pull request or an issue resolves on any clone.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

use crate::date::Date;
use crate::domain::Rule;
use crate::layout::ProjectLayout;
use crate::projection::brief::{BriefScope, BriefView};
use crate::projection::decisions::{self, DecisionFacts, DecisionsView, Review};
use crate::projection::rubric::RubricFacts;
use crate::projection::trajectory::{self, RuleTrajectory};
use crate::rulebook::{self, RuleEntry, Rulebook, RulebookError, RULEBOOK_PATH};

use super::check::findings;
use super::{
    bounded_request_id, project_error, rulebook_log, unknown_response, RulebookCommit,
    ServiceResponse, ServiceState,
};

#[derive(Debug, Clone)]
pub struct ExplainRequest {
    pub project_dir: PathBuf,
    pub request_id: Option<String>,
    /// A finding fingerprint (`sha256:...` or bare hex) or a rule id.
    pub target: String,
    /// A findings file to resolve the fingerprint from.
    pub findings: Option<PathBuf>,
    /// With paths, the brief for them instead of one target.
    pub paths: Vec<String>,
    /// With a base, the brief for every path changed since it (with any
    /// paths given too), resolved as `wh check --base` resolves them.
    pub base: Option<String>,
    /// With the target `decisions`: replay each rule across this many
    /// commits.
    pub history: Option<usize>,
}

/// The target that names the rules owed a decision. Like `purpose`, it gives
/// way to a rule or a principle of that name.
const DECISIONS: &str = "decisions";

/// The most `#n` suffixes tried when recomputing a fingerprint.
const MAX_SUBJECT_REPEATS: usize = 20;

pub(crate) fn explain(request: ExplainRequest) -> ServiceResponse {
    let layout = match ProjectLayout::resolve(&request.project_dir) {
        Ok(layout) => layout,
        Err(error) => return project_error("explain", request.request_id, error),
    };
    let request_id = match bounded_request_id(request.request_id.clone(), "explain".into()) {
        Ok(request_id) => request_id,
        Err(summary) => return unknown_response("explain", "invalid-request-id".into(), summary),
    };
    let today = match Date::today() {
        Ok(today) => today,
        Err(error) => return unknown_response("explain", request_id, error),
    };
    let root = layout.project_root();
    if !request.paths.is_empty() || request.base.is_some() {
        let book = match rulebook::load(root) {
            Ok(book) => book,
            Err(error) => return unreadable(request_id, &error),
        };
        return match brief_scope(root, &request) {
            Ok(scope) => explain_for(request_id, &layout, &book, scope),
            Err(summary) => needs(request_id, summary),
        };
    }
    let target = request.target.trim().to_string();
    if target.is_empty() || target.len() > 300 {
        return needs(
            request_id,
            "Name a finding fingerprint, a rule id, a principle id, a campaign id, purpose or decisions to explain, or give --for <paths>.".into(),
        );
    }
    let book = match rulebook::load(root) {
        Ok(book) => book,
        Err(error) => return unreadable(request_id, &error),
    };
    let names_decisions = names_decisions(&book, &target);
    if request.history.is_some() && !names_decisions {
        return needs(
            request_id,
            format!(
                "--history goes with wh explain decisions; replay one rule with wh check --rule <id> --history {}.",
                request.history.unwrap_or_default()
            ),
        );
    }
    if names_decisions {
        return explain_decisions(
            request_id,
            &decisions_view(root, &book, today, request.history),
        );
    }
    let rule_ids = book
        .rules
        .iter()
        .map(|entry| entry.id.as_str().to_string())
        .collect::<Vec<_>>();
    let (rule_id, resolved) = if rule_ids.contains(&target) {
        (target.clone(), json!({"kind": "rule", "rule": target}))
    } else if let Some(retired) = retired_summary(&book, &target) {
        return needs(request_id, retired);
    } else if let Some(principle) = book.principle_named(&target) {
        return explain_principle(request_id, &layout, &book, principle);
    } else if target == "purpose" || target == "mission" {
        return explain_mission(request_id, &layout, &book);
    } else if let Some(campaign) = book.campaign(&target) {
        return explain_campaign(request_id, &layout, &book, campaign);
    } else if looks_like_fingerprint(&target) {
        let fingerprint = normalize(&target);
        let found = match from_findings_file(root, request.findings.as_deref(), &fingerprint) {
            Ok(found) => found,
            Err(error) => return needs(request_id, error),
        };
        let found = found.or_else(|| recompute(root, &book, &fingerprint));
        let Some((rule, subject, source)) = found else {
            let retired = recompute_retired(root, &book, &fingerprint)
                .and_then(|rule| retired_summary(&book, &rule));
            return needs(
                request_id,
                match retired {
                    Some(retired) => format!("The finding {fingerprint} came from a retired rule. {retired}"),
                    None => format!(
                        "No rule here produces the finding {fingerprint}. Pass the scan's findings file with --findings, or check that this is the repository the scan ran on."
                    ),
                },
            );
        };
        if !rule_ids.contains(&rule) {
            return needs(
                request_id,
                match retired_summary(&book, &rule) {
                    Some(retired) => format!("The finding came from a retired rule. {retired}"),
                    None => {
                        format!("The finding names {rule}, which is not a rule in {RULEBOOK_PATH}.")
                    }
                },
            );
        }
        (
            rule,
            json!({"kind": "fingerprint", "fingerprint": fingerprint, "subject": subject, "resolved_from": source}),
        )
    } else {
        return needs(
            request_id,
            format!(
                "{target} is not a rule, a principle or a campaign in {RULEBOOK_PATH}, nor purpose, decisions or a finding fingerprint (sha256:...). Rules here: {}.",
                rule_ids.join(", ")
            ),
        );
    };
    let entry = book
        .rules
        .iter()
        .find(|entry| entry.id.as_str() == rule_id)
        .expect("the resolved rule is in the rulebook");
    let rule = &entry.rule;
    let decisions = match decisions(root, &rule_id) {
        Ok(decisions) => decisions,
        Err(error) => return unknown_response("explain", request_id, error),
    };
    let (mut trajectory, retire_candidates, rubric) = {
        let (log, versions) = log_and_versions(root);
        let files = crate::gates::FileSet::repository(root)
            .unwrap_or_default()
            .retain(|path| !crate::wire::is_generated(path));
        let in_scope = crate::coverage::files_in_scope_in_fileset(rule, &files);
        let suppressions = crate::suppressions::count_in_fileset(rule, &files);
        // The candidates that name this rule, as the one that repeats a
        // check or as the one whose check is repeated.
        let candidates = crate::retire::candidates(
            &book,
            &|entry| crate::coverage::files_in_scope_in_fileset(&entry.rule, &files) > 0,
            &crate::retire::fought_in(root, &files),
            &|script| crate::retire::script_reads_rule_id(root, script),
        )
        .into_iter()
        .filter(|candidate| {
            candidate.rule == rule_id
                || matches!(&candidate.reason, crate::retire::Reason::Duplicate { of } if *of == rule_id)
        })
        .collect::<Vec<_>>();
        let mut trajectory =
            RuleTrajectory::compute(&rule_id, rule, &log, &versions, in_scope, suppressions);
        trajectory.confirm_rises(&rule_id, root);
        let rubric = RubricFacts::read(&rule_id, rule, &versions);
        (trajectory, candidates, rubric)
    };
    let super::check::history::Recent {
        last_flagged,
        caught,
    } = super::check::history::recent(root, &entry.id, rule);
    trajectory.caught = Some(caught);
    let lifecycle = lifecycle(root, entry);
    let principle = principle_of(&book, rule);
    let proof = crate::proof::read(&layout, &entry.id, rule, entry.digest.as_str());
    let (mechanism, command) = crate::gates::mechanism_label(rule);
    let flagged = book.when_flagged(rule);
    let mut rule_json = json!({
        "id": rule_id,
        "digest": entry.digest,
        "lifecycle": lifecycle,
        "statement": rule.statement,
        "rationale": rule.rationale,
        "strength": rule.strength.label(),
        "tolerated": rule.tolerated,
        "enforcer": rule.enforcer,
        "mechanism": mechanism,
        "command": command,
        "runs_at": crate::projection::runs_at(rule),
        "paths": rule.paths,
        "exclude": rule.exclusions(),
        "mode": rule.mode.label(),
        "agents_may": crate::projection::page::agents_may(&flagged),
        // `class` and `scope` repeat `when_flagged` under the names a host
        // read before it.
        "sweep": {
            "class": flagged.agents_may.label(),
            "priority": flagged.priority,
            "scope": (flagged.from.edit_budget != crate::domain::Origin::BuiltIn)
                .then(|| flagged.edit_budget.label()),
            "unsure": rule.when_flagged.unsure,
            "batch": rule.when_flagged.batch.map(crate::domain::Batch::label),
        },
        "when_flagged": crate::projection::page::when_flagged(rule, &flagged),
        "source": rule.source,
        "campaign": rule.campaign,
        "proof": proof,
        "files_in_scope": trajectory.files_in_scope,
        "scope_rot": trajectory.scope_rot,
        "suppression_count": trajectory.suppression_count,
        "trajectory": trajectory,
    });
    if let Some(allowance) = &rule.proof_allowance {
        rule_json["proof_allowance"] = json!(allowance);
    }
    let reasoned = rule.reasoned_exclusions();
    if !reasoned.is_empty() {
        rule_json["exclusion_reasons"] = json!(reasoned);
    }
    let review = Review::of(rule, today);
    if let (Some(rule), Value::Object(review)) = (rule_json.as_object_mut(), json!(review)) {
        rule.extend(review);
    }
    let expired = decisions::expired(rule, today);
    if !expired.is_empty() {
        rule_json["expired_exclusions"] = json!(expired);
    }
    let chain = crate::projection::brief::chain(&book, rule);
    let trajectory_text = format!(
        "Trajectory: {}\n{}{}",
        trajectory.summary_line(),
        last_flagged
            .as_ref()
            .map(|note| format!("{}\n", note.line()))
            .unwrap_or_default(),
        retire_text(&rule_id, &retire_candidates)
    );
    let text = render_text(
        &rule_id,
        rule,
        flagged,
        lifecycle,
        &resolved,
        principle.as_ref(),
        &decisions,
    ) + &proof_text(&proof)
        + &rubric
            .iter()
            .flat_map(RubricFacts::lines)
            .map(|line| format!("{line}\n"))
            .collect::<String>()
        + &rule
            .proof_allowance
            .as_ref()
            .map(|allowance| {
                format!(
                    "{}\nProve it: {}\n",
                    allowance.line(),
                    crate::proof::prove_command(&rule_id, rule)
                )
            })
            .unwrap_or_default()
        + &review
            .as_ref()
            .map(|review| {
                let next = if review.days_overdue.is_some() {
                    "\nDecide: wh explain decisions"
                } else {
                    ""
                };
                format!("{}{next}\n", review.line())
            })
            .unwrap_or_default()
        + &decisions::expired_line(&expired)
            .map(|line| format!("{line}\nDecide: wh explain decisions\n"))
            .unwrap_or_default()
        + &trajectory_text
        + &chain_text(&chain);
    let mut response = ServiceResponse::new(
        request_id,
        "explain",
        ServiceState::Success,
        format!(
            "{rule_id} ({}, {lifecycle}): {}",
            rule.strength.label(),
            rule.statement
        ),
    );
    response.permitted_actions = vec![
        "repair the code the finding names, then wh check".into(),
        format!(
            "wh change --kind rule --record-id {rule_id} ... --rationale <why> (a person accepts)"
        ),
        proof.command.clone(),
    ];
    response.data = json!({
        "target": target,
        "resolved": resolved,
        "rule": rule_json,
        "trajectory": trajectory,
        "chain": chain,
        "principle": principle,
        "decisions": decisions,
        "created": decisions.first(),
        "last_changed": decisions.last(),
        "text": text,
    });
    if let Some(rubric) = &rubric {
        response.data["rubric"] = json!(rubric);
    }
    if let Some(note) = &last_flagged {
        response.data["last_flagged"] = json!(note);
    }
    if !retire_candidates.is_empty() {
        response.data["retire_candidates"] = crate::retire::to_json(&retire_candidates);
        for candidate in &retire_candidates {
            if candidate.rule == rule_id {
                response
                    .permitted_actions
                    .push(format!("{} (a person decides)", candidate.retire));
            }
        }
    }
    response
}

/// Why the rule is worth retiring, or why another rule that repeats its
/// check is, with what to run; empty when neither is.
fn retire_text(rule_id: &str, candidates: &[crate::retire::Candidate]) -> String {
    candidates
        .iter()
        .map(|candidate| match &candidate.reason {
            crate::retire::Reason::Duplicate { of } if of == rule_id => format!(
                "Worth retiring: {}, which repeats this rule's check; {}. Retire it: {} (a person decides).\n",
                candidate.rule, candidate.why, candidate.retire
            ),
            _ => format!(
                "Worth retiring: {}. Retire it: {} (a person decides), or keep it: {}.\n",
                candidate.why, candidate.retire, candidate.instead
            ),
        })
        .collect()
}

/// A campaign: its statement and why, its status, what serves it (the
/// principles and rules that name it, and the rules serving those
/// principles) and, for a measured one, each rule's count as the rulebook
/// holds it against the campaign's target.
fn explain_campaign(
    request_id: String,
    layout: &ProjectLayout,
    book: &Rulebook,
    entry: &rulebook::CampaignEntry,
) -> ServiceResponse {
    use std::fmt::Write as _;
    let id = entry.id.as_str();
    let campaign = &entry.campaign;
    let servers = book.serving_campaign(&entry.id);
    let principles = servers
        .principles
        .iter()
        .map(|principle| json!({"id": principle.id.as_str(), "statement": principle.principle.statement}))
        .collect::<Vec<_>>();
    let rules = servers
        .rules
        .iter()
        .map(|rule| {
            let proof = crate::proof::read(layout, &rule.id, &rule.rule, rule.digest.as_str());
            json!({
                "id": rule.id.as_str(),
                "title": rule.rule.statement,
                "strength": rule.rule.strength.label(),
                "tolerated": rule.rule.tolerated,
                "proof": proof.state,
            })
        })
        .collect::<Vec<_>>();
    let measures = campaign
        .measures
        .iter()
        .map(|measure| {
            let held = book
                .rules
                .iter()
                .find(|rule| rule.id == measure.rule)
                .and_then(|rule| Rulebook::held_count(&rule.rule));
            json!({
                "rule": measure.rule.as_str(),
                "target": measure.target,
                "count": held,
                "met": held.map(|held| held <= measure.target),
            })
        })
        .collect::<Vec<_>>();
    let idle = campaign.status.is_active()
        && principles.is_empty()
        && rules.is_empty()
        && campaign.measures.is_empty();
    let mut text = format!(
        "Campaign {id} · {}\n  {}\nWhy: {}\n",
        campaign.status.label(),
        campaign.statement,
        campaign.why
    );
    if idle {
        let _ = writeln!(
            text,
            "Nothing serves this campaign yet: wh change --kind rule ... --campaign {id} (or --kind principle ... --campaign {id})"
        );
    }
    for principle in &principles {
        let _ = writeln!(
            text,
            "  principle {}: {}",
            principle["id"].as_str().unwrap_or_default(),
            principle["statement"].as_str().unwrap_or_default()
        );
    }
    for rule in &rules {
        let _ = writeln!(
            text,
            "  rule {} ({}{}, {}): {}",
            rule["id"].as_str().unwrap_or_default(),
            rule["strength"].as_str().unwrap_or_default(),
            rule["tolerated"]
                .as_u64()
                .map(|count| format!(" {count}"))
                .unwrap_or_default(),
            rule["proof"].as_str().unwrap_or_default(),
            rule["title"].as_str().unwrap_or_default()
        );
    }
    if !measures.is_empty() {
        let _ = writeln!(text, "Measured by (count held now, target):");
        for measure in &measures {
            let _ = writeln!(
                text,
                "  {}: {} -> {}{}",
                measure["rule"].as_str().unwrap_or_default(),
                measure["count"]
                    .as_u64()
                    .map_or_else(|| "no count".to_string(), |count| count.to_string()),
                measure["target"],
                if measure["met"] == true { " (met)" } else { "" }
            );
        }
    }
    let _ = writeln!(text, "Chain: under the purpose: {}", book.purpose.statement);
    let mut response = ServiceResponse::new(
        request_id,
        "explain",
        ServiceState::Success,
        if idle {
            format!("{id}: nothing serves this campaign yet.")
        } else {
            format!(
                "{id} ({}): served by {} principle(s) and {}.",
                campaign.status.label(),
                principles.len(),
                plural_rules(rules.len())
            )
        },
    );
    response.permitted_actions = vec![
        format!(
            "wh change --kind rule --record-id <rule id> ... --campaign {id} (a person accepts)"
        ),
        format!("wh change --kind campaign --record-id {id} --measure <rule id>=<target>"),
    ];
    response.data = json!({
        "target": id,
        "resolved": {"kind": "campaign", "campaign": id},
        "campaign": rulebook::campaign_value(entry),
        "principles": principles,
        "rules": rules,
        "measures": measures,
        "idle": idle,
        "chain": {"purpose": purpose_value(book), "mission": purpose_value(book)},
        "text": text,
    });
    response
}

/// What a brief is for: the paths given, and every path changed since the
/// base (the working tree included, as `wh check --base` reads it), each
/// a normalised repository-relative path.
pub(crate) fn brief_scope(root: &Path, request: &ExplainRequest) -> Result<BriefScope, String> {
    if request.paths.len() > 512 {
        return Err("Give at most 512 paths to --for.".into());
    }
    let mut paths = Vec::new();
    for path in &request.paths {
        let path = path.trim().trim_start_matches("./").to_string();
        if !crate::domain::safe_relative_path(&path) || path.contains('\\') {
            return Err(format!("{path} is not a repository-relative path."));
        }
        paths.push(path);
    }
    let base = request
        .base
        .as_deref()
        .map(str::trim)
        .filter(|base| !base.is_empty());
    if request.base.is_some() && base.is_none() {
        return Err("Name the base to brief the change against: --base <ref>.".into());
    }
    if let Some(base) = base {
        let changed = crate::gates::changed_paths_between(root, Some(base), true).map_err(|error| {
            format!("The change since {base} could not be read: {error} Name a branch or commit this repository has: --base <ref>.")
        })?;
        paths.extend(changed);
        paths.sort();
        paths.dedup();
    }
    Ok(BriefScope {
        base: base.map(str::to_string),
        paths,
    })
}

/// Whether `target` asks for the rules owed a decision rather than an entry
/// of that name.
fn names_decisions(book: &Rulebook, target: &str) -> bool {
    target == DECISIONS
        && !book.rules.iter().any(|entry| entry.id.as_str() == target)
        && !book.retired.iter().any(|entry| entry.id.as_str() == target)
        && book.principle_named(target).is_none()
        && book.campaign(target).is_none()
}

/// The rules owed a decision on `today` with the facts to decide on, read
/// from the rulebook's Git log and the working tree; with `history`, each
/// replayed across that many commits.
fn decisions_view(
    root: &Path,
    book: &Rulebook,
    today: Date,
    history: Option<usize>,
) -> DecisionsView {
    let owed = decisions::owed(book, today);
    if owed.is_empty() {
        return DecisionsView {
            today,
            decisions: Vec::new(),
        };
    }
    let (log, versions) = log_and_versions(root);
    let files = crate::gates::FileSet::repository(root)
        .unwrap_or_default()
        .retain(|path| !crate::wire::is_generated(path));
    let candidates = crate::retire::in_files(root, book, &files);
    let period_start = today.minus_days(book.review_period());
    let decisions = owed
        .into_iter()
        .filter_map(|decision| {
            let entry = book
                .rules
                .iter()
                .find(|entry| entry.id.as_str() == decision.id)?;
            let (id, rule) = (entry.id.as_str(), &entry.rule);
            let mut trajectory = RuleTrajectory::compute(
                id,
                rule,
                &log,
                &versions,
                crate::coverage::files_in_scope_in_fileset(rule, &files),
                crate::suppressions::count_in_fileset(rule, &files),
            );
            trajectory.confirm_rises(id, root);
            let super::check::history::Recent {
                last_flagged,
                caught,
            } = super::check::history::recent(root, &entry.id, rule);
            trajectory.caught = Some(caught);
            let stalled_since = decision
                .days_overdue
                .and_then(|_| trajectory::stalled_since(id, rule, &log, &versions, period_start));
            Some(DecisionFacts {
                statement: rule.statement.clone(),
                review_note: rule.review_note.clone(),
                age_days: trajectory::first_commit(id, &log, &versions)
                    .and_then(|commit| commit.date.get(..10)?.parse::<Date>().ok())
                    .map(|first| today.days_since(first).max(0)),
                trajectory,
                stalled: stalled_since.is_some(),
                stalled_since,
                last_flagged,
                rubric: RubricFacts::read(id, rule, &versions),
                retire_candidate: candidates
                    .iter()
                    .find(|candidate| candidate.rule == id)
                    .cloned(),
                history: history.and_then(|limit| {
                    super::check::history::replay_rule(root, &entry.id, rule, limit).ok()
                }),
                decision,
            })
        })
        .collect();
    DecisionsView { today, decisions }
}

fn explain_decisions(request_id: String, view: &DecisionsView) -> ServiceResponse {
    let mut response =
        ServiceResponse::new(request_id, "explain", ServiceState::Success, view.summary());
    response.permitted_actions = view
        .decisions
        .iter()
        .flat_map(|facts| {
            let commands = &facts.decision.commands;
            [
                commands.promote.as_ref(),
                Some(&commands.tighten),
                commands.extend.as_ref(),
                commands.renew_exclusions.as_ref(),
                commands.drop_exclusions.as_ref(),
                Some(&commands.retire),
            ]
            .into_iter()
            .flatten()
        })
        .map(|command| format!("{command} (a person decides)"))
        .collect();
    response.data = json!({
        "target": DECISIONS,
        "resolved": {"kind": DECISIONS},
        "today": view.today,
        "decisions": view.decisions,
        "text": view.text(),
    });
    response
}

/// The commits that touched the rulebook, newest first, with the file as
/// each left it; empty when Git cannot say.
fn log_and_versions(root: &Path) -> (Vec<RulebookCommit>, Vec<Option<Value>>) {
    let log = rulebook_log(root).unwrap_or_default();
    let commits: Vec<&str> = log.iter().map(|c| c.commit.as_str()).collect();
    let versions = super::rulebook_texts(root, &commits)
        .unwrap_or_else(|_| vec![None; commits.len()])
        .into_iter()
        .map(|text| text.and_then(|t| serde_json::from_str::<Value>(&t).ok()))
        .collect();
    (log, versions)
}

/// A rubric rule with what is known of each criterion, as Markdown.
fn rubric_markdown(entry: &rulebook::RuleEntry, facts: &RubricFacts) -> String {
    use std::fmt::Write as _;
    let rule = &entry.rule;
    let (_, judged) = crate::gates::mechanism_label(rule);
    let mut out = format!(
        "# `{}`\n\n{} (`{}`)\n\n- Why: {}\n- Judges: {judged}\n",
        entry.id.as_str(),
        rule.statement,
        rule.strength.label(),
        rule.rationale,
    );
    for line in facts.lines() {
        let _ = writeln!(out, "- {line}");
    }
    out
}

/// The brief (`wh explain --for/--base --format markdown`), the rules owed
/// a decision (`wh explain decisions --format markdown`) or a rubric rule
/// (`wh explain <rule id> --format markdown`) as Markdown: the same view the
/// envelope carries, or the envelope that says why there is
/// none (nothing asked for, an unknown base, no rulebook).
pub fn explain_markdown(request: ExplainRequest) -> Result<String, Box<ServiceResponse>> {
    let request_id = request
        .request_id
        .clone()
        .unwrap_or_else(|| "explain".into());
    let target = request.target.trim();
    let brief = !request.paths.is_empty() || request.base.is_some();
    let nothing_to_render = |request_id| {
        Box::new(needs(
            request_id,
            "--format markdown is the brief for a change (--for <paths> or --base <ref>), the rules owed a decision (wh explain decisions) or one rubric rule (wh explain <rule id>)."
                .into(),
        ))
    };
    if !brief && target.is_empty() {
        return Err(nothing_to_render(request_id));
    }
    let layout = ProjectLayout::resolve(&request.project_dir)
        .map_err(|error| Box::new(project_error("explain", request.request_id.clone(), error)))?;
    let root = layout.project_root();
    let book =
        rulebook::load(root).map_err(|error| Box::new(unreadable(request_id.clone(), &error)))?;
    if !brief {
        let named = book.rules.iter().find(|entry| entry.id.as_str() == target);
        if let Some(entry) = named.filter(|entry| entry.rule.enforcer.is_rubric()) {
            let (_, versions) = log_and_versions(root);
            if let Some(facts) = RubricFacts::read(target, &entry.rule, &versions) {
                return Ok(rubric_markdown(entry, &facts));
            }
        }
        if !names_decisions(&book, target) {
            return Err(nothing_to_render(request_id));
        }
        let today = Date::today()
            .map_err(|error| Box::new(unknown_response("explain", request_id, error)))?;
        return Ok(decisions_view(root, &book, today, request.history).markdown());
    }
    let scope =
        brief_scope(root, &request).map_err(|summary| Box::new(needs(request_id, summary)))?;
    Ok(BriefView::build(&book, &layout, scope).markdown())
}

/// The brief for a change in hand: every rule whose scope covers one of
/// the paths, the same rules `wh check` runs on them, and the part of the
/// rulebook above them that they lead to (see [`BriefView`]).
fn explain_for(
    request_id: String,
    layout: &ProjectLayout,
    book: &Rulebook,
    scope: BriefScope,
) -> ServiceResponse {
    let view = BriefView::build(book, layout, scope);
    let summary = if view.scope.paths.is_empty() {
        format!(
            "Nothing changed since {}, so no rule applies.",
            view.scope.base.as_deref().unwrap_or("the base")
        )
    } else {
        format!(
            "{} apply to {} path(s){}{}.",
            plural_rules(view.rules.len()),
            view.scope.paths.len(),
            view.scope
                .base
                .as_deref()
                .map(|base| format!(" changed since {base}"))
                .unwrap_or_default(),
            if view.unread.is_empty() {
                String::new()
            } else {
                format!("; no rule reads {}", view.unread.join(", "))
            }
        )
    };
    let mut response = ServiceResponse::new(request_id, "explain", ServiceState::Success, summary);
    response.permitted_actions = vec![
        "wh check --changed (before pushing)".into(),
        "wh explain <rule id>".into(),
    ];
    response.data = view.data();
    response
}

/// A held principle: its statement and rationale, the rules that serve it
/// and, when none does, the command that would add one.
fn explain_principle(
    request_id: String,
    layout: &ProjectLayout,
    book: &Rulebook,
    principle: &rulebook::PrincipleEntry,
) -> ServiceResponse {
    let id = principle.id.as_str();
    let rules = book
        .served_by(&principle.id)
        .into_iter()
        .map(|entry| {
            let proof = crate::proof::read(layout, &entry.id, &entry.rule, entry.digest.as_str());
            json!({
                "id": entry.id.as_str(),
                "title": entry.rule.statement,
                "strength": entry.rule.strength.label(),
                "enforcer": entry.rule.enforcer.kind(),
                "scope": scope(&entry.rule),
                "proof": proof.state,
                "proof_summary": proof.summary,
            })
        })
        .collect::<Vec<_>>();
    let unserved = rules.is_empty();
    let add = format!("wh change --kind rule --record-id <rule id> ... --serves {id}");
    let mut text = format!("Principle {id}\n  {}\n", principle.principle.statement);
    if let Some(rationale) = &principle.principle.rationale {
        text.push_str(&format!("Why: {rationale}\n"));
    }
    let category = principle
        .principle
        .category
        .as_deref()
        .and_then(|category| book.category(category));
    if let Some(category) = category {
        let owned = if category.owners.is_empty() {
            String::new()
        } else {
            format!(", owned by {}", category.owners.join(", "))
        };
        text.push_str(&format!("Category: {}{owned}\n", category.id));
    }
    for yielded in &principle.principle.yields_to {
        text.push_str(&format!(
            "Yields to {}: {}\n",
            yielded.principle.as_str(),
            yielded.reason
        ));
    }
    let yielded_by = book
        .principles
        .iter()
        .filter(|other| {
            other
                .principle
                .yields_to
                .iter()
                .any(|yielded| yielded.principle == principle.id)
        })
        .map(|other| other.id.as_str())
        .collect::<Vec<_>>();
    if !yielded_by.is_empty() {
        text.push_str(&format!("Others yield to it: {}\n", yielded_by.join(", ")));
    }
    if unserved {
        text.push_str(&format!("No rule serves this principle yet; {add}\n"));
    } else {
        text.push_str("Served by (what each link checks):\n");
        for rule in &rules {
            text.push_str(&format!(
                "  {} ({}, {}, {}): {}\n    checks {}\n",
                rule["id"].as_str().unwrap_or_default(),
                rule["strength"].as_str().unwrap_or_default(),
                rule["enforcer"].as_str().unwrap_or_default(),
                rule["proof"].as_str().unwrap_or_default(),
                rule["title"].as_str().unwrap_or_default(),
                rule["scope"].as_str().unwrap_or_default(),
            ));
        }
    }
    let campaign = principle
        .principle
        .campaign
        .as_ref()
        .and_then(|campaign| book.campaign(campaign.as_str()));
    let chain = json!({
        "principle": {"id": id, "statement": principle.principle.statement},
        "category": category.map(category_value),
        "campaign": campaign.map(|entry| json!({"id": entry.id.as_str(), "statement": entry.campaign.statement})),
        "purpose": purpose_value(book),
        "mission": purpose_value(book),
    });
    text.push_str(&chain_text(&chain));
    let mut response = ServiceResponse::new(
        request_id,
        "explain",
        ServiceState::Success,
        if unserved {
            format!("{id}: no rule serves this principle yet.")
        } else {
            format!("{id}: served by {}.", plural_rules(rules.len()))
        },
    );
    response.permitted_actions = vec![format!("{add} (a person accepts)")];
    response.data = json!({
        "target": id,
        "resolved": {"kind": "principle", "principle": id},
        "principle": rulebook::principle_value(principle),
        "category": category.map(category_value),
        "owner": category.and_then(|category| category.first_owner().map(str::to_string)),
        "owners": category.map(|category| category.owners.clone()).unwrap_or_default(),
        "yields_to": principle.principle.yields_to,
        "yielded_by": yielded_by,
        "chain": chain,
        "rules": rules,
        "unserved": unserved,
        "text": text,
    });
    response
}

/// The mission: its statement and reason, every principle held with how
/// many rules serve it and how many of those are proven, and the commits
/// that changed it.
fn explain_mission(request_id: String, layout: &ProjectLayout, book: &Rulebook) -> ServiceResponse {
    use std::fmt::Write as _;
    let root = layout.project_root();
    let principles = book
        .principles
        .iter()
        .map(|entry| {
            let serving = book.served_by(&entry.id);
            let proven = serving
                .iter()
                .filter(|rule| {
                    crate::proof::read(layout, &rule.id, &rule.rule, rule.digest.as_str())
                        .state
                        .is_proven()
                })
                .count();
            json!({
                "id": entry.id.as_str(),
                "statement": entry.principle.statement,
                "rules": serving.len(),
                "proven": proven,
            })
        })
        .collect::<Vec<_>>();
    let decisions = match mission_decisions(root) {
        Ok(decisions) => decisions,
        Err(error) => return unknown_response("explain", request_id, error),
    };
    let mut text = format!("Purpose\n  {}\n", book.purpose.statement);
    if let Some(rationale) = &book.purpose.rationale {
        let _ = writeln!(text, "Why: {rationale}");
    }
    let campaigns = book
        .campaigns
        .iter()
        .map(|entry| {
            let servers = book.serving_campaign(&entry.id);
            json!({
                "id": entry.id.as_str(),
                "statement": entry.campaign.statement,
                "status": entry.campaign.status.label(),
                "principles": servers.principles.len(),
                "rules": servers.rules.len(),
            })
        })
        .collect::<Vec<_>>();
    if !campaigns.is_empty() {
        let _ = writeln!(text, "Campaigns (principles, rules serving):");
        for campaign in &campaigns {
            let _ = writeln!(
                text,
                "  {} ({}; {}, {}): {}",
                campaign["id"].as_str().unwrap_or_default(),
                campaign["status"].as_str().unwrap_or_default(),
                campaign["principles"],
                plural_rules(campaign["rules"].as_u64().unwrap_or_default() as usize),
                campaign["statement"].as_str().unwrap_or_default()
            );
        }
    }
    if principles.is_empty() {
        let _ = writeln!(
            text,
            "No principle is held yet: wh change --kind principle --record-id <id> --content <text>"
        );
    } else {
        let _ = writeln!(text, "Principles (rules serving, proven):");
        for principle in &principles {
            let _ = writeln!(
                text,
                "  {} ({}, {} proven): {}",
                principle["id"].as_str().unwrap_or_default(),
                plural_rules(principle["rules"].as_u64().unwrap_or_default() as usize),
                principle["proven"].as_u64().unwrap_or_default(),
                principle["statement"].as_str().unwrap_or_default()
            );
        }
    }
    let _ = writeln!(text, "Decisions:");
    if decisions.is_empty() {
        let _ = writeln!(text, "  none yet: the purpose is not committed");
    }
    for decision in &decisions {
        let field = |name: &str| decision[name].as_str().unwrap_or_default().to_string();
        let commit = field("commit");
        let _ = writeln!(
            text,
            "  {} {} by {} at {}: {}",
            &commit[..commit.len().min(12)],
            field("change"),
            field("by"),
            field("at"),
            field("subject")
        );
    }
    let mut response = ServiceResponse::new(
        request_id,
        "explain",
        ServiceState::Success,
        format!(
            "The purpose, with {} campaign(s) and {} principle(s): {}",
            campaigns.len(),
            principles.len(),
            book.purpose.statement
        ),
    );
    response.permitted_actions = vec![
        "wh change --kind purpose --content <text> --rationale <why> (a person accepts)".into(),
        "wh explain <principle id>".into(),
        "wh explain <campaign id>".into(),
    ];
    response.data = json!({
        "target": "purpose",
        "resolved": {"kind": "purpose"},
        "purpose": purpose_value(book),
        // The old name, kept beside the new one until a v2 envelope.
        "mission": purpose_value(book),
        "defaults": crate::projection::page::defaults_view(&book.defaults),
        "campaigns": campaigns,
        "principles": principles,
        "decisions": decisions,
        "text": text,
    });
    response
}

fn purpose_value(book: &Rulebook) -> Value {
    json!({"statement": book.purpose.statement, "rationale": book.purpose.rationale})
}

fn category_value(category: &crate::domain::Category) -> Value {
    json!({"id": category.id, "owner": category.first_owner(), "owners": category.owners, "statement": category.statement})
}

/// The commits that set or changed the purpose (`mission` in a file written
/// before v0.20), oldest first.
fn mission_decisions(root: &Path) -> Result<Vec<Value>, String> {
    let log = rulebook_log(root)?;
    let mission_at = |revision: &str| -> Option<Value> {
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["show", &format!("{revision}:{RULEBOOK_PATH}")])
            .env("GIT_OPTIONAL_LOCKS", "0")
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| serde_json::from_slice::<Value>(&output.stdout).ok())
            .map(|value| {
                if value["purpose"].is_null() {
                    value["mission"].clone()
                } else {
                    value["purpose"].clone()
                }
            })
    };
    let mut decisions = Vec::new();
    for commit in log.iter().rev() {
        let after = mission_at(&commit.commit);
        let before = mission_at(&format!("{}^", commit.commit));
        let change = match (&before, &after) {
            (None, Some(_)) => "set",
            (Some(old), Some(new)) if old != new => "changed",
            _ => continue,
        };
        decisions.push(decision(commit, change));
    }
    Ok(decisions)
}

/// What a rule reads, in a few words.
fn scope(rule: &Rule) -> String {
    let paths = if rule.paths.is_empty() {
        "every file".to_string()
    } else {
        rule.paths.join(", ")
    };
    let (mechanism, command) = crate::gates::mechanism_label(rule);
    format!("{paths} with {mechanism} ({command})")
}

fn chain_text(chain: &Value) -> String {
    let purpose = chain["purpose"]["statement"].as_str().unwrap_or_default();
    let campaign = chain["campaign"]["id"]
        .as_str()
        .map(|campaign| format!(" and campaign {campaign}"))
        .unwrap_or_default();
    let category = chain["category"]["id"]
        .as_str()
        .map(|category| {
            let owners = chain["category"]["owners"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|joined| !joined.is_empty())
                .or_else(|| chain["category"]["owner"].as_str().map(str::to_string));
            format!(
                " (category {category}{})",
                owners
                    .map(|owners| format!(", owned by {owners}"))
                    .unwrap_or_default()
            )
        })
        .unwrap_or_default();
    match chain["principle"]["id"].as_str() {
        Some(id) => format!(
            "Chain: serves {id}{category}{campaign}, under the purpose: {purpose}\n"
        ),
        None if !campaign.is_empty() => format!(
            "Chain: serves no principle; it serves{campaign}, under the purpose: {purpose}\n"
        ),
        None => format!(
            "Chain: serves no principle, so nothing links it to the purpose ({purpose}); wh change --kind rule --record-id <id> --serves <principle id>\n"
        ),
    }
}

fn proof_text(proof: &crate::proof::FixtureReport) -> String {
    use std::fmt::Write as _;
    let mut out = format!("Proof: {}: {}\n", proof.state.label(), proof.summary);
    for example in &proof.examples {
        let _ = writeln!(
            out,
            "  {}. {} expects {}, got {}{}: {}",
            example.index + 1,
            if example.holds { "ok  " } else { "FAIL" },
            crate::proof::verdict_label(example.expected),
            example.actual.label(),
            example
                .location
                .as_deref()
                .map(|location| format!(" at {location}"))
                .unwrap_or_default(),
            example.reason
        );
    }
    let _ = writeln!(out, "Rerun: {}", proof.command);
    out
}

fn plural_rules(count: usize) -> String {
    format!("{count} rule{}", if count == 1 { "" } else { "s" })
}

fn needs(request_id: String, summary: String) -> ServiceResponse {
    let mut response = ServiceResponse::new(
        request_id,
        "explain",
        ServiceState::NeedsInput,
        summary.clone(),
    );
    response.blocking_questions = vec![summary];
    response
}

fn unreadable(request_id: String, error: &RulebookError) -> ServiceResponse {
    let mut response = unknown_response(
        "explain",
        request_id,
        format!("Nothing can be explained: {error}"),
    );
    response.permitted_actions = vec![format!("repair {RULEBOOK_PATH}, then wh explain")];
    response
}

pub(crate) fn looks_like_fingerprint(target: &str) -> bool {
    let hex = target.strip_prefix("sha256:").unwrap_or(target);
    hex.len() >= 12 && hex.chars().all(|character| character.is_ascii_hexdigit())
}

pub(crate) fn normalize(target: &str) -> String {
    let hex = target.strip_prefix("sha256:").unwrap_or(target);
    format!("sha256:{}", hex.to_ascii_lowercase())
}

/// The finding with this fingerprint in a findings file: `(rule, subject
/// title, file)`. A given file must exist and parse; the default one is used
/// only when present.
pub(crate) fn from_findings_file(
    root: &Path,
    given: Option<&Path>,
    fingerprint: &str,
) -> Result<Option<(String, String, String)>, String> {
    let path = match given {
        Some(path) => path.to_path_buf(),
        None => {
            let default = root.join("findings.json");
            if !default.is_file() {
                return Ok(None);
            }
            default
        }
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("{} could not be read: {error}", path.display()))?;
    // A scan writes one finding per line; a JSON array reads the same.
    let items = match serde_json::from_str::<Value>(&text) {
        Ok(Value::Array(items)) => items,
        Ok(Value::Object(object)) => object
            .get("findings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        _ => text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(serde_json::from_str::<Value>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("{} is not a findings file: {error}", path.display()))?,
    };
    // A short prefix of a fingerprint is enough when it is unambiguous.
    let matches = items
        .iter()
        .filter(|item| {
            item.get("fingerprint")
                .and_then(Value::as_str)
                .is_some_and(|candidate| candidate.starts_with(fingerprint))
        })
        .collect::<Vec<_>>();
    Ok(match matches.as_slice() {
        [item] => item
            .get("responsibility")
            .and_then(Value::as_str)
            .map(|rule| {
                (
                    rule.to_string(),
                    item.get("title")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    path.display().to_string(),
                )
            }),
        _ => None,
    })
}

/// Why `id` is no longer in the rulebook, when it was retired from it.
fn retired_summary(book: &Rulebook, id: &str) -> Option<String> {
    book.retired
        .iter()
        .find(|entry| entry.id.as_str() == id)
        .map(|retired| format!("{id} was retired from {RULEBOOK_PATH}: {}", retired.reason))
}

/// The rule among `ids` whose fingerprint over one of `subjects` (or a
/// repeat of it) matches: `(rule, subject)`.
fn unbatched_match<'a>(
    repository: &str,
    subjects: &[String],
    ids: impl Iterator<Item = &'a str> + Clone,
    fingerprint: &str,
) -> Option<(String, String)> {
    for repeat in 1..=MAX_SUBJECT_REPEATS {
        for rule in ids.clone() {
            for subject in subjects {
                let subject = if repeat == 1 {
                    subject.clone()
                } else {
                    format!("{subject}#{repeat}")
                };
                if findings::fingerprint(rule, repository, &subject).starts_with(fingerprint) {
                    return Some((rule.to_string(), subject));
                }
            }
        }
    }
    None
}

/// The retired rule a fingerprint came from, where it can still be told: a
/// finding on a file the repository holds or on the repository as a whole.
/// A batched rule's finding cannot be, because its batching went with it.
fn recompute_retired(root: &Path, book: &Rulebook, fingerprint: &str) -> Option<String> {
    let mut subjects = vec![
        "repository".to_string(),
        findings::TOLERATED_SUBJECT.to_string(),
    ];
    subjects.extend(
        crate::gates::FileSet::repository(root)
            .map(|files| files.paths().map(str::to_owned).collect::<Vec<_>>())
            .unwrap_or_default(),
    );
    let ids = book.retired.iter().map(|entry| entry.id.as_str());
    unbatched_match(
        &findings::repository_identity(root),
        &subjects,
        ids,
        fingerprint,
    )
    .map(|(rule, _)| rule)
}

/// Recompute fingerprints for every rule over every subject a scan could
/// have named (a batched rule's batches included), and return the one that
/// matches: `(rule, subject, how)`.
pub(crate) fn recompute(
    root: &Path,
    book: &Rulebook,
    fingerprint: &str,
) -> Option<(String, String, String)> {
    let repository = findings::repository_identity(root);
    let files = crate::gates::FileSet::repository(root)
        .map(|files| files.paths().map(str::to_owned).collect::<Vec<_>>())
        .unwrap_or_default();
    // A tolerate rule's one finding is about the whole tree.
    let mut subjects = vec![
        "repository".to_string(),
        findings::TOLERATED_SUBJECT.to_string(),
    ];
    subjects.extend(files.iter().cloned());
    let ids = book.rules.iter().map(|entry| entry.id.as_str());
    if let Some((rule, subject)) = unbatched_match(&repository, &subjects, ids, fingerprint) {
        return Some((rule, subject, "recomputed".into()));
    }
    for entry in &book.rules {
        let Some(batch) = entry.rule.when_flagged.batch else {
            continue;
        };
        let keys = files
            .iter()
            .map(|path| findings::batch_key(root, batch, path))
            .collect::<std::collections::BTreeSet<_>>();
        let doubts = std::iter::once(None).chain(
            entry
                .rule
                .when_flagged
                .unsure
                .iter()
                .map(|unsure| Some(unsure.reason.trim())),
        );
        for doubt in doubts {
            for key in &keys {
                let subject = findings::batch_subject(batch, key, doubt);
                if findings::fingerprint(entry.id.as_str(), &repository, &subject)
                    .starts_with(fingerprint)
                {
                    return Some((entry.id.as_str().to_string(), subject, "recomputed".into()));
                }
            }
        }
    }
    None
}

/// Whether the rule as the file holds it is the accepted one (committed with
/// the same digest) or a draft in the working tree.
fn lifecycle(root: &Path, entry: &RuleEntry) -> &'static str {
    match super::change::committed(root) {
        Some(Ok(head))
            if head
                .rules
                .iter()
                .any(|accepted| accepted.id == entry.id && accepted.digest == entry.digest) =>
        {
            "accepted"
        }
        _ => "draft",
    }
}

/// The principle a rule serves, when its source names one in the rulebook.
fn principle_of(book: &Rulebook, rule: &Rule) -> Option<Value> {
    book.principle_for(rule).map(rulebook::principle_value)
}

/// The rule's entry in the rulebook at a revision, as plain JSON (an older
/// file may not read strictly), and whether it is retired there.
fn entry_at(root: &Path, revision: &str, id: &str) -> (Option<Value>, bool) {
    let text = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["show", &format!("{revision}:{RULEBOOK_PATH}")])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| output.stdout);
    let Some(value) = text.and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()) else {
        return (None, false);
    };
    let find = |list: &str| {
        value[list]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["id"] == id).cloned())
    };
    (find("rules"), find("retired").is_some())
}

/// Every commit that changed the rule, oldest first: who changed it, when,
/// how (added, changed, retired, reinstated) and why.
fn decisions(root: &Path, id: &str) -> Result<Vec<Value>, String> {
    let log = rulebook_log(root)?;
    let mut decisions = Vec::new();
    for commit in log.iter().rev() {
        let (after, retired) = entry_at(root, &commit.commit, id);
        let (before, was_retired) = entry_at(root, &format!("{}^", commit.commit), id);
        let change = match (&before, &after) {
            (None, Some(_)) if was_retired => "reinstated",
            (None, Some(_)) => "added",
            (Some(_), None) if retired => "retired",
            (Some(_), None) => "removed",
            (Some(old), Some(new)) if old != new => "changed",
            _ => continue,
        };
        decisions.push(decision(commit, change));
    }
    Ok(decisions)
}

fn decision(commit: &RulebookCommit, change: &str) -> Value {
    json!({
        "commit": commit.commit,
        "change": change,
        "by": commit.author,
        "at": commit.date,
        "subject": commit.subject,
        "rationale": commit.body.split("\n\n").next().unwrap_or_default(),
    })
}

fn render_text(
    id: &str,
    rule: &Rule,
    flagged: crate::domain::Resolved,
    lifecycle: &str,
    resolved: &Value,
    principle: Option<&Value>,
    decisions: &[Value],
) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    if resolved["kind"] == "fingerprint" {
        let _ = writeln!(
            out,
            "Finding {} ({})",
            resolved["fingerprint"].as_str().unwrap_or_default(),
            resolved["subject"].as_str().unwrap_or_default()
        );
    }
    let _ = writeln!(
        out,
        "Rule {id} · {}{} · {lifecycle}",
        rule.strength.label(),
        rule.tolerated
            .map(|count| format!(" (holds {count} breaks; the count only falls)"))
            .unwrap_or_default()
    );
    let _ = writeln!(out, "  {}", rule.statement);
    let _ = writeln!(out, "Why: {}", rule.rationale);
    if let Some(prose) = crate::projection::page::prose_origin(rule) {
        let _ = writeln!(out, "From: {}: \"{}\"", prose.at, prose.text);
    }
    let (mechanism, command) = crate::gates::mechanism_label(rule);
    let _ = writeln!(out, "Enforcer: {mechanism}: {command}");
    let _ = writeln!(
        out,
        "Covers: {}",
        if rule.paths.is_empty() {
            "every file".to_string()
        } else {
            rule.paths.join(", ")
        }
    );
    let exclusions = rule.exclusions();
    let _ = writeln!(
        out,
        "Excludes: {}{}",
        if exclusions.is_empty() {
            "nothing".to_string()
        } else {
            match &rule.exclude {
                Some(own) => own
                    .iter()
                    .map(crate::domain::Exclusion::line)
                    .collect::<Vec<_>>()
                    .join(", "),
                None => exclusions.join(", "),
            }
        },
        if rule.exclude.is_none() {
            " (the default)"
        } else {
            ""
        }
    );
    let _ = writeln!(
        out,
        "Mode: {}",
        match rule.mode {
            crate::domain::RuleMode::Tree => "tree: every check runs it over the files in scope",
            crate::domain::RuleMode::Change =>
                "change: only a check against a base runs it (pre-push, wh check --ci --base); a scan counts its flags and files no finding",
        }
    );
    let tag = |from: crate::domain::Origin| match from {
        crate::domain::Origin::Rule => "",
        crate::domain::Origin::Defaults => " (default)",
        crate::domain::Origin::BuiltIn => " (built-in)",
    };
    let _ = writeln!(
        out,
        "When flagged: agents may {}{}{}, priority {}{}{}",
        flagged.agents_may.label(),
        tag(flagged.from.agents_may),
        if rule.enforcer.is_rubric() {
            String::new()
        } else {
            format!(
                ", edit budget {}{}",
                flagged.edit_budget.label(),
                tag(flagged.from.edit_budget)
            )
        },
        flagged.priority,
        tag(flagged.from.priority),
        rule.when_flagged
            .batch
            .map(|batch| format!(", one finding per batch {}", batch.label()))
            .unwrap_or_default()
    );
    if let Some(principle) = principle {
        let _ = writeln!(
            out,
            "Serves: {} ({})",
            principle["statement"].as_str().unwrap_or_default(),
            principle["id"].as_str().unwrap_or_default()
        );
    }
    let _ = writeln!(out, "Decisions:");
    if decisions.is_empty() {
        let _ = writeln!(
            out,
            "  none yet: the rule is not committed, so no one has accepted it"
        );
    }
    for decision in decisions {
        let text = |field: &str| decision[field].as_str().unwrap_or_default().to_string();
        let commit = text("commit");
        let _ = writeln!(
            out,
            "  {} {} by {} at {}: {}",
            &commit[..commit.len().min(12)],
            text("change"),
            text("by"),
            text("at"),
            if text("rationale").is_empty() {
                text("subject")
            } else {
                text("rationale")
            }
        );
    }
    out
}
