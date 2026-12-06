//! `$EDITOR` handoff and structured JSON templates for drafting and editing
//! rulebook entries (purpose, campaigns, categories, principles, hard rules
//! and soft rubrics). Every saved edit becomes a `ChangeRequest` executed
//! through `CommandService` so CLI-first parity holds.

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::domain::ActorKind;
use crate::projection::page::PageView;
use crate::service::{ChangeDefinition, ChangeKind, ChangeRequest, HierarchyFields, RuleFields};

use super::book::{find_campaign, find_principle, find_rule, Page, UNCATEGORIZED_ID, UNLINKED_ID};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewRecordKind {
    Purpose,
    Campaign,
    Category,
    Principle,
    HardRule,
    SoftRubric,
}

impl NewRecordKind {
    pub const ALL: [Self; 6] = [
        Self::HardRule,
        Self::SoftRubric,
        Self::Principle,
        Self::Campaign,
        Self::Category,
        Self::Purpose,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::HardRule => "Hard rule (mechanical check: lint, formatter, AST, test, script)",
            Self::SoftRubric => "Soft rubric (3-criterion starter, judged by host)",
            Self::Principle => "Principle (with optional category and campaign)",
            Self::Campaign => "Campaign (target under the purpose, with optional measures)",
            Self::Category => "Category (tag for principles, with owner handle)",
            Self::Purpose => "Purpose (where this project is headed)",
        }
    }
}

/// Wire shape edited in `$EDITOR` and converted directly into `ChangeRequest`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditorDraft {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serves: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<ChangeDefinition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<RuleFields>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hierarchy: Option<HierarchyFields>,
}

/// Generate a crisp starter JSON buffer for `$EDITOR`.
pub fn template_for_new(kind: NewRecordKind, serves_principle: Option<&str>) -> String {
    let value = match kind {
        NewRecordKind::Purpose => json!({
            "kind": "purpose",
            "content": "What this project exists to do, in one clear sentence.",
            "rationale": "Why this purpose matters to the team."
        }),
        NewRecordKind::Campaign => json!({
            "kind": "campaign",
            "record_id": "campaign.example",
            "content": "Tangible target under the purpose.",
            "rationale": "Why this campaign matters right now.",
            "hierarchy": {
                "status": "active",
                "measures": []
            }
        }),
        NewRecordKind::Category => json!({
            "kind": "category",
            "record_id": "architecture",
            "content": "Architectural boundaries and clarity.",
            "hierarchy": {
                "owner": "@team-handle"
            }
        }),
        NewRecordKind::Principle => json!({
            "kind": "principle",
            "record_id": "principle.example",
            "content": "State the principle in plain language.",
            "rationale": "Why the team holds this principle.",
            "hierarchy": {
                "category": null,
                "campaign": null
            }
        }),
        NewRecordKind::HardRule => json!({
            "kind": "rule",
            "record_id": "rule.example",
            "content": "State what must hold in one clear sentence.",
            "rationale": "Why this rule exists (shown beside every violation).",
            "serves": serves_principle,
            "definition": {
                "type": "rule",
                "strength": "should",
                "enforcer": {
                    "kind": "ast",
                    "query": "((macro_invocation macro: (identifier) @name) @match (#eq? @name \"dbg\"))",
                    "language": "rust"
                },
                "paths": ["src/**"],
                "examples": [
                    {
                        "input": "fn f() { dbg!(1); }\n",
                        "expected": "flag",
                        "reason": "Debug macro was left in source.",
                        "path": "src/lib.rs"
                    },
                    {
                        "input": "fn f() {}\n",
                        "expected": "pass",
                        "reason": "Clean source with no debug macro.",
                        "path": "src/lib.rs"
                    }
                ]
            }
        }),
        NewRecordKind::SoftRubric => json!({
            "kind": "rule",
            "record_id": "rule.soft-example",
            "content": "State the soft standard a host judges after mechanical checks.",
            "rationale": "Why this judgment matters (never blocks; judged by host).",
            "serves": serves_principle,
            "definition": {
                "type": "rule",
                "strength": "should",
                "enforcer": {
                    "kind": "rubric",
                    "scope": "the diff",
                    "criteria": [
                        {
                            "question": "Does each new function name state what it does?",
                            "unsure": "Unsure when matching a third-party trait or wire name.",
                            "examples": [
                                {
                                    "input": "fn load_rulebook(root: &Path)",
                                    "expected": "pass",
                                    "reason": "Verb phrase naming the action and subject."
                                },
                                {
                                    "input": "fn data(p: &Path)",
                                    "expected": "flag",
                                    "reason": "Noun-only name hides behaviour."
                                }
                            ]
                        },
                        {
                            "question": "Is each new error message actionable for the caller?",
                            "unsure": "Unsure for internal unreachable invariants.",
                            "examples": [
                                {
                                    "input": "Err(\"whetstone/rulebook.json is missing; run wh init\")",
                                    "expected": "pass",
                                    "reason": "Names the missing file and the fix."
                                },
                                {
                                    "input": "Err(\"invalid\")",
                                    "expected": "flag",
                                    "reason": "Gives no context or next step."
                                }
                            ]
                        },
                        {
                            "question": "Are edge cases handled without silent fallback?",
                            "unsure": "Unsure when a caller explicitly opts into a default.",
                            "examples": [
                                {
                                    "input": "return Err(RulebookError::Invalid(err))",
                                    "expected": "pass",
                                    "reason": "Surfaces the failure explicitly."
                                },
                                {
                                    "input": "let book = load().unwrap_or_default();",
                                    "expected": "flag",
                                    "reason": "Silently masks a corrupt file as empty."
                                }
                            ]
                        }
                    ]
                },
                "paths": ["src/**"],
                "sweep": "discuss"
            }
        }),
    };
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
}

/// Pre-populate an editable JSON buffer for the currently opened notebook page.
pub fn template_for_edit(page: &PageView, current: &Page) -> Option<String> {
    let value = match current {
        Page::Contents => {
            if let Some(purpose) = page.purpose.as_ref().or(page.mission.as_ref()) {
                json!({
                    "kind": "purpose",
                    "content": purpose.statement,
                    "rationale": purpose.rationale,
                })
            } else {
                return Some(template_for_new(NewRecordKind::Purpose, None));
            }
        }
        Page::Campaign { id } => {
            let campaign = find_campaign(page, id)?;
            json!({
                "kind": "campaign",
                "record_id": campaign.id,
                "content": campaign.statement,
                "rationale": campaign.why,
                "hierarchy": {
                    "status": campaign.status,
                    "measures": campaign.measures.iter().map(|measure| json!({
                        "rule": measure.rule,
                        "target": measure.target,
                    })).collect::<Vec<_>>(),
                }
            })
        }
        Page::Category { id } => {
            if let Some(category) = page.categories.iter().find(|entry| entry.id == *id) {
                json!({
                    "kind": "category",
                    "record_id": category.id,
                    "content": category.statement,
                    "hierarchy": {
                        "owner": category.owner,
                    }
                })
            } else if id == UNCATEGORIZED_ID || id == UNLINKED_ID {
                return None;
            } else {
                json!({
                    "kind": "category",
                    "record_id": id,
                    "content": null,
                    "hierarchy": {
                        "owner": null,
                    }
                })
            }
        }
        Page::Principle { id, .. } => {
            let principle = find_principle(page, id)?;
            json!({
                "kind": "principle",
                "record_id": principle.id,
                "content": principle.statement,
                "rationale": principle.rationale,
                "definition": principle.edit.definition,
                "hierarchy": {
                    "category": principle.category,
                    "campaign": principle.campaign,
                    "yields_to": principle.yields_to.iter().map(|yielded| json!({
                        "principle": yielded.principle,
                        "reason": yielded.reason,
                    })).collect::<Vec<_>>(),
                }
            })
        }
        Page::Rule { id, .. } => {
            let rule = find_rule(page, id)?;
            json!({
                "kind": "rule",
                "record_id": rule.id,
                "content": rule.statement,
                "rationale": rule.rationale,
                "serves": rule.serves.as_ref().map(|serves| serves.id.as_str()),
                "definition": rule.edit.definition,
                "hierarchy": {
                    "campaign": rule.campaign,
                }
            })
        }
        Page::Campaigns | Page::Changelog | Page::Retired => return None,
    };
    serde_json::to_string_pretty(&value).ok()
}

/// Parse an edited JSON buffer into a `ChangeRequest` for `CommandService`.
pub fn parse_draft(
    text: &str,
    project_dir: &Path,
    actor: ActorKind,
    allow_unvalidated: bool,
) -> Result<ChangeRequest, String> {
    let draft: EditorDraft =
        serde_json::from_str(text).map_err(|error| format!("invalid JSON: {error}"))?;
    let kind = match draft.kind.as_str() {
        "purpose" | "mission" => ChangeKind::Purpose,
        "campaign" => ChangeKind::Campaign,
        "category" => ChangeKind::Category,
        "principle" => ChangeKind::Principle,
        "rule" => ChangeKind::Rule,
        other => {
            return Err(format!(
                "unknown kind '{other}' (expected purpose, campaign, category, principle or rule)"
            ))
        }
    };
    let hierarchy = draft.hierarchy.and_then(|fields| {
        if fields.is_empty() {
            None
        } else {
            Some(Box::new(fields))
        }
    });
    let rule = draft.rule.and_then(|fields| {
        if fields.is_empty() {
            None
        } else {
            Some(Box::new(fields))
        }
    });
    Ok(ChangeRequest {
        project_dir: project_dir.to_path_buf(),
        kind: Some(kind),
        record_id: draft.record_id,
        content: draft.content,
        rationale: draft.rationale,
        serves: draft.serves,
        definition: draft.definition.map(Box::new),
        rule,
        hierarchy,
        actor,
        allow_unvalidated,
        ..ChangeRequest::default()
    })
}

/// Suspend the terminal, open `$VISUAL` / `$EDITOR` on a temporary JSON file,
/// and return the new contents if modified.
pub fn open_in_editor(initial: &str) -> Result<Option<String>, String> {
    let editor = std::env::var("VISUAL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::env::var("EDITOR")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| "vi".into());
    let path = std::env::temp_dir().join(format!("whetstone-edit-{}.json", std::process::id()));
    std::fs::write(&path, initial)
        .map_err(|error| format!("could not write temporary edit file: {error}"))?;
    let mut parts = editor.split_whitespace();
    let Some(program) = parts.next() else {
        let _ = std::fs::remove_file(&path);
        return Err("EDITOR is empty".into());
    };
    let status = Command::new(program)
        .args(parts)
        .arg(&path)
        .status()
        .map_err(|error| {
            let _ = std::fs::remove_file(&path);
            format!("could not launch {program}: {error}")
        })?;
    let after = std::fs::read_to_string(&path).map_err(|error| {
        let _ = std::fs::remove_file(&path);
        format!("could not read edited file: {error}")
    })?;
    let _ = std::fs::remove_file(&path);
    if !status.success() {
        return Err(format!("{program} exited with status {status}"));
    }
    if after.trim() == initial.trim() {
        Ok(None)
    } else {
        Ok(Some(after))
    }
}
