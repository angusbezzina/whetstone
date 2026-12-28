//! The exclusions past their date: what a check names and never acts on.

use serde_json::json;

use crate::date::Date;
use crate::domain::RecordId;
use crate::rulebook::Rulebook;
use crate::service::command_line::quote;
use crate::service::{CheckRequest, GateMode, ServiceResponse};

/// The start of the line that names the expired exclusions.
const EXPIRED: &str = "Expired: ";

/// That line of a check's summary, when it has one.
pub(crate) fn expired_line(response: &ServiceResponse) -> Option<&str> {
    response
        .summary
        .lines()
        .find(|line| line.starts_with(EXPIRED))
}

/// Name the exclusions past their date (`data.expired_exclusions` and one
/// line), among the rules `--rule` and `--exclude-rule` leave and whether or
/// not this check ran them. They still exclude, so the state never changes.
/// A scan's summary is about its findings, so it names none.
pub(crate) fn attach_expired(
    response: &mut ServiceResponse,
    rulebook: &Rulebook,
    request: &CheckRequest,
    today: Date,
) {
    if request.gate_mode == GateMode::Scan {
        return;
    }
    let expired = rulebook
        .expired_exclusions(today)
        .into_iter()
        .filter(|entry| request.names(entry.rule.as_str()))
        .collect::<Vec<_>>();
    let Some(first) = expired.first() else {
        return;
    };
    let named = expired
        .iter()
        .map(|entry| {
            format!(
                "{} for {} until {}",
                entry.rule.as_str(),
                entry.glob,
                entry.until
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    response.summary.push_str(&format!(
        "\n{EXPIRED}{} past {} date and still {} ({named}). Drop {}: {}",
        if expired.len() == 1 {
            "1 exclusion is".to_string()
        } else {
            format!("{} exclusions are", expired.len())
        },
        if expired.len() == 1 { "its" } else { "their" },
        if expired.len() == 1 {
            "excludes"
        } else {
            "exclude"
        },
        if expired.len() == 1 { "it" } else { "one" },
        drop_command(rulebook, &first.rule, &first.glob),
    ));
    response.data["expired_exclusions"] = json!(expired);
}

/// The command that takes one exclusion off a rule and keeps the others,
/// each with its reason and date.
fn drop_command(rulebook: &Rulebook, id: &RecordId, glob: &str) -> String {
    let kept = rulebook
        .rules
        .iter()
        .find(|entry| entry.id == *id)
        .map(|entry| entry.rule.exclusions())
        .unwrap_or_default()
        .into_iter()
        .filter(|held| *held != glob)
        .map(|held| format!(" --exclude {}", quote(held)))
        .collect::<String>();
    format!(
        "wh change --kind rule --record-id {}{}",
        id.as_str(),
        if kept.is_empty() {
            " --exclude none"
        } else {
            &kept
        }
    )
}
