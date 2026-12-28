//! `wh check`: run every applicable rule the cheapest reliable way and
//! return actionable findings.
//!
//! Modes: the staged index (pre-commit: mechanical content checks only), the
//! change since a base (pre-push and CI), everything, or a scan that reports
//! every flag of the rules below must as a finding. Every enforcer is
//! mechanical and runs through `crate::gates`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::date::Date;
use crate::domain::{ContentDigest, Enforcer, RecordId, Rule, RuleMode, Strength};
use crate::gates::{ArtifactFailure, FileSet, GateOutcome, GateState};
use crate::layout::ProjectLayout;
use crate::rulebook::{Revision, Rulebook, RulebookError, RULEBOOK_PATH};

use super::snapshot::{compute_check_snapshot, digest_bytes};
use super::{
    bounded_request_id, unix_now, unknown_response, utc_now, CheckRequest, GateMode,
    RequiredSnapshot, ServiceEvidence, ServiceResponse, ServiceState,
};

pub(crate) mod decisions;
pub(crate) mod exclusions;
pub(crate) mod findings;
mod fixes;
pub(crate) mod history;
pub(crate) mod proofs;
mod report;
pub(crate) mod slack;

pub(crate) use report::{code_tree_digest, Finding, SnapshotBinding};
use report::{CheckReport, CheckResult, CheckState, EvidencePointer, RuleReference};

/// A rulebook rule chosen for this check.
pub(crate) struct SelectedRule {
    pub(crate) id: RecordId,
    pub(crate) digest: ContentDigest,
    pub(crate) rule: Rule,
}

/// A rubric rule in scope for this check, with the exact repository-relative
/// paths that matched it.
pub(crate) struct SelectedJudgement {
    pub(crate) selected: SelectedRule,
    pub(crate) matched_paths: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Selection {
    pub(crate) rules: Vec<SelectedRule>,
    pub(crate) rule_ids: BTreeSet<String>,
    pub(crate) changed_paths: Vec<String>,
    /// Change-mode rules this check leaves to a check against a base.
    pub(crate) change_only: Vec<String>,
    /// Rubric rules in scope: a host judges them; they never run here.
    pub(crate) judgement: Vec<SelectedJudgement>,
    /// Tolerate rules pre-commit leaves to pre-push and CI, which count
    /// the whole tree.
    pub(crate) tree_only: Vec<String>,
    /// For a check of a change: the rules whose scope covers a changed
    /// path, the ones `wh explain --for <paths>` names for the same paths.
    pub(crate) in_scope: Vec<String>,
}

/// Whether a rule's scope covers `path`: its checker reads the file (a
/// rubric, which no checker reads, by its paths alone).
pub(crate) fn covers(rule: &Rule, path: &str) -> bool {
    if rule.enforcer.is_rubric() {
        rule.applies_to(path)
    } else {
        crate::coverage::reads(rule, path)
    }
}

/// The rules whose scope covers any of `paths`, by id, each with the paths
/// it covers. A check of a change and `wh explain --for` both read it, so
/// the brief and the check never disagree.
pub(crate) fn rules_covering<'a>(
    rulebook: &'a Rulebook,
    paths: &[String],
) -> Vec<(&'a crate::rulebook::RuleEntry, Vec<String>)> {
    let mut covering = rulebook
        .rules
        .iter()
        .filter_map(|entry| {
            let covered = paths
                .iter()
                .filter(|path| covers(&entry.rule, path))
                .cloned()
                .collect::<Vec<_>>();
            (!covered.is_empty()).then_some((entry, covered))
        })
        .collect::<Vec<_>>();
    covering.sort_by(|left, right| left.0.id.cmp(&right.0.id));
    covering
}

use crate::execution::{default_jobs, run_in_parallel_ordered};

const RULE_TIMINGS_FILE: &str = "rule-timings.json";
static TIMINGS_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct RuleTimingsCache {
    version: u8,
    durations_ms: BTreeMap<String, u64>,
}

fn rule_timings_path(layout: &ProjectLayout) -> PathBuf {
    layout.state_root().join(RULE_TIMINGS_FILE)
}

/// Read prior per-rule `duration_ms` hints for LPT scheduling. Missing or
/// corrupt cache files degrade silently to an empty map and never block a check.
fn read_rule_timings(path: &Path) -> BTreeMap<String, u64> {
    let Ok(bytes) = fs::read(path) else {
        return BTreeMap::new();
    };
    serde_json::from_slice::<RuleTimingsCache>(&bytes)
        .map(|cache| cache.durations_ms)
        .unwrap_or_default()
}

/// Atomically merge new per-rule durations into the timing hint cache, pruning
/// stale rule IDs not present in `valid_ids`. I/O errors are ignored so caching
/// never fails a check.
fn write_rule_timings(
    path: &Path,
    measured: impl IntoIterator<Item = (String, u64)>,
    valid_ids: &BTreeSet<String>,
) {
    let mut durations = read_rule_timings(path);
    for (id, ms) in measured {
        durations.insert(id, ms);
    }
    durations.retain(|id, _| valid_ids.contains(id));
    let cache = RuleTimingsCache {
        version: 1,
        durations_ms: durations,
    };
    let Ok(bytes) = serde_json::to_vec(&cache) else {
        return;
    };
    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    let seq = TIMINGS_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(
        ".{RULE_TIMINGS_FILE}.{}.{seq}.tmp",
        std::process::id()
    ));
    if fs::write(&tmp, &bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

/// Longest-Processing-Time-First (LPT) dispatch order: rules with larger prior
/// `duration_ms` hints start first so slow stragglers overlap with fast rules;
/// ties and unknown rules preserve rulebook order.
fn lpt_dispatch_order(ids: &[&str], hints: &BTreeMap<String, u64>) -> Vec<usize> {
    let mut order = (0..ids.len()).collect::<Vec<_>>();
    order.sort_by_key(|&idx| (std::cmp::Reverse(hints.get(ids[idx]).copied()), idx));
    order
}

const MAX_RULE_FILTERS: usize = 1024;

fn invalid(summary: &str) -> ServiceResponse {
    unknown_response("check", "invalid-request".into(), summary.into())
}

pub(super) fn check(mut request: CheckRequest) -> ServiceResponse {
    let today = match Date::today() {
        Ok(today) => today,
        Err(error) => return invalid(&error),
    };
    if request.rules.len() > MAX_RULE_FILTERS || request.exclude_rules.len() > MAX_RULE_FILTERS {
        return invalid(&format!(
            "A check accepts at most {MAX_RULE_FILTERS} rule filters."
        ));
    }
    if request
        .rules
        .iter()
        .chain(request.exclude_rules.iter())
        .any(|rule| rule.is_empty() || rule.len() > 256)
        || request
            .timeout_seconds
            .is_some_and(|seconds| seconds == 0 || seconds > 3_600)
    {
        return invalid("A check input exceeds its bound or contains an invalid rule or timeout.");
    }
    if let Some(overlap) = request
        .exclude_rules
        .iter()
        .find(|excluded| request.rules.iter().any(|included| included == *excluded))
    {
        return invalid(&format!(
            "{overlap} cannot be passed to both --rule and --exclude-rule."
        ));
    }
    // CI sends the all-zero sha for a branch's first push: no base.
    if request
        .base
        .as_deref()
        .is_some_and(|base| !base.is_empty() && base.chars().all(|character| character == '0'))
    {
        request.base = None;
    }
    if request.base.is_some() && request.gate_mode == GateMode::All {
        request.gate_mode = GateMode::Changed;
    }
    let project = match request.project_dir.canonicalize() {
        Ok(project) => project,
        Err(error) => {
            return unknown_response(
                "check",
                request.request_id.unwrap_or_else(|| "check".into()),
                format!("Project path is unavailable: {error}"),
            )
        }
    };
    let request_id = match bounded_request_id(
        request.request_id.clone(),
        format!(
            "check-{:x}",
            Sha256::digest(project.to_string_lossy().as_bytes())
        )[..22]
            .to_string(),
    ) {
        Ok(request_id) => request_id,
        Err(summary) => return unknown_response("check", "invalid-request-id".into(), summary),
    };
    let layout = ProjectLayout::resolve(&project).ok();
    let rulebook = match crate::rulebook::load(
        layout
            .as_ref()
            .map_or(project.as_path(), ProjectLayout::project_root),
    ) {
        Ok(rulebook) => rulebook,
        Err(error) => return rulebook_error(request_id, &error),
    };
    // CI enforces the rules the team merged, never an edit still in a
    // working tree; a local check reads the file as it is.
    if request.ci && rulebook.revision == Revision::Uncommitted {
        return unknown_response(
            "check",
            request_id,
            format!("The CI check enforces the committed rulebook, and {RULEBOOK_PATH} has uncommitted changes; commit them, then wh check --ci."),
        );
    }
    if let Some(pushed) = request.pushed.as_deref() {
        if let Some(reason) = pushed_mismatch(&project, pushed) {
            return unknown_response("check", request_id, reason);
        }
    }
    let staged_files = match request.gate_mode {
        GateMode::Staged => match FileSet::staged(&project) {
            Ok(files) => files,
            Err(error) => {
                return unknown_response(
                    "check",
                    request_id,
                    format!("The staged index could not be read: {error}"),
                )
            }
        },
        _ => FileSet::default(),
    };
    let mut cached_repo_files: Option<FileSet> = None;
    let selection = match select_rules(
        &rulebook,
        &project,
        &request,
        &staged_files,
        &mut cached_repo_files,
    ) {
        Ok(selection) => selection,
        Err(summary) => return unknown_response("check", request_id, summary),
    };
    // CI proves the rules a change touched: their fixtures run beside the
    // code's gates.
    let to_prove = match (request.fixtures, request.ci, request.base.as_deref()) {
        (true, _, _) => selection.rules.iter().collect::<Vec<_>>(),
        (false, true, Some(base)) => {
            proofs::changed_since(&project, base, &selection.rules, &selection.changed_paths)
        }
        _ => Vec::new(),
    };
    if request.dry_run {
        let mut response = dry_run_response(request_id, &request, &rulebook, &selection);
        response.data["fixtures"] = proofs::dry_run_ids(&to_prove);
        if !to_prove.is_empty() {
            response.summary.push_str(&format!(
                "\nThe fixtures of {} rule(s) would run.",
                to_prove.len()
            ));
        }
        return response;
    }
    if let Some(limit) = request.history {
        let mut replaying = selection.rules;
        replaying.extend(selection.judgement.into_iter().map(|item| item.selected));
        replaying.sort_by(|left, right| left.id.cmp(&right.id));
        if replaying.is_empty() {
            return unknown_response(
                "check",
                request_id,
                "No rule is selected for history replay.".into(),
            );
        }
        return history::history_response(request_id, &project, &replaying, limit);
    }
    if request.fixtures {
        let Some(layout) = layout.as_ref() else {
            return unknown_response(
                "check",
                request_id,
                "Fixtures run inside a Git repository; this is not one.".into(),
            );
        };
        // A rubric rule is listed too, so its proof says it is the host's.
        let mut proving = selection.rules;
        proving.extend(selection.judgement.into_iter().map(|item| item.selected));
        proving.sort_by(|left, right| left.id.cmp(&right.id));
        if proving.is_empty() {
            return unknown_response(
                "check",
                request_id,
                "No rule is selected, so no fixture ran, which is not a pass.".into(),
            );
        }
        let jobs = request.jobs.unwrap_or_else(default_jobs);
        let mut response =
            proofs::fixtures_response(request_id, layout, &rulebook, &proving, jobs, today);
        proofs::attach_unproven(&mut response, &rulebook, &request, today);
        exclusions::attach_expired(&mut response, &rulebook, &request, today);
        decisions::attach(&mut response, &rulebook, &request, today);
        return response;
    }
    // Build the working FileSet and at most one repository FileSet for the
    // entire check (reused by gates, coverage, suppressions and retire).
    let files = match request.gate_mode {
        GateMode::Staged => staged_files.retain(|path| !crate::wire::is_generated(path)),
        GateMode::Changed => FileSet::working(&project, &selection.changed_paths)
            .retain(|path| !crate::wire::is_generated(path)),
        GateMode::All | GateMode::Scan => cached_repo_files.take().unwrap_or_else(|| {
            FileSet::repository(&project)
                .unwrap_or_default()
                .retain(|path| !crate::wire::is_generated(path))
        }),
    };
    let repo_files = match request.gate_mode {
        GateMode::All | GateMode::Scan => None,
        _ if !selection.rules.is_empty() || request.gate_mode == GateMode::Changed => {
            Some(cached_repo_files.take().unwrap_or_else(|| {
                FileSet::repository(&project)
                    .unwrap_or_default()
                    .retain(|path| !crate::wire::is_generated(path))
            }))
        }
        _ => None,
    };
    let tree_files: &FileSet = repo_files.as_ref().unwrap_or(&files);
    let snapshot = match compute_check_snapshot(&project, &request.rules, &request.exclude_rules) {
        Ok(snapshot) => snapshot,
        Err(error) => return unknown_response("check", request_id, error),
    };
    let mut results = Vec::new();
    // Each check is its own run with its own evidence directory.
    let started_at = format!("{}:{}", utc_now(), std::process::id());
    let run_id = {
        let digest = digest_bytes(
            format!(
                "{request_id}\0{started_at}\0{}\0{:?}",
                selection
                    .rules
                    .iter()
                    .map(|rule| rule.digest.as_str())
                    .collect::<Vec<_>>()
                    .join(","),
                request.gate_mode
            )
            .as_bytes(),
        );
        digest.as_str()["sha256:".len().."sha256:".len() + 16].to_string()
    };
    let mut outcomes = Vec::new();
    if let (Some(layout), false) = (layout.as_ref(), selection.rules.is_empty()) {
        let run_dir = crate::gates::evidence_root(layout).join(&run_id);
        if let Err(error) = fs::create_dir_all(&run_dir) {
            return unknown_response(
                "check",
                request_id,
                format!("The evidence directory could not be created: {error}"),
            );
        }
        let timeout = request.timeout_seconds.map_or(
            crate::gates::DEFAULT_GATE_TIMEOUT,
            std::time::Duration::from_secs,
        );
        // What the content gates read: the change without Whetstone's own
        // wiring.
        let content_changed = selection
            .changed_paths
            .iter()
            .filter(|path| !crate::wire::is_generated(path))
            .cloned()
            .collect::<Vec<_>>();
        let mode = match request.gate_mode {
            GateMode::Staged => crate::gates::RunMode::Staged,
            GateMode::Scan => crate::gates::RunMode::Scan,
            GateMode::Changed if request.base.is_some() => crate::gates::RunMode::Base,
            GateMode::Changed => crate::gates::RunMode::Changed,
            GateMode::All => crate::gates::RunMode::All,
        };
        let jobs = request.jobs.unwrap_or_else(default_jobs);
        // Batch base-revision suppression counts in a single git ls-tree +
        // git cat-file --batch pass across all in-scope lint rules.
        let base_suppressions: Vec<Option<usize>> = match request.base.as_deref() {
            Some(base) => {
                let rule_refs = selection
                    .rules
                    .iter()
                    .map(|selected| &selected.rule)
                    .collect::<Vec<_>>();
                crate::suppressions::counts_at_revision(&project, base, &rule_refs)
            }
            None => vec![None; selection.rules.len()],
        };
        // Evaluate AST rules in a shared per-file pass so each source file is
        // read and tree-sitter-parsed at most once per language, grouped by
        // the FileSet each rule reads (changed files vs whole tree for
        // tolerate rules).
        type PrecomputedAst = (Result<crate::gates::ast::AstRun, String>, u64);
        let precomputed_ast: Vec<std::sync::Mutex<Option<PrecomputedAst>>> =
            (0..selection.rules.len())
                .map(|_| std::sync::Mutex::new(None))
                .collect();
        let mut primary_ast_indices = Vec::new();
        let mut tree_ast_indices = Vec::new();
        for (idx, selected) in selection.rules.iter().enumerate() {
            if matches!(selected.rule.enforcer, Enforcer::Ast { .. }) {
                let uses_tree = repo_files.is_some()
                    && selected.rule.strength == Strength::Tolerate
                    && selected.rule.tolerated.is_some();
                if uses_tree {
                    tree_ast_indices.push(idx);
                } else {
                    primary_ast_indices.push(idx);
                }
            }
        }
        for (ast_files, indices) in [
            (&files, &primary_ast_indices),
            (tree_files, &tree_ast_indices),
        ] {
            if indices.is_empty() {
                continue;
            }
            let started = std::time::Instant::now();
            let predicates: Vec<_> = indices
                .iter()
                .map(|&idx| {
                    let rule = &selection.rules[idx].rule;
                    move |path: &str| rule.applies_to(path)
                })
                .collect();
            let specs: Vec<_> = indices
                .iter()
                .enumerate()
                .map(|(pos, &idx)| match &selection.rules[idx].rule.enforcer {
                    Enforcer::Ast { query, language } => crate::gates::ast::AstQuerySpec {
                        query,
                        language: language.as_deref(),
                        applies: &predicates[pos],
                    },
                    _ => unreachable!("filtered to AST rules"),
                })
                .collect();
            let runs = crate::gates::ast::run_queries(ast_files, &specs, jobs);
            let elapsed = started.elapsed().as_millis() as u64;
            for (&idx, run) in indices.iter().zip(runs) {
                *precomputed_ast[idx]
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((run, elapsed));
            }
        }
        let indexed_rules: Vec<(usize, &SelectedRule)> =
            selection.rules.iter().enumerate().collect();
        let run_rule = |&(idx, selected): &(usize, &SelectedRule)| {
            let tolerated = selected
                .rule
                .tolerated
                .filter(|_| selected.rule.strength == Strength::Tolerate);
            let context = crate::gates::GateContext {
                project_root: &project,
                run_dir: &run_dir,
                run_id: &run_id,
                timeout,
                files: match (&repo_files, tolerated) {
                    (Some(tree), Some(_)) => tree,
                    _ => &files,
                },
                changed: if tolerated.is_some() {
                    &[]
                } else {
                    &content_changed
                },
                mode: match (tolerated, mode) {
                    (Some(_), crate::gates::RunMode::Scan) => mode,
                    (Some(_), _) => crate::gates::RunMode::All,
                    (None, _) => mode,
                },
                base: request.base.as_deref(),
            };
            let started = std::time::Instant::now();
            let precomputed = precomputed_ast[idx]
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            let (mut outcome, extra_elapsed) = match (&selected.rule.enforcer, precomputed) {
                (Enforcer::Ast { query, language }, Some((ast_run, batch_ms))) => (
                    crate::gates::finish_ast_gate(
                        &context,
                        &selected.id,
                        &selected.rule,
                        query,
                        language.as_deref(),
                        ast_run,
                    ),
                    batch_ms,
                ),
                _ => (
                    crate::gates::run_gate(&context, &selected.id, &selected.rule),
                    0,
                ),
            };
            let elapsed = started.elapsed().as_millis() as u64 + extra_elapsed;
            if let Some(tolerated) = tolerated {
                outcome = outcome.tolerated(
                    &selected.rule.enforcer,
                    tolerated,
                    request.gate_mode == GateMode::Scan,
                );
            }
            outcome.duration_ms = outcome.elapsed_ms.max(elapsed);
            outcome.files_in_scope =
                crate::coverage::files_in_scope_in_fileset(&selected.rule, tree_files);
            outcome.finding_count = outcome
                .count
                .unwrap_or_else(|| outcome.failures.len() + outcome.omitted);
            outcome.suppression_count =
                crate::suppressions::count_in_fileset(&selected.rule, tree_files);
            if let (Some(current), Some(before)) =
                (outcome.suppression_count, base_suppressions[idx])
            {
                outcome.suppression_delta = Some(current as i64 - before as i64);
            }
            (
                gate_result(selected, &rulebook.revision, &outcome, &run_id),
                outcome,
            )
        };
        let timings_path = rule_timings_path(layout);
        let dispatch_order = if jobs > 1 {
            let hints = read_rule_timings(&timings_path);
            let rule_ids = selection
                .rules
                .iter()
                .map(|selected| selected.id.as_str())
                .collect::<Vec<_>>();
            lpt_dispatch_order(&rule_ids, &hints)
        } else {
            (0..indexed_rules.len()).collect()
        };
        for (result, outcome) in
            run_in_parallel_ordered(&indexed_rules, &dispatch_order, jobs, run_rule)
        {
            results.push(result);
            outcomes.push(outcome);
        }
        write_rule_timings(
            &timings_path,
            outcomes
                .iter()
                .map(|outcome| (outcome.id.clone(), outcome.duration_ms)),
            &selection.rule_ids,
        );
        crate::gates::prune_evidence(
            &crate::gates::evidence_root(layout),
            &run_id,
            crate::gates::EVIDENCE_RUNS_KEPT,
            crate::gates::EVIDENCE_IN_PROGRESS,
        );
    }
    let scan_findings = (request.gate_mode == GateMode::Scan).then(|| {
        let mut scan = findings::findings(&project, &rulebook, &selection.rules, &outcomes);
        fixes::attach(&project, &selection.rules, &mut scan.findings);
        scan
    });
    if results.is_empty() {
        let mut response = nothing_ran(request_id, &request, &rulebook, &selection, &outcomes);
        attach_findings(&mut response, scan_findings.as_ref());
        attach_judgement(&mut response, &rulebook, &request, &selection);
        proofs::attach_unproven(&mut response, &rulebook, &request, today);
        exclusions::attach_expired(&mut response, &rulebook, &request, today);
        decisions::attach(&mut response, &rulebook, &request, today);
        return response;
    }
    let required = results.iter().any(|result| result.required);
    let report = CheckReport::new(
        format!(
            "project:{:x}:check",
            Sha256::digest(project.to_string_lossy().as_bytes())
        ),
        snapshot,
        results,
        unix_now(),
    );
    let mut state = match report.state {
        CheckState::Success => ServiceState::Success,
        CheckState::Violated => ServiceState::Violated,
        CheckState::Unknown => ServiceState::Unknown,
        CheckState::Unavailable => ServiceState::Unavailable,
    };
    let mut summary = report.human_summary();
    if !required {
        // Only should rules ran: there is no must rule to hold,
        // so the check itself neither passes nor fails a must; its flags are
        // listed below for repair or labelling.
        state = ServiceState::Success;
        summary = "No must rule applies to this check; should results are listed.".into();
    }
    let flags = outcomes
        .iter()
        .filter(|outcome| outcome.state == GateState::Fail && !outcome.strength.blocks())
        .map(|outcome| outcome.id.clone())
        .collect::<Vec<_>>();
    if !flags.is_empty() {
        summary.push_str(&format!(
            "\n{} should-rule flag(s) to repair: {}.",
            flags.len(),
            flags.join(", ")
        ));
    }
    // A should rule that reached no verdict never changes the state, but it
    // is not a pass either, so it is named beside the flags.
    let no_verdict = outcomes
        .iter()
        .filter(|outcome| outcome.state == GateState::Unknown && !outcome.strength.blocks())
        .map(|outcome| outcome.id.clone())
        .collect::<Vec<_>>();
    if !no_verdict.is_empty() {
        summary.push_str(&format!(
            "\n{} should rule(s) reached no verdict, which is not a pass: {}.",
            no_verdict.len(),
            no_verdict.join(", ")
        ));
    }
    if !selection.change_only.is_empty() {
        summary.push_str(&format!(
            "\n{} change-mode rule(s) run only against a base: {}.",
            selection.change_only.len(),
            selection.change_only.join(", ")
        ));
    }

    // The chain from principle to rule is a fact about the rulebook, not the
    // code: it is reported beside the result and never changes the state.
    // Pre-commit stays fast, and the scan's findings keep their shape.
    let coverage =
        matches!(request.gate_mode, GateMode::All | GateMode::Changed).then(|| rulebook.coverage());
    if let Some(sentence) = coverage
        .as_ref()
        .and_then(crate::rulebook::Coverage::sentence)
    {
        summary.push_str(&format!(
            "\nPrinciples: {sentence} (wh explain <principle id>; wh change --kind rule ... --serves <principle id>)."
        ));
    }
    // Like the chain's gaps, the rules worth retiring are a fact about the
    // rulebook reported beside the result: they never change the state and
    // never enter findings.json.
    let retire_candidates = coverage
        .is_some()
        .then(|| crate::retire::in_files(&project, &rulebook, tree_files));
    if let Some(sentence) = retire_candidates
        .as_deref()
        .and_then(crate::retire::sentence)
    {
        summary.push_str(&format!("\n{sentence}"));
    }
    let mut response = ServiceResponse::new(request_id, "check", state, summary);
    response.required_snapshot = Some(RequiredSnapshot {
        code_digest: Some(report.snapshot.code_tree.as_str().into()),
        policy_digest: Some(report.snapshot.policy.as_str().into()),
        checker_digest: Some(report.snapshot.checker_bundle.as_str().into()),
        scope_digest: Some(report.snapshot.scope.as_str().into()),
        environment_digest: Some(report.snapshot.environment.as_str().into()),
        trust_digest: Some(report.snapshot.trust.as_str().into()),
    });
    response.evidence = vec![ServiceEvidence {
        kind: "deterministic_scan".into(),
        locator: "local-project".into(),
        digest: Some(report.report_id.as_str().into()),
    }];
    for outcome in &outcomes {
        for evidence in &outcome.evidence {
            response.evidence.push(ServiceEvidence {
                kind: format!("gate:{}", outcome.id),
                locator: evidence.locator.clone(),
                digest: evidence
                    .digest
                    .as_ref()
                    .map(|digest| digest.as_str().to_string()),
            });
        }
    }
    response.permitted_actions = next_actions(state, &outcomes);
    response.data = json!({
        "report": report,
        "gates": outcomes,
        "flags": flags,
        "no_verdict": no_verdict,
        "run_id": if selection.rules.is_empty() { None } else { Some(run_id) },
        "evidence_root": layout.as_ref().map(|layout| crate::gates::evidence_root(layout).display().to_string()),
        "ci": request.ci,
        "rulebook": rulebook_json(&rulebook),
        "selection": selection_json(&request, &selection),
    });
    if request.ci {
        let failed = failed_must(&outcomes);
        if !failed.is_empty() {
            response.data["failed_must"] = json!(failed);
        }
    }
    if let Some(coverage) = &coverage {
        response.data["coverage"] = coverage_json(coverage);
    }
    if let Some(candidates) = &retire_candidates {
        response.data["retire_candidates"] = crate::retire::to_json(candidates);
    }
    attach_findings(&mut response, scan_findings.as_ref());
    attach_judgement(&mut response, &rulebook, &request, &selection);
    if let (Some(layout), true) = (layout.as_ref(), request.ci) {
        let started = std::time::Instant::now();
        let finder = proofs::line_finder(&project);
        let jobs = request.jobs.unwrap_or_else(default_jobs);
        let gates = proofs::run(layout, &finder, &to_prove, jobs, today);
        proofs::fold(&mut response, gates, started.elapsed().as_secs_f64());
    }
    slack::attach(&mut response, &selection.rules, &outcomes);
    proofs::attach_unproven(&mut response, &rulebook, &request, today);
    exclusions::attach_expired(&mut response, &rulebook, &request, today);
    decisions::attach(&mut response, &rulebook, &request, today);
    response
}

/// The blocking rules (must, and tolerate above its count) that flagged the
/// code, sorted. A rule that reached no verdict or lacks proof fails a check
/// too, but caught nothing.
fn failed_must(outcomes: &[GateOutcome]) -> BTreeSet<&str> {
    outcomes
        .iter()
        .filter(|outcome| outcome.state == GateState::Fail && outcome.strength.blocks())
        .map(|outcome| outcome.id.as_str())
        .collect()
}

/// The breaks in the chain from principle to rule, as the envelope carries
/// them.
fn coverage_json(coverage: &crate::rulebook::Coverage) -> Value {
    let ids = |ids: &[crate::domain::RecordId]| {
        ids.iter()
            .map(|id| id.as_str().to_string())
            .collect::<Vec<_>>()
    };
    json!({
        "unserved": ids(&coverage.unserved),
        "unanchored": ids(&coverage.unanchored),
        "complete": coverage.is_complete(),
    })
}

/// Why there is nothing to check: the rulebook is missing or not a rulebook.
fn rulebook_error(request_id: String, error: &RulebookError) -> ServiceResponse {
    let (summary, action) = match error {
        RulebookError::Missing => (
            format!("{RULEBOOK_PATH} does not exist, so no rule was checked, which is not a pass."),
            format!("draft {RULEBOOK_PATH} with wh init --action agree (or wh change --kind mission, then wh change --kind rule), accept it with wh change --accept, then wh check"),
        ),
        other => (
            format!("{other}; no rule was checked, which is not a pass."),
            format!("repair {RULEBOOK_PATH}, then wh check"),
        ),
    };
    let mut response = unknown_response("check", request_id, summary);
    response.permitted_actions = vec![action];
    response.data = json!({ "rulebook": { "path": RULEBOOK_PATH } });
    response
}

/// The rulebook a check read: where it is and the commit that last touched it.
fn rulebook_json(rulebook: &Rulebook) -> Value {
    json!({ "path": RULEBOOK_PATH, "revision": rulebook.revision })
}

/// The rubric rules in scope, handed to the host that judges them. They
/// never pass and never block: the check's state is the same without them.
fn attach_judgement(
    response: &mut ServiceResponse,
    rulebook: &Rulebook,
    request: &CheckRequest,
    selection: &Selection,
) {
    if !selection.tree_only.is_empty() {
        response.summary.push_str(&format!(
            "\n{} tolerate rule(s) count the whole tree at pre-push and in CI: {}.",
            selection.tree_only.len(),
            selection.tree_only.join(", ")
        ));
    }
    let linked_principles = selection
        .rules
        .iter()
        .filter(|selected| {
            !matches!(request.gate_mode, GateMode::Staged | GateMode::Changed)
                || selection
                    .in_scope
                    .iter()
                    .any(|id| id == selected.id.as_str())
        })
        .chain(selection.judgement.iter().map(|item| &item.selected))
        .filter_map(|selected| rulebook.principle_for(&selected.rule))
        .map(|entry| entry.id.as_str())
        .collect::<BTreeSet<_>>();
    let tradeoffs =
        crate::projection::brief::tradeoffs_for_principles(rulebook, &linked_principles);
    if !tradeoffs.is_empty() {
        response.data["tradeoffs"] = json!(tradeoffs);
    }
    if selection.judgement.is_empty() {
        return;
    }
    let ids = selection
        .judgement
        .iter()
        .map(|item| item.selected.id.as_str())
        .collect::<Vec<_>>();
    response.summary.push_str(&format!(
        "\n{} rule(s) need judgement by the host, which never passes or blocks here: {} (data.judgement holds each rubric).",
        ids.len(),
        ids.join(", ")
    ));
    response.data["judgement"] = json!(selection
        .judgement
        .iter()
        .map(|item| judgement_json(rulebook, item))
        .collect::<Vec<_>>());
    // A passed check has not judged these: the next step is the brief.
    if !request.fixtures && request.history.is_none() {
        response
            .permitted_actions
            .push(judgement_command(request, selection));
    }
}

/// The exact brief for the change a check covered, to grade it against
/// the rubrics in scope: against the base when there is one, else for the
/// changed paths the rubrics cover.
fn judgement_command(request: &CheckRequest, selection: &Selection) -> String {
    if let Some(base) = request.base.as_deref() {
        return format!(
            "wh explain --base {} --format markdown",
            crate::service::command_line::quote(base)
        );
    }
    let paths = selection
        .changed_paths
        .iter()
        .filter(|path| {
            selection
                .judgement
                .iter()
                .any(|item| covers(&item.selected.rule, path))
        })
        .map(|path| crate::service::command_line::quote(path))
        .collect::<Vec<_>>();
    if paths.is_empty() {
        "wh explain --for <paths> --format markdown".into()
    } else {
        format!("wh explain --for {} --format markdown", paths.join(" "))
    }
}

/// A rubric rule as the host judges it: the rule, its digest, its rubric,
/// its matched paths and its chain.
pub(crate) fn judgement_json(rulebook: &Rulebook, item: &SelectedJudgement) -> Value {
    let selected = &item.selected;
    let rule = &selected.rule;
    let (scope, criteria) = match &rule.enforcer {
        Enforcer::Rubric {
            scope, criteria, ..
        } => (scope.as_str(), criteria.as_slice()),
        _ => ("", &[][..]),
    };
    let category = rulebook.category_for(rule);
    let principle = rulebook.principle_for(rule);
    let yields_to = principle
        .map(|entry| {
            let set = BTreeSet::from([entry.id.as_str()]);
            crate::projection::brief::tradeoffs_for_principles(rulebook, &set)
        })
        .unwrap_or_default();
    json!({
        "id": selected.id.as_str(),
        "rule": selected.id.as_str(),
        "rule_digest": selected.digest.as_str(),
        "criteria_digest": crate::rulebook::criteria_digest(scope, criteria),
        "statement": rule.statement,
        "rationale": rule.rationale,
        "strength": rule.strength.label(),
        "state": "needs_judgement",
        "scope": scope,
        "criteria": criteria,
        "answers": ["yes", "no", "unsure"],
        "paths": rule.paths,
        "exclude": rule.exclusions(),
        "matched_paths": item.matched_paths,
        "files_in_scope": item.matched_paths.len(),
        "principle": principle.map(|entry| entry.id.as_str()),
        "campaign": rulebook.campaign_for(rule).map(|entry| entry.id.as_str()),
        "category": category.map(|category| category.id.as_str()),
        "owner": category.and_then(|category| category.first_owner()),
        "owners": category.map(|category| category.owners.as_slice()).unwrap_or(&[]),
        "yields_to": yields_to,
    })
}

/// One gate run as a report result: must and tolerate rules are required
/// (tolerate above its count), a should rule is not.
fn gate_result(
    selected: &SelectedRule,
    revision: &Revision,
    outcome: &GateOutcome,
    run_id: &str,
) -> CheckResult {
    let id = selected.id.as_str();
    CheckResult {
        requirement_id: format!("gate:{id}"),
        required: selected.rule.strength.blocks(),
        state: match outcome.state {
            GateState::Pass => CheckState::Success,
            GateState::Fail => CheckState::Violated,
            GateState::Unknown => CheckState::Unknown,
        },
        summary: outcome.summary.clone(),
        evidence: EvidencePointer {
            source: crate::gates::EVIDENCE_SYSTEM.into(),
            locator: outcome
                .evidence
                .last()
                .map_or_else(|| run_id.to_string(), |evidence| evidence.locator.clone()),
            digest: outcome
                .evidence
                .last()
                .and_then(|evidence| evidence.digest.clone())
                .unwrap_or_else(|| digest_bytes(outcome.summary.as_bytes())),
        },
        findings: outcome
            .failures
            .iter()
            .map(|failure| gate_finding(selected, failure))
            .collect(),
        governing_rule: RuleReference {
            id: id.into(),
            digest: selected.digest.clone(),
            revision: revision.clone(),
        },
        repair_direction:
            "Repair within the current task scope; never change or weaken the rule to pass it."
                .into(),
        permitted_next_action: format!("repair, then wh check --rule {id}"),
        recheck_command: format!("wh check --rule {id}"),
    }
}

fn gate_finding(selected: &SelectedRule, failure: &ArtifactFailure) -> Finding {
    let (file, line) = match failure.location.rsplit_once(':') {
        Some((file, line))
            if line.chars().all(|character| character.is_ascii_digit())
                && !file.contains(' ')
                && !file.starts_with('/')
                && !file.contains("..") =>
        {
            (Some(file.to_string()), line.parse::<u32>().ok())
        }
        _ if !failure.location.contains(' ')
            && !failure.location.starts_with('/')
            && !failure.location.contains("..")
            && failure.location.contains('.') =>
        {
            (Some(failure.location.clone()), None)
        }
        _ => (None, None),
    };
    Finding {
        file,
        line,
        column: None,
        rule_id: selected.id.as_str().into(),
        observed: failure.message.clone(),
        expected: selected.rule.statement.clone(),
        rationale: selected.rule.rationale.clone(),
        repair_direction: "Repair within the current task scope; never weaken the rule.".into(),
        permitted_next_action: format!("repair, then wh check --rule {}", selected.id.as_str()),
        recheck_command: format!("wh check --rule {}", selected.id.as_str()),
    }
}

/// What a scan adds beside its gates: its findings, and how many times
/// each change-mode rule flagged, which files no finding.
fn attach_findings(response: &mut ServiceResponse, scan: Option<&findings::Scan>) {
    if let Some(scan) = scan {
        response.data["findings"] = json!(scan.findings);
        response.data["findings_json"] = json!(findings::json_array(&scan.findings));
        response.data["counts"] = json!(scan.counts);
        let counted = scan
            .counts
            .iter()
            .map(|count| match count.state {
                GateState::Unknown => format!("{} unknown", count.rule),
                _ => format!("{} {}", count.rule, count.count),
            })
            .collect::<Vec<_>>();
        if !counted.is_empty() {
            response.summary.push_str(&format!(
                "\nChange-mode rules, counted and not filed: {}.",
                counted.join(", ")
            ));
        }
    }
}

fn selection_json(request: &CheckRequest, selection: &Selection) -> Value {
    let mut object = json!({
        // A scan's mode keeps the name hosts already compare against.
        "mode": match request.gate_mode {
            GateMode::Scan => "sweep".to_string(),
            mode => format!("{mode:?}").to_ascii_lowercase(),
        },
        "rules": selection.rules.iter().map(|rule| rule.id.as_str()).collect::<Vec<_>>(),
        "change_only": selection.change_only,
        "in_scope": selection.in_scope,
        "changed_paths": selection.changed_paths,
        "base": request.base,
    });
    if !request.exclude_rules.is_empty() {
        object["excluded_rules"] = json!(request.exclude_rules);
    }
    object
}

fn next_actions(state: ServiceState, outcomes: &[GateOutcome]) -> Vec<String> {
    match state {
        ServiceState::Success => vec!["handoff the verified result".into()],
        ServiceState::Violated => {
            let failing = outcomes
                .iter()
                .filter(|outcome| outcome.state == GateState::Fail)
                .map(|outcome| format!("repair, then wh check --rule {}", outcome.id))
                .collect::<Vec<_>>();
            if failing.is_empty() {
                vec!["repair within the current task scope, then wh check".into()]
            } else {
                failing
            }
        }
        _ => vec!["restore the rule's checker or evidence, then wh check".into()],
    }
}

fn nothing_ran(
    request_id: String,
    request: &CheckRequest,
    rulebook: &Rulebook,
    selection: &Selection,
    outcomes: &[GateOutcome],
) -> ServiceResponse {
    // The rulebook has rules, but none runs at pre-commit (command rules run
    // at pre-push), or every rule checks only a change against a base: the
    // commit or push is not blocked on them.
    let deferred = request.gate_mode == GateMode::Staged
        && selection.rules.is_empty()
        && !selection.rule_ids.is_empty();
    let change_only = selection.rules.is_empty() && !selection.change_only.is_empty();
    let (state, summary) = if deferred {
        (
            ServiceState::Success,
            "No fast mechanical rule applies at pre-commit; the other rules run at pre-push and in CI.",
        )
    } else if change_only {
        (
            ServiceState::Success,
            "Every rule this check would run is change-mode: they run only against a base (pre-push, wh check --ci --base).",
        )
    } else {
        (
            ServiceState::Unknown,
            "Nothing ran: no rule in the rulebook applies, which is unknown, not a pass.",
        )
    };
    let mut response = ServiceResponse::new(request_id, "check", state, summary);
    response.permitted_actions = vec![format!(
        "add a rule to {RULEBOOK_PATH} with wh change --kind rule, then wh check"
    )];
    response.data = json!({
        "gates": outcomes,
        "ci": request.ci,
        "rulebook": rulebook_json(rulebook),
        "selection": selection_json(request, selection),
    });
    response
}

fn dry_run_response(
    request_id: String,
    request: &CheckRequest,
    rulebook: &Rulebook,
    selection: &Selection,
) -> ServiceResponse {
    let mut response = ServiceResponse::new(
        request_id,
        "check",
        ServiceState::NeedsDecision,
        format!(
            "Dry run: {} rule(s) would run; nothing was executed, asked or recorded.",
            selection.rules.len()
        ),
    );
    response.permitted_actions = vec!["repeat without --dry-run to run them".into()];
    response.data = json!({
        "dry_run": true,
        "gates": selection.rules.iter().map(|selected| {
            let (mechanism, command) = crate::gates::mechanism_label(&selected.rule);
            json!({
                "id": selected.id.as_str(),
                "strength": selected.rule.strength.label(),
                "mechanism": mechanism,
                "command": command,
                "argv": match &selected.rule.enforcer {
                    Enforcer::Test { command } | Enforcer::Validator { command } => {
                        crate::gates::parse_command(command).ok()
                    }
                    _ => None,
                },
                "timeout_seconds": request.timeout_seconds.unwrap_or(crate::gates::DEFAULT_GATE_TIMEOUT.as_secs()),
            })
        }).collect::<Vec<_>>(),
        "environment_allowlist": crate::gates::ENV_ALLOWLIST,
        "rulebook": rulebook_json(rulebook),
        "selection": selection_json(request, selection),
    });
    response
}

/// Choose the rulebook rules this check runs.
pub(crate) fn select_rules(
    rulebook: &Rulebook,
    project: &Path,
    request: &CheckRequest,
    staged: &FileSet,
    cached_repo_files: &mut Option<FileSet>,
) -> Result<Selection, String> {
    let mut entries = rulebook.rules.iter().collect::<Vec<_>>();
    entries.sort_by(|left, right| left.id.cmp(&right.id));
    let mut selection = Selection {
        rule_ids: entries
            .iter()
            .map(|entry| entry.id.as_str().to_string())
            .collect(),
        ..Selection::default()
    };
    if request.gate_mode != GateMode::Staged {
        if let Some(name) = request
            .rules
            .iter()
            .chain(request.exclude_rules.iter())
            .find(|name| !selection.rule_ids.contains(name.as_str()))
        {
            return Err(format!("{name} is not a rule in {RULEBOOK_PATH}."));
        }
    }
    let named = request.rules.iter().cloned().collect::<BTreeSet<_>>();
    let excluded = request
        .exclude_rules
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let mut wanted: Option<BTreeSet<String>> = (!named.is_empty()).then_some(named);
    match request.gate_mode {
        GateMode::Staged => {
            selection.changed_paths = staged.paths().map(str::to_owned).collect();
            selection
                .changed_paths
                .extend(staged.deleted.iter().cloned());
            // A tolerate rule counts the whole tree, which pre-commit does
            // not read; pre-push and CI count it.
            let content = entries
                .iter()
                .filter(|entry| {
                    entry.rule.enforcer.runs_staged() && entry.rule.strength != Strength::Tolerate
                })
                .map(|entry| entry.id.as_str().to_string())
                .collect::<BTreeSet<_>>();
            selection.tree_only = entries
                .iter()
                .filter(|entry| {
                    entry.rule.strength == Strength::Tolerate
                        && !excluded.contains(entry.id.as_str())
                        && wanted
                            .as_ref()
                            .map_or(true, |named| named.contains(entry.id.as_str()))
                })
                .map(|entry| entry.id.as_str().to_string())
                .collect();
            wanted = Some(match wanted {
                Some(named) => named.intersection(&content).cloned().collect(),
                None => content,
            });
        }
        GateMode::Changed => {
            selection.changed_paths = crate::gates::changed_paths_between(
                project,
                request.base.as_deref(),
                request.pushed.is_none(),
            )?;
        }
        GateMode::All | GateMode::Scan => {}
    }
    if matches!(request.gate_mode, GateMode::Staged | GateMode::Changed) {
        selection.in_scope = rules_covering(rulebook, &selection.changed_paths)
            .into_iter()
            .map(|(entry, _)| entry.id.as_str().to_string())
            .collect();
    }
    for entry in entries {
        if excluded.contains(entry.id.as_str()) {
            continue;
        }
        if wanted
            .as_ref()
            .is_some_and(|wanted| !wanted.contains(entry.id.as_str()))
        {
            continue;
        }
        // A rubric rule runs nothing: it is handed to the host when the
        // check covers a file in its scope (including `--sweep --json`, while
        // keeping mechanical `findings.json` pure and exit codes unchanged).
        if entry.rule.enforcer.is_rubric() {
            let mut matched_paths = match request.gate_mode {
                GateMode::Staged | GateMode::Changed => selection
                    .changed_paths
                    .iter()
                    .filter(|path| covers(&entry.rule, path))
                    .cloned()
                    .collect::<Vec<_>>(),
                GateMode::All | GateMode::Scan => cached_repo_files
                    .get_or_insert_with(|| {
                        FileSet::repository(project)
                            .unwrap_or_default()
                            .retain(|path| !crate::wire::is_generated(path))
                    })
                    .paths()
                    .filter(|path| entry.rule.applies_to(path))
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            };
            matched_paths.sort();
            matched_paths.dedup();
            if !matched_paths.is_empty() || request.fixtures {
                selection.judgement.push(SelectedJudgement {
                    selected: SelectedRule {
                        id: entry.id.clone(),
                        digest: entry.digest.clone(),
                        rule: entry.rule.clone(),
                    },
                    matched_paths,
                });
            }
            continue;
        }
        if request.gate_mode == GateMode::Scan && !findings::scannable(&entry.rule) {
            continue;
        }
        // A change-mode rule checks only what changed since a base; a sweep
        // runs it to count its flags.
        let against_base = request.gate_mode == GateMode::Changed && request.base.is_some();
        if entry.rule.mode == RuleMode::Change
            && !against_base
            && request.gate_mode != GateMode::Scan
        {
            selection.change_only.push(entry.id.as_str().to_string());
            continue;
        }
        selection.rules.push(SelectedRule {
            id: entry.id.clone(),
            digest: entry.digest.clone(),
            rule: entry.rule.clone(),
        });
    }
    Ok(selection)
}

/// Why the working tree is not exactly the commit being pushed, if it is
/// not. The check runs commands and reads files in the working tree, so it
/// can only vouch for a push when that tree is the pushed commit.
fn pushed_mismatch(project: &Path, pushed: &str) -> Option<String> {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(project)
            .args(args)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
    };
    if pushed.len() < 7
        || !pushed
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        return Some(format!(
            "{pushed} is not a commit id; the pre-push hook passes the pushed commit."
        ));
    }
    let head = git(&["rev-parse", "--verify", "--quiet", "HEAD"])?;
    let pushed_commit = git(&[
        "rev-parse",
        "--verify",
        "--quiet",
        "--end-of-options",
        &format!("{pushed}^{{commit}}"),
    ]);
    if pushed_commit.as_deref() != Some(head.as_str()) {
        return Some(format!(
            "The push sends {} but {} is checked out; the check reads the working tree, so it cannot vouch for a commit that is not checked out. Check out the branch you push (or push the checked-out one), then push again.",
            &pushed[..pushed.len().min(12)],
            &head[..head.len().min(12)]
        ));
    }
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).unwrap_or_default();
    if !dirty.is_empty() {
        return Some(
            "Tracked files have uncommitted changes, so the working tree is not what you push. Commit or stash them, then push again."
                .into(),
        );
    }
    None
}

#[cfg(test)]
mod parallel_tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;

    use crate::execution::{run_in_parallel, run_in_parallel_ordered};

    use super::{lpt_dispatch_order, read_rule_timings, write_rule_timings};

    #[test]
    fn results_come_back_in_the_items_order_whatever_the_job_count() {
        let items = (0..40u64).collect::<Vec<_>>();
        for jobs in [1, 3, 8, 64] {
            let results = run_in_parallel(&items, jobs, |item| {
                // Later items finish first, so completion order differs from
                // item order.
                std::thread::sleep(Duration::from_millis(40 - item));
                item * 2
            });
            assert_eq!(
                results,
                items.iter().map(|item| item * 2).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn rules_run_at_once_up_to_the_job_count() {
        let running = AtomicUsize::new(0);
        let most = AtomicUsize::new(0);
        let items = vec![(); 12];
        run_in_parallel(&items, 4, |_| {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(30));
            running.fetch_sub(1, Ordering::SeqCst);
        });
        assert!(most.load(Ordering::SeqCst) <= 4);
        assert!(most.load(Ordering::SeqCst) >= 2);
    }

    #[test]
    fn no_items_runs_nothing() {
        let results = run_in_parallel(&Vec::<u8>::new(), 8, |_| 1);
        assert!(results.is_empty());
    }

    #[test]
    fn lpt_dispatch_order_puts_slowest_known_rules_first_and_keeps_unknown_order() {
        let ids = ["rule.a", "rule.b", "rule.c", "rule.d", "rule.e"];
        let hints = BTreeMap::from([
            ("rule.b".to_string(), 50),
            ("rule.d".to_string(), 500),
            ("rule.e".to_string(), 50),
        ]);
        // d (500) first, then b & e (50, tie broken by rulebook order), then
        // unknown a & c in rulebook order.
        assert_eq!(lpt_dispatch_order(&ids, &hints), vec![3, 1, 4, 0, 2]);
    }

    #[test]
    fn lpt_starts_slow_last_rule_first_on_second_run_and_keeps_rulebook_output_order() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache_path = temp.path().join("rule-timings.json");
        let rules: [(&str, u64); 4] = [
            ("rule.a", 25),
            ("rule.b", 25),
            ("rule.c", 25),
            ("rule.z-slow", 140),
        ];
        let ids = rules.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        let valid_ids = ids
            .iter()
            .map(|id| (*id).to_string())
            .collect::<BTreeSet<_>>();

        // Run 1: empty cache -> dispatches in rulebook order, records durations.
        let hints_1 = read_rule_timings(&cache_path);
        assert!(hints_1.is_empty());
        let order_1 = lpt_dispatch_order(&ids, &hints_1);
        assert_eq!(order_1, vec![0, 1, 2, 3]);
        let started_1 = Mutex::new(Vec::new());
        let results_1 = run_in_parallel_ordered(&rules, &order_1, 2, |&(id, delay)| {
            started_1.lock().expect("lock").push(id);
            let t0 = std::time::Instant::now();
            std::thread::sleep(Duration::from_millis(delay));
            (id, t0.elapsed().as_millis() as u64)
        });
        assert_eq!(results_1.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ids);
        // On run 1, the slow rule at the end was not in the first batch of 2.
        let first_batch_1 = started_1.into_inner().expect("lock");
        assert!(!first_batch_1[..2].contains(&"rule.z-slow"));

        write_rule_timings(
            &cache_path,
            results_1.iter().map(|&(id, ms)| (id.to_string(), ms)),
            &valid_ids,
        );

        // Run 2: cache populated -> slow last rule is scheduled at position 0,
        // starts in the first batch alongside fast rules, and finishes faster
        // while outputs stay strictly in rulebook order.
        let hints_2 = read_rule_timings(&cache_path);
        let order_2 = lpt_dispatch_order(&ids, &hints_2);
        assert_eq!(order_2[0], 3, "slowest rule must dispatch first");
        let started_2 = Mutex::new(Vec::new());
        let finished_2 = Mutex::new(Vec::new());
        let results_2 = run_in_parallel_ordered(&rules, &order_2, 2, |&(id, delay)| {
            started_2.lock().expect("lock").push(id);
            std::thread::sleep(Duration::from_millis(delay));
            finished_2.lock().expect("lock").push(id);
            id
        });
        assert_eq!(results_2, ids);
        let first_batch_2 = started_2.into_inner().expect("lock");
        assert!(
            first_batch_2[..2].contains(&"rule.z-slow"),
            "expected rule.z-slow in initial batch, got {first_batch_2:?}"
        );
        let completed_2 = finished_2.into_inner().expect("lock");
        // All three fast rules complete on worker 2 while rule.z-slow runs on
        // worker 1, proving overlap that reduces makespan to ~max(slow).
        assert_eq!(completed_2.last(), Some(&"rule.z-slow"));
    }

    #[test]
    fn timing_cache_tolerates_missing_or_corrupt_file_and_prunes_stale_rules() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("rule-timings.json");

        assert!(read_rule_timings(&path).is_empty());

        std::fs::write(&path, "{not valid json").expect("corrupt write");
        assert!(read_rule_timings(&path).is_empty());

        let keep = BTreeSet::from(["rule.keep".to_string()]);
        write_rule_timings(
            &path,
            [
                ("rule.keep".to_string(), 120),
                ("rule.stale".to_string(), 999),
            ],
            &keep,
        );
        let loaded = read_rule_timings(&path);
        assert_eq!(loaded, BTreeMap::from([("rule.keep".to_string(), 120)]));

        for entry in std::fs::read_dir(temp.path()).expect("dir").flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(!name.ends_with(".tmp"), "stray temp file: {name}");
        }
    }

    #[test]
    fn exclude_rule_omits_named_rules_and_rejects_overlap_and_unknown_ids() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path();
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["init", "--quiet"])
            .status()
            .expect("git init");
        assert!(status.success());

        std::fs::create_dir_all(root.join("whetstone")).expect("whetstone dir");
        std::fs::create_dir_all(root.join("src")).expect("src dir");
        std::fs::write(root.join("src/lib.rs"), "pub fn ok() {}\n").expect("lib.rs");

        // Build a rulebook with 3 rules (2 AST + 1 rubric) so we also verify
        // rubric repository caching + exclusion.
        let rulebook = serde_json::json!({
            "schema": "whetstone.rulebook.v1",
            "purpose": {
                "statement": "Test repo.",
                "rationale": "Test."
            },
            "principles": [],
            "rules": [
                {
                    "id": "rule.a",
                    "statement": "No dbg.",
                    "rationale": "Test.",
                    "strength": "must",
                    "enforcer": {"kind": "ast", "language": "rust", "query": "((macro_invocation macro: (identifier) @n) @match (#eq? @n \"dbg\"))"},
                    "source": {"kind": "owner"}
                },
                {
                    "id": "rule.b",
                    "statement": "No todo.",
                    "rationale": "Test.",
                    "strength": "must",
                    "enforcer": {"kind": "ast", "language": "rust", "query": "((macro_invocation macro: (identifier) @n) @match (#eq? @n \"todo\"))"},
                    "source": {"kind": "owner"}
                },
                {
                    "id": "rule.c",
                    "statement": "Rubric.",
                    "rationale": "Test.",
                    "strength": "should",
                    "enforcer": {
                        "kind": "rubric",
                        "scope": "diff",
                        "criteria": [
                            {
                                "question": "One?",
                                "unsure": "Not sure.",
                                "examples": [
                                    {"input": "bad", "expected": "flag", "reason": "No."},
                                    {"input": "good", "expected": "pass", "reason": "Yes."}
                                ]
                            },
                            {
                                "question": "Two?",
                                "unsure": "Not sure.",
                                "examples": [
                                    {"input": "bad", "expected": "flag", "reason": "No."},
                                    {"input": "good", "expected": "pass", "reason": "Yes."}
                                ]
                            },
                            {
                                "question": "Three?",
                                "unsure": "Not sure.",
                                "examples": [
                                    {"input": "bad", "expected": "flag", "reason": "No."},
                                    {"input": "good", "expected": "pass", "reason": "Yes."}
                                ]
                            }
                        ]
                    },
                    "source": {"kind": "owner"}
                }
            ]
        });
        std::fs::write(
            root.join("whetstone/rulebook.json"),
            serde_json::to_vec_pretty(&rulebook).expect("json"),
        )
        .expect("write rulebook");

        // Excluding rule.b runs only rule.a (deterministic order).
        let excluded = super::check(crate::service::CheckRequest {
            project_dir: root.to_path_buf(),
            exclude_rules: vec!["rule.b".into()],
            dry_run: true,
            ..Default::default()
        });
        assert_eq!(
            excluded.state,
            crate::service::ServiceState::NeedsDecision,
            "summary: {}",
            excluded.summary
        );
        let selected: Vec<&str> = excluded.data["selection"]["rules"]
            .as_array()
            .expect("rules array")
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert_eq!(selected, vec!["rule.a"]);
        assert_eq!(
            excluded.data["selection"]["excluded_rules"],
            serde_json::json!(["rule.b"])
        );

        // Live execution excluding rule.b runs rule.a and succeeds cleanly.
        let live = super::check(crate::service::CheckRequest {
            project_dir: root.to_path_buf(),
            exclude_rules: vec!["rule.b".into(), "rule.c".into()],
            ..Default::default()
        });
        assert_eq!(
            live.state,
            crate::service::ServiceState::Success,
            "summary: {}",
            live.summary
        );
        let gates = live.data["gates"].as_array().expect("gates array");
        assert_eq!(gates.len(), 1);
        assert_eq!(gates[0]["id"], "rule.a");
        assert!(live.data.get("judgement").is_none());

        // Overlap between --rule and --exclude-rule is rejected.
        let overlap = super::check(crate::service::CheckRequest {
            project_dir: root.to_path_buf(),
            rules: vec!["rule.a".into()],
            exclude_rules: vec!["rule.a".into()],
            dry_run: true,
            ..Default::default()
        });
        assert_eq!(overlap.state, crate::service::ServiceState::Unknown);
        assert!(
            overlap.summary.contains("both --rule and --exclude-rule"),
            "unexpected summary: {}",
            overlap.summary
        );

        // Unknown rule id in --exclude-rule is rejected.
        let unknown = super::check(crate::service::CheckRequest {
            project_dir: root.to_path_buf(),
            exclude_rules: vec!["rule.does-not-exist".into()],
            dry_run: true,
            ..Default::default()
        });
        assert_eq!(unknown.state, crate::service::ServiceState::Unknown);
        assert!(
            unknown.summary.contains("rule.does-not-exist"),
            "unexpected summary: {}",
            unknown.summary
        );

        // More than 64 --rule filters are accepted (lifted cap).
        let many_rules: Vec<String> = (0..70).map(|_| "rule.a".to_string()).collect();
        let lifted = super::check(crate::service::CheckRequest {
            project_dir: root.to_path_buf(),
            rules: many_rules,
            dry_run: true,
            ..Default::default()
        });
        assert_eq!(lifted.state, crate::service::ServiceState::NeedsDecision);
    }
}
