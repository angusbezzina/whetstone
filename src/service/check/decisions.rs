//! The rules owed a decision, as `wh check` names them. They never change
//! its verdict.

use serde_json::json;

use crate::date::Date;
use crate::projection::decisions::{self, DecisionReason};
use crate::rulebook::Rulebook;
use crate::service::{CheckRequest, GateMode, ServiceResponse};

/// The start of the line that names how many decisions are owed.
const OWED: &str = "Decision owed: ";

/// That line of a check's summary, when it has one.
pub(crate) fn owed_line(response: &ServiceResponse) -> Option<&str> {
    response.summary.lines().find(|line| line.starts_with(OWED))
}

/// Name the rules owed a decision, by a review date that is past or an
/// expired exclusion (`data.decisions_owed` and the summary's last line),
/// among those `--rule` and `--exclude-rule` leave.
pub(crate) fn attach(
    response: &mut ServiceResponse,
    rulebook: &Rulebook,
    request: &CheckRequest,
    today: Date,
) {
    if request.gate_mode == GateMode::Scan {
        return;
    }
    let mut owed = decisions::owed(rulebook, today);
    owed.retain(|decision| super::proofs::asked_about(request, &decision.id));
    if owed.is_empty() {
        return;
    }
    let past = owed
        .iter()
        .filter(|decision| decision.reasons.contains(&DecisionReason::ReviewDate))
        .count();
    let why = [
        match past {
            0 => None,
            1 => Some("1 rule is past its review date".to_string()),
            count => Some(format!("{count} rules are past their review date")),
        },
        match owed.len() - past {
            0 => None,
            1 => Some("1 rule has an expired exclusion".to_string()),
            count => Some(format!("{count} rules have an expired exclusion")),
        },
    ];
    response.summary.push_str(&format!(
        "\n{OWED}{}. Run: wh explain decisions",
        why.into_iter().flatten().collect::<Vec<_>>().join(" and ")
    ));
    response.data["decisions_owed"] = json!(owed);
}
