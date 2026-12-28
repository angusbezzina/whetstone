//! The rules owed a decision, as `wh check` names them. They never change
//! its verdict.

use serde_json::json;

use crate::date::Date;
use crate::projection::decisions;
use crate::rulebook::Rulebook;
use crate::service::{CheckRequest, GateMode, ServiceResponse};

/// The start of the line that names how many decisions are owed.
const OWED: &str = "Decision owed: ";

/// That line of a check's summary, when it has one.
pub(crate) fn owed_line(response: &ServiceResponse) -> Option<&str> {
    response.summary.lines().find(|line| line.starts_with(OWED))
}

/// Name the rules past their review date (`data.decisions_owed` and the
/// summary's last line), among those `--rule` and `--exclude-rule` leave.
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
    response.summary.push_str(&format!(
        "\n{OWED}{} review date. Run: wh explain decisions",
        if owed.len() == 1 {
            "1 rule is past its".to_string()
        } else {
            format!("{} rules are past their", owed.len())
        }
    ));
    response.data["decisions_owed"] = json!(owed);
}
