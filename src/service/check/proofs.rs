//! A rule's fixtures as part of `wh check`: on request (`--fixtures`), and in
//! CI for every rule a change touched (its digest differs from the base's
//! rulebook, or a fixture directory it runs changed).

use std::path::Path;
use std::time::Instant;

use serde::Serialize;
use serde_json::{json, Value};

use crate::date::Date;
use crate::domain::Strength;
use crate::layout::ProjectLayout;
use crate::proof::{self, FixtureReport, ProofState};
use crate::rulebook::{Revision, Rulebook, RULEBOOK_PATH};
use crate::service::{CheckRequest, GateMode, ServiceResponse, ServiceState};

use super::SelectedRule;

/// One rule's fixtures as a check result.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct FixtureGate {
    pub(crate) id: String,
    pub(crate) strength: Strength,
    /// `success` when proven, `violated` when an example failed, `unknown`
    /// otherwise: no evidence or no verdict is never a pass.
    pub(crate) state: ServiceState,
    pub(crate) proof: ProofState,
    pub(crate) summary: String,
    /// Where the rule is written, for an annotation.
    pub(crate) location: String,
    pub(crate) fixtures: FixtureReport,
    /// Whether an allowance lets the rule block unproven today.
    #[serde(skip)]
    allowed: bool,
    /// Whether the rule lacks proof with no such allowance, which fails the
    /// check by itself ([`attach_unproven`]).
    #[serde(skip)]
    owes_proof: bool,
}

/// The fixtures of `rules`, run now with at most `jobs` concurrent work items.
pub(crate) fn run(
    layout: &ProjectLayout,
    rulebook_line: &dyn Fn(&str) -> usize,
    rules: &[&SelectedRule],
    jobs: usize,
    today: Date,
) -> Vec<FixtureGate> {
    let specs = rules
        .iter()
        .map(|selected| (&selected.id, &selected.rule, selected.digest.as_str()))
        .collect::<Vec<_>>();
    proof::run_many(layout, &specs, jobs)
        .into_iter()
        .zip(rules.iter())
        .map(|(report, selected)| gate(selected, report, rulebook_line, today))
        .collect()
}

fn gate(
    selected: &SelectedRule,
    report: FixtureReport,
    rulebook_line: &dyn Fn(&str) -> usize,
    today: Date,
) -> FixtureGate {
    let state = match report.state {
        ProofState::Proven => ServiceState::Success,
        ProofState::Failing => ServiceState::Violated,
        _ => ServiceState::Unknown,
    };
    FixtureGate {
        id: selected.id.as_str().to_string(),
        strength: selected.rule.strength,
        state,
        proof: report.state,
        summary: report.summary.clone(),
        location: format!(
            "{RULEBOOK_PATH}:{}",
            rulebook_line(selected.id.as_str()).max(1)
        ),
        fixtures: report,
        allowed: selected.rule.lacks_proof() && !selected.rule.owes_proof(today),
        owes_proof: selected.rule.owes_proof(today),
    }
}

/// The line of the rulebook that names `id`, for an annotation.
pub(crate) fn line_finder(project: &Path) -> impl Fn(&str) -> usize {
    let text = std::fs::read_to_string(project.join(RULEBOOK_PATH)).unwrap_or_default();
    move |id: &str| {
        let quoted = format!("\"{id}\"");
        text.lines()
            .position(|line| line.contains(&quoted))
            .map_or(0, |index| index + 1)
    }
}

/// The state fixtures give a check: a must rule's failing fixture violates
/// it, a must rule's unknown one makes it unknown; a should rule's never
/// blocks. With `require_evidence` (`--fixtures`), a must rule with no
/// runnable example violates it too, unless an allowance covers the rule;
/// without (CI, which runs the fixtures of the rules a change touched), such
/// a rule is reported as unproven without changing the state.
pub(crate) fn state(gates: &[FixtureGate], require_evidence: bool) -> ServiceState {
    let must = gates
        .iter()
        .filter(|gate| gate.strength.blocks())
        .filter(|gate| gate.proof != ProofState::NoEvidence || (require_evidence && !gate.allowed))
        .collect::<Vec<_>>();
    if must.iter().any(|gate| {
        gate.state == ServiceState::Violated
            || (gate.strength == Strength::Must && gate.proof == ProofState::NoEvidence)
    }) {
        ServiceState::Violated
    } else if must.iter().any(|gate| gate.state == ServiceState::Unknown) {
        ServiceState::Unknown
    } else {
        ServiceState::Success
    }
}

/// `wh check --fixtures`: run the selected rules' fixtures instead of the
/// tree.
pub(crate) fn fixtures_response(
    request_id: String,
    layout: &ProjectLayout,
    rulebook: &Rulebook,
    rules: &[SelectedRule],
    jobs: usize,
    today: Date,
) -> ServiceResponse {
    let started = Instant::now();
    let finder = line_finder(layout.project_root());
    let gates = run(
        layout,
        &finder,
        &rules.iter().collect::<Vec<_>>(),
        jobs,
        today,
    );
    let seconds = started.elapsed().as_secs_f64();
    let state = state(&gates, true);
    let proven = gates.iter().filter(|gate| gate.proof.is_proven()).count();
    let mut summary = format!(
        "Fixtures: {proven} of {} rule(s) proven in {seconds:.1}s.",
        gates.len()
    );
    for gate in gates.iter().filter(|gate| !gate.proof.is_proven()) {
        summary.push_str(&format!(
            "\n{} ({}) is {}: {}",
            gate.id,
            gate.strength.label(),
            gate.proof.label(),
            gate.summary
        ));
    }
    let mut response = ServiceResponse::new(request_id, "check", state, summary);
    response.permitted_actions = gates
        .iter()
        .zip(rules)
        .filter(|(gate, _)| !gate.proof.is_proven())
        .map(|(gate, selected)| {
            if selected.rule.enforcer.is_rubric() {
                return format!(
                    "nothing to run for {}: a host judges a rubric, and its criteria carry its examples (wh explain {})",
                    gate.id, gate.id
                );
            }
            format!(
                "give {} a flag and a pass example that hold ({} --preview), then {}",
                gate.id,
                proof::prove_command(&gate.id, &selected.rule),
                gate.fixtures.command
            )
        })
        .collect();
    if response.permitted_actions.is_empty() {
        response.permitted_actions = vec!["handoff the verified result".into()];
    }
    response.data = json!({
        "fixtures_only": true,
        "gates": gates,
        "fixture_seconds": seconds,
        "rulebook": {"path": RULEBOOK_PATH, "revision": rulebook.revision},
    });
    response
}

/// The rules whose fixtures a check against `base` runs: those whose digest
/// differs from the base's rulebook (or that it lacks), and those whose
/// fixture directory or script changed.
pub(crate) fn changed_since<'a>(
    project: &Path,
    base: &str,
    rules: &'a [SelectedRule],
    changed_paths: &[String],
) -> Vec<&'a SelectedRule> {
    let before = base_rulebook(project, base);
    rules
        .iter()
        .filter(|selected| {
            let edited = before.as_ref().map_or(true, |book| {
                !book
                    .rules
                    .iter()
                    .any(|entry| entry.id == selected.id && entry.digest == selected.digest)
            });
            let touched = selected.rule.examples.iter().any(|example| {
                example.fixture.as_deref().is_some_and(|fixture| {
                    let prefix = format!("{}/", fixture.trim_end_matches('/'));
                    changed_paths.iter().any(|path| path.starts_with(&prefix))
                })
            }) || selected
                .rule
                .enforcer
                .command()
                .and_then(|command| crate::gates::parse_command(command).ok())
                .is_some_and(|sequences| {
                    crate::probe::required_files(&sequences)
                        .iter()
                        .any(|file| changed_paths.contains(file))
                });
            edited || touched
        })
        .collect()
}

fn base_rulebook(project: &Path, base: &str) -> Option<Rulebook> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(project)
        .args(["show", &format!("{base}:{RULEBOOK_PATH}")])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    crate::rulebook::parse(
        &String::from_utf8_lossy(&output.stdout),
        Revision::Commit(base.to_string()),
    )
    .ok()
}

/// Fold a CI check's fixture gates into its response: the state, a line of
/// summary with their seconds, and `data.fixtures`.
pub(crate) fn fold(response: &mut ServiceResponse, gates: Vec<FixtureGate>, seconds: f64) {
    if gates.is_empty() {
        response.data["fixtures"] = json!({"gates": [], "seconds": seconds});
        return;
    }
    let fixture_state = state(&gates, false);
    let before = response.state;
    response.state = match (response.state, fixture_state) {
        (_, ServiceState::Success) => response.state,
        (ServiceState::Violated, _) | (_, ServiceState::Violated) => ServiceState::Violated,
        (ServiceState::Success, ServiceState::Unknown) => ServiceState::Unknown,
        (state, _) => state,
    };
    if before == ServiceState::Success && response.state != before {
        // The code holds, but a rule it was checked against is not proven:
        // the first line says what decides the state.
        let rest = response
            .summary
            .split_once('\n')
            .map_or("", |(_, rest)| rest)
            .to_string();
        response.summary = format!(
            "The code holds every applicable must rule, but a must rule this change touched is not proven by its fixtures ({}).\n{rest}",
            response.state.label()
        );
    }
    let proven = gates.iter().filter(|gate| gate.proof.is_proven()).count();
    response.summary.push_str(&format!(
        "\nFixtures of the {} rule(s) this change touched: {proven} proven ({seconds:.1}s).",
        gates.len()
    ));
    for gate in gates.iter().filter(|gate| !gate.proof.is_proven()) {
        let effect = match (gate.strength.blocks(), gate.state, gate.proof) {
            (true, _, ProofState::NoEvidence) if gate.owes_proof => "fails the check",
            (true, _, ProofState::NoEvidence) => {
                "is not proven (reported; it does not change the check)"
            }
            (true, ServiceState::Violated, _) => "fails the check",
            (true, _, _) => "is not green",
            _ => "is reported and does not block",
        };
        response.summary.push_str(&format!(
            "\n{} ({}) is {} and {effect}: {}",
            gate.id,
            gate.strength.label(),
            gate.proof.label(),
            gate.summary
        ));
        response.permitted_actions.push(format!(
            "repair {}'s examples or its enforcer, then {}",
            gate.id, gate.fixtures.command
        ));
    }
    response.data["fixtures"] = json!({"gates": gates, "seconds": seconds});
}

/// The start of the line that names the must rules lacking proof.
const UNPROVEN: &str = "Unproven: ";

/// That line of a check's summary, when it has one.
pub(crate) fn unproven_line(response: &ServiceResponse) -> Option<&str> {
    response
        .summary
        .lines()
        .find(|line| line.starts_with(UNPROVEN))
}

/// Whether `--rule` and `--exclude-rule` leave the rule in the check.
pub(super) fn asked_about(request: &CheckRequest, id: &str) -> bool {
    let named = |ids: &[String]| ids.iter().any(|named| named == id);
    (request.rules.is_empty() || named(&request.rules)) && !named(&request.exclude_rules)
}

/// Name the must rules that lack proof (`data.unproven_must` and one line),
/// among those `--rule` and `--exclude-rule` leave and whether or not this
/// check ran them. In CI and with `--fixtures`, one that no allowance covers
/// today fails the check. A scan reports the rules below must, so it names
/// none.
pub(crate) fn attach_unproven(
    response: &mut ServiceResponse,
    rulebook: &Rulebook,
    request: &CheckRequest,
    today: Date,
) {
    if request.gate_mode == GateMode::Scan {
        return;
    }
    let mut unproven = rulebook
        .rules
        .iter()
        .filter(|entry| entry.rule.lacks_proof())
        .filter(|entry| request.names(entry.id.as_str()))
        .map(|entry| {
            let id = entry.id.as_str();
            (id, &entry.rule, proof::prove_command(id, &entry.rule))
        })
        .collect::<Vec<_>>();
    unproven.sort_by_key(|(id, _, _)| *id);
    let Some((_, _, first)) = unproven.first() else {
        return;
    };
    let named = unproven
        .iter()
        .map(|(id, rule, _)| match &rule.proof_allowance {
            None => (*id).to_string(),
            Some(allowance) if allowance.expired(today) => {
                format!("{id}, whose allowance ended {}", allowance.until)
            }
            Some(allowance) => format!("{id} until {}", allowance.until),
        })
        .collect::<Vec<_>>()
        .join(", ");
    // Some hold examples that only a reader can use.
    let run = if unproven
        .iter()
        .any(|(_, rule, _)| !rule.examples.iter().all(|example| rule.can_run(example)))
    {
        " an enforcer can run"
    } else {
        ""
    };
    let line = format!(
        "{UNPROVEN}{} with no flag and pass example{run} ({named}). Prove one: {first}",
        if unproven.len() == 1 {
            "1 must rule blocks".to_string()
        } else {
            format!("{} must rules block", unproven.len())
        }
    );
    response.data["unproven_must"] = json!(unproven
        .iter()
        .map(|(id, rule, prove)| json!({
            "id": id,
            "allowance": rule.proof_allowance,
            "expired": rule
                .proof_allowance
                .as_ref()
                .is_some_and(|allowance| allowance.expired(today)),
            "prove": prove,
        }))
        .collect::<Vec<_>>());
    let owing = unproven
        .iter()
        .filter(|(_, rule, _)| rule.owes_proof(today))
        .collect::<Vec<_>>();
    if owing.is_empty() || !(request.ci || request.fixtures) {
        response.summary.push_str(&format!("\n{line}"));
        return;
    }
    if response.state != ServiceState::Violated {
        // The first line says what decides the state; a line that said the
        // check holds no longer does.
        let rest = if response.state == ServiceState::Success {
            response.permitted_actions.clear();
            response
                .summary
                .split_once('\n')
                .map_or("", |(_, rest)| rest)
        } else {
            response.summary.as_str()
        };
        response.summary = format!(
            "{} must rule(s) block with neither proof nor a live allowance, which fails the check ({}).{}{rest}",
            owing.len(),
            ServiceState::Violated.label(),
            if rest.is_empty() { "" } else { "\n" }
        );
        response.state = ServiceState::Violated;
    }
    response.summary.push_str(&format!("\n{line}"));
    for (id, rule, prove) in owing {
        let (why, or) = match &rule.proof_allowance {
            Some(allowance) => (format!("its allowance ended {}", allowance.until), ""),
            None => (
                "it has no allowance".to_string(),
                " Or let every such rule block unproven until a date: wh change --unproven-until <YYYY-MM-DD> --unproven-reason '<why>'",
            ),
        };
        response.summary.push_str(&format!(
            "\n{id} fails the check: it lacks {}, and {why}. Prove it: {prove}.{or}",
            rule.missing_proof()
        ));
        response.permitted_actions.push(prove.clone());
    }
}

/// What a dry run says about fixtures: the rules whose fixtures would run.
pub(crate) fn dry_run_ids(rules: &[&SelectedRule]) -> Value {
    json!(rules
        .iter()
        .map(|selected| json!({
            "id": selected.id.as_str(),
            "command": proof::rerun_command(selected.id.as_str()),
            "runs_a_command": proof::runs_a_command(&selected.rule),
        }))
        .collect::<Vec<_>>())
}
