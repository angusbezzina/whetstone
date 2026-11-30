//! The `wh change` command line equal to a change request, quoted for a
//! shell, so every action on the page names the command that does the same
//! from a terminal. Built here, never in the page.

use crate::domain::{Enforcer, ExampleVerdict, RuleExample, RuleMode, Strength, SweepClass};

use super::{BatchField, ChangeDefinition, ChangeKind, ChangeRequest, RuleFields};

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
    if let Some(kind) = request.kind {
        flag(
            "kind",
            Some(match kind {
                ChangeKind::Mission => "mission",
                ChangeKind::Principle => "principle",
                ChangeKind::Rule => "rule",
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
    if let Some(finding) = &request.from_finding {
        flag("from-finding", Some(finding));
    }
    if let Some(spec) = &request.from_diff {
        flag("from-diff", Some(spec));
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
    if request.allow_unvalidated {
        args.push("--allow-unvalidated".into());
    }
    if request.preview {
        args.push("--preview".into());
    }
    Some(args.join(" "))
}

fn definition_value(definition: &ChangeDefinition) -> Option<serde_json::Value> {
    serde_json::to_value(definition).ok()
}

fn rule_flags(fields: &RuleFields, args: &mut Vec<String>) -> Option<()> {
    let mut flag = |name: &str, value: &str| {
        args.push(format!("--{name}"));
        args.push(quote(value));
    };
    if let Some(strength) = fields.strength {
        flag(
            "strength",
            match strength {
                Strength::Must => "must",
                Strength::Should => "should",
            },
        );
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
        None => {}
    }
    for path in fields.paths.iter().flatten() {
        flag("path", path);
    }
    match fields.exclude.as_deref() {
        Some([]) => flag("exclude", "none"),
        Some(globs) => globs.iter().for_each(|glob| flag("exclude", glob)),
        None => {}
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
    if let Some(sweep) = fields.sweep {
        flag(
            "sweep-class",
            match sweep {
                SweepClass::Discuss => "discuss",
                SweepClass::ConfirmFirst => "confirm_first",
                SweepClass::DraftPr => "draft_pr",
            },
        );
    }
    if let Some(priority) = fields.sweep_priority {
        flag("sweep-priority", &priority.to_string());
    }
    match fields.sweep_unsure.as_deref() {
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
        example_flags(examples, args)?;
    }
    Some(())
}

/// Examples as flags, kind by kind: the inputs, then each one's path and
/// reason in the same order. Fixture examples follow the inputs.
fn example_flags(examples: &[RuleExample], args: &mut Vec<String>) -> Option<()> {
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
            args.push(format!("--{kind}-example"));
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
}
