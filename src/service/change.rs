//! `wh change`: edit the rulebook file. A change or a retirement is a draft,
//! an edit to `whetstone/rulebook.json` in the working tree; accepting it is
//! committing the file, and withdrawing it restores the last commit.

use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::date::Date;
use crate::domain::{
    Campaign, Category, Exclusion, FlagDefaults, Principle, PrincipleSource, ProofAllowance,
    Purpose, RecordId, Rule, RuleSource, Strength, WhenFlagged, RULE_SCHEMA_V2,
};
use crate::layout::ProjectLayout;
use crate::probe::ProbeReport;
use crate::proof::{FixtureReport, ProofState};
use crate::rulebook::{
    self, CampaignEntry, PrincipleEntry, RetiredEntry, Revision, RuleEntry, Rulebook,
    RulebookError, RULEBOOK_PATH,
};

use super::{
    bounded_input, bounded_request_id, project_error, unknown_response, AllowanceField,
    ChangeDefinition, ChangeKind, ChangeRequest, ServiceResponse, ServiceState,
};

/// Every change answers with the `wh change` command line that makes it
/// (`data.command`), and a preview also with the one that writes it
/// (`data.write_command`), so the page can show the terminal's way beside
/// each action.
pub(super) fn change(request: ChangeRequest) -> ServiceResponse {
    let command = super::command_line::change_command(&request);
    let write_command = request
        .preview
        .then(|| {
            super::command_line::change_command(&ChangeRequest {
                preview: false,
                ..request.clone()
            })
        })
        .flatten();
    let mut response = respond(request);
    if response.data.is_null() {
        response.data = json!({});
    }
    if let Some(data) = response.data.as_object_mut() {
        if let Some(command) = command {
            data.insert("command".into(), json!(command));
        }
        if let Some(write) = write_command {
            data.insert("write_command".into(), json!(write));
        }
    }
    response
}

fn respond(request: ChangeRequest) -> ServiceResponse {
    let layout = match ProjectLayout::resolve(&request.project_dir) {
        Ok(layout) => layout,
        Err(error) => return project_error("change", request.request_id, error),
    };
    let request_id = match bounded_request_id(
        request.request_id.clone(),
        default_request_id(&layout, &request),
    ) {
        Ok(request_id) => request_id,
        Err(summary) => return unknown_response("change", "invalid-request-id".into(), summary),
    };
    // A date the environment gives wrongly is reported whatever was asked.
    let today = match Date::today() {
        Ok(today) => today,
        Err(error) => return unknown_response("change", request_id, error),
    };
    let root = layout.project_root();
    if let Some(question) = super::rubric::misused(&request) {
        return ask(request_id, question);
    }
    if request.accept {
        return accept(root, request_id, &request, today);
    }
    if request.withdraw {
        return withdraw(root, request_id, &request);
    }
    if let Some(target) = request.retire.as_deref() {
        return retire(root, request_id, target, &request);
    }
    if let Some(strict) = request.require_served {
        return require_served(root, request_id, strict, &request);
    }
    if request.ratchet {
        return super::ratchet::ratchet(&layout, request_id, &request, today);
    }
    if let Some(target) = request.export_pack.as_deref() {
        return super::pack_export::export(&layout, request_id, target, &request);
    }
    if request.import_pack.is_some() || request.import_text.is_some() {
        return super::pack_import::import(&layout, request_id, &request);
    }
    if request.from_text.is_some()
        || !request.from_file.is_empty()
        || request.from_finding.is_some()
    {
        return super::compile::compile(&layout, request_id, &request);
    }
    if let Some(spec) = request.from_diff.as_deref() {
        return from_diff(root, request_id, spec, &request);
    }
    if let Some(name) = request.template.as_deref() {
        return template(root, request_id, name, &request, Vec::new());
    }
    if allowance_alone(&request) {
        return adopt_unproven(root, request_id, &request, today);
    }
    if nothing_asked(&request) {
        if let Some(response) = pending(&layout, request_id.clone(), today) {
            return response;
        }
    }
    edit(root, request_id, &request)
}

/// Whether the request is a proof allowance and nothing else, naming no
/// rule.
fn allowance_alone(request: &ChangeRequest) -> bool {
    request.rule.as_deref().is_some_and(|fields| {
        fields.proof_allowance.is_some()
            && super::RuleFields {
                proof_allowance: None,
                ..fields.clone()
            }
            .is_empty()
    }) && nothing_asked(&ChangeRequest {
        rule: None,
        ..request.clone()
    }) && request.rationale.is_none()
        && request.source_prose.is_none()
}

/// The allowance a request gives the rules it writes, checked against
/// `today`; clearing one is for a rule the request names.
pub(super) fn given_allowance(
    request: &ChangeRequest,
    today: Date,
) -> Result<Option<ProofAllowance>, String> {
    match request
        .rule
        .as_deref()
        .and_then(|fields| fields.proof_allowance.as_ref())
    {
        None => Ok(None),
        Some(AllowanceField::Cleared(_)) => Err(
            "--unproven-until none clears one rule's allowance: name the rule with --kind rule --record-id <id>."
                .into(),
        ),
        Some(AllowanceField::Given(allowance)) if allowance.until <= today => Err(format!(
            "--unproven-until {} is not in the future (today is {today}); give a later date.",
            allowance.until
        )),
        Some(AllowanceField::Given(allowance)) => match allowance.validate() {
            Ok(()) => Ok(Some(allowance.clone())),
            Err(error) => Err(format!("The allowance is not valid: {error}.")),
        },
    }
}

/// `wh change --unproven-until <date> --unproven-reason <why>` with no rule
/// named: that allowance on every must rule that lacks proof and has none.
fn adopt_unproven(
    root: &Path,
    request_id: String,
    request: &ChangeRequest,
    today: Date,
) -> ServiceResponse {
    let allowance = match given_allowance(request, today) {
        Ok(Some(allowance)) => allowance,
        Ok(None) => {
            return ask(
                request_id,
                "Give the allowance: --unproven-until <YYYY-MM-DD> --unproven-reason <why>.",
            )
        }
        Err(question) => return ask(request_id, question),
    };
    let before = match rulebook::load(root) {
        Ok(book) => book,
        Err(error) => return rulebook_unreadable(request_id, &error),
    };
    let mut after = before.clone();
    let mut adopted = Vec::new();
    let mut ended = Vec::new();
    for entry in &mut after.rules {
        if !entry.rule.lacks_proof() {
            continue;
        }
        if let Some(held) = &entry.rule.proof_allowance {
            if held.expired(today) {
                ended.push(entry.id.as_str().to_string());
            }
            continue;
        }
        let rule = Rule {
            proof_allowance: Some(allowance.clone()),
            ..entry.rule.clone()
        };
        if let Err(error) = rule.validate() {
            return ask(request_id, format!("The allowance is not valid: {error}."));
        }
        match RuleEntry::new(entry.id.clone(), rule) {
            Ok(rewritten) => *entry = rewritten,
            Err(error) => return invalid_change(request_id, &error),
        }
        adopted.push(entry.id.as_str().to_string());
    }
    // An allowance that ended is renewed rule by rule, never in bulk.
    let ended_note = if ended.is_empty() {
        String::new()
    } else {
        format!(
            " Left alone, because the allowance they hold has ended: {} (prove them, or renew each with --kind rule --record-id <id>).",
            ended.join(", ")
        )
    };
    let data = json!({
        "adopted": adopted,
        "allowance": allowance,
        "changes": field_changes(Some(&before), &after),
        "path": RULEBOOK_PATH,
        "preview_only": request.preview,
        "written": !request.preview && !adopted.is_empty(),
    });
    if adopted.is_empty() {
        let mut response = ServiceResponse::new(
            request_id,
            "change",
            ServiceState::Success,
            format!(
                "No must rule lacks both proof and an allowance; nothing was written.{ended_note}"
            ),
        );
        response.data = data;
        return response;
    }
    let named = format!(
        "{} must rule(s) that lack proof may block unproven until {}: {}.{ended_note}",
        adopted.len(),
        allowance.until,
        adopted.join(", ")
    );
    let (_, mut response, _) = match draft(
        root,
        request_id,
        request.preview,
        &after,
        Probing::default(),
        format!("Review the allowance before it is written to {RULEBOOK_PATH}: {named}"),
        format!("{named} {RULEBOOK_PATH} holds it as a draft until you accept it, which commits the file."),
    ) {
        Ok(drafted) => drafted,
        Err(response) => return *response,
    };
    set_data(&mut response, data);
    response
}

/// `wh change --template <name> --param k=v`: the rule a template drafts,
/// written (or previewed) through the same edit every rule goes through, so
/// its probe and its fixtures run. Template rules start as should. A
/// template's script is written beside it, and removed again when the draft
/// is only previewed or is refused.
fn template(
    root: &Path,
    request_id: String,
    name: &str,
    request: &ChangeRequest,
    extra_examples: Vec<crate::domain::RuleExample>,
) -> ServiceResponse {
    if name == "list" {
        let templates = crate::templates::list();
        let mut response = ServiceResponse::new(
            request_id,
            "change",
            ServiceState::Success,
            format!(
                "{} rule templates: {}.",
                templates.len(),
                templates
                    .iter()
                    .map(|template| template.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
        response.permitted_actions = templates
            .iter()
            .map(|template| template.command.clone())
            .collect();
        response.data = json!({"templates": templates});
        return response;
    }
    if request.definition.is_some() {
        return ask(
            request_id,
            "--template and --definition both describe the rule; give one of them.",
        );
    }
    let params = match crate::templates::parse_params(&request.params) {
        Ok(params) => params,
        Err(question) => return ask(request_id, question),
    };
    let expanded = match crate::templates::expand(name, &params, request.record_id.as_deref()) {
        Ok(expanded) => expanded,
        Err(question) => {
            let mut response = ask(request_id, question);
            response.data = json!({"templates": crate::templates::list()});
            return response;
        }
    };
    let mut written = Vec::new();
    for (path, text) in &expanded.files {
        let target = root.join(path);
        match std::fs::read_to_string(&target) {
            Ok(existing) if existing == *text => {}
            Ok(_) => {
                return ask(
                    request_id,
                    format!("{path} exists and differs from what the {name} template writes; pick another --param name, or move it."),
                )
            }
            Err(_) => {
                let created = target
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::write(&target, text));
                if let Err(error) = created {
                    return unknown_response(
                        "change",
                        request_id,
                        format!("{path} could not be written: {error}"),
                    );
                }
                written.push(target);
            }
        }
    }
    let given = request.rule.as_deref().cloned().unwrap_or_default();
    let fields = super::RuleFields {
        strength: given.strength.or(Some(crate::domain::Strength::Should)),
        enforcer: given.enforcer.clone().or(Some(expanded.enforcer.clone())),
        paths: given.paths.clone().or(Some(expanded.paths.clone())),
        exclude: given.exclude.clone().or(expanded.exclude.clone()),
        examples: given.examples.clone().or(Some(
            expanded
                .examples
                .iter()
                .cloned()
                .chain(extra_examples)
                .collect(),
        )),
        ..given
    };
    let drafted = ChangeRequest {
        kind: Some(ChangeKind::Rule),
        record_id: Some(expanded.record_id.clone()),
        content: request.content.clone().or(Some(expanded.statement.clone())),
        rationale: request
            .rationale
            .clone()
            .or(Some(expanded.rationale.clone())),
        rule: Some(Box::new(fields)),
        template: None,
        params: Vec::new(),
        ..request.clone()
    };
    let mut response = edit(root, request_id, &drafted);
    let kept = !request.preview && response.state == ServiceState::Success;
    if !kept {
        for path in &written {
            let _ = std::fs::remove_file(path);
        }
    }
    if response.data.is_null() {
        response.data = json!({});
    }
    response.data["template"] = json!({
        "name": expanded.template,
        "params": params,
        "record_id": expanded.record_id,
        "files": expanded.files.iter().map(|(path, text)| json!({"path": path, "text": text, "written": kept})).collect::<Vec<_>>(),
    });
    if kept && !expanded.files.is_empty() {
        response.permitted_actions.insert(
            0,
            format!(
                "git add {} (accepting commits the rulebook only)",
                expanded
                    .files
                    .iter()
                    .map(|(path, _)| path.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        );
    }
    response
}

/// The most hunks `--from-diff` turns into examples.
const MAX_DIFF_HUNKS: usize = 8;

/// `wh change --from-diff <commit | a..b | patch file>`: each hunk's before
/// as a flag example and its after as a pass example, with the file's path,
/// from Git alone. With an enforcer (flags, `--definition` or a template)
/// the rule is drafted and proven against them; without one, the candidate
/// comes back in the shape `--from-text` gives one that needs an enforcer.
fn from_diff(
    root: &Path,
    request_id: String,
    spec: &str,
    request: &ChangeRequest,
) -> ServiceResponse {
    let text = match diff_text(root, spec) {
        Ok(text) => text,
        Err(question) => return ask(request_id, question),
    };
    let scope = request
        .rule
        .as_deref()
        .and_then(|fields| fields.paths.clone())
        .unwrap_or_default();
    let hunks = hunks(&text)
        .into_iter()
        .filter(|hunk| {
            scope.is_empty()
                || scope.iter().any(|glob| {
                    crate::domain::entry_point_matches(glob.trim_start_matches("./"), &hunk.path)
                })
        })
        .collect::<Vec<_>>();
    if hunks.is_empty() {
        return ask(
            request_id,
            format!(
                "{spec} changes no line{}, so there is no example to take from it.",
                if scope.is_empty() {
                    String::new()
                } else {
                    format!(" under {}", scope.join(", "))
                }
            ),
        );
    }
    if let Some(criterion) = request.append_criterion {
        return append_criterion(root, request_id, spec, request, &hunks, criterion);
    }
    let left_out = hunks.len().saturating_sub(MAX_DIFF_HUNKS);
    let mut examples = Vec::new();
    for hunk in hunks.iter().take(MAX_DIFF_HUNKS) {
        if !hunk.before.trim().is_empty() {
            examples.push(crate::domain::RuleExample {
                input: hunk.before.clone(),
                expected: crate::domain::ExampleVerdict::Flag,
                reason: format!("What the reviewer corrected in {spec}."),
                path: Some(hunk.path.clone()),
                fixture: None,
                escaped: None,
            });
        }
        if !hunk.after.trim().is_empty() {
            examples.push(crate::domain::RuleExample {
                input: hunk.after.clone(),
                expected: crate::domain::ExampleVerdict::Pass,
                reason: format!("The correction in {spec}."),
                path: Some(hunk.path.clone()),
                fixture: None,
                escaped: None,
            });
        }
    }
    let note = if left_out > 0 {
        format!(" {left_out} more hunk(s) were left out (the first {MAX_DIFF_HUNKS} are taken).")
    } else {
        String::new()
    };
    let existing_rule = request.record_id.as_deref().and_then(|id| {
        rulebook::load(root)
            .ok()?
            .rules
            .into_iter()
            .find(|entry| entry.id.as_str() == id)
    });
    if request.append_examples && existing_rule.is_none() {
        let missing = request.record_id.as_deref().unwrap_or("<rule-id>");
        return ask(
            request_id,
            format!(
                "--append-examples requires an existing rule in the rulebook, and `{missing}` was not found. Create the rule first or drop --append-examples."
            ),
        );
    }
    let has_enforcer = request.definition.is_some()
        || request
            .rule
            .as_deref()
            .is_some_and(|fields| fields.enforcer.is_some());
    let mut response = if let Some(name) = request.template.as_deref() {
        let without = ChangeRequest {
            from_diff: None,
            append_examples: false,
            ..request.clone()
        };
        template(root, request_id, name, &without, examples.clone())
    } else if has_enforcer
        || request.append_examples
        || (request.kind == Some(ChangeKind::Rule) && existing_rule.is_some())
    {
        let mut fields = request.rule.as_deref().cloned().unwrap_or_default();
        let is_rubric = fields
            .enforcer
            .as_ref()
            .is_some_and(crate::domain::Enforcer::is_rubric)
            || matches!(
                request.definition.as_deref(),
                Some(ChangeDefinition::Rule { enforcer, .. }) if enforcer.is_rubric()
            )
            || existing_rule
                .as_ref()
                .is_some_and(|entry| entry.rule.enforcer.is_rubric());
        if request.append_examples {
            if is_rubric {
                return ask(
                    request_id,
                    "Cannot use --from-diff --append-examples on a soft rubric rule because rubric examples belong to a specific criterion; use --add-criterion-flag N=<input> and --add-criterion-pass N=<input>.",
                );
            }
            let mut merged = fields.add_examples.take().unwrap_or_default();
            let escaped = match escaped_in(root, spec) {
                Ok(escaped) => escaped,
                Err(question) => return ask(request_id, question),
            };
            merged.extend(
                examples
                    .iter()
                    .cloned()
                    .map(|example| crate::domain::RuleExample {
                        escaped: Some(escaped.clone()),
                        ..example
                    }),
            );
            fields.add_examples = Some(merged);
        } else if fields.examples.is_none() && !is_rubric {
            fields.examples = Some(examples.clone());
        }
        let drafted = ChangeRequest {
            kind: Some(ChangeKind::Rule),
            rule: Some(Box::new(fields)),
            from_diff: None,
            append_examples: false,
            ..request.clone()
        };
        edit(root, request_id, &drafted)
    } else {
        let id = request
            .record_id
            .clone()
            .unwrap_or_else(|| "rule.<name>".into());
        let paths = hunks
            .iter()
            .map(|hunk| hunk.path.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let mut response = ServiceResponse::new(
            request_id,
            "change",
            ServiceState::NeedsInput,
            format!(
                "{} example(s) from {spec}: the before of each hunk to flag, the after to pass. The rule still needs an enforcer.{note}",
                examples.len()
            ),
        );
        response.blocking_questions =
            vec!["Which enforcer tells the before from the after? Give it with the rule flags or a template, and repeat with --from-diff.".into()];
        response.permitted_actions = vec![
            format!("wh change --from-diff {spec} --kind rule --record-id {id} --content <what must hold> --rationale <why> --strength should --ast <query> --language <language> --preview"),
            format!("wh change --from-diff {spec} --template <name> --param ... --record-id {id} --preview (wh change --template list)"),
            "only if no mechanical enforcer fits: use the before/after hunks to seed 3-7 --criterion pass/flag examples with --rubric-scope 'the diff' --strength should --preview".to_string(),
        ];
        let (matching, follow_ups) = matching_rules(root, spec, &paths);
        if !matching.is_empty() {
            response.summary.push_str(&format!(
                " {} rule(s) already read these files: tighten one before drafting another (data.matching_rules).",
                matching.len()
            ));
        }
        let draft = matching
            .is_empty()
            .then(|| uncovered_draft(spec, &hunks, &paths, request.record_id.as_deref(), left_out));
        let mut actions = follow_ups;
        if let Some(draft) = &draft {
            response.summary.push_str(&format!(
                " No rule reads the corrected files: complete the draft of a new rule (data.draft_rule) with what only you can say, then preview it.{}",
                draft_gap(spec, draft)
            ));
            actions.push(draft["command"].as_str().unwrap_or_default().to_string());
        }
        actions.append(&mut response.permitted_actions);
        response.permitted_actions = actions;
        response.data = json!({
            "matching_rules": matching,
            "needs_enforcer": [{
                "prose": format!("What {spec} corrected."),
                "strength": "should",
                "paths": paths,
                "suggested_record_id": id,
                "examples": examples,
                "templates": crate::templates::list(),
                "next": format!("wh change --from-diff {spec} --kind rule --record-id {id} --content <what must hold> --rationale <why> --strength should --ast <query> --language <language> --preview"),
            }],
            "left_out": left_out,
            "written": false,
        });
        if let Some(draft) = draft {
            response.data["draft_rule"] = draft;
        }
        return response;
    };
    if response.data.is_null() {
        response.data = json!({});
    }
    response.data["from_diff"] =
        json!({"source": spec, "examples": examples.len(), "left_out": left_out});
    if left_out > 0 {
        response.summary.push_str(&note);
    }
    response
}

/// `--from-diff <spec> --append-criterion N`: the changed lines of each hunk
/// (no context) appended to criterion N of an existing rubric rule, the
/// removed lines as a flag anchor and the added ones as a pass anchor, each
/// with the reviewer's reason.
fn append_criterion(
    root: &Path,
    request_id: String,
    spec: &str,
    request: &ChangeRequest,
    hunks: &[Hunk],
    criterion: usize,
) -> ServiceResponse {
    use crate::domain::{ExampleVerdict, RuleExample};
    let Some(id) = request.record_id.as_deref() else {
        return ask(
            request_id,
            "--append-criterion appends to an existing rubric rule: name it with --record-id <rule id>.",
        );
    };
    let Some(reason) = request
        .rationale
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
    else {
        return ask(
            request_id,
            "--append-criterion needs the reviewer's reason: --rationale <why the before flags and the after passes>.",
        );
    };
    let existing = rulebook::load(root)
        .ok()
        .and_then(|book| book.rules.into_iter().find(|entry| entry.id.as_str() == id));
    let criteria = match existing.as_ref().map(|entry| &entry.rule.enforcer) {
        Some(crate::domain::Enforcer::Rubric { criteria, .. }) => criteria.len(),
        Some(_) => {
            return ask(
                request_id,
                format!("{id} is a hard rule, not a rubric: use --append-examples to add the diff to its examples."),
            )
        }
        None => {
            return ask(
                request_id,
                format!("--append-criterion needs an existing rubric rule, and {id} is not a rule in {RULEBOOK_PATH}."),
            )
        }
    };
    if criterion == 0 || criterion > criteria {
        return ask(
            request_id,
            format!("{id} has {}, numbered 1 to {criteria}; --append-criterion {criterion} names none of them (wh explain {id}).", crate::retire::counted(criteria, "criterion", "criteria")),
        );
    }
    let escaped = match escaped_in(root, spec) {
        Ok(escaped) => escaped,
        Err(question) => return ask(request_id, question),
    };
    let mut appended = Vec::new();
    for hunk in hunks.iter().take(MAX_DIFF_HUNKS) {
        for (lines, expected, side) in [
            (&hunk.removed, ExampleVerdict::Flag, "before"),
            (&hunk.added, ExampleVerdict::Pass, "after"),
        ] {
            if lines.trim().is_empty() {
                continue;
            }
            if lines.chars().count() > 1500 {
                return ask(
                    request_id,
                    format!("A {side} hunk of {} in {spec} is over 1500 characters, the most a rubric anchor holds; give a smaller commit or patch that holds only the corrected lines.", hunk.path),
                );
            }
            appended.push(super::CriterionExampleAppend {
                criterion,
                example: RuleExample {
                    input: lines.clone(),
                    expected,
                    reason: format!("{reason} ({side}, {spec}, {})", hunk.path),
                    path: Some(hunk.path.clone()),
                    fixture: None,
                    escaped: Some(escaped.clone()),
                },
            });
        }
    }
    if appended.is_empty() {
        return ask(
            request_id,
            format!("{spec} removes and adds no line to anchor criterion {criterion} with."),
        );
    }
    let count = appended.len();
    let mut fields = request.rule.as_deref().cloned().unwrap_or_default();
    let mut merged = fields.add_criterion_examples.take().unwrap_or_default();
    merged.extend(appended);
    fields.add_criterion_examples = Some(merged);
    let drafted = ChangeRequest {
        kind: Some(ChangeKind::Rule),
        rule: Some(Box::new(fields)),
        rationale: None,
        from_diff: None,
        append_criterion: None,
        ..request.clone()
    };
    let mut response = edit(root, request_id, &drafted);
    if response.data.is_null() {
        response.data = json!({});
    }
    response.data["from_diff"] = json!({
        "source": spec,
        "criterion": criterion,
        "examples": count,
        "left_out": hunks.len().saturating_sub(MAX_DIFF_HUNKS),
    });
    response
}

/// The rules that already read a diff's files, and the exact command that
/// tightens each: a hard rule takes the diff as examples, a rubric as a
/// criterion's anchors; and, for a correction that is a trade-off rather
/// than a pattern, the change that adds a `yields_to` to a principle those
/// rules serve.
fn matching_rules(root: &Path, spec: &str, paths: &[String]) -> (Vec<Value>, Vec<String>) {
    use super::command_line::quote;
    let Ok(book) = rulebook::load(root) else {
        return (Vec::new(), Vec::new());
    };
    let covering = super::check::rules_covering(&book, paths);
    let mut actions = Vec::new();
    let matching = covering
        .iter()
        .map(|(entry, covered)| {
            let id = entry.id.as_str();
            let rule = &entry.rule;
            let mut value = json!({
                "id": id,
                "statement": rule.statement,
                "strength": rule.strength.label(),
                "validation": if rule.enforcer.is_rubric() { "soft" } else { "hard" },
                "covers": covered,
                "principle": book.principle_for(rule).map(|principle| principle.id.as_str()),
            });
            if let crate::domain::Enforcer::Rubric { criteria, .. } = &rule.enforcer {
                value["criteria"] = json!(criteria
                    .iter()
                    .map(|criterion| criterion.question.clone())
                    .collect::<Vec<_>>());
                actions.push(format!(
                    "wh change --from-diff {spec} --append-criterion <N> --kind rule --record-id {id} --rationale <why it flags> --preview"
                ));
            } else {
                actions.push(format!(
                    "wh change --from-diff {spec} --append-examples --kind rule --record-id {id} --preview"
                ));
            }
            value
        })
        .collect::<Vec<_>>();
    // One pointer: the principle a covering rubric serves, else the first
    // covering rule's. Its current trade-offs are restated, since the
    // change replaces the list.
    let principle = covering
        .iter()
        .filter(|(entry, _)| entry.rule.enforcer.is_rubric())
        .chain(covering.iter())
        .find_map(|(entry, _)| book.principle_for(&entry.rule));
    if let Some(principle) = principle {
        let mut command = format!(
            "if the correction is a trade-off, not a pattern: wh change --kind principle --record-id {} --content {}",
            principle.id.as_str(),
            quote(&principle.principle.statement)
        );
        for yielded in &principle.principle.yields_to {
            command.push_str(&format!(
                " --yields-to {} --yields-reason {}",
                yielded.principle.as_str(),
                quote(&yielded.reason)
            ));
        }
        command.push_str(" --yields-to <principle id> --yields-reason <why> --preview");
        actions.push(command);
    }
    (matching, actions)
}

/// The command that drafts a new rule from a correction no rule reads: the
/// lines each hunk removed as flag examples and the lines it added as pass
/// examples, each at its hunk's file, `--path` set to the diff's files, and
/// `<...>` placeholders for what only the author can say (the statement, the
/// reason, the principle, the strength and the enforcer). Nothing is
/// guessed. The hunks are taken as `--append-examples` takes them: the first
/// [`MAX_DIFF_HUNKS`].
fn uncovered_draft(
    spec: &str,
    hunks: &[Hunk],
    paths: &[String],
    record_id: Option<&str>,
    left_out: usize,
) -> Value {
    use super::command_line::quote;
    let id = record_id.map_or_else(|| "rule.<name>".to_string(), quote);
    let mut command = format!(
        "wh change --kind rule --record-id {id} --content <what must hold> --rationale <why> --serves <principle id> --strength <must|should> --ast <query with @match> --language <language>"
    );
    for path in paths {
        command.push_str(&format!(" --path {}", quote(path)));
    }
    let mut flags = 0;
    let mut passes = 0;
    for (verdict, count, reason) in [
        (
            "flag",
            &mut flags,
            format!("What the reviewer corrected in {spec}."),
        ),
        ("pass", &mut passes, format!("The correction in {spec}.")),
    ] {
        for hunk in hunks.iter().take(MAX_DIFF_HUNKS) {
            let lines = if verdict == "flag" {
                &hunk.removed
            } else {
                &hunk.added
            };
            if lines.trim().is_empty() {
                continue;
            }
            command.push_str(&format!(
                " --{verdict}-example {} --{verdict}-path {} --{verdict}-reason {}",
                quote(lines.trim_end_matches('\n')),
                quote(&hunk.path),
                quote(&reason)
            ));
            *count += 1;
        }
    }
    command.push_str(" --preview");
    let missing = [("flag", flags), ("pass", passes)]
        .into_iter()
        .filter(|(_, count)| *count == 0)
        .map(|(verdict, _)| verdict)
        .collect::<Vec<_>>();
    json!({
        "source": spec,
        "command": command,
        "paths": paths,
        "flag_examples": flags,
        "pass_examples": passes,
        "missing": missing,
        "left_out": left_out,
        "placeholders": [
            "--record-id: the rule's id, when none was given",
            "--content: what must hold",
            "--rationale: why it holds",
            "--serves: the principle it serves (drop the flag when it serves none)",
            "--strength: must or should",
            "--ast and --language: the enforcer that tells the removed lines from the added ones, or the --lint/--code, --formatter, --test or --validator flag that fits",
        ],
    })
}

/// What a draft from a diff cannot hold: the side of the correction the diff
/// does not state, which the author adds.
fn draft_gap(spec: &str, draft: &Value) -> String {
    let missing = |verdict: &str| {
        draft["missing"]
            .as_array()
            .is_some_and(|missing| missing.iter().any(|value| value == verdict))
    };
    match (missing("flag"), missing("pass")) {
        (true, true) => format!(" {spec} changes only blank lines, so the draft has no example: add a --flag-example and a --pass-example."),
        (true, false) => format!(" {spec} removes no line, so the draft has no flag example: add a --flag-example of what the rule must flag."),
        (false, true) => format!(" {spec} adds no line, so the draft has no pass example: add a --pass-example of what the rule must pass."),
        (false, false) => String::new(),
    }
}

/// The unified diff a spec names: a patch file, a range, or a commit
/// against its parent. Git is only read.
fn diff_text(root: &Path, spec: &str) -> Result<String, String> {
    let file = root.join(spec);
    if !spec.starts_with('-') && file.is_file() {
        return std::fs::read_to_string(&file)
            .map_err(|error| format!("{spec} could not be read: {error}"));
    }
    if spec.starts_with('-') || spec.contains(char::is_whitespace) {
        return Err(format!("{spec} is not a commit, a range or a patch file."));
    }
    let args: Vec<&str> = if spec.contains("..") {
        vec!["diff", "-U0", "--no-color", "--no-ext-diff", spec, "--"]
    } else {
        vec![
            "show",
            "-U0",
            "--no-color",
            "--no-ext-diff",
            "--format=",
            spec,
            "--",
        ]
    };
    git(root, &args)
        .map_err(|error| format!("{spec} is not a commit, a range or a patch file here: {error}"))
}

/// What an example a correction added says it escaped in: the full id of
/// the commit `spec` names (a range's newest), or
/// [`crate::domain::ESCAPED_IN_A_PATCH`] for a patch file.
fn escaped_in(root: &Path, spec: &str) -> Result<String, String> {
    if root.join(spec).is_file() {
        return Ok(crate::domain::ESCAPED_IN_A_PATCH.into());
    }
    let newest = match spec.split_once("..") {
        Some((_, end)) => end.trim_start_matches('.'),
        None => spec,
    };
    let newest = if newest.is_empty() { "HEAD" } else { newest };
    git(
        root,
        &["rev-parse", "--verify", &format!("{newest}^{{commit}}")],
    )
    .map(|id| id.trim().to_string())
    .map_err(|error| format!("The commit {spec} names could not be read: {error}"))
}

/// One hunk: the file, the lines it took out and the lines it put in.
struct Hunk {
    path: String,
    /// The hunk's lines before, context included.
    before: String,
    /// The hunk's lines after, context included.
    after: String,
    /// Only the lines the change removed.
    removed: String,
    /// Only the lines the change added.
    added: String,
}

fn hunks(text: &str) -> Vec<Hunk> {
    let mut found: Vec<Hunk> = Vec::new();
    let mut path = String::new();
    let mut open = false;
    for line in text.lines() {
        if let Some(target) = line.strip_prefix("+++ ") {
            path = target.trim().trim_start_matches("b/").to_string();
            open = false;
        } else if line.starts_with("--- ")
            || line.starts_with("diff ")
            || line.starts_with("index ")
        {
            open = false;
        } else if line.starts_with("@@") {
            if path != "/dev/null" && !path.is_empty() {
                found.push(Hunk {
                    path: path.clone(),
                    before: String::new(),
                    after: String::new(),
                    removed: String::new(),
                    added: String::new(),
                });
                open = true;
            }
        } else if open {
            let Some(hunk) = found.last_mut() else {
                continue;
            };
            if let Some(removed) = line.strip_prefix('-') {
                hunk.before.push_str(removed);
                hunk.before.push('\n');
                hunk.removed.push_str(removed);
                hunk.removed.push('\n');
            } else if let Some(added) = line.strip_prefix('+') {
                hunk.after.push_str(added);
                hunk.after.push('\n');
                hunk.added.push_str(added);
                hunk.added.push('\n');
            } else if let Some(context) = line.strip_prefix(' ') {
                hunk.before.push_str(context);
                hunk.before.push('\n');
                hunk.after.push_str(context);
                hunk.after.push('\n');
            }
        }
    }
    found
        .into_iter()
        .filter(|hunk| hunk.before != hunk.after)
        .collect()
}

/// Whether the request names no change at all (`wh change` alone).
pub(super) fn nothing_asked(request: &ChangeRequest) -> bool {
    request.kind.is_none()
        && request.record_id.is_none()
        && request.content.is_none()
        && request.definition.is_none()
        && request.rule.is_none()
        && request.hierarchy.is_none()
        && request.serves.is_none()
        && request.from_diff.is_none()
}

/// `wh change` with nothing else, while the rulebook has drafts: the
/// pending entries, their field-level before and after, the principle links
/// they change, the commit message accepting would use, and the two
/// commands that settle them. Without drafts, `None`.
fn pending(layout: &ProjectLayout, request_id: String, today: Date) -> Option<ServiceResponse> {
    let book = rulebook::load(layout.project_root()).ok()?;
    if book.revision != Revision::Uncommitted {
        return None;
    }
    let log = super::rulebook_log(layout.project_root());
    let current = super::dash::current(layout, Some(&book), &log, today);
    let pending = current
        .get("pending")
        .filter(|pending| !pending.is_null())?;
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        ServiceState::NeedsDecision,
        format!(
            "{RULEBOOK_PATH} has drafts: {}",
            pending["summary"].as_str().unwrap_or_default()
        ),
    );
    response.blocking_questions =
        vec!["Accept these drafts (one commit of the rulebook), or withdraw them?".into()];
    response.permitted_actions = vec![
        "wh change --accept --rationale <why>".into(),
        "wh change --withdraw".into(),
    ];
    response.data = json!({"pending": pending, "path": RULEBOOK_PATH});
    Some(response)
}

/// Without `--request-id`, the id is derived from what the change says, so
/// two different changes never share one.
fn default_request_id(layout: &ProjectLayout, request: &ChangeRequest) -> String {
    // Every field the parts below do not name, so that a field added later
    // counts without being listed. A preview has the id of its write.
    let rest = format!(
        "{:?}",
        ChangeRequest {
            project_dir: Default::default(),
            request_id: None,
            actor: Default::default(),
            agent_reason: None,
            preview: false,
            kind: None,
            record_id: None,
            content: None,
            definition: None,
            rationale: None,
            accept: false,
            withdraw: false,
            retire: None,
            allow_unvalidated: false,
            from_text: None,
            from_file: Vec::new(),
            from_finding: None,
            findings: None,
            export_pack: None,
            include_paths: false,
            import_pack: None,
            import_text: None,
            only: Vec::new(),
            keep_paths: Vec::new(),
            with_files: Vec::new(),
            pack_name: None,
            pack_version: None,
            map_paths: Vec::new(),
            allow_commands: false,
            start_at: None,
            source_prose: None,
            ..request.clone()
        }
    );
    let nothing = format!("{:?}", ChangeRequest::default());
    let input = format!(
        "{:?}\0{:?}\0{:?}\0{:?}\0{:?}\0{:?}\0{:?}\0{:?}\0{:?}",
        request.kind,
        request.record_id,
        request.content,
        request.definition,
        request.rationale,
        request.accept,
        request.withdraw,
        request.retire,
        layout.project_id(),
    ) + &format!(
        "\0{}\0{:?}\0{:?}\0{:?}\0{:?}\0{:?}\0{}\0{:?}\0{:?}\0{:?}\0{:?}\0{:?}\0{:?}\0{:?}\0{:?}\0{}",
        request.allow_unvalidated,
        request.from_text,
        // One file reads as it did when the flag took one path.
        match request.from_file.as_slice() {
            [] => None,
            [one] => Some(std::path::PathBuf::from(one)),
            _ => Some(std::path::PathBuf::from(request.from_file.join("\0"))),
        },
        request.from_finding,
        request.findings,
        request.export_pack,
        request.include_paths,
        request.import_pack,
        request.import_text,
        request.only,
        request.keep_paths,
        request.with_files,
        request.pack_name,
        request.pack_version,
        request.map_paths,
        request.allow_commands,
    ) + &[
        request.start_at.map(|start| format!("\0start-at {start}")),
        request.source_prose.as_ref().map(|spec| format!("\0source-prose {spec}")),
        (rest != nothing).then(|| format!("\0{rest}")),
    ]
    .into_iter()
    .flatten()
    .collect::<String>();
    format!(
        "change-{}",
        &format!("{:x}", Sha256::digest(input.as_bytes()))[..16]
    )
}

pub(super) fn ask(request_id: String, question: impl Into<String>) -> ServiceResponse {
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        ServiceState::NeedsInput,
        "More owner input is required; the rulebook was not changed.",
    );
    response.blocking_questions = vec![question.into()];
    response.permitted_actions = vec![
        "wh change --kind <purpose|campaign|category|principle|rule> --record-id <id> --content <text> --rationale <why>"
            .into(),
    ];
    response
}

pub(super) fn rulebook_unreadable(request_id: String, error: &RulebookError) -> ServiceResponse {
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        ServiceState::Unknown,
        format!("The rulebook was not changed: {error}"),
    );
    response.permitted_actions = vec![format!("repair {RULEBOOK_PATH}, then retry")];
    response
}

/// A rule's or principle's entry as the file holds it, or the mission.
fn entry_json(book: &Rulebook, id: &str) -> Value {
    rulebook::entry(book, id).unwrap_or(Value::Null)
}

fn digest_of(book: &Rulebook, id: &str) -> Option<String> {
    book.rules
        .iter()
        .find(|entry| entry.id.as_str() == id)
        .map(|entry| entry.digest.as_str().to_string())
}

/// One rule's probe, kept with the rule it probed.
pub(super) struct Probed {
    pub(super) id: RecordId,
    pub(super) rule: Rule,
    pub(super) report: ProbeReport,
}

/// The probes as the envelope carries them.
pub(super) fn probes_json(probes: &[Probed]) -> Value {
    json!(probes
        .iter()
        .map(|probed| json!({"record_id": probed.id.as_str(), "probe": probed.report}))
        .collect::<Vec<_>>())
}

/// Probe each rule `after` adds or re-aims (a new enforcer, new paths or new
/// exclusions),
/// compared with the rulebook on disk. A probe in `known` of the same rule is
/// reused rather than run again.
pub(super) fn probe_changed(root: &Path, after: &Rulebook, known: &[Probed]) -> Vec<Probed> {
    let before = rulebook::load(root).ok();
    let Ok(layout) = ProjectLayout::resolve(root) else {
        return Vec::new();
    };
    after
        .rules
        .iter()
        .filter(|entry| {
            !before.as_ref().is_some_and(|book| {
                book.rules.iter().any(|old| {
                    old.id == entry.id
                        && old.rule.enforcer == entry.rule.enforcer
                        && old.rule.paths == entry.rule.paths
                        && old.rule.exclusions() == entry.rule.exclusions()
                })
            })
        })
        .map(|entry| {
            let report = known
                .iter()
                .find(|probed| probed.id == entry.id && probed.rule == entry.rule)
                .map_or_else(
                    || crate::probe::probe(&layout, &entry.id, &entry.rule),
                    |probed| probed.report.clone(),
                );
            Probed {
                id: entry.id.clone(),
                rule: entry.rule.clone(),
                report,
            }
        })
        .collect()
}

/// A change refused because a rule's enforcer cannot be checked here.
fn unvalidated(request_id: String, probes: &[Probed]) -> ServiceResponse {
    let refused = probes
        .iter()
        .filter(|probed| !probed.report.validatable)
        .collect::<Vec<_>>();
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        ServiceState::NeedsInput,
        format!(
            "{}; the rulebook was not changed. Fix the enforcer and try again, or pass --allow-unvalidated to write it anyway.",
            refused
                .iter()
                .map(|probed| format!("{}: {}", probed.id.as_str(), probed.report.summary))
                .collect::<Vec<_>>()
                .join("; ")
        ),
    );
    response.blocking_questions = refused
        .iter()
        .map(|probed| {
            format!(
                "{}: {}",
                probed.id.as_str(),
                probed
                    .report
                    .reason
                    .as_deref()
                    .unwrap_or(&probed.report.summary)
            )
        })
        .collect();
    response.permitted_actions = vec![
        "fix the enforcer or its paths, then repeat the change".into(),
        "repeat with --allow-unvalidated to write it without a validating probe".into(),
    ];
    response.data = json!({"written": false, "probes": probes_json(probes)});
    response
}

/// Whether two versions of a rule differ in nothing but its proof
/// allowance and its review date, which no example or enforcer reads.
fn same_but_dates(old: &Rule, new: &Rule) -> bool {
    *old == Rule {
        proof_allowance: old.proof_allowance.clone(),
        review_by: old.review_by,
        review_note: old.review_note.clone(),
        ..new.clone()
    }
}

/// The rules `after` makes must with neither proof nor an allowance that
/// holds on `today`: new ones, promoted ones and ones whose proof it takes
/// away. A must rule the rulebook already holds without proof can be edited
/// in every other way: the check names it until it is proven or allowed.
fn unproven_must<'a>(root: &Path, after: &'a Rulebook, today: Date) -> Vec<&'a RuleEntry> {
    let before = rulebook::load(root).ok();
    after
        .rules
        .iter()
        .filter(|entry| entry.rule.owes_proof(today))
        .filter(|entry| {
            !before.as_ref().is_some_and(|book| {
                book.rules
                    .iter()
                    .any(|old| old.id == entry.id && old.rule.lacks_proof())
            })
        })
        .collect()
}

/// Why a rule drafted among others is left out: it would block unproven.
pub(super) const LACKS_PROOF: &str =
    "a must rule needs a flag and a pass example its enforcer can run";

/// A request as a command line that more example flags can follow.
pub(super) struct Repeat {
    command: String,
    /// Whether the flags that follow add to examples the rule already has.
    append: bool,
}

/// A change refused because it would leave rules must without proof, with
/// what each lacks and the command that adds it: the same request again when
/// flags can say it, else the rule's own. `undone` says what did not happen.
fn blocks_unproven(
    request_id: String,
    root: &Path,
    owing: &[&RuleEntry],
    repeat: Option<&Repeat>,
    undone: &str,
) -> ServiceResponse {
    const ALLOWANCE: &str = "--unproven-until <YYYY-MM-DD> --unproven-reason <why>";
    let held = rulebook::load(root).ok();
    let mut listed = Vec::new();
    let mut allowances = Vec::new();
    for entry in owing {
        let id = entry.id.as_str();
        let exists = held
            .as_ref()
            .is_some_and(|book| book.rules.iter().any(|old| old.id == entry.id));
        let (prove, allow) = match repeat {
            Some(repeat) => (
                format!(
                    "{} {}",
                    repeat.command,
                    crate::proof::example_flags(&entry.rule, repeat.append)
                ),
                format!("{} {ALLOWANCE}", repeat.command),
            ),
            None if exists => (
                crate::proof::prove_command(id, &entry.rule),
                format!("wh change --kind rule --record-id {id} {ALLOWANCE}"),
            ),
            None => (
                format!(
                    "repeat with a flag and a pass example in {id}'s definition (\"examples\")"
                ),
                format!("repeat with {ALLOWANCE}"),
            ),
        };
        listed.push((id, &entry.rule, prove));
        allowances.push(allow);
    }
    allowances.dedup();
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        ServiceState::NeedsInput,
        format!(
            "{}; {undone}. Prove {pronoun}, or let {pronoun} block unproven until a date with {ALLOWANCE}.",
            listed
                .iter()
                .map(|(id, rule, _)| format!("{id} would block without {}", rule.missing_proof()))
                .collect::<Vec<_>>()
                .join(", "),
            pronoun = if listed.len() == 1 { "it" } else { "them" },
        ),
    );
    response.blocking_questions = listed
        .iter()
        .map(|(id, rule, prove)| {
            format!(
                "{id} is must and lacks {}. Prove it: {prove}",
                rule.missing_proof()
            )
        })
        .collect();
    response.permitted_actions = listed
        .iter()
        .map(|(_, _, prove)| prove.clone())
        .chain(allowances)
        .collect();
    response.data = json!({
        "written": false,
        "unproven_must": listed
            .iter()
            .map(|(id, rule, prove)| json!({
                "id": id,
                "allowance": rule.proof_allowance,
                "expired": rule.proof_allowance.is_some(),
                "prove": prove,
            }))
            .collect::<Vec<_>>(),
    });
    response
}

/// Run the fixtures of every rule `after` adds or changes (beyond its proof
/// allowance and review date): AST examples in memory, command
/// fixtures in a scratch directory.
pub(super) fn fixtures_changed(root: &Path, after: &Rulebook) -> Vec<FixtureReport> {
    let before = rulebook::load(root).ok();
    let Ok(layout) = ProjectLayout::resolve(root) else {
        return Vec::new();
    };
    after
        .rules
        .iter()
        .filter(|entry| {
            !before.as_ref().is_some_and(|book| {
                book.rules
                    .iter()
                    .any(|old| old.id == entry.id && same_but_dates(&old.rule, &entry.rule))
            })
        })
        .map(|entry| crate::proof::run(&layout, &entry.id, &entry.rule, entry.digest.as_str()))
        .collect()
}

/// The fixtures as the envelope carries them.
pub(super) fn fixtures_json(fixtures: &[FixtureReport]) -> Value {
    json!(fixtures)
}

/// Set a drafted response's data and keep the fixtures [`draft`] ran.
pub(super) fn set_data(response: &mut ServiceResponse, data: Value) {
    let kept = ["fixtures", "loop"].map(|key| (key, response.data.get(key).cloned()));
    response.data = data;
    for (key, value) in kept {
        if let Some(value) = value {
            response.data[key] = value;
        }
    }
}

/// What the authoring loop reads after each preview: the rule's proof, the
/// examples that do not hold and why, what the enforcer matches in the
/// repository (bounded), and the next step.
pub(super) fn loop_json(probes: &[Probed], fixtures: &[FixtureReport]) -> Value {
    json!(fixtures
        .iter()
        .map(|report| {
            let probe = probes
                .iter()
                .find(|probed| probed.id.as_str() == report.rule)
                .map(|probed| &probed.report);
            let next = match report.state {
                ProofState::Proven => "Both kinds of example hold. Check that the repository's matches are the ones intended, write it (repeat without --preview), and stop for a person to accept.",
                ProofState::JudgedByHost => "This is a soft rubric (judged by a host, never proven mechanically). Confirm no criterion can be split into a mechanical check, calibrate each flag example against recent commits with the owner, write it (repeat without --preview), and stop for a person to accept.",
                ProofState::NoEvidence => "Add a flag and a pass example (--flag-example, --pass-example), then preview again.",
                ProofState::Failing => "An example does not do what it expects: correct the enforcer (or the example), then preview again.",
                _ => "The enforcer reached no verdict on an example: make the example parse, or the command runnable here, then preview again.",
            };
            json!({
                "rule": report.rule,
                "proof": report.state,
                "failing": report
                    .examples
                    .iter()
                    .filter(|example| !example.holds)
                    .map(|example| json!({
                        "index": example.index,
                        "expected": example.expected,
                        "actual": example.actual,
                        "why": example.detail,
                    }))
                    .collect::<Vec<_>>(),
                "repository": probe.map(|probe| json!({
                    "files_in_scope": probe.files_in_scope,
                    "matched": probe.matched,
                    "samples": probe.samples,
                })),
                "next": next,
            })
        })
        .collect::<Vec<_>>())
}

/// A change refused because a rule's examples do not do what they expect,
/// or reach no verdict here.
fn unproven(request_id: String, probes: &[Probed], fixtures: &[FixtureReport]) -> ServiceResponse {
    let refused = fixtures
        .iter()
        .filter(|report| matches!(report.state, ProofState::Failing | ProofState::Unknown))
        .collect::<Vec<_>>();
    let failing = refused
        .iter()
        .any(|report| report.state == ProofState::Failing);
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        if failing {
            ServiceState::NeedsInput
        } else {
            ServiceState::Unavailable
        },
        format!(
            "{}; the rulebook was not changed. Correct the enforcer or the example and try again, or pass --allow-unvalidated with --rationale to write it anyway.",
            refused
                .iter()
                .map(|report| format!("{} is {}: {}", report.rule, report.state.label(), report.summary))
                .collect::<Vec<_>>()
                .join("; ")
        ),
    );
    response.blocking_questions = refused
        .iter()
        .flat_map(|report| {
            report
                .examples
                .iter()
                .filter(|example| !example.holds)
                .map(|example| {
                    format!(
                        "{} example {} expects {} and the enforcer said {}: {}",
                        report.rule,
                        example.index + 1,
                        crate::proof::verdict_label(example.expected),
                        example.actual.label(),
                        example.detail
                    )
                })
        })
        .collect();
    response.permitted_actions = vec![
        "correct the enforcer or the example, then repeat the change with --preview".into(),
        "repeat with --allow-unvalidated --rationale <why> to write it unproven".into(),
    ];
    response.data = json!({
        "written": false,
        "probes": probes_json(probes),
        "fixtures": fixtures_json(fixtures),
        "loop": loop_json(probes, fixtures),
    });
    response
}

/// How [`draft`] treats the probes of the rules a change adds or re-aims.
#[derive(Default)]
pub(super) struct Probing<'a> {
    /// Write a rule even when its probe says it is not validatable here.
    pub(super) allow_unvalidated: bool,
    /// Probes this change already ran, reused for the same rule.
    pub(super) known: &'a [Probed],
    /// The request, for a refusal that says how to complete it.
    pub(super) repeat: Option<Repeat>,
}

/// Validate `after` strictly and probe every rule it adds or re-aims, then
/// write it unless this is a preview. A rule whose probe says it is not
/// validatable here is not written unless the probing allows it, and one
/// that would be must without proof is not written without an allowance.
pub(super) fn draft(
    root: &Path,
    request_id: String,
    preview: bool,
    after: &Rulebook,
    probing: Probing<'_>,
    preview_summary: String,
    written_summary: String,
) -> Result<(Rulebook, ServiceResponse, Vec<Probed>), Box<ServiceResponse>> {
    let checked = rulebook::render(after)
        .and_then(|text| rulebook::parse(&text, Revision::Uncommitted))
        .map_err(|error| Box::new(invalid_change(request_id.clone(), &error)))?;
    if let Some((rule, held)) = duplicate_made(root, &checked) {
        return Err(Box::new(duplicate(request_id, &checked, &rule, &held)));
    }
    let probes = probe_changed(root, &checked, probing.known);
    if !probing.allow_unvalidated && probes.iter().any(|probed| !probed.report.validatable) {
        return Err(Box::new(unvalidated(request_id, &probes)));
    }
    let fixtures = fixtures_changed(root, &checked);
    if !probing.allow_unvalidated
        && fixtures
            .iter()
            .any(|report| matches!(report.state, ProofState::Failing | ProofState::Unknown))
    {
        return Err(Box::new(unproven(request_id, &probes, &fixtures)));
    }
    let today = Date::today()
        .map_err(|error| Box::new(unknown_response("change", request_id.clone(), error)))?;
    let owing = unproven_must(root, &checked, today);
    if !owing.is_empty() {
        let mut response = blocks_unproven(
            request_id,
            root,
            &owing,
            probing.repeat.as_ref(),
            "the rulebook was not changed",
        );
        response.data["probes"] = probes_json(&probes);
        response.data["fixtures"] = fixtures_json(&fixtures);
        response.data["loop"] = loop_json(&probes, &fixtures);
        return Err(Box::new(response));
    }
    // Agents may merge lets a host merge a fix with no person, so the rule
    // must be proven by its examples; nothing waives it.
    let merge_unproven = checked
        .rules
        .iter()
        .filter(|entry| {
            entry.rule.when_flagged.agents_may == Some(crate::domain::AgentReach::Merge)
        })
        .filter_map(|entry| {
            let report = fixtures
                .iter()
                .find(|report| report.rule == entry.id.as_str())?;
            (report.state != ProofState::Proven).then(|| entry.id.as_str().to_string())
        })
        .collect::<Vec<_>>();
    if !merge_unproven.is_empty() {
        let mut response = ServiceResponse::new(
            request_id,
            "change",
            ServiceState::NeedsInput,
            format!(
                "Only a rule its examples prove can take agents_may merge, and {} is not proven; the rulebook was not changed. Add a flag and a pass example its enforcer holds, or choose --agents-may draft_pr.",
                merge_unproven.join(", ")
            ),
        );
        response.blocking_questions = merge_unproven
            .iter()
            .map(|id| format!("{id} is not proven, so it cannot take agents_may merge."))
            .collect();
        response.data = json!({
            "fixtures": fixtures_json(&fixtures),
            "loop": loop_json(&probes, &fixtures),
        });
        return Err(Box::new(response));
    }
    let unproven_note = fixtures
        .iter()
        .filter(|report| report.state == ProofState::NoEvidence)
        .filter_map(|report| {
            checked
                .rules
                .iter()
                .find(|entry| entry.id.as_str() == report.rule)
        })
        .collect::<Vec<_>>();
    let note = |response: &mut ServiceResponse| {
        response.data = json!({
            "fixtures": fixtures_json(&fixtures),
            "loop": loop_json(&probes, &fixtures),
        });
        if !unproven_note.is_empty() {
            response.summary.push_str(&format!(
                " No example proves {} yet (no_evidence): add a flag and a pass example its enforcer can run.",
                unproven_note
                    .iter()
                    .map(|entry| entry.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            for entry in &unproven_note {
                response.permitted_actions.push(format!(
                    "{} --preview",
                    crate::proof::prove_command(entry.id.as_str(), &entry.rule)
                ));
            }
        }
    };
    if preview {
        let mut response = ServiceResponse::new(
            request_id,
            "change",
            ServiceState::NeedsDecision,
            preview_summary,
        );
        response.blocking_questions =
            vec!["Does this exact before-and-after change express the intended decision?".into()];
        response.permitted_actions = vec![
            "repeat this exact request without --preview to write it".into(),
            "cancel without changing the rulebook".into(),
        ];
        note(&mut response);
        return Ok((checked, response, probes));
    }
    let written = rulebook::write(root, after).map_err(|error| {
        Box::new(match error {
            RulebookError::Invalid(_) => invalid_change(request_id.clone(), &error),
            other => rulebook_unreadable(request_id.clone(), &other),
        })
    })?;
    let mut response =
        ServiceResponse::new(request_id, "change", ServiceState::Success, written_summary);
    response.permitted_actions = vec![
        "wh change --accept".into(),
        "wh change --withdraw".into(),
        "wh check".into(),
    ];
    note(&mut response);
    Ok((written, response, probes))
}

/// The first pair of rules the change makes the same check, as the rule it
/// drafts or edits and the rule already holding that check, when the
/// rulebook on disk did not already hold them as a pair. A pair the rulebook
/// already holds is a retire candidate, not a reason to refuse an unrelated
/// edit.
fn duplicate_made(root: &Path, after: &Rulebook) -> Option<(String, String)> {
    let pairs = |book: &Rulebook| {
        crate::retire::candidates(book, &|_| true, &|_| None, &|script| {
            crate::retire::script_reads_rule_id(root, script)
        })
        .into_iter()
        .filter_map(|candidate| match candidate.reason {
            crate::retire::Reason::Duplicate { of } => Some((candidate.rule, of)),
            crate::retire::Reason::ScopeRot | crate::retire::Reason::FoughtNotFollowed(_) => None,
        })
        .collect::<Vec<_>>()
    };
    let before = rulebook::load(root).ok();
    let held = before.as_ref().map(pairs).unwrap_or_default();
    // A rule the change leaves exactly as it was is the one holding the
    // check; the other is the one the change drafts or edits.
    let unchanged = |id: &str| {
        let digest = |book: &Rulebook| {
            book.rules
                .iter()
                .find(|entry| entry.id.as_str() == id)
                .map(|entry| entry.digest.clone())
        };
        before.as_ref().and_then(digest).is_some()
            && before.as_ref().and_then(digest) == digest(after)
    };
    pairs(after)
        .into_iter()
        .find(|(rule, of)| {
            !held
                .iter()
                .any(|(a, b)| (a == rule && b == of) || (a == of && b == rule))
        })
        .map(|(rule, of)| {
            if unchanged(&rule) {
                (of, rule)
            } else {
                (rule, of)
            }
        })
}

/// Why a change that would run one check under two ids is refused.
fn duplicate(request_id: String, after: &Rulebook, rule: &str, held: &str) -> ServiceResponse {
    let kind = after
        .rules
        .iter()
        .find(|entry| entry.id.as_str() == held)
        .map_or("enforcer", |entry| entry.rule.enforcer.kind());
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        ServiceState::Conflict,
        format!(
            "{rule} would run the same check as {held} (the same {kind} over the same files in the same mode), so every break would be reported twice; the rulebook was not changed. Change {held} instead, or give {rule} other paths or another enforcer."
        ),
    );
    response.blocking_questions = vec![format!(
        "{held} already runs this check: should {held} change instead?"
    )];
    response.permitted_actions = vec![
        format!(
            "wh change --kind rule --record-id {held} ... (change the rule that holds the check)"
        ),
        format!("repeat the request for {rule} with other --path globs or another enforcer"),
        format!("wh explain {held}"),
    ];
    response.data = json!({"duplicate": {"rule": rule, "of": held}});
    response
}

pub(super) fn invalid_change(request_id: String, error: &RulebookError) -> ServiceResponse {
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        ServiceState::Conflict,
        format!("The change would not make a valid rulebook: {error}"),
    );
    response.permitted_actions = vec!["correct the bounded input and submit a new request".into()];
    response
}

fn edit(root: &Path, request_id: String, request: &ChangeRequest) -> ServiceResponse {
    let Some(kind) = request.kind else {
        return ask(
            request_id,
            "Missing --kind (purpose, campaign, category, principle, rule or defaults).",
        );
    };
    let before = match rulebook::load(root) {
        Ok(book) => Some(book),
        Err(RulebookError::Missing) => None,
        Err(error) => return rulebook_unreadable(request_id, &error),
    };
    // An edit to a rule that exists keeps what it does not name.
    let existing = (kind == ChangeKind::Rule)
        .then(|| {
            let id = request.record_id.as_deref()?.trim();
            before
                .as_ref()?
                .rules
                .iter()
                .find(|entry| entry.id.as_str() == id)
                .map(|entry| entry.rule.clone())
        })
        .flatten();
    // A campaign or a category that exists keeps what an edit does not name.
    let held = |id: &str| {
        before.as_ref().is_some_and(|book| match kind {
            ChangeKind::Campaign => book.campaign(id).is_some(),
            ChangeKind::Category => book.category(id).is_some(),
            _ => false,
        })
    };
    let kept = existing.is_some()
        || request
            .record_id
            .as_deref()
            .is_some_and(|id| held(id.trim()));
    if kind == ChangeKind::Rule && !kept {
        if let Some(fields) = request.rule.as_deref() {
            let label = request.record_id.as_deref().unwrap_or("<rule>");
            if fields.add_examples.is_some() {
                return ask(
                    request_id,
                    format!(
                        "Cannot append examples because rule `{label}` does not exist in the rulebook. Create the rule first or use --flag-example / --pass-example."
                    ),
                );
            }
            if fields.add_criterion_examples.is_some() {
                return ask(
                    request_id,
                    format!(
                        "Cannot append criterion examples because rubric rule `{label}` does not exist in the rulebook."
                    ),
                );
            }
        }
    }
    let missing = [
        (
            "--record-id",
            !matches!(kind, ChangeKind::Purpose | ChangeKind::Defaults)
                && request.record_id.is_none(),
        ),
        (
            "--content",
            request.content.is_none()
                && !kept
                && !matches!(kind, ChangeKind::Category | ChangeKind::Defaults),
        ),
        (
            "--rationale",
            matches!(kind, ChangeKind::Rule | ChangeKind::Campaign)
                && request.rationale.is_none()
                && !kept,
        ),
    ]
    .into_iter()
    .filter_map(|(flag, absent)| absent.then_some(flag))
    .collect::<Vec<_>>();
    if !missing.is_empty() {
        let mut question = format!("Missing {}.", missing.join(", "));
        if kind == ChangeKind::Rule {
            question = format!("{question} {}", shortest_rule_command(root, request));
        }
        return ask(request_id, question);
    }
    let content = match request.content.clone() {
        None => existing
            .as_ref()
            .map(|rule| rule.statement.clone())
            .unwrap_or_default(),
        given => match bounded_input(given, "content", 16_000) {
            Ok(content) => content,
            Err(question) => return ask(request_id, question),
        },
    };
    let mut request = request.clone();
    if request.rationale.is_none() {
        request.rationale = existing.as_ref().map(|rule| rule.rationale.clone());
    }
    let request = &request;
    let mut after = match (&before, kind) {
        (Some(book), _) => book.clone(),
        (None, ChangeKind::Purpose) => Rulebook {
            purpose: Purpose {
                statement: String::new(),
                rationale: None,
            },
            campaigns: Vec::new(),
            categories: Vec::new(),
            principles: Vec::new(),
            rules: Vec::new(),
            retired: Vec::new(),
            require_served: false,
            defaults: crate::domain::FlagDefaults::default(),
            review_days: None,
            revision: Revision::Uncommitted,
        },
        (None, _) => {
            return ask(
                request_id,
                format!("{RULEBOOK_PATH} does not exist yet. Set the purpose first: wh change --kind purpose --content <text>."),
            )
        }
    };
    let hierarchy = request.hierarchy.as_deref().cloned().unwrap_or_default();
    let mut graduation = None;
    let id = match kind {
        ChangeKind::Campaign => match campaign_of(request, &content, &hierarchy, &after) {
            Ok(entry) => {
                let id = entry.id.as_str().to_string();
                after.campaigns.retain(|held| held.id != entry.id);
                after.retired.retain(|retired| retired.id != entry.id);
                after.campaigns.push(entry);
                id
            }
            Err(question) => return ask(request_id, question),
        },
        ChangeKind::Category => match category_of(request, &hierarchy, &after) {
            Ok(category) => {
                let id = format!("category:{}", category.id);
                after.categories.retain(|held| held.id != category.id);
                after.categories.push(category);
                id
            }
            Err(question) => return ask(request_id, question),
        },
        ChangeKind::Defaults => match defaults_of(request, &after) {
            Ok((defaults, review_days)) => {
                after.defaults = defaults;
                after.review_days = review_days;
                "defaults".to_string()
            }
            Err(question) => return ask(request_id, question),
        },
        ChangeKind::Purpose => {
            // The edit replaces the purpose whole, as it does a principle:
            // a statement given without a reason carries none.
            let rationale = match request.rationale.as_deref().map(str::trim) {
                None | Some("") => None,
                Some(_) => match bounded_input(request.rationale.clone(), "rationale", 4_000) {
                    Ok(rationale) => Some(rationale),
                    Err(question) => return ask(request_id, question),
                },
            };
            after.purpose = Purpose {
                statement: content,
                rationale,
            };
            "purpose".to_string()
        }
        ChangeKind::Principle | ChangeKind::Rule => {
            let id_text = request.record_id.clone().unwrap_or_default();
            let id = match RecordId::new(id_text.trim()) {
                Ok(id) => id,
                Err(error) => return ask(request_id, format!("--record-id: {error}")),
            };
            let (taken, other) = match kind {
                ChangeKind::Rule => (
                    after.principles.iter().any(|entry| entry.id == id)
                        || after.campaign(id.as_str()).is_some(),
                    "principle or campaign",
                ),
                _ => (
                    after.rules.iter().any(|entry| entry.id == id)
                        || after.campaign(id.as_str()).is_some(),
                    "rule or campaign",
                ),
            };
            if taken {
                return ask(
                    request_id,
                    format!(
                        "{} is already a {other} in the rulebook; pick another id.",
                        id.as_str()
                    ),
                );
            }
            if kind == ChangeKind::Rule {
                let current = after.rules.iter().find(|entry| entry.id == id);
                let rule = match &request.calibration {
                    Some(file) => Date::today().and_then(|today| {
                        super::rubric::calibrated(file, id.as_str(), current, today)
                    }),
                    None => rule_of(
                        root,
                        request,
                        content,
                        current.map(|entry| &entry.rule),
                        &after,
                    ),
                };
                let moved = rule.and_then(|rule| match &request.graduate {
                    Some(spec) => {
                        let layout =
                            ProjectLayout::resolve(root).map_err(|error| error.to_string())?;
                        super::rubric::graduate(&layout, &after, &id, rule, spec, request)
                            .map(|(rule, graduation)| (rule, Some(graduation)))
                    }
                    None => Ok((rule, None)),
                });
                let entry = match moved {
                    Ok((rule, moved)) => {
                        graduation = moved;
                        RuleEntry::new(id.clone(), rule)
                    }
                    Err(question) => return ask(request_id, question),
                };
                if let Some(graduation) = &graduation {
                    graduation.apply(&mut after);
                }
                match entry {
                    Ok(entry) => {
                        after.rules.retain(|entry| entry.id != id);
                        after.rules.push(entry);
                    }
                    Err(error) => return invalid_change(request_id, &error),
                }
            } else {
                let current = after
                    .principles
                    .iter()
                    .find(|entry| entry.id == id)
                    .map(|entry| entry.principle.clone());
                let principle = match principle_of(root, request, content, current.as_ref())
                    .and_then(|principle| {
                        linked_principle(principle, current.as_ref(), &hierarchy, &after)
                    }) {
                    Ok(principle) => principle,
                    Err(question) => return ask(request_id, question),
                };
                after.principles.retain(|entry| entry.id != id);
                after.principles.push(PrincipleEntry {
                    id: id.clone(),
                    principle,
                });
            }
            after.retired.retain(|entry| entry.id != id);
            id.as_str().to_string()
        }
    };
    let reinstated = before
        .as_ref()
        .is_some_and(|book| book.retired.iter().any(|entry| entry.id.as_str() == id));
    let diff = json!({
        "before": before.as_ref().map_or(Value::Null, |book| entry_json(book, &id)),
        "after": entry_json(&after, &id),
    });
    if before
        .as_ref()
        .is_some_and(|book| entry_json(book, &id) == diff["after"] && !reinstated)
        && graduation.is_none()
    {
        let mut response = ServiceResponse::new(
            request_id,
            "change",
            ServiceState::Success,
            format!("The rulebook already says this about {id}; nothing was written."),
        );
        response.data = json!({
            "record_id": id,
            "path": RULEBOOK_PATH,
            "written": false,
            "diff": diff,
        });
        return response;
    }
    let (written, mut response, probes) = match draft(
        root,
        request_id,
        request.preview,
        &after,
        Probing {
            allow_unvalidated: request.allow_unvalidated,
            known: &[],
            repeat: repeatable(request, existing.is_some()),
        },
        format!("Review the exact change to {id} before it is written to {RULEBOOK_PATH}."),
        format!("{RULEBOOK_PATH} now holds the change to {id}. It is a draft until you accept it, which commits the file."),
    ) {
        Ok(drafted) => drafted,
        Err(response) => return *response,
    };
    if let Some(probed) = probes.iter().find(|probed| probed.id.as_str() == id) {
        response.summary = format!("{} {}", probed.report.summary, response.summary);
    }
    let mut changes = field_changes(before.as_ref(), &after);
    let rubric = graduation.as_ref().map(super::rubric::Graduation::rubric);
    changes.retain(|change| change.id == id || Some(change.id.as_str()) == rubric);
    set_data(
        &mut response,
        json!({
            "changes": changes,
            "record_id": id,
            "path": RULEBOOK_PATH,
            "preview_only": request.preview,
            "written": !request.preview,
            "reinstated": reinstated,
            "revision": written.revision,
            "diff": diff,
            "digest": {
                "before": before.as_ref().and_then(|book| digest_of(book, &id)),
                "after": digest_of(&written, &id),
            },
            "probes": probes_json(&probes),
        }),
    );
    if let Some(graduation) = &graduation {
        response.summary = format!("{} {}", graduation.line(&id), response.summary);
        response.data["graduation"] = graduation.data(&id);
    }
    if request.preview {
        if let (Some(limit), ChangeKind::Rule) = (request.history, kind) {
            if let Some(entry) = written.rules.iter().find(|entry| entry.id.as_str() == id) {
                match super::check::history::replay_rule(root, &entry.id, &entry.rule, limit) {
                    Ok(report) => {
                        response
                            .summary
                            .push_str(&format!("\nHistory: {}", report.summary_line()));
                        response.data["history"] = json!(report);
                    }
                    Err(error) => {
                        response
                            .summary
                            .push_str(&format!("\nHistory replay failed: {error}"));
                    }
                }
            }
        }
    }
    response
}

/// The field-level before and after, as the page's pending band shows it.
pub(super) fn field_changes(
    before: Option<&Rulebook>,
    after: &Rulebook,
) -> Vec<crate::projection::diff::EntryChange> {
    let as_json = |book: &Rulebook| {
        rulebook::render(book)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    };
    as_json(after)
        .map(|after| crate::projection::diff::diff(before.and_then(as_json).as_ref(), &after))
        .unwrap_or_default()
}

/// The request as a command line that example flags can follow: `None` when
/// a definition says a new rule whole, since its examples go in it.
fn repeatable(request: &ChangeRequest, exists: bool) -> Option<Repeat> {
    if request.definition.is_some() && !exists {
        return None;
    }
    let replaces = request
        .rule
        .as_deref()
        .is_some_and(|fields| fields.examples.is_some());
    let command = super::command_line::change_command(&ChangeRequest {
        preview: false,
        ..request.clone()
    })?;
    Some(Repeat {
        command,
        append: exists && !replaces,
    })
}

/// The principle a change writes: its source is the pack entry the
/// definition picks, or else the one it had (restating a pack principle to
/// add a trade-off keeps its pack), or else the team's own; its rationale is
/// the one given, or else the one it had.
fn principle_of(
    root: &Path,
    request: &ChangeRequest,
    content: String,
    current: Option<&Principle>,
) -> Result<Principle, String> {
    let (picked, rationale) = match request.definition.as_deref() {
        Some(ChangeDefinition::Principle {
            pstack,
            principle,
            rationale,
        }) => (
            principle
                .clone()
                .or_else(|| pstack.as_ref().map(|id| format!("pstack/{id}"))),
            rationale.clone(),
        ),
        None => (None, None),
        Some(_) => {
            return Err(
                "A principle's definition is {\"type\": \"principle\", \"principle\": \"<id or pack/id>\"}."
                    .into(),
            )
        }
    };
    let source = match picked {
        Some(spec) => {
            let catalogue = crate::catalogue::catalogue(root);
            let Some(entry) = catalogue.get(&spec) else {
                return Err(format!(
                    "{spec} is not a principle in any loaded pack ({}); name one as <id> or <pack>/<id>, or leave it out for your own.",
                    catalogue.describe()
                ));
            };
            entry.source()
        }
        None => current.map_or(PrincipleSource::Custom, |current| current.source.clone()),
    };
    let rationale = rationale
        .or_else(|| request.rationale.clone())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| current.and_then(|current| current.rationale.clone()));
    Ok(Principle::new(content, source, rationale))
}

/// A principle's category, campaign and yields-to: the ones given, or else
/// the ones it had. Each has to name what the rulebook holds.
fn linked_principle(
    mut principle: Principle,
    current: Option<&Principle>,
    hierarchy: &super::HierarchyFields,
    book: &Rulebook,
) -> Result<Principle, String> {
    principle.category = match cleared(hierarchy.category.as_deref()) {
        Some(Some(category)) => {
            if book.category(category).is_none() {
                return Err(format!(
                    "{category} is not a category in the rulebook; add it first: wh change --kind category --record-id {category} [--owner <handle> ...]."
                ));
            }
            Some(category.to_string())
        }
        Some(None) => None,
        None => current.and_then(|current| current.category.clone()),
    };
    principle.campaign = match cleared(hierarchy.campaign.as_deref()) {
        Some(Some(campaign)) => Some(held_campaign(book, campaign)?),
        Some(None) => None,
        None => current.and_then(|current| current.campaign.clone()),
    };
    principle.yields_to = match &hierarchy.yields_to {
        Some(yields) => yields.clone(),
        None => current
            .map(|current| current.yields_to.clone())
            .unwrap_or_default(),
    };
    Ok(principle)
}

/// A link given as text: `None` when not given, `Some(None)` when `none`
/// (or empty) clears it.
fn cleared(value: Option<&str>) -> Option<Option<&str>> {
    value.map(str::trim).map(|value| match value {
        "" | "none" => None,
        value => Some(value),
    })
}

fn held_campaign(book: &Rulebook, campaign: &str) -> Result<RecordId, String> {
    match book.campaign(campaign) {
        Some(entry) => Ok(entry.id.clone()),
        None => {
            let held = book
                .campaigns
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>();
            Err(format!(
                "{campaign} is not a campaign in the rulebook{}; add it first: wh change --kind campaign --record-id <id> --content <target> --rationale <why>.",
                if held.is_empty() {
                    String::new()
                } else {
                    format!(" (held: {})", held.join(", "))
                }
            ))
        }
    }
}

/// A campaign as `wh change --kind campaign` writes it: the statement and
/// the why given, or else the ones it had, with its status and measures.
fn campaign_of(
    request: &ChangeRequest,
    content: &str,
    hierarchy: &super::HierarchyFields,
    book: &Rulebook,
) -> Result<CampaignEntry, String> {
    let id = RecordId::new(request.record_id.as_deref().unwrap_or_default().trim())
        .map_err(|error| format!("--record-id: {error}"))?;
    if book.rules.iter().any(|entry| entry.id == id)
        || book.principles.iter().any(|entry| entry.id == id)
    {
        return Err(format!(
            "{} is already a rule or principle in the rulebook; pick another id.",
            id.as_str()
        ));
    }
    let current = book.campaign(id.as_str()).map(|entry| &entry.campaign);
    let why = match (&request.rationale, current) {
        (Some(_), _) | (None, None) => {
            bounded_input(request.rationale.clone(), "rationale", 4_000)?
        }
        (None, Some(current)) => current.why.clone(),
    };
    let statement = if content.trim().is_empty() {
        current
            .map(|current| current.statement.clone())
            .unwrap_or_default()
    } else {
        content.to_string()
    };
    let measures = match &hierarchy.measures {
        Some(measures) => measures.clone(),
        None => current
            .map(|current| current.measures.clone())
            .unwrap_or_default(),
    };
    for measure in &measures {
        let Some(rule) = book.rules.iter().find(|entry| entry.id == measure.rule) else {
            return Err(format!(
                "{} is not a rule in the rulebook, so the campaign cannot be measured by it.",
                measure.rule.as_str()
            ));
        };
        if Rulebook::held_count(&rule.rule).is_none() {
            return Err(format!(
                "{} is a {} rule, which holds no count; a campaign is measured by a tolerate rule (or a must rule, at zero).",
                measure.rule.as_str(),
                rule.rule.strength.label()
            ));
        }
    }
    let campaign = Campaign {
        statement,
        why,
        status: hierarchy
            .status
            .or(current.map(|current| current.status))
            .unwrap_or_default(),
        measures,
    };
    campaign
        .validate()
        .map_err(|error| format!("The campaign is not valid: {error}"))?;
    Ok(CampaignEntry { id, campaign })
}

/// A category as `wh change --kind category` writes it: its id, the
/// statement given (or the one it had) and its owners.
fn category_of(
    request: &ChangeRequest,
    hierarchy: &super::HierarchyFields,
    book: &Rulebook,
) -> Result<Category, String> {
    let id = request.record_id.as_deref().unwrap_or_default().trim();
    let current = book.category(id);
    let owners = match &hierarchy.owners {
        Some(given) => match given.as_slice() {
            [] => Vec::new(),
            [single] if matches!(single.trim(), "" | "none") => Vec::new(),
            handles => {
                let mut seen = std::collections::BTreeSet::new();
                let mut parsed = Vec::with_capacity(handles.len());
                for raw in handles {
                    let trimmed = raw.trim();
                    if trimmed == "none" {
                        return Err(
                            "--owner: `none` clears owners and cannot be combined with another handle."
                                .into(),
                        );
                    }
                    if trimmed.is_empty() {
                        return Err(
                            "--owner: an owner handle cannot be empty; pass `--owner none` to clear."
                                .into(),
                        );
                    }
                    if !seen.insert(trimmed.to_string()) {
                        return Err(format!(
                            "--owner: duplicate handle `{trimmed}`; a category's owners are unique."
                        ));
                    }
                    parsed.push(trimmed.to_string());
                }
                if parsed.len() > 16 {
                    return Err("--owner: a category has at most 16 owners.".into());
                }
                parsed
            }
        },
        None => current
            .map(|current| current.owners.clone())
            .unwrap_or_default(),
    };
    let category = Category {
        id: id.to_string(),
        owners,
        statement: match request.content.as_deref().map(str::trim) {
            Some("") | None => current.and_then(|current| current.statement.clone()),
            Some(statement) => Some(statement.to_string()),
        },
    };
    category
        .validate()
        .map_err(|error| format!("The category is not valid: {error}"))?;
    Ok(category)
}

/// Read `path:line` or `path:line-end` as the guidance sentence there: the
/// candidate the splitter finds on that line, or the lines' own text when it
/// finds none.
fn prose_source(root: &Path, spec: &str) -> Result<crate::domain::ProseSource, String> {
    let shape = || {
        format!("--source-prose {spec}: give the guidance as path:line or path:line-end, a tracked file in this repository.")
    };
    let (path, lines) = spec.rsplit_once(':').ok_or_else(shape)?;
    let (line, end) = match lines.split_once('-') {
        Some((line, end)) => (line.parse::<usize>(), Some(end.parse::<usize>())),
        None => (lines.parse::<usize>(), None),
    };
    let line = line.ok().filter(|line| *line > 0).ok_or_else(shape)?;
    let end = match end {
        Some(Ok(end)) if end >= line => Some(end),
        Some(_) => return Err(shape()),
        None => None,
    };
    let path = path.trim_start_matches("./");
    if !crate::domain::safe_relative_path(path) {
        return Err(shape());
    }
    let text = std::fs::read_to_string(root.join(path))
        .map_err(|error| format!("--source-prose {spec}: {path} could not be read: {error}"))?;
    let count = text.lines().count();
    if line > count || end.is_some_and(|end| end > count) {
        return Err(format!(
            "--source-prose {spec}: {path} has {count} line(s)."
        ));
    }
    let spans = crate::compile::split(&text);
    let found = spans.iter().find(|span| match end {
        Some(end) => span.line == line && span.end_line == end,
        None => span.line <= line && line <= span.end_line,
    });
    let (line, end_line, words) = match found {
        Some(span) => (span.line, span.end_line, span.prose.clone()),
        None => {
            let end_line = end.unwrap_or(line);
            (
                line,
                end_line,
                crate::compile::prose_at(&text, line, end_line),
            )
        }
    };
    if words.trim().is_empty() {
        return Err(format!(
            "--source-prose {spec}: {path}:{line} holds no text."
        ));
    }
    Ok(crate::domain::ProseSource {
        path: path.to_string(),
        line,
        end_line: (end_line > line).then_some(end_line),
        text: words.chars().take(2_000).collect(),
    })
}

fn rule_of(
    root: &Path,
    request: &ChangeRequest,
    content: String,
    current: Option<&Rule>,
    book: &Rulebook,
) -> Result<Rule, String> {
    let fields = request.rule.as_deref().cloned().unwrap_or_default();
    let defined =
        match request.definition.as_deref() {
            Some(ChangeDefinition::Rule {
                strength,
                enforcer,
                examples,
                source,
                paths,
                exclude,
                mode,
                when_flagged,
                ..
            }) => {
                conflicts(&fields, request.definition.as_deref())?;
                Some((
                    *strength,
                    enforcer.clone(),
                    examples.clone(),
                    source.clone(),
                    paths.clone(),
                    exclude.clone(),
                    *mode,
                    when_flagged.clone(),
                ))
            }
            Some(ChangeDefinition::Principle { .. }) => return Err(
                "A rule takes a rule definition ({\"type\": \"rule\", ...}), not a principle's."
                    .into(),
            ),
            None => current.map(|rule| {
                (
                    rule.strength,
                    rule.enforcer.clone(),
                    rule.examples.clone(),
                    Some(rule.source.clone()),
                    rule.paths.clone(),
                    rule.exclude.clone(),
                    rule.mode,
                    rule.when_flagged.clone(),
                )
            }),
        };
    let (strength, enforcer, examples, source, paths, exclude, mode, when_flagged) =
        match (defined, fields.strength, fields.enforcer.clone()) {
            (Some(defined), _, _) => defined,
            (None, Some(strength), Some(enforcer)) => (
                strength,
                enforcer,
                Vec::new(),
                None,
                Vec::new(),
                None,
                crate::domain::RuleMode::Tree,
                WhenFlagged::default(),
            ),
            (None, _, _) => return Err(shortest_rule_command(root, request)),
        };
    if fields.review_days.is_some() {
        return Err("--review-days sets the rulebook's period: give it with --kind defaults, and one rule's date with --review-by.".into());
    }
    // Flags (or the page's fields) change only what they name.
    let defined_tolerated = match request.definition.as_deref() {
        Some(ChangeDefinition::Rule { tolerated, .. }) => *tolerated,
        _ => current.and_then(|rule| rule.tolerated),
    };
    let (strength, tolerated) = tolerance(
        fields.strength,
        fields.tolerated,
        strength,
        defined_tolerated,
        current,
    )?;
    let at_zero = tolerated == Some(0);
    let (strength, tolerated) = if at_zero {
        (Strength::Must, None)
    } else {
        (strength, tolerated)
    };
    let campaign = match cleared(
        request
            .hierarchy
            .as_deref()
            .and_then(|hierarchy| hierarchy.campaign.as_deref()),
    ) {
        Some(Some(campaign)) => Some(held_campaign(book, campaign)?),
        Some(None) => None,
        None => current.and_then(|rule| rule.campaign.clone()),
    };
    let record_label = request.record_id.as_deref().unwrap_or("<rule>");
    if fields.add_examples.is_some() && current.is_none() {
        return Err(format!(
            "Cannot append examples because rule `{record_label}` does not exist in the rulebook. Create the rule first or use --flag-example / --pass-example."
        ));
    }
    if fields.add_criterion_examples.is_some() && current.is_none() {
        return Err(format!(
            "Cannot append criterion examples because rubric rule `{record_label}` does not exist in the rulebook."
        ));
    }
    let mut enforcer = fields.enforcer.clone().unwrap_or(enforcer);
    let mut examples = fields.examples.clone().unwrap_or(examples);
    if let Some(added) = &fields.add_examples {
        if enforcer.is_rubric() {
            return Err(format!(
                "Cannot use --add-flag-example or --add-pass-example on soft rubric `{record_label}`; use --add-criterion-flag N=<input> or --add-criterion-pass N=<input>."
            ));
        }
        let total = examples.len() + added.len();
        if total > crate::domain::MAX_RULE_EXAMPLES {
            return Err(format!(
                "Appending {} example(s) to `{record_label}` would result in {total} examples, exceeding the limit of {} examples per rule. Replace or trim older examples first.",
                added.len(),
                crate::domain::MAX_RULE_EXAMPLES
            ));
        }
        examples.extend(added.iter().cloned());
    }
    if let Some(criterion_added) = &fields.add_criterion_examples {
        let crate::domain::Enforcer::Rubric { criteria, .. } = &mut enforcer else {
            return Err(format!(
                "Rule `{record_label}` is not a soft rubric; use --add-flag-example or --add-pass-example instead."
            ));
        };
        let count = criteria.len();
        for item in criterion_added {
            if item.criterion == 0 || item.criterion > count {
                let flag = match item.example.expected {
                    crate::domain::ExampleVerdict::Pass => "add-criterion-pass",
                    crate::domain::ExampleVerdict::Flag => "add-criterion-flag",
                };
                return Err(format!(
                    "--{flag}: criterion {} is out of range for `{record_label}` (has {}, numbered 1 to {count}).",
                    item.criterion,
                    crate::retire::counted(count, "criterion", "criteria")
                ));
            }
            let target = &mut criteria[item.criterion - 1];
            let total = target.examples.len() + 1;
            if total > crate::domain::MAX_RULE_EXAMPLES {
                return Err(format!(
                    "Appending an example to criterion {} of `{record_label}` would result in {total} examples, exceeding the limit of {} examples per criterion.",
                    item.criterion,
                    crate::domain::MAX_RULE_EXAMPLES
                ));
            }
            target.examples.push(item.example.clone());
        }
    }
    super::rubric::kept(&mut enforcer, current)?;
    let paths = fields.paths.clone().unwrap_or(paths);
    let exclude = match fields.exclude.clone() {
        Some(given) => Some(exclusions_after(given, exclude.as_deref(), current)?),
        None => exclude,
    };
    let exclude = match &fields.renew_exclude {
        Some(renewed) => Some(exclusions_renewed(renewed, exclude, Date::today()?)?),
        None => exclude,
    };
    let mode = fields.mode.unwrap_or(mode);
    let when_flagged = fields.applied_to(when_flagged);
    let source = &source;
    let enforcer = &enforcer;
    let examples = &examples;
    let paths = &paths;
    let exclude = &exclude;
    let mode = &mode;
    let strength = &strength;
    if let crate::domain::Enforcer::Test { command }
    | crate::domain::Enforcer::Validator { command } = enforcer
    {
        crate::gates::parse_command(command)?;
    }
    // The principle the rule serves: `--serves` wins over the definition's
    // source, and either has to name a principle the rulebook holds, so a
    // rule never cites an idea that is not there.
    // A sentence the rule came from survives a change of the principle it
    // serves.
    let kept_prose = source.as_ref().and_then(|source| source.prose.clone());
    let source = match request.serves.as_deref().map(str::trim) {
        Some(serves) if !serves.is_empty() => RuleSource {
            kind: crate::domain::RuleSourceKind::Principle,
            reference: Some(serves.to_string()),
            provenance: Vec::new(),
            prose: kept_prose,
        },
        _ => source.clone().unwrap_or_else(RuleSource::owner),
    };
    let source = match (&source.kind, source.reference.as_deref()) {
        (crate::domain::RuleSourceKind::Principle, reference) => {
            let named = reference.and_then(|reference| book.principle_named(reference));
            let Some(entry) = named else {
                let held = book
                    .principles
                    .iter()
                    .map(|entry| entry.id.as_str())
                    .collect::<Vec<_>>();
                return Err(format!(
                    "{} is not a principle in the rulebook{}; adopt it first (wh init --action agree --principle <id>) or leave --serves out.",
                    reference.unwrap_or("(none)"),
                    if held.is_empty() {
                        String::new()
                    } else {
                        format!(" (held: {})", held.join(", "))
                    }
                ));
            };
            // Stored as the record id, so the link survives a pack rename.
            RuleSource {
                kind: crate::domain::RuleSourceKind::Principle,
                reference: Some(entry.id.as_str().to_string()),
                provenance: source.provenance.clone(),
                prose: source.prose.clone(),
            }
        }
        _ => source,
    };
    // `--source-prose`: the same prose source `--from-file` writes. A rule
    // with no other source becomes a prose rule; one that serves a
    // principle keeps serving it.
    let source = match request.source_prose.as_deref() {
        Some(spec) => {
            let prose = Box::new(prose_source(root, spec)?);
            if source.kind == crate::domain::RuleSourceKind::Owner {
                RuleSource {
                    kind: crate::domain::RuleSourceKind::Prose,
                    reference: Some(prose.reference()),
                    provenance: source.provenance,
                    prose: Some(prose),
                }
            } else {
                RuleSource {
                    prose: Some(prose),
                    ..source
                }
            }
        }
        None => source,
    };
    let rule = Rule {
        schema: RULE_SCHEMA_V2.into(),
        statement: content,
        rationale: bounded_input(request.rationale.clone(), "rationale", 4_000)?,
        strength: *strength,
        tolerated,
        enforcer: enforcer.clone(),
        examples: examples.clone(),
        proof_allowance: None,
        review_by: None,
        review_note: None,
        source,
        campaign,
        paths: paths.clone(),
        exclude: exclude.clone(),
        mode: *mode,
        when_flagged,
    };
    let rule = Rule {
        proof_allowance: allowance_after(&rule, request, current)?,
        ..rule
    };
    // A tolerate rule that this edit brings to zero may block unproven for a
    // while; a new rule, or a promotion by strength, needs its proof now.
    let rule = if at_zero && current.is_some_and(|rule| rule.strength == Strength::Tolerate) {
        super::ratchet::at_zero(rule, book, Date::today()?)
    } else {
        rule
    };
    let rule = reviewed(rule, request, current, book)?;
    // What an agent may do with this rule's flags — and the edit budget it
    // allows — is a person's call: an agent never widens either, by its own
    // value or by dropping one to inherit a wider default. A new rule starts
    // from what it would inherit.
    if request.actor != crate::domain::ActorKind::Person {
        let inherited = Rule {
            when_flagged: WhenFlagged::default(),
            ..rule.clone()
        };
        let then = current.unwrap_or(&inherited).resolved(&book.defaults);
        let now = rule.resolved(&book.defaults);
        widened_by_agent(request, then, now)?;
    }
    rule.validate()
        .map_err(|error| match error {
            crate::domain::DomainError::InvalidField(reason) if reason.contains("rubric") => format!(
                "The rule is not valid: {reason}. Give each criterion N its examples: --criterion-pass N=<input> --criterion-flag N=<input> (and --criterion-unsure N=<text> for a borderline case)."
            ),
            crate::domain::DomainError::InvalidField(reason) => {
                format!("The rule is not valid: {reason}.")
            }
            error => format!("The rule is not valid: {error}"),
        })?;
    Ok(rule)
}

/// The exclusions a rule holds after an edit that gives them: one given with
/// no reason keeps the reason and date `held` has for its glob. A date that
/// is new to the rule is not yet past.
fn exclusions_after(
    given: Vec<Exclusion>,
    held: Option<&[Exclusion]>,
    current: Option<&Rule>,
) -> Result<Vec<Exclusion>, String> {
    let today = Date::today()?;
    let after = keeping_reasons(given, held);
    let kept = current.and_then(|rule| rule.exclude.as_deref());
    if let Some((exclusion, until)) = after
        .iter()
        .filter(|entry| entry.expired(today) && !kept.is_some_and(|kept| kept.contains(entry)))
        .find_map(|entry| Some((entry, entry.until?)))
    {
        return Err(format!(
            "--exclude-until {until} for {} is already past (today is {today}); give a later date, or leave it out.",
            exclusion.glob
        ));
    }
    Ok(after)
}

/// The exclusions a rule holds after `renewed` gives some of them a later
/// last day.
fn exclusions_renewed(
    renewed: &super::RenewedExclusions,
    held: Option<Vec<Exclusion>>,
    today: Date,
) -> Result<Vec<Exclusion>, String> {
    let until = renewed.until;
    if until < today {
        return Err(format!(
            "--exclude-until {until} is already past (today is {today}); give a later date."
        ));
    }
    let mut after = held.unwrap_or_default();
    for glob in &renewed.globs {
        let Some(entry) = after.iter_mut().find(|entry| entry.glob == *glob) else {
            return Err(format!(
                "--renew-exclude {glob}: the rule names no such exclusion; wh explain <rule id> lists the ones it has."
            ));
        };
        if renewed.reason.is_some() {
            entry.reason.clone_from(&renewed.reason);
        }
        if entry.reason.is_none() {
            return Err(format!(
                "--renew-exclude {glob}: the exclusion gives no reason yet; add --exclude-reason <TEXT>."
            ));
        }
        entry.until = Some(until);
    }
    Ok(after)
}

/// `given`, each entry with no reason taking the one `held` has for its glob.
fn keeping_reasons(given: Vec<Exclusion>, held: Option<&[Exclusion]>) -> Vec<Exclusion> {
    given
        .into_iter()
        .map(|entry| {
            held.filter(|_| entry.reason.is_none())
                .and_then(|held| held.iter().find(|kept| kept.glob == entry.glob))
                .cloned()
                .unwrap_or(entry)
        })
        .collect()
}

/// The proof allowance a rule holds after an edit: the one given, or else
/// the one it had. A rule that has proof, or is not must, holds none.
fn allowance_after(
    rule: &Rule,
    request: &ChangeRequest,
    current: Option<&Rule>,
) -> Result<Option<ProofAllowance>, String> {
    let field = request
        .rule
        .as_deref()
        .and_then(|fields| fields.proof_allowance.as_ref());
    if field == Some(&AllowanceField::CLEARED) {
        return Ok(None);
    }
    let given = given_allowance(request, Date::today()?)?;
    if rule.lacks_proof() {
        return Ok(given.or_else(|| current.and_then(|rule| rule.proof_allowance.clone())));
    }
    if given.is_some() {
        return Err(if rule.strength == Strength::Must {
            "The rule has a flag and a pass example, so it needs no allowance: drop --unproven-until and --unproven-reason.".into()
        } else {
            format!(
                "Only a must rule blocks unproven, and this one is {}: drop --unproven-until and --unproven-reason.",
                rule.strength.label()
            )
        });
    }
    Ok(None)
}

/// A rule with the review date it holds after an edit: the one given, or
/// else the one it had. A rule that is new, or that was must, is to be
/// decided within the rulebook's period; a must rule has nothing to decide;
/// and a rule held without a date is not given one it did not ask for.
fn reviewed(
    rule: Rule,
    request: &ChangeRequest,
    current: Option<&Rule>,
    book: &Rulebook,
) -> Result<Rule, String> {
    let fields = request.rule.as_deref();
    let given = fields.and_then(|fields| fields.review_by);
    let reason = fields
        .and_then(|fields| fields.review_note.as_deref())
        .map(|reason| reason.trim().to_string());
    if rule.strength == Strength::Must {
        return if given.is_some() || reason.is_some() {
            Err("A must rule is already decided, so it has no review date: drop --review-by and --review-reason.".into())
        } else {
            Ok(rule)
        };
    }
    if given.is_none() && reason.is_some() {
        return Err("--review-reason says why --review-by moves a date later: give both.".into());
    }
    let trial = current.filter(|rule| rule.strength != Strength::Must);
    let held = trial.and_then(|rule| rule.review_by);
    if let (Some(date), Some(held), None) = (given, held, &reason) {
        if date > held {
            let request = ChangeRequest {
                preview: false,
                ..request.clone()
            };
            let command = super::command_line::change_command(&request).unwrap_or_else(|| {
                format!(
                    "wh change --kind rule --record-id {} --review-by {date}",
                    request.record_id.as_deref().unwrap_or("<id>")
                )
            });
            return Err(format!(
                "Moving the review date later, from {held} to {date}, needs a reason: {command} --review-reason '<why>'"
            ));
        }
    }
    // The note says why the date moved later, so moving it earlier drops it.
    let earlier = given.zip(held).is_some_and(|(date, held)| date < held);
    if earlier && reason.is_some() {
        return Err(
            "--review-reason says why --review-by moves a date later, and this date is earlier than the one held: drop --review-reason."
                .into(),
        );
    }
    let rule = Rule {
        review_by: given.or(held),
        review_note: reason.or_else(|| {
            trial
                .filter(|_| !earlier)
                .and_then(|rule| rule.review_note.clone())
        }),
        ..rule
    };
    Ok(if trial.is_none() {
        rule.to_decide_by(Date::today()?.plus_days(book.review_period()))
    } else {
        rule
    })
}

/// The rulebook's `when_flagged` defaults and review period after `--kind
/// defaults`: `--agents-may`, `--edit-budget`, `--priority` and
/// `--review-days` change only what they name, and `default` drops the
/// rulebook's own value for the built-in one.
fn defaults_of(
    request: &ChangeRequest,
    book: &Rulebook,
) -> Result<(FlagDefaults, Option<u32>), String> {
    const USAGE: &str = "wh change --kind defaults takes --agents-may, --edit-budget, --priority and --review-days (each a value, or default to fall back to the built-in one)";
    let current = &book.defaults;
    let fields = request.rule.as_deref().cloned().unwrap_or_default();
    let others = super::RuleFields {
        agents_may: None,
        edit_budget: None,
        priority: None,
        review_days: None,
        ..fields.clone()
    };
    if !others.is_empty()
        || request.definition.is_some()
        || request.hierarchy.is_some()
        || request.content.is_some()
    {
        return Err(format!("{USAGE}, and nothing else."));
    }
    if fields.is_empty() {
        return Err(format!("{USAGE}; give at least one."));
    }
    let mut defaults = *current;
    if let Some(agents_may) = fields.agents_may {
        defaults.agents_may = agents_may.held();
    }
    if let Some(edit_budget) = fields.edit_budget {
        defaults.edit_budget = edit_budget.held();
    }
    if let Some(priority) = fields.priority {
        defaults.priority = priority.held();
    }
    defaults
        .validate()
        .map_err(|error| format!("The defaults are not valid: {error}."))?;
    if request.actor != crate::domain::ActorKind::Person {
        let resolve = |defaults: &FlagDefaults| crate::domain::Resolved {
            agents_may: defaults.agents_may.unwrap_or_default(),
            edit_budget: defaults.edit_budget.unwrap_or_default(),
            priority: defaults.priority.unwrap_or(crate::domain::DEFAULT_PRIORITY),
            from: crate::domain::Origins {
                agents_may: crate::domain::Origin::Defaults,
                edit_budget: crate::domain::Origin::Defaults,
                priority: crate::domain::Origin::Defaults,
            },
        };
        widened_by_agent(request, resolve(current), resolve(&defaults))?;
    }
    let review_days = fields
        .review_days
        .map_or(book.review_days, crate::domain::OrDefault::held);
    Ok((defaults, review_days))
}

/// Refuses an agent's edit that widens what agents may do with a rule's
/// flags or how far their fix may edit; a person sets both.
fn widened_by_agent(
    request: &ChangeRequest,
    then: crate::domain::Resolved,
    now: crate::domain::Resolved,
) -> Result<(), String> {
    if now.agents_may.reach() > then.agents_may.reach() {
        return Err(format!(
            "An agent cannot widen what agents may do with these flags (from {} to {}); a person sets when_flagged.agents_may. {}",
            then.agents_may.label(),
            now.agents_may.label(),
            crate::service::agent_note(request.agent_reason.as_deref())
        ));
    }
    if now.edit_budget.reach() > then.edit_budget.reach() {
        return Err(format!(
            "An agent cannot widen an edit budget (from {} to {}); a person sets when_flagged.edit_budget. {}",
            then.edit_budget.label(),
            now.edit_budget.label(),
            crate::service::agent_note(request.agent_reason.as_deref())
        ));
    }
    Ok(())
}

/// A rule's strength and tolerated count after an edit. `--tolerate` alone
/// makes a rule tolerate; a tolerate rule needs a count; and the count of a
/// tolerate rule only falls. A count of zero is the caller's to write as
/// must.
fn tolerance(
    given: Option<Strength>,
    given_count: Option<u32>,
    strength: Strength,
    count: Option<u32>,
    current: Option<&Rule>,
) -> Result<(Strength, Option<u32>), String> {
    let strength = match (given, given_count) {
        (Some(Strength::Must | Strength::Should), Some(_)) => {
            return Err(
                "--tolerate goes with --strength tolerate: only a tolerate rule holds a count."
                    .into(),
            )
        }
        (None, Some(_)) => Strength::Tolerate,
        (given, _) => given.unwrap_or(strength),
    };
    if strength != Strength::Tolerate {
        return Ok((strength, None));
    }
    let Some(count) = given_count.or(count) else {
        return Err(
            "A tolerate rule holds its count of breaks: give --tolerate <count>, the breaks the tree has today (wh check --rule <id> --json counts them)."
                .into(),
        );
    };
    if let Some(held) = current
        .filter(|rule| rule.strength == Strength::Tolerate)
        .and_then(|rule| rule.tolerated)
    {
        if count > held {
            return Err(format!(
                "A tolerated count only falls: this rule holds {held}, so {count} is refused. Fix the new breaks instead."
            ));
        }
    }
    Ok((Strength::Tolerate, Some(count)))
}

/// A flag that says something else than the `--definition` given with it.
fn conflicts(
    fields: &super::RuleFields,
    definition: Option<&ChangeDefinition>,
) -> Result<(), String> {
    let Some(ChangeDefinition::Rule {
        strength,
        enforcer,
        examples,
        paths,
        exclude,
        mode,
        when_flagged,
        ..
    }) = definition
    else {
        return Ok(());
    };
    let mut clashes = Vec::new();
    let mut clash = |name: &str, differs: bool| {
        if differs {
            clashes.push(name.to_string());
        }
    };
    clash(
        "--strength",
        fields.strength.is_some_and(|value| value != *strength),
    );
    clash(
        "the enforcer flag",
        fields
            .enforcer
            .as_ref()
            .is_some_and(|value| value != enforcer),
    );
    clash(
        "the example flags",
        fields
            .examples
            .as_ref()
            .is_some_and(|value| value != examples),
    );
    clash(
        "--path",
        fields.paths.as_ref().is_some_and(|value| value != paths),
    );
    clash(
        "--exclude",
        fields
            .exclude
            .clone()
            .is_some_and(|value| Some(keeping_reasons(value, exclude.as_deref())) != *exclude),
    );
    clash("--mode", fields.mode.is_some_and(|value| value != *mode));
    clash(
        "--batch",
        fields
            .batch
            .is_some_and(|value| value.batch() != when_flagged.batch),
    );
    clash(
        "--agents-may",
        fields
            .agents_may
            .is_some_and(|value| value.held() != when_flagged.agents_may),
    );
    clash(
        "--priority",
        fields
            .priority
            .is_some_and(|value| value.held() != when_flagged.priority),
    );
    clash(
        "--edit-budget",
        fields
            .edit_budget
            .is_some_and(|value| value.held() != when_flagged.edit_budget),
    );
    clash(
        "the unsure flags",
        fields
            .unsure
            .as_ref()
            .is_some_and(|value| *value != when_flagged.unsure),
    );
    if clashes.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} and --definition say different things; give one of them.",
            clashes.join(", ")
        ))
    }
}

/// What a person types to write a whole rule here: the shortest complete
/// command, with this repository's test command when it has one.
fn shortest_rule_command(root: &Path, request: &ChangeRequest) -> String {
    let id = request.record_id.as_deref().unwrap_or("rule.<name>");
    let enforcer = match crate::starter::detected_test_command(root) {
        Some((command, _)) => format!("--test \"{command}\""),
        None => {
            "--ast '<tree-sitter query with @match>' --language <rust|typescript|python>".into()
        }
    };
    format!(
        "A new rule needs a strength and an enforcer. The shortest complete command here: wh change --kind rule --record-id {id} --content \"<what must hold>\" --rationale \"<why>\" --strength must {enforcer} --flag-example '<code it flags>' --pass-example '<code it passes>' --preview (or the --ast, --lint/--code, --formatter, --test or --validator flag that fits; --definition takes the same as JSON)."
    )
}

/// Take a rule or principle out of the rulebook and record why in its
/// `retired` list. The entry itself stays in Git history.
fn retire(
    root: &Path,
    request_id: String,
    target: &str,
    request: &ChangeRequest,
) -> ServiceResponse {
    let before = match rulebook::load(root) {
        Ok(book) => book,
        Err(error) => return rulebook_unreadable(request_id, &error),
    };
    let reason = match bounded_input(request.rationale.clone(), "rationale", 4_000) {
        Ok(reason) => reason,
        Err(question) => {
            return ask(
                request_id,
                format!("{question} Say why {target} is retired."),
            )
        }
    };
    let title = before
        .rules
        .iter()
        .find(|entry| entry.id.as_str() == target)
        .map(|entry| entry.rule.statement.clone())
        .or_else(|| {
            before
                .principles
                .iter()
                .find(|entry| entry.id.as_str() == target)
                .map(|entry| entry.principle.statement.clone())
        });
    let (Some(title), Ok(id)) = (title, RecordId::new(target)) else {
        let retired = before
            .retired
            .iter()
            .any(|entry| entry.id.as_str() == target);
        return ask(
            request_id,
            if retired {
                format!("{target} is already retired.")
            } else {
                format!("{target} is not a rule or principle in {RULEBOOK_PATH}, so there is nothing to retire.")
            },
        );
    };
    // A principle that rules still serve stays until they serve another
    // or are retired themselves: the chain never breaks silently.
    let serving = before
        .served_by(&id)
        .iter()
        .map(|entry| entry.id.as_str().to_string())
        .collect::<Vec<_>>();
    if !serving.is_empty() {
        let mut response = ask(
            request_id,
            format!(
                "{target} is served by {}; point {} at another principle with --serves, or retire {}, before retiring it.",
                serving.join(", "),
                if serving.len() == 1 { "that rule" } else { "those rules" },
                if serving.len() == 1 { "it" } else { "them" },
            ),
        );
        response.permitted_actions = serving
            .iter()
            .flat_map(|rule| {
                [
                    format!("wh change --kind rule --record-id {rule} ... --serves <another principle id>"),
                    format!("wh change --retire {rule} --rationale <why>"),
                ]
            })
            .collect();
        response.data = json!({"retire": target, "served_by": serving});
        return response;
    }
    let mut after = before.clone();
    after.rules.retain(|entry| entry.id != id);
    after.principles.retain(|entry| entry.id != id);
    after.retired.push(RetiredEntry {
        id,
        reason: reason.clone(),
    });
    let (written, mut response, _) = match draft(
        root,
        request_id,
        request.preview,
        &after,
        Probing::default(),
        format!("Review the exact effect before {target} is retired."),
        format!("{target} is out of {RULEBOOK_PATH} and its retirement is recorded there. It is a draft until you accept it, which commits the file."),
    ) {
        Ok(drafted) => drafted,
        Err(response) => return *response,
    };
    set_data(
        &mut response,
        json!({
            "retire": target,
            "title": title,
            "reason": reason,
            "path": RULEBOOK_PATH,
            "preview_only": request.preview,
            "written": !request.preview,
            "revision": written.revision,
            "diff": {"before": entry_json(&before, target), "after": Value::Null},
            "digest": {"before": digest_of(&before, target), "after": Value::Null},
        }),
    );
    response
}

/// Draft strict mode on or off. It is read only when the drafts are
/// accepted, so drafting stays free.
fn require_served(
    root: &Path,
    request_id: String,
    strict: bool,
    request: &ChangeRequest,
) -> ServiceResponse {
    let before = match rulebook::load(root) {
        Ok(book) => book,
        Err(error) => return rulebook_unreadable(request_id, &error),
    };
    if before.require_served == strict {
        return ask(
            request_id,
            format!("require_served is already {strict} in {RULEBOOK_PATH}."),
        );
    }
    let mut after = before.clone();
    after.require_served = strict;
    let gaps = after.coverage().sentence();
    let (written, mut response, _) = match draft(
        root,
        request_id,
        request.preview,
        &after,
        Probing::default(),
        format!("Review the exact effect before require_served is set to {strict}."),
        match (strict, &gaps) {
            (true, Some(gaps)) => format!("require_served is drafted as true. Until the gaps are closed ({gaps}), wh change --accept refuses the rulebook."),
            (true, None) => "require_served is drafted as true: wh change --accept will refuse a principle without a rule or a rule without a principle.".into(),
            (false, _) => "require_served is drafted as false: --accept no longer checks that every principle is served.".into(),
        },
    ) {
        Ok(drafted) => drafted,
        Err(response) => return *response,
    };
    set_data(
        &mut response,
        json!({
            "require_served": strict,
            "path": RULEBOOK_PATH,
            "preview_only": request.preview,
            "written": !request.preview,
            "revision": written.revision,
        }),
    );
    response
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|error| format!("git could not start: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let mut message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if message.is_empty() {
            message = String::from_utf8_lossy(&output.stdout).trim().to_string();
        }
        Err(format!("git {} failed: {message}", args[0]))
    }
}

fn git_failed(request_id: String, error: String) -> ServiceResponse {
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        ServiceState::Unknown,
        format!("The operation stopped without partial success: {error}"),
    );
    response.permitted_actions = vec!["fix what Git reported, then retry the same request".into()];
    response
}

/// The rulebook as last committed, if it was ever committed. `Err` holds the
/// reader's complaint about a committed file it cannot read.
pub(super) fn committed(root: &Path) -> Option<Result<Rulebook, RulebookError>> {
    let text = git(root, &["show", &format!("HEAD:{RULEBOOK_PATH}")]).ok()?;
    let commit = git(root, &["log", "-1", "--format=%H", "--", RULEBOOK_PATH])
        .map(|commit| commit.trim().to_string())
        .unwrap_or_default();
    Some(rulebook::parse(&text, Revision::Commit(commit)))
}

/// The edits from one rulebook to another (from nothing when `before` is
/// absent), each as the edit and its detail: `add rule.x` with the digest,
/// `retire rule.y` with the reason, and so on.
pub(super) fn changes(before: Option<&Rulebook>, after: &Rulebook) -> Vec<(String, String)> {
    let mut lines = Vec::new();
    let Some(before) = before else {
        lines.push(("set the purpose".into(), String::new()));
        let empty = Rulebook {
            campaigns: Vec::new(),
            categories: Vec::new(),
            principles: Vec::new(),
            rules: Vec::new(),
            retired: Vec::new(),
            ..after.clone()
        };
        lines.extend(changes(Some(&empty), after));
        return lines;
    };
    if before.purpose != after.purpose {
        lines.push(("change the purpose".into(), String::new()));
    }
    let ids = |book: &Rulebook| {
        book.campaigns
            .iter()
            .map(|entry| entry.id.as_str().to_string())
            .chain(
                book.categories
                    .iter()
                    .map(|category| format!("category:{}", category.id)),
            )
            .chain(
                book.principles
                    .iter()
                    .map(|entry| entry.id.as_str().to_string()),
            )
            .chain(book.rules.iter().map(|entry| entry.id.as_str().to_string()))
            .collect::<std::collections::BTreeSet<_>>()
    };
    for id in ids(before).union(&ids(after)) {
        let (old, new) = (entry_json(before, id), entry_json(after, id));
        let digests = (digest_of(before, id), digest_of(after, id));
        if old.is_null() {
            let detail = digests
                .1
                .map(|digest| format!(" ({digest})"))
                .unwrap_or_default();
            lines.push((format!("add {id}"), detail));
        } else if new.is_null() {
            match after.retired.iter().find(|entry| entry.id.as_str() == id) {
                Some(retired) => {
                    lines.push((format!("retire {id}"), format!(": {}", retired.reason)))
                }
                None => lines.push((format!("remove {id}"), String::new())),
            }
        } else if old != new {
            let detail = match digests {
                (Some(old), Some(new)) => format!(" ({old} -> {new})"),
                _ => String::new(),
            };
            lines.push((format!("change {id}"), detail));
        }
    }
    // A draft retired before it was ever committed leaves only its retired
    // entry behind; the commit still names it.
    let live = ids(before).union(&ids(after)).cloned().collect::<Vec<_>>();
    for retired in &after.retired {
        let id = retired.id.as_str();
        if !live.iter().any(|live| live == id)
            && !before.retired.iter().any(|entry| entry.id.as_str() == id)
        {
            lines.push((format!("retire {id}"), format!(": {}", retired.reason)));
        }
    }
    if before.defaults != after.defaults || before.review_days != after.review_days {
        lines.push(("change the defaults".into(), String::new()));
    }
    if before.require_served != after.require_served {
        lines.push((
            if after.require_served {
                "require every principle served".into()
            } else {
                "stop requiring every principle served".into()
            },
            String::new(),
        ));
    }
    lines
}

/// The commit message: a subject naming the edits and a body with the
/// owner's reason, each edit, the new digests and the retirement reasons.
pub(super) fn message(edits: &[(String, String)], rationale: Option<&str>) -> (String, String) {
    let subject = match edits {
        [(only, _)] => match only.split_once(' ') {
            Some(("add", id)) => format!("Add {id} to the rulebook"),
            Some(("change", "the purpose")) => "Change the rulebook's purpose".into(),
            Some((verb @ ("retire" | "remove"), id)) => {
                format!("{} {id} from the rulebook", capitalized(verb))
            }
            _ => format!("{} in the rulebook", capitalized(only)),
        },
        _ => {
            let listed = format!(
                "Change the rulebook: {}",
                edits
                    .iter()
                    .map(|(edit, _)| edit.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            if listed.len() <= 72 {
                listed
            } else {
                format!("Change the rulebook: {} edits", edits.len())
            }
        }
    };
    let mut body = rationale
        .map(str::trim)
        .filter(|rationale| !rationale.is_empty())
        .map(|rationale| format!("{rationale}\n\n"))
        .unwrap_or_default();
    for (edit, detail) in edits {
        body.push_str(&format!("{}{detail}\n", capitalized(edit)));
    }
    (subject, body.trim_end().to_string())
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default()
}

fn uncommitted(root: &Path) -> Result<bool, String> {
    git(
        root,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--",
            RULEBOOK_PATH,
        ],
    )
    .map(|status| !status.trim().is_empty())
}

/// Quote a path for a command a person pastes.
fn shell_quoted(path: &str) -> String {
    let plain = !path.is_empty()
        && path
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._-/+@".contains(character));
    if plain {
        path.to_string()
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

/// The files the commands of `rule` name that are on disk.
fn named_files(root: &Path, rule: &Rule) -> Vec<String> {
    rule.enforcer
        .command()
        .and_then(|command| crate::gates::parse_command(command).ok())
        .map(|sequences| crate::probe::named_paths(&sequences))
        .unwrap_or_default()
        .into_iter()
        .filter(|path| root.join(path).is_file())
        .collect()
}

/// Whether Git holds `path` as it stands. A file the command itself names
/// has to be committed even when it is ignored; a file only mentioned may be
/// a build output, so ignoring it is the repository's call.
fn differs_from_head(root: &Path, path: &str, named: bool) -> bool {
    let mut args = vec!["status", "--porcelain", "--untracked-files=all"];
    if named {
        args.push("--ignored=matching");
    }
    args.extend(["--", path]);
    git(root, &args).map_or(true, |status| !status.trim().is_empty())
}

/// The files the rules a draft adds or re-aims run, and those the scripts
/// mention, that are not committed as they stand. Accepting commits the
/// rulebook and only it, so such a rule would pass here and fail in CI, where
/// the file does not exist. A rule whose enforcer is already committed is not
/// judged again.
fn uncommitted_files(root: &Path, head: Option<&Rulebook>, current: &Rulebook) -> Vec<String> {
    let named = current
        .rules
        .iter()
        .filter(|entry| {
            !head.is_some_and(|head| {
                head.rules
                    .iter()
                    .any(|old| old.id == entry.id && old.rule.enforcer == entry.rule.enforcer)
            })
        })
        .flat_map(|entry| named_files(root, &entry.rule))
        .collect::<Vec<_>>();
    let mut files = super::pack_files::support_files(root, &named)
        .into_iter()
        .filter(|path| differs_from_head(root, path, false))
        .collect::<Vec<_>>();
    files.extend(
        named
            .into_iter()
            .filter(|path| differs_from_head(root, path, true)),
    );
    files.sort();
    files.dedup();
    files
}

/// Accepting refused until the files the drafted rules run are committed.
fn files_first(request_id: String, files: Vec<String>) -> ServiceResponse {
    let quoted = files
        .iter()
        .map(|path| shell_quoted(path))
        .collect::<Vec<_>>()
        .join(" ");
    let add = format!("git add {quoted} && git commit -m \"Add the files the rules run\"");
    let mut response = ask(
        request_id,
        format!(
            "The drafted rules run {}, which {} not committed, and accepting commits {RULEBOOK_PATH} and only it. Commit {} first: {add}, then wh change --accept.",
            files.join(", "),
            if files.len() == 1 { "is" } else { "are" },
            if files.len() == 1 { "it" } else { "them" },
        ),
    );
    response.summary = format!(
        "Nothing was committed: {} must be committed before the rules that run {} are accepted.",
        files.join(", "),
        if files.len() == 1 { "it" } else { "them" },
    );
    response.permitted_actions = vec![add.clone(), "wh change --accept".into()];
    response.data = json!({"uncommitted_files": files, "commands": [add, "wh change --accept"]});
    response
}

/// Accept the drafted edits: commit the rulebook file, and only it.
fn accept(
    root: &Path,
    request_id: String,
    request: &ChangeRequest,
    today: Date,
) -> ServiceResponse {
    match uncommitted(root) {
        Ok(true) => {}
        Ok(false) => {
            return ask(
                request_id,
                format!("{RULEBOOK_PATH} has no uncommitted edit, so there is nothing to accept."),
            )
        }
        Err(error) => return git_failed(request_id, error),
    }
    let mut current = match rulebook::load(root) {
        Ok(book) => book,
        Err(error) => return rulebook_unreadable(request_id, &error),
    };
    // A tolerated count only falls, whoever edited the file; and a rule
    // whose count reached zero is accepted as must, with an allowance to
    // block unproven when it lacks proof.
    let head_book = committed(root).and_then(Result::ok);
    if let Some(head) = &head_book {
        let raised = raised_counts(head, &current);
        if !raised.is_empty() {
            let mut response = ask(
                request_id,
                format!(
                    "A tolerated count only falls, and this edit raises {}; lower it back, or fix the new breaks.",
                    raised.join(", ")
                ),
            );
            response.permitted_actions =
                vec!["wh change --kind rule --record-id <id> --tolerate <count>".into()];
            return response;
        }
    }
    let at_zero = current
        .rules
        .iter()
        .filter(|entry| {
            entry.rule.strength == Strength::Tolerate && entry.rule.tolerated == Some(0)
        })
        .map(|entry| entry.id.clone())
        .collect::<Vec<_>>();
    let mut allowed_note = String::new();
    let mut as_must = current.clone();
    if !at_zero.is_empty() {
        // Only a rule the last commit holds as tolerate reached zero; one
        // drafted at zero is a new must rule.
        let reached = |id: &RecordId| {
            head_book.as_ref().is_some_and(|head| {
                head.rules
                    .iter()
                    .any(|held| held.id == *id && held.rule.strength == Strength::Tolerate)
            })
        };
        for entry in &mut as_must.rules {
            if at_zero.contains(&entry.id) {
                let rule = if reached(&entry.id) {
                    super::ratchet::at_zero(entry.rule.clone(), &current, today)
                } else {
                    Rule {
                        strength: Strength::Must,
                        tolerated: None,
                        ..entry.rule.clone()
                    }
                };
                if let Some(allowance) = &rule.proof_allowance {
                    allowed_note.push_str(&format!(
                        " {} reached zero breaks and is must; no example proves it yet, so it may block unproven until {}.",
                        entry.id.as_str(),
                        allowance.until
                    ));
                }
                let rule = Rule {
                    review_by: None,
                    review_note: None,
                    ..rule
                };
                match RuleEntry::new(entry.id.clone(), rule) {
                    Ok(rewritten) => *entry = rewritten,
                    Err(error) => return invalid_change(request_id, &error),
                }
            }
        }
    }
    // Nor does a hand edit make a rule block without proof: only one the last
    // commit already held so stays as it is, for the check to name.
    let owing = as_must
        .rules
        .iter()
        .filter(|entry| entry.rule.owes_proof(today))
        .filter(|entry| {
            !head_book.as_ref().is_some_and(|head| {
                head.rules
                    .iter()
                    .any(|held| held.id == entry.id && held.rule.owes_proof(today))
            })
        })
        .collect::<Vec<_>>();
    if !owing.is_empty() {
        return blocks_unproven(request_id, root, &owing, None, "nothing was committed");
    }
    if !at_zero.is_empty() {
        current = if request.preview {
            as_must
        } else {
            match rulebook::write(root, &as_must) {
                Ok(book) => book,
                Err(error) => return invalid_change(request_id, &error),
            }
        };
    }
    // Strict mode holds the chain at the moment the rulebook is committed.
    let coverage = current.coverage();
    if current.require_served && !coverage.is_complete() {
        let listed = |ids: &[RecordId]| {
            ids.iter()
                .map(RecordId::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut gaps = Vec::new();
        if !coverage.unserved.is_empty() {
            gaps.push(format!("no rule serves {}", listed(&coverage.unserved)));
        }
        if !coverage.unanchored.is_empty() {
            gaps.push(format!(
                "{} {} no principle",
                listed(&coverage.unanchored),
                if coverage.unanchored.len() == 1 {
                    "serves"
                } else {
                    "serve"
                }
            ));
        }
        let mut response = ask(
            request_id,
            format!(
                "{RULEBOOK_PATH} requires every principle served (require_served), and {}; close the gaps, then accept.",
                gaps.join("; ")
            ),
        );
        response.permitted_actions = vec![
            "wh change --kind rule ... --serves <principle id>".into(),
            "wh change --retire <id> --rationale <why>".into(),
            "wh change --require-served false".into(),
        ];
        let links = crate::projection::page::link_changes(
            committed(root).and_then(Result::ok).as_ref(),
            &current,
        );
        response.data = json!({
            "require_served": true,
            "coverage": {
                "unserved": coverage.unserved.iter().map(RecordId::as_str).collect::<Vec<_>>(),
                "unanchored": coverage.unanchored.iter().map(RecordId::as_str).collect::<Vec<_>>(),
            },
            "links": links,
        });
        return response;
    }
    let head = committed(root);
    let waiting = match &head {
        Some(Err(_)) => Vec::new(),
        Some(Ok(head)) => uncommitted_files(root, Some(head), &current),
        None => uncommitted_files(root, None, &current),
    };
    if !waiting.is_empty() {
        return files_first(request_id, waiting);
    }
    let edits = match head {
        Some(Ok(head)) => changes(Some(&head), &current),
        Some(Err(_)) => vec![(
            "replace the unreadable committed rulebook".into(),
            String::new(),
        )],
        None => changes(None, &current),
    };
    let rationale = request.rationale.as_deref();
    if rationale.is_some_and(|value| value.len() > 4_000) {
        return ask(request_id, "rationale exceeds the 4000-byte limit.");
    }
    let (subject, body) = message(&edits, rationale);
    let listed = edits
        .iter()
        .map(|(edit, detail)| format!("{edit}{detail}"))
        .collect::<Vec<_>>();
    let (superseded, unproven) = superseded(root, head_book.as_ref(), &current);
    if request.preview {
        let mut response = ServiceResponse::new(
            request_id,
            "change",
            ServiceState::NeedsDecision,
            format!("Review the commit before {RULEBOOK_PATH} is accepted.{allowed_note}"),
        );
        response.permitted_actions = vec!["repeat without --preview to commit it".into()];
        response.data = json!({
            "preview_only": true,
            "path": RULEBOOK_PATH,
            "message": {"subject": subject, "body": body},
            "changes": listed,
            "superseded": superseded,
            "unproven_prose": unproven,
        });
        return response;
    }
    let mut commit = vec!["commit", "--quiet", "-m", subject.as_str()];
    if !body.is_empty() {
        commit.extend(["-m", body.as_str()]);
    }
    commit.extend(["--", RULEBOOK_PATH]);
    let committed = git(root, &["add", "--", RULEBOOK_PATH])
        .and_then(|_| git(root, &commit))
        .and_then(|_| git(root, &["rev-parse", "HEAD"]));
    let commit = match committed {
        Ok(commit) => commit.trim().to_string(),
        Err(error) => return git_failed(request_id, error),
    };
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        ServiceState::Success,
        format!(
            "Accepted: {RULEBOOK_PATH} was committed as {}. Share it the way you share any commit.{allowed_note}",
            &commit[..12.min(commit.len())]
        ),
    );
    response.permitted_actions = vec!["wh check".into(), "git push".into()];
    if !superseded.is_empty() {
        response.permitted_actions.push(
            "delete the prose in data.superseded in a change a person reviews (wh never edits it)"
                .into(),
        );
    }
    response.data = json!({
        "path": RULEBOOK_PATH,
        "commit": commit,
        "revision": commit,
        "message": {"subject": subject, "body": body},
        "changes": listed,
        "superseded": superseded,
        "unproven_prose": unproven,
    });
    response
}

/// The prose the accepted rules make redundant: for each rule this accept
/// adds or changes that came from a sentence, is mechanical and whose
/// examples prove it, the sentence's file, lines and text. An entry whose
/// lines no longer say the sentence is marked stale and never names a wrong
/// line. The second list names the prose rules left out and why. Nothing
/// here writes to the prose.
fn superseded(
    root: &Path,
    head: Option<&Rulebook>,
    current: &Rulebook,
) -> (Vec<Value>, Vec<Value>) {
    let Ok(layout) = ProjectLayout::resolve(root) else {
        return (Vec::new(), Vec::new());
    };
    let mut superseded = Vec::new();
    let mut unproven = Vec::new();
    for entry in &current.rules {
        let Some(prose) = &entry.rule.source.prose else {
            continue;
        };
        let accepted = !head.is_some_and(|head| {
            head.rules
                .iter()
                .any(|old| old.id == entry.id && old.digest == entry.digest)
        });
        if !accepted {
            continue;
        }
        let state = if entry.rule.enforcer.is_rubric() {
            None
        } else {
            Some(crate::proof::read(&layout, &entry.id, &entry.rule, entry.digest.as_str()).state)
        };
        if state != Some(crate::proof::ProofState::Proven) {
            unproven.push(json!({
                "rule": entry.id.as_str(),
                "file": prose.path,
                "line": prose.line,
                "end_line": prose.last_line(),
                "reason": match state {
                    None => "a rubric is judged, not proven: its prose is not grounds for deletion".to_string(),
                    Some(state) => format!(
                        "its examples do not prove it ({}); run {} and accept again",
                        state.label(),
                        crate::proof::rerun_command(entry.id.as_str())
                    ),
                },
            }));
            continue;
        }
        let mut item = json!({
            "rule": entry.id.as_str(),
            "file": prose.path,
            "line": prose.line,
            "end_line": prose.last_line(),
            "prose": prose.text,
            "stale": false,
        });
        let text = crate::domain::safe_relative_path(&prose.path)
            .then(|| std::fs::read_to_string(root.join(&prose.path)).ok())
            .flatten();
        match text {
            None => {
                item["stale"] = json!(true);
                item["reason"] = json!(format!("{} can no longer be read", prose.path));
            }
            Some(text) => {
                let there = crate::compile::prose_at(&text, prose.line, prose.last_line());
                if there.contains(&prose.text) {
                    // Other prose shares these lines: delete the sentence,
                    // not the lines.
                    item["shares_lines"] = json!(there != prose.text);
                } else {
                    item["stale"] = json!(true);
                    item["reason"] =
                        json!("the lines no longer say this; find the sentence by its text");
                    if let Some(span) = crate::compile::split(&text)
                        .into_iter()
                        .find(|span| span.prose == prose.text)
                    {
                        item["now_at"] = json!({"line": span.line, "end_line": span.end_line});
                    }
                }
            }
        }
        superseded.push(item);
    }
    (superseded, unproven)
}

/// The tolerate rules whose count an edit raised, as `id (held -> new)`.
fn raised_counts(head: &Rulebook, current: &Rulebook) -> Vec<String> {
    current
        .rules
        .iter()
        .filter_map(|entry| {
            let now = entry.rule.tolerated?;
            let held = head
                .rules
                .iter()
                .find(|held| held.id == entry.id && held.rule.strength == Strength::Tolerate)?
                .rule
                .tolerated?;
            (now > held).then(|| format!("{} ({held} -> {now})", entry.id.as_str()))
        })
        .collect()
}

/// The untracked files that only rules being withdrawn run or mention: what
/// an import wrote and withdrawing leaves in place.
fn untracked_after_withdraw(root: &Path, head: &Rulebook, current: &Rulebook) -> Vec<String> {
    let named = current
        .rules
        .iter()
        .filter(|entry| !head.rules.iter().any(|old| old.id == entry.id))
        .flat_map(|entry| named_files(root, &entry.rule))
        .collect::<Vec<_>>();
    let mut files = super::pack_files::support_files(root, &named);
    files.extend(named);
    files.retain(|path| {
        git(
            root,
            &["status", "--porcelain", "--untracked-files=all", "--", path],
        )
        .is_ok_and(|status| status.starts_with("??"))
    });
    files.sort();
    files.dedup();
    files
}

/// Withdraw the drafted edits: restore the rulebook to its last commit.
fn withdraw(root: &Path, request_id: String, request: &ChangeRequest) -> ServiceResponse {
    let Some(head) = committed(root) else {
        return ask(
            request_id,
            format!("{RULEBOOK_PATH} was never committed, so there is no accepted rulebook to go back to."),
        );
    };
    match uncommitted(root) {
        Ok(true) => {}
        Ok(false) => {
            return ask(
                request_id,
                format!(
                    "{RULEBOOK_PATH} has no uncommitted edit, so there is nothing to withdraw."
                ),
            )
        }
        Err(error) => return git_failed(request_id, error),
    }
    let mut left_behind = Vec::new();
    let edits = match (head, rulebook::load(root)) {
        (Ok(head), Ok(current)) => {
            left_behind = untracked_after_withdraw(root, &head, &current);
            changes(Some(&head), &current)
        }
        _ => vec![("restore the rulebook as committed".into(), String::new())],
    };
    let listed = edits
        .into_iter()
        .map(|(edit, detail)| format!("{edit}{detail}"))
        .collect::<Vec<_>>();
    if request.preview {
        let mut response = ServiceResponse::new(
            request_id,
            "change",
            ServiceState::NeedsDecision,
            format!("Review the edits that withdrawing discards from {RULEBOOK_PATH}."),
        );
        response.permitted_actions = vec!["repeat without --preview to withdraw them".into()];
        response.data = json!({"preview_only": true, "path": RULEBOOK_PATH, "discards": listed, "left_behind": left_behind});
        return response;
    }
    if let Err(error) = git(
        root,
        &[
            "restore",
            "--source=HEAD",
            "--staged",
            "--worktree",
            "--",
            RULEBOOK_PATH,
        ],
    ) {
        return git_failed(request_id, error);
    }
    let mut response = ServiceResponse::new(
        request_id,
        "change",
        ServiceState::Success,
        if left_behind.is_empty() {
            format!("The drafted edits were withdrawn; {RULEBOOK_PATH} is as last committed.")
        } else {
            format!(
                "The drafted edits were withdrawn; {RULEBOOK_PATH} is as last committed. Nothing else was touched, so these files are still here: {}.",
                left_behind.join(", ")
            )
        },
    );
    response.permitted_actions = vec!["wh check".into()];
    response.data = json!({
        "path": RULEBOOK_PATH,
        "discarded": listed,
        "left_behind": left_behind,
        "revision": rulebook::revision(root),
    });
    response
}
