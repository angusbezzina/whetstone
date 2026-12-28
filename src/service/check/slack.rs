//! The tolerate rules whose tree holds fewer breaks than their count: facts
//! reported beside a check's result, which they never change.

use serde_json::json;

use crate::domain::RuleMode;
use crate::gates::GateOutcome;
use crate::service::ServiceResponse;

use super::SelectedRule;

/// The start of the line that names them.
const RATCHET: &str = "Ratchet: ";

/// That line of a check's summary, when it has one.
pub(crate) fn slack_line(response: &ServiceResponse) -> Option<&str> {
    response
        .summary
        .lines()
        .find(|line| line.starts_with(RATCHET))
}

/// Name the tolerate rules this check counted below the count they hold
/// (`data.tolerate_slack` and one line). A count the command only stood in
/// for says nothing, and a change-mode rule's is not of the whole tree.
pub(super) fn attach(
    response: &mut ServiceResponse,
    rules: &[SelectedRule],
    outcomes: &[GateOutcome],
) {
    let slack = outcomes
        .iter()
        .filter(|outcome| !outcome.uncounted)
        .filter(|outcome| {
            rules.iter().any(|selected| {
                selected.id.as_str() == outcome.id && selected.rule.mode == RuleMode::Tree
            })
        })
        .filter_map(|outcome| {
            let (tolerated, measured) = (outcome.tolerated?, outcome.count?);
            (measured < tolerated as usize).then_some((outcome.id.as_str(), tolerated, measured))
        })
        .collect::<Vec<_>>();
    if slack.is_empty() {
        return;
    }
    let named = slack
        .iter()
        .map(|(id, tolerated, measured)| {
            format!(
                "{id} holds {tolerated} and {measured} {} found",
                if *measured == 1 { "was" } else { "were" }
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    response.summary.push_str(&format!(
        "\n{RATCHET}{named}. Lower {}: wh change --ratchet",
        if slack.len() == 1 { "it" } else { "them" }
    ));
    response.data["tolerate_slack"] = json!(slack
        .iter()
        .map(|(id, tolerated, measured)| {
            json!({"id": id, "tolerated": tolerated, "measured": measured})
        })
        .collect::<Vec<_>>());
}
