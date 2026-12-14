//! A rule's fixtures as part of `wh check`: on request (`--fixtures`), and in
//! CI for every rule a change touched (its digest differs from the base's
//! rulebook, or a fixture directory it runs changed).

use std::path::Path;
use std::time::Instant;

use serde::Serialize;
use serde_json::{json, Value};

use crate::domain::Strength;
use crate::layout::ProjectLayout;
use crate::proof::{self, FixtureReport, ProofState};
use crate::rulebook::{Revision, Rulebook, RULEBOOK_PATH};
use crate::service::{ServiceResponse, ServiceState};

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
}

/// The fixtures of `rules`, run now with at most `jobs` concurrent work items.
pub(crate) fn run(
    layout: &ProjectLayout,
    rulebook_line: &dyn Fn(&str) -> usize,
    rules: &[&SelectedRule],
    jobs: usize,
) -> Vec<FixtureGate> {
    let specs = rules
        .iter()
        .map(|selected| (&selected.id, &selected.rule, selected.digest.as_str()))
        .collect::<Vec<_>>();
    proof::run_many(layout, &specs, jobs)
        .into_iter()
        .zip(rules.iter())
        .map(|(report, selected)| gate(selected, report, rulebook_line))
        .collect()
}

fn gate(
    selected: &SelectedRule,
    report: FixtureReport,
    rulebook_line: &dyn Fn(&str) -> usize,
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
/// blocks. With `require_evidence` false (CI, which runs the fixtures of
/// the rules a change touched), a rule with no runnable example is reported
/// as unproven without changing the state.
pub(crate) fn state(gates: &[FixtureGate], require_evidence: bool) -> ServiceState {
    let must = gates
        .iter()
        .filter(|gate| gate.strength.blocks())
        .filter(|gate| require_evidence || gate.proof != ProofState::NoEvidence)
        .collect::<Vec<_>>();
    if must.iter().any(|gate| gate.state == ServiceState::Violated) {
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
) -> ServiceResponse {
    let started = Instant::now();
    let finder = line_finder(layout.project_root());
    let gates = run(layout, &finder, &rules.iter().collect::<Vec<_>>(), jobs);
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
        .filter(|gate| !gate.proof.is_proven())
        .map(|gate| {
            format!(
                "give {} a flag and a pass example that hold (wh change --kind rule --record-id {} --definition ... --preview), then {}",
                gate.id, gate.id, gate.fixtures.command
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
