//! The exclusions past their date: what a check names and never acts on.

use serde_json::json;

use crate::date::Date;
use crate::projection::decisions;
use crate::rulebook::Rulebook;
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
        rulebook
            .rules
            .iter()
            .find(|entry| entry.id == first.rule)
            .map(|entry| {
                decisions::drop_exclusions(first.rule.as_str(), &entry.rule, &[&first.glob])
            })
            .unwrap_or_default(),
    ));
    response.data["expired_exclusions"] = json!(expired);
}
