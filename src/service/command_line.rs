//! The `wh change` command line equal to a change request, quoted for a
//! shell, so every action on the page names the command that does the same
//! from a terminal. Built here, never in the page.

use crate::domain::{AgentReach, EditBudget, Enforcer, ExampleVerdict, RuleExample, RuleMode};

use super::{AllowanceField, BatchField, ChangeDefinition, ChangeKind, ChangeRequest, RuleFields};

/// Quote `value` for a POSIX shell: plain words stay as they are, anything
/// else is single-quoted.
pub fn quote(value: &str) -> String {
    let plain = !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_./:@=,+-".contains(character));
    if plain {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

/// The command line, or `None` when flags cannot say the request exactly
/// (a pack upload, or examples whose paths no flag order can give).
pub fn change_command(request: &ChangeRequest) -> Option<String> {
    if request.import_text.is_some() {
        return None;
    }
    let mut args: Vec<String> = vec!["wh".into(), "change".into()];
    let mut flag = |name: &str, value: Option<&str>| {
        args.push(format!("--{name}"));
        if let Some(value) = value {
            args.push(quote(value));
        }
    };
    if request.accept {
        flag("accept", None);
    }
    if request.withdraw {
        flag("withdraw", None);
    }
    if let Some(target) = &request.retire {
        flag("retire", Some(target));
    }
    if let Some(strict) = request.require_served {
        flag(
            "require-served",
            Some(if strict { "true" } else { "false" }),
        );
    }
    if request.ratchet {
        flag("ratchet", None);
    }
    if let Some(kind) = request.kind {
        flag(
            "kind",
            Some(match kind {
                ChangeKind::Purpose => "purpose",
                ChangeKind::Campaign => "campaign",
                ChangeKind::Category => "category",
                ChangeKind::Principle => "principle",
                ChangeKind::Rule => "rule",
                ChangeKind::Defaults => "defaults",
            }),
        );
    }
    if let Some(id) = &request.record_id {
        flag("record-id", Some(id));
    }
    if let Some(content) = &request.content {
        flag("content", Some(content));
    }
    if let Some(text) = &request.from_text {
        flag("from-text", Some(text));
    }
    for file in &request.from_file {
        flag("from-file", Some(file));
    }
    if let Some(start) = request.start_at {
        flag("start-at", Some(&start.to_string()));
    }
    if let Some(spec) = &request.source_prose {
        flag("source-prose", Some(spec));
    }
    if let Some(finding) = &request.from_finding {
        flag("from-finding", Some(finding));
    }
    if let Some(spec) = &request.from_diff {
        flag("from-diff", Some(spec));
        if request.append_examples {
            flag("append-examples", None);
        }
        if let Some(criterion) = request.append_criterion {
            flag("append-criterion", Some(&criterion.to_string()));
        }
    }
    if let Some(spec) = &request.graduate {
        flag("graduate", Some(spec));
    }
    if let Some(file) = &request.calibration {
        flag("calibration", Some(file.to_str()?));
    }
    if let Some(name) = &request.template {
        flag("template", Some(name));
        for param in &request.params {
            flag("param", Some(param));
        }
    }
    if let Some(definition) = &request.definition {
        let text = serde_json::to_string(definition_value(definition).as_ref()?).ok()?;
        flag("definition", Some(&text));
    }
    if let Some(serves) = &request.serves {
        flag("serves", Some(serves));
    }
    if let Some(rationale) = &request.rationale {
        flag("rationale", Some(rationale));
    }
    if let Some(fields) = &request.rule {
        rule_flags(fields, &mut args)?;
    }
    if let Some(fields) = &request.hierarchy {
        hierarchy_flags(fields, &mut args);
    }
    if request.allow_unvalidated {
        args.push("--allow-unvalidated".into());
    }
    if request.preview {
        args.push("--preview".into());
        if let Some(limit) = request.history {
            args.push("--history".into());
            args.push(limit.to_string());
        }
    }
    Some(args.join(" "))
}

fn definition_value(definition: &ChangeDefinition) -> Option<serde_json::Value> {
    serde_json::to_value(definition).ok()
}

fn hierarchy_flags(fields: &crate::service::HierarchyFields, args: &mut Vec<String>) {
    let mut flag = |name: &str, value: &str| {
        args.push(format!("--{name}"));
        args.push(quote(value));
    };
    if let Some(campaign) = &fields.campaign {
        flag("campaign", campaign);
    }
    if let Some(category) = &fields.category {
        flag("category", category);
    }
    match fields.owners.as_deref() {
        Some([]) => flag("owner", "none"),
        Some(owners) => {
            for owner in owners {
                flag("owner", owner);
            }
        }
        None => {}
    }
    match fields.yields_to.as_deref() {
        Some([]) => flag("yields-to", "none"),
        Some(yields) => {
            for yielded in yields {
                flag("yields-to", yielded.principle.as_str());
            }
            for yielded in yields {
                flag("yields-reason", &yielded.reason);
            }
        }
        None => {}
    }
    if let Some(status) = fields.status {
        flag("status", status.label());
    }
    match fields.measures.as_deref() {
        Some([]) => flag("measure", "none"),
        Some(measures) => {
            for measure in measures {
                flag(
                    "measure",
                    &format!("{}={}", measure.rule.as_str(), measure.target),
                );
            }
        }
        None => {}
    }
}

fn rule_flags(fields: &RuleFields, args: &mut Vec<String>) -> Option<()> {
    let mut flag = |name: &str, value: &str| {
        args.push(format!("--{name}"));
        args.push(quote(value));
    };
    if let Some(strength) = fields.strength {
        flag("strength", strength.label());
    }
    if let Some(count) = fields.tolerated {
        flag("tolerate", &count.to_string());
    }
    match &fields.enforcer {
        Some(Enforcer::Ast { query, language }) => {
            flag("ast", query);
            if let Some(language) = language {
                flag("language", language);
            }
        }
        Some(Enforcer::Lint { tool, code }) => {
            flag("lint", tool);
            flag("code", code);
        }
        Some(Enforcer::Formatter { tool }) => flag("formatter", tool),
        Some(Enforcer::Test { command }) => flag("test", command),
        Some(Enforcer::Validator { command }) => flag("validator", command),
        Some(Enforcer::Rubric {
            scope, criteria, ..
        }) => {
            flag("rubric-scope", scope);
            for criterion in criteria {
                flag("criterion", &criterion.question);
            }
            for (index, criterion) in criteria.iter().enumerate() {
                for example in &criterion.examples {
                    // A reason other than the default has no flag.
                    let (kind, default) = match example.expected {
                        ExampleVerdict::Pass => ("criterion-pass", "The answer is yes."),
                        ExampleVerdict::Flag => ("criterion-flag", "The answer is no."),
                    };
                    if example.reason != default || example.path.is_some() {
                        return None;
                    }
                    flag(kind, &format!("{}={}", index + 1, example.input));
                }
                if let Some(unsure) = &criterion.unsure {
                    flag("criterion-unsure", &format!("{}={unsure}", index + 1));
                }
            }
        }
        None => {}
    }
    for path in fields.paths.iter().flatten() {
        flag("path", path);
    }
    match fields.exclude.as_deref() {
        Some([]) => flag("exclude", "none"),
        Some(exclusions) => {
            exclusions
                .iter()
                .for_each(|entry| flag("exclude", &entry.glob));
            let shared = &exclusions[0];
            // One reason and one date go to every --exclude of a request.
            if exclusions
                .iter()
                .any(|entry| (&entry.reason, entry.until) != (&shared.reason, shared.until))
            {
                return None;
            }
            if let Some(reason) = &shared.reason {
                flag("exclude-reason", reason);
            }
            if let Some(until) = shared.until {
                flag("exclude-until", &until.to_string());
            }
        }
        None => {}
    }
    if let Some(renewed) = &fields.renew_exclude {
        for glob in &renewed.globs {
            flag("renew-exclude", glob);
        }
        if let Some(reason) = &renewed.reason {
            flag("exclude-reason", reason);
        }
        flag("exclude-until", &renewed.until.to_string());
    }
    if let Some(mode) = fields.mode {
        flag(
            "mode",
            match mode {
                RuleMode::Tree => "tree",
                RuleMode::Change => "change",
            },
        );
    }
    if let Some(batch) = fields.batch {
        flag(
            "batch",
            match batch {
                BatchField::ByFile => "by-file",
                BatchField::ByCrate => "by-crate",
                BatchField::None => "none",
            },
        );
    }
    if let Some(class) = fields.agents_may {
        flag(
            "agents-may",
            class.held().map_or("default", AgentReach::label),
        );
    }
    if let Some(priority) = fields.priority {
        flag(
            "priority",
            &priority
                .held()
                .map_or_else(|| "default".to_string(), |priority| priority.to_string()),
        );
    }
    if let Some(budget) = fields.edit_budget {
        flag(
            "edit-budget",
            budget.held().map_or("default", EditBudget::label),
        );
    }
    match fields.unsure.as_deref() {
        None | Some([]) => {}
        Some([unsure]) if unsure.exclude.is_empty() => {
            for path in &unsure.paths {
                flag("unsure-path", path);
            }
            if let Some(matching) = &unsure.matching {
                flag("unsure-matching", matching);
            }
            flag("unsure-reason", &unsure.reason);
        }
        // Several doubts, or one with exclusions, have no flags.
        Some(_) => return None,
    }
    if let Some(examples) = &fields.examples {
        example_flags(examples, args, false)?;
    }
    if let Some(added) = &fields.add_examples {
        example_flags(added, args, true)?;
    }
    if let Some(criterion_added) = &fields.add_criterion_examples {
        for item in criterion_added {
            if item.example.escaped.is_some() || item.example.path.is_some() {
                return None;
            }
            let (kind, default) = match item.example.expected {
                ExampleVerdict::Pass => ("add-criterion-pass", "The answer is yes."),
                ExampleVerdict::Flag => ("add-criterion-flag", "The answer is no."),
            };
            let value = if item.example.reason == default {
                format!("{}={}", item.criterion, item.example.input)
            } else {
                format!(
                    "{}={} — {}",
                    item.criterion, item.example.input, item.example.reason
                )
            };
            args.push(format!("--{kind}"));
            args.push(quote(&value));
        }
    }
    match &fields.proof_allowance {
        Some(AllowanceField::Given(allowance)) => args.extend([
            "--unproven-until".into(),
            allowance.until.to_string(),
            "--unproven-reason".into(),
            quote(&allowance.reason),
        ]),
        Some(AllowanceField::Cleared(_)) => {
            args.extend(["--unproven-until".into(), "none".into()]);
        }
        None => {}
    }
    if let Some(date) = fields.review_by {
        args.extend(["--review-by".into(), date.to_string()]);
    }
    if let Some(reason) = &fields.review_note {
        args.extend(["--review-reason".into(), quote(reason)]);
    }
    if let Some(days) = fields.review_days {
        args.push("--review-days".into());
        args.push(
            days.held()
                .map_or_else(|| "default".to_string(), |days| days.to_string()),
        );
    }
    Some(())
}

/// Examples as flags, kind by kind: the inputs, then each one's path and
/// reason in the same order. Fixture examples follow the inputs.
fn example_flags(examples: &[RuleExample], args: &mut Vec<String>, append: bool) -> Option<()> {
    // Only --from-diff says which commit an example came from.
    if examples.iter().any(|example| example.escaped.is_some()) {
        return None;
    }
    let prefix = if append { "add-" } else { "" };
    for (verdict, kind) in [
        (ExampleVerdict::Flag, "flag"),
        (ExampleVerdict::Pass, "pass"),
    ] {
        let of_kind = examples
            .iter()
            .filter(|example| example.expected == verdict)
            .collect::<Vec<_>>();
        let (inputs, fixtures): (Vec<&RuleExample>, Vec<&RuleExample>) = of_kind
            .iter()
            .copied()
            .partition(|example| example.fixture.is_none());
        // Inputs come before fixtures among the reasons; the flags cannot
        // say an order that interleaves them.
        if of_kind
            .windows(2)
            .any(|pair| pair[0].fixture.is_some() && pair[1].fixture.is_none())
        {
            return None;
        }
        let with_path = inputs
            .iter()
            .filter(|example| example.path.is_some())
            .count();
        if with_path != 0 && with_path != inputs.len() {
            return None;
        }
        for example in &inputs {
            args.push(format!("--{prefix}{kind}-example"));
            args.push(quote(&example.input));
        }
        for example in &inputs {
            if let Some(path) = &example.path {
                args.push(format!("--{kind}-path"));
                args.push(quote(path));
            }
        }
        for example in &fixtures {
            args.push(format!("--{kind}-fixture"));
            args.push(quote(example.fixture.as_deref().unwrap_or_default()));
        }
        for example in inputs.iter().chain(fixtures.iter()) {
            args.push(format!("--{kind}-reason"));
            args.push(quote(&example.reason));
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_leaves_plain_words_and_single_quotes_the_rest() {
        assert_eq!(quote("rule.no-dbg"), "rule.no-dbg");
        assert_eq!(quote("src/**"), "'src/**'");
        assert_eq!(quote("it's"), "'it'\\''s'");
        assert_eq!(quote(""), "''");
    }

    #[test]
    fn a_rule_request_becomes_its_flags() {
        let request = ChangeRequest {
            kind: Some(ChangeKind::Rule),
            record_id: Some("rule.no-dbg".into()),
            content: Some("No dbg!.".into()),
            rationale: Some("Unfinished.".into()),
            rule: Some(Box::new(
                serde_json::from_value(serde_json::json!({
                    "strength": "must",
                    "enforcer": {"kind": "ast", "query": "(x) @match", "language": "rust"},
                    "paths": ["src/**"],
                    "exclude": [],
                    "examples": [
                        {"input": "dbg!(1)", "expected": "flag", "reason": "Left.", "path": "src/a.rs"},
                        {"input": "1", "expected": "pass", "reason": "Fine.", "path": "src/a.rs"}
                    ]
                }))
                .expect("fields"),
            )),
            preview: true,
            ..ChangeRequest::default()
        };
        assert_eq!(
            change_command(&request).expect("expressible"),
            "wh change --kind rule --record-id rule.no-dbg --content 'No dbg!.' --rationale Unfinished. --strength must --ast '(x) @match' --language rust --path 'src/**' --exclude none --flag-example 'dbg!(1)' --flag-path src/a.rs --flag-reason Left. --pass-example 1 --pass-path src/a.rs --pass-reason Fine. --preview"
        );
        assert_eq!(
            change_command(&ChangeRequest {
                accept: true,
                rationale: Some("Why.".into()),
                ..ChangeRequest::default()
            })
            .expect("accept"),
            "wh change --accept --rationale Why."
        );
    }

    #[test]
    fn the_hierarchy_and_a_tolerated_count_become_their_flags() {
        let hierarchy = |fields: serde_json::Value| {
            Some(Box::new(
                serde_json::from_value::<crate::service::HierarchyFields>(fields).expect("fields"),
            ))
        };
        let principle = ChangeRequest {
            kind: Some(ChangeKind::Principle),
            record_id: Some("principle.safe".into()),
            hierarchy: hierarchy(serde_json::json!({
                "campaign": "campaign.docs",
                "category": "security",
                "yields_to": [{"principle": "principle.ship", "reason": "Ship first."}]
            })),
            ..ChangeRequest::default()
        };
        assert_eq!(
            change_command(&principle).expect("expressible"),
            "wh change --kind principle --record-id principle.safe --campaign campaign.docs --category security --yields-to principle.ship --yields-reason 'Ship first.'"
        );
        let campaign = ChangeRequest {
            kind: Some(ChangeKind::Campaign),
            record_id: Some("campaign.docs".into()),
            hierarchy: hierarchy(serde_json::json!({
                "status": "retired",
                "measures": [{"rule": "rule.no-dbg", "target": 0}]
            })),
            ..ChangeRequest::default()
        };
        assert_eq!(
            change_command(&campaign).expect("expressible"),
            "wh change --kind campaign --record-id campaign.docs --status retired --measure rule.no-dbg=0"
        );
        let category = ChangeRequest {
            kind: Some(ChangeKind::Category),
            record_id: Some("security".into()),
            hierarchy: hierarchy(serde_json::json!({"owner": "@sec"})),
            ..ChangeRequest::default()
        };
        assert_eq!(
            change_command(&category).expect("expressible"),
            "wh change --kind category --record-id security --owner @sec"
        );
        let multi_owner = ChangeRequest {
            kind: Some(ChangeKind::Category),
            record_id: Some("security".into()),
            hierarchy: hierarchy(serde_json::json!({"owners": ["@a", "@b"]})),
            ..ChangeRequest::default()
        };
        assert_eq!(
            change_command(&multi_owner).expect("expressible"),
            "wh change --kind category --record-id security --owner @a --owner @b"
        );
        let cleared_owner = ChangeRequest {
            kind: Some(ChangeKind::Category),
            record_id: Some("security".into()),
            hierarchy: hierarchy(serde_json::json!({"owners": []})),
            ..ChangeRequest::default()
        };
        assert_eq!(
            change_command(&cleared_owner).expect("expressible"),
            "wh change --kind category --record-id security --owner none"
        );
        let tolerate = ChangeRequest {
            kind: Some(ChangeKind::Rule),
            record_id: Some("rule.no-dbg".into()),
            rule: Some(Box::new(
                serde_json::from_value(serde_json::json!({"strength": "tolerate", "tolerated": 4}))
                    .expect("fields"),
            )),
            ..ChangeRequest::default()
        };
        assert_eq!(
            change_command(&tolerate).expect("expressible"),
            "wh change --kind rule --record-id rule.no-dbg --strength tolerate --tolerate 4"
        );
    }
}
