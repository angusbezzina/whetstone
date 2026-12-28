//! `wh change --ratchet`: lower each tolerate rule's count to the breaks its
//! enforcer finds over the tree. A count is never raised, and a rule that
//! reaches zero is written as must.

use serde::Serialize;
use serde_json::{json, Value};

use crate::date::Date;
use crate::domain::{AgentReach, ProofAllowance, Rule, RuleMode, Strength};
use crate::layout::ProjectLayout;
use crate::proof::ProofState;
use crate::rulebook::{self, RuleEntry, Rulebook, RULEBOOK_PATH};

use super::change::{
    ask, draft, field_changes, invalid_change, nothing_asked, rulebook_unreadable, set_data,
    Probing,
};
use super::{ChangeRequest, CheckRequest, ServiceResponse, ServiceState};

/// Why a rule that reached zero without proof may block for a while.
const REACHED_ZERO: &str = "reached zero breaks; add a flag and a pass example";

/// A tolerate rule at zero breaks, as it is written: must, and when it lacks
/// proof, with the allowance it holds or else one of the rulebook's review
/// period from `today`.
pub(super) fn at_zero(rule: Rule, rulebook: &Rulebook, today: Date) -> Rule {
    let mut rule = Rule {
        strength: Strength::Must,
        tolerated: None,
        review_by: None,
        review_note: None,
        ..rule
    };
    if rule.lacks_proof() && rule.proof_allowance.is_none() {
        rule.proof_allowance = Some(ProofAllowance {
            until: today.plus_days(rulebook.review_period()),
            reason: REACHED_ZERO.into(),
        });
    }
    rule
}

/// What a ratchet did with one tolerate rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    /// Fewer breaks than it holds: its count falls to them.
    Lowered,
    /// No break left: it is written as must.
    WrittenAsMust,
    /// As many breaks as it holds.
    Held,
    /// More breaks than it holds: untouched, and the check fails it.
    Above,
    /// Its enforcer gave no count of the tree.
    NotMeasured,
    /// Fewer breaks, but the rule cannot be written as it stands.
    NotLowered,
}

/// One tolerate rule as `data.ratchet` lists it.
#[derive(Debug, Serialize)]
struct Measured {
    id: String,
    tolerated: u32,
    measured: Option<u32>,
    outcome: Outcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    proof_allowance: Option<ProofAllowance>,
}

impl Measured {
    fn falls(&self) -> bool {
        matches!(self.outcome, Outcome::Lowered | Outcome::WrittenAsMust)
    }

    fn line(&self) -> String {
        let (id, tolerated) = (&self.id, self.tolerated);
        let why = self.why.as_deref().unwrap_or_default();
        let Some(measured) = self.measured else {
            return format!("{id} holds {tolerated} and was not measured: {why}");
        };
        let counts = format!(
            "{id} holds {tolerated} and {measured} {} found",
            if measured == 1 { "was" } else { "were" }
        );
        match self.outcome {
            Outcome::Lowered => format!("{counts}: lowered to {measured}."),
            Outcome::WrittenAsMust => match &self.proof_allowance {
                Some(allowance) => format!(
                    "{counts}: written as must, which may block unproven until {}.",
                    allowance.until
                ),
                None => format!("{counts}: written as must."),
            },
            Outcome::Held => format!("{counts}: untouched."),
            Outcome::Above => {
                format!("{counts}: untouched, since a count never rises. Fix the new breaks: wh check --rule {id}")
            }
            Outcome::NotMeasured | Outcome::NotLowered => format!("{counts}: untouched. {why}"),
        }
    }
}

/// The enforcers' counts over the whole tree, as a check of these rules
/// gives them: the count, or why there is none.
fn measure(
    layout: &ProjectLayout,
    rules: &[&RuleEntry],
) -> impl Fn(&RuleEntry) -> Result<u32, String> {
    let counted = rules
        .iter()
        .filter(|entry| entry.rule.mode == RuleMode::Tree)
        .map(|entry| entry.id.as_str().to_string())
        .collect::<Vec<_>>();
    let check = (!counted.is_empty()).then(|| {
        super::check::check(CheckRequest {
            project_dir: layout.project_root().to_path_buf(),
            rules: counted,
            ..CheckRequest::default()
        })
    });
    move |entry| {
        if entry.rule.mode == RuleMode::Change {
            return Err("a change-mode rule runs only against a base, so no check counts the whole tree for it.".into());
        }
        let Some(check) = &check else {
            return Err("no check ran.".into());
        };
        let id = entry.id.as_str();
        let named = |list: &Value| {
            list.as_array()
                .into_iter()
                .flatten()
                .find(|item| item["id"] == id)
                .cloned()
        };
        let Some(gate) = named(&check.data["gates"]) else {
            return Err(check.summary.lines().next().unwrap_or_default().to_string());
        };
        let count = gate["count"]
            .as_u64()
            .and_then(|count| u32::try_from(count).ok());
        let exit_code = gate["exit_code"]
            .as_i64()
            .and_then(|code| i32::try_from(code).ok());
        match (
            count,
            crate::gates::not_a_count(&entry.rule.enforcer, exit_code),
        ) {
            (Some(_), Some(why)) => Err(why),
            // Below the held count, only what the check calls slack is a
            // count of breaks.
            (Some(count), None)
                if entry.rule.tolerated.is_some_and(|held| count >= held)
                    || named(&check.data["tolerate_slack"]).is_some() =>
            {
                Ok(count)
            }
            _ => Err(gate["summary"].as_str().unwrap_or_default().to_string()),
        }
    }
}

/// Why the lowered rule cannot be written: an example its enforcer does not
/// hold, or a reach its proof does not allow.
fn blocked(layout: &ProjectLayout, entry: &RuleEntry) -> Option<String> {
    let report = crate::proof::run(layout, &entry.id, &entry.rule, entry.digest.as_str());
    let id = entry.id.as_str();
    match report.state {
        ProofState::Failing | ProofState::Unknown => Some(format!(
            "Its examples do not hold, so its enforcer is not trusted to count: {} Correct them, then wh change --ratchet --record-id {id}",
            report.summary
        )),
        state
            if state != ProofState::Proven
                && entry.rule.when_flagged.agents_may == Some(AgentReach::Merge) =>
        {
            Some(format!(
                "Only a rule its examples prove can take agents_may merge. Prove it: {}",
                crate::proof::prove_command(id, &entry.rule)
            ))
        }
        _ => None,
    }
}

/// `wh change --ratchet`: measure the tolerate rules (or the one named) and
/// draft the count of each that holds more than was found.
pub(super) fn ratchet(
    layout: &ProjectLayout,
    request_id: String,
    request: &ChangeRequest,
    today: Date,
) -> ServiceResponse {
    let alone = nothing_asked(&ChangeRequest {
        record_id: None,
        ..request.clone()
    }) && request.rationale.is_none();
    if !alone {
        return ask(
            request_id,
            "--ratchet takes only --record-id <rule> and --preview; make any other edit in its own request.",
        );
    }
    let root = layout.project_root();
    let before = match rulebook::load(root) {
        Ok(book) => book,
        Err(error) => return rulebook_unreadable(request_id, &error),
    };
    let named = request.record_id.as_deref().map(str::trim);
    if let Some(id) = named {
        match before.rules.iter().find(|entry| entry.id.as_str() == id) {
            None => {
                return ask(
                    request_id,
                    format!("{id} is not a rule in {RULEBOOK_PATH}."),
                )
            }
            Some(entry) if entry.rule.strength != Strength::Tolerate => {
                return ask(
                    request_id,
                    format!(
                    "{id} is a {} rule, which holds no count; --ratchet lowers a tolerate rule's.",
                    entry.rule.strength.label()
                ),
                )
            }
            Some(_) => {}
        }
    }
    let mut rules = before
        .rules
        .iter()
        .filter(|entry| entry.rule.strength == Strength::Tolerate)
        .filter(|entry| named.map_or(true, |id| entry.id.as_str() == id))
        .collect::<Vec<_>>();
    rules.sort_by(|left, right| left.id.cmp(&right.id));

    let count = measure(layout, &rules);
    let mut after = before.clone();
    let mut listed = Vec::new();
    for entry in &rules {
        let tolerated = entry.rule.tolerated.unwrap_or_default();
        let mut item = Measured {
            id: entry.id.as_str().to_string(),
            tolerated,
            measured: None,
            outcome: Outcome::NotMeasured,
            why: None,
            proof_allowance: None,
        };
        let measured = match count(entry) {
            Ok(measured) => measured,
            Err(why) => {
                item.why = Some(why);
                listed.push(item);
                continue;
            }
        };
        item.measured = Some(measured);
        // A hand edit can leave a rule at zero; it is written as must too.
        if measured > tolerated || (measured == tolerated && measured > 0) {
            item.outcome = if measured > tolerated {
                Outcome::Above
            } else {
                Outcome::Held
            };
            listed.push(item);
            continue;
        }
        let rule = if measured == 0 {
            at_zero(entry.rule.clone(), &before, today)
        } else {
            Rule {
                tolerated: Some(measured),
                ..entry.rule.clone()
            }
        };
        let rewritten = match RuleEntry::new(entry.id.clone(), rule) {
            Ok(rewritten) => rewritten,
            Err(error) => return invalid_change(request_id, &error),
        };
        if let Some(why) = blocked(layout, &rewritten) {
            item.outcome = Outcome::NotLowered;
            item.why = Some(why);
            listed.push(item);
            continue;
        }
        item.outcome = if measured == 0 {
            Outcome::WrittenAsMust
        } else {
            Outcome::Lowered
        };
        item.proof_allowance = rewritten.rule.proof_allowance.clone();
        if let Some(held) = after.rules.iter_mut().find(|held| held.id == entry.id) {
            *held = rewritten;
        }
        listed.push(item);
    }

    let falling = listed.iter().filter(|item| item.falls()).count();
    let lines = listed
        .iter()
        .map(|item| format!("\n{}", item.line()))
        .collect::<String>();
    let data = json!({
        "ratchet": listed,
        "changes": field_changes(Some(&before), &after),
        "path": RULEBOOK_PATH,
        "preview_only": request.preview,
        "written": !request.preview && falling > 0,
    });
    if falling == 0 {
        let unmeasured = listed
            .iter()
            .any(|item| item.outcome == Outcome::NotMeasured);
        let summary = if listed.is_empty() {
            "The rulebook holds no tolerate rule, so there is no count to lower; nothing was written."
        } else {
            "No count was lowered; nothing was written."
        };
        let mut response = ServiceResponse::new(
            request_id,
            "change",
            if unmeasured {
                ServiceState::Unknown
            } else {
                ServiceState::Success
            },
            format!("{summary}{lines}"),
        );
        response.data = data;
        return response;
    }
    let (_, mut response, _) = match draft(
        root,
        request_id,
        request.preview,
        &after,
        Probing::default(),
        format!("Review the {falling} lowered count(s) before they are written to {RULEBOOK_PATH}."),
        format!("{falling} tolerated count(s) lowered to what was found. {RULEBOOK_PATH} holds them as a draft until you accept it, which commits the file."),
    ) {
        Ok(drafted) => drafted,
        Err(response) => return *response,
    };
    response.summary.push_str(&lines);
    set_data(&mut response, data);
    response
}
