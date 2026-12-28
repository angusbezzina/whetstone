//! In-TUI inline form editing, `$EDITOR` handoff, and structured JSON
//! templates for drafting and editing rulebook entries (purpose, campaigns,
//! categories, principles, hard rules and soft rubrics). Every saved edit
//! becomes a `ChangeRequest` executed through `CommandService` so CLI-first
//! parity holds.

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::domain::{
    ActorKind, AgentReach, CampaignStatus, Criterion, EditBudget, Enforcer, ExampleVerdict,
    OrDefault, RuleExample, Strength, WhenFlagged,
};
use crate::projection::page::PageView;
use crate::service::{
    BatchField, ChangeDefinition, ChangeKind, ChangeRequest, HierarchyFields, RuleFields,
};

use super::book::{find_campaign, find_principle, find_rule, Page, UNCATEGORIZED_ID, UNLINKED_ID};

/// What an active inline form editor is creating or modifying.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorTarget {
    Purpose,
    Principle { id: String },
    Rule { id: String },
    Category { id: String },
    Campaign { id: String },
    NewPrinciple,
    NewCategory,
    NewCampaign,
    NewHardRule { serves: Option<String> },
    NewSoftRubric { serves: Option<String> },
}

/// One labeled editable text field inside the inline form block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormField {
    pub key: &'static str,
    pub label: String,
    pub hint: String,
    pub value: String,
    /// Original value when the form opened (for detecting whether optional
    /// fields like `exclude` or enforcer details were explicitly changed).
    pub initial: String,
    /// Character index (not byte index) of the caret within `value`.
    pub cursor: usize,
    pub required: bool,
}

impl FormField {
    pub fn new(
        key: &'static str,
        label: impl Into<String>,
        hint: impl Into<String>,
        value: impl Into<String>,
        required: bool,
    ) -> Self {
        let value = value.into();
        let cursor = value.chars().count();
        Self {
            key,
            label: label.into(),
            hint: hint.into(),
            initial: value.clone(),
            value,
            cursor,
            required,
        }
    }

    pub fn char_len(&self) -> usize {
        self.value.chars().count()
    }

    fn byte_index(&self, char_idx: usize) -> usize {
        self.value
            .char_indices()
            .nth(char_idx)
            .map_or(self.value.len(), |(idx, _)| idx)
    }

    pub fn insert_char(&mut self, ch: char) {
        let pos = self.cursor.min(self.char_len());
        let byte_idx = self.byte_index(pos);
        self.value.insert(byte_idx, ch);
        self.cursor = pos + 1;
    }

    pub fn backspace(&mut self) {
        let pos = self.cursor.min(self.char_len());
        if pos == 0 {
            return;
        }
        let start = self.byte_index(pos - 1);
        let end = self.byte_index(pos);
        self.value.replace_range(start..end, "");
        self.cursor = pos - 1;
    }

    pub fn delete(&mut self) {
        let len = self.char_len();
        let pos = self.cursor.min(len);
        if pos >= len {
            return;
        }
        let start = self.byte_index(pos);
        let end = self.byte_index(pos + 1);
        self.value.replace_range(start..end, "");
    }

    pub fn move_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn move_right(&mut self) {
        let len = self.char_len();
        self.cursor = (self.cursor + 1).min(len);
    }

    pub fn move_home(&mut self) {
        self.cursor = 0;
    }

    pub fn move_end(&mut self) {
        self.cursor = self.char_len();
    }

    pub fn clear(&mut self) {
        self.value.clear();
        self.cursor = 0;
    }

    pub fn delete_prev_word(&mut self) {
        let pos = self.cursor.min(self.char_len());
        if pos == 0 {
            return;
        }
        let chars: Vec<char> = self.value.chars().collect();
        let mut new_pos = pos;
        while new_pos > 0 && chars[new_pos - 1].is_whitespace() {
            new_pos -= 1;
        }
        while new_pos > 0 && !chars[new_pos - 1].is_whitespace() {
            new_pos -= 1;
        }
        let start = self.byte_index(new_pos);
        let end = self.byte_index(pos);
        self.value.replace_range(start..end, "");
        self.cursor = new_pos;
    }

    pub fn trimmed(&self) -> &str {
        self.value.trim()
    }

    pub fn changed(&self) -> bool {
        self.value.trim() != self.initial.trim()
    }
}

/// Active state for the in-TUI structured inline editor block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineEditorState {
    pub title: String,
    pub subtitle: Option<String>,
    pub target: EditorTarget,
    pub fields: Vec<FormField>,
    pub active: usize,
    /// Optional raw JSON template for power users opting into `Ctrl+O` (`$EDITOR`).
    pub raw_editor_initial: Option<String>,
}

impl InlineEditorState {
    pub fn field(&self, key: &str) -> Option<&FormField> {
        self.fields.iter().find(|f| f.key == key)
    }

    pub fn active_field_mut(&mut self) -> Option<&mut FormField> {
        self.fields.get_mut(self.active)
    }

    pub fn next_field(&mut self) {
        if !self.fields.is_empty() {
            self.active = (self.active + 1) % self.fields.len();
        }
    }

    pub fn prev_field(&mut self) {
        if !self.fields.is_empty() {
            self.active = (self.active + self.fields.len() - 1) % self.fields.len();
        }
    }

    pub fn step_down(&mut self) {
        if self.active + 1 < self.fields.len() {
            self.active += 1;
        }
    }

    pub fn step_up(&mut self) {
        self.active = self.active.saturating_sub(1);
    }
}

/// Result of converting an `InlineEditorState` into a `CommandService` change.
pub struct InlineSavePlan {
    pub request: ChangeRequest,
    pub success_note: String,
    /// Record id to navigate to after saving (for newly created entries or
    /// principles whose category changed).
    pub navigate_record: Option<String>,
    /// Category id to navigate to after creating a new category.
    pub navigate_category: Option<String>,
}

/// Build an inline form editor for the currently opened page, or `None` for
/// read-only summary pages (`Campaigns`, `Changelog`, `Retired`, synthetic categories).
pub fn inline_editor_for_page(page: &PageView, current: &Page) -> Option<InlineEditorState> {
    let raw = template_for_edit(page, current);
    match current {
        Page::Contents => {
            let purpose = page.purpose.as_ref().or(page.mission.as_ref());
            let title = if purpose.is_some() {
                "Edit Mission".into()
            } else {
                "Set Mission".into()
            };
            let statement = purpose.map(|p| p.statement.clone()).unwrap_or_default();
            let rationale = purpose
                .and_then(|p| p.rationale.clone())
                .unwrap_or_default();
            Some(InlineEditorState {
                title,
                subtitle: None,
                target: EditorTarget::Purpose,
                fields: vec![
                    FormField::new(
                        "statement",
                        "Mission",
                        "What this project exists to do, in one clear sentence.",
                        statement,
                        true,
                    ),
                    FormField::new(
                        "rationale",
                        "Rationale",
                        "Optional: why this mission matters to the team (leave blank to omit).",
                        rationale,
                        false,
                    ),
                ],
                active: 0,
                raw_editor_initial: raw,
            })
        }
        Page::Principle { id, .. } => {
            let p = find_principle(page, id)?;
            Some(InlineEditorState {
                title: format!("Edit Principle · {}", p.id),
                subtitle: None,
                target: EditorTarget::Principle { id: p.id.clone() },
                fields: vec![
                    FormField::new(
                        "statement",
                        "Statement",
                        "State the principle in plain language.",
                        p.statement.clone(),
                        true,
                    ),
                    FormField::new(
                        "rationale",
                        "Rationale",
                        "Optional: why the team holds this principle.",
                        p.rationale.clone().unwrap_or_default(),
                        false,
                    ),
                    FormField::new(
                        "category",
                        "Category",
                        "Optional category id (e.g. clarity). Leave blank for uncategorized.",
                        p.category.clone().unwrap_or_default(),
                        false,
                    ),
                    FormField::new(
                        "campaign",
                        "Campaign",
                        "Optional campaign id (e.g. campaign.zero-dbg). Leave blank for none.",
                        p.campaign.clone().unwrap_or_default(),
                        false,
                    ),
                ],
                active: 0,
                raw_editor_initial: raw,
            })
        }
        Page::Rule { id, .. } => {
            let r = find_rule(page, id)?;
            let def: Option<ChangeDefinition> =
                serde_json::from_value(r.edit.definition.clone()).ok();
            let explicit_exclude = match &def {
                Some(ChangeDefinition::Rule {
                    exclude: Some(list),
                    ..
                }) => list
                    .iter()
                    .map(|entry| entry.glob.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => String::new(),
            };
            let mut fields = vec![
                FormField::new(
                    "statement",
                    "Statement",
                    "What must hold, in one clear sentence.",
                    r.statement.clone(),
                    true,
                ),
                FormField::new(
                    "rationale",
                    "Rationale",
                    "Why this rule exists (shown beside every violation).",
                    r.rationale.clone(),
                    true,
                ),
                FormField::new(
                    "paths",
                    "Scope (paths)",
                    "Comma-separated globs (e.g. src/**, tests/**). Leave blank for whole repo.",
                    r.paths.join(", "),
                    false,
                ),
                FormField::new(
                    "exclude",
                    "Except (exclude)",
                    "Comma-separated excluded globs (e.g. **/generated/**). Leave blank for default.",
                    explicit_exclude,
                    false,
                ),
            ];

            if let Some(ChangeDefinition::Rule { enforcer, .. }) = &def {
                match enforcer {
                    Enforcer::Ast { query, language } => {
                        fields.push(FormField::new(
                            "ast_query",
                            "AST Query",
                            "Tree-sitter S-expression query; a match flags a violation.",
                            query.clone(),
                            true,
                        ));
                        fields.push(FormField::new(
                            "ast_language",
                            "Language",
                            "Parser language (e.g. rust, typescript, python).",
                            language.clone().unwrap_or_default(),
                            false,
                        ));
                    }
                    Enforcer::Lint { tool, code } => {
                        fields.push(FormField::new(
                            "lint_tool",
                            "Linter Tool",
                            "Native linter tool or command (e.g. clippy, ruff, eslint).",
                            tool.clone(),
                            true,
                        ));
                        fields.push(FormField::new(
                            "lint_code",
                            "Lint Code",
                            "Specific lint rule or diagnostic code.",
                            code.clone(),
                            true,
                        ));
                    }
                    Enforcer::Formatter { tool } => {
                        fields.push(FormField::new(
                            "fmt_tool",
                            "Formatter Tool",
                            "Formatter in check mode (e.g. rustfmt, prettier).",
                            tool.clone(),
                            true,
                        ));
                    }
                    Enforcer::Test { command } => {
                        fields.push(FormField::new(
                            "command",
                            "Test Command",
                            "Command run without a shell.",
                            command.clone(),
                            true,
                        ));
                    }
                    Enforcer::Validator { command } => {
                        fields.push(FormField::new(
                            "command",
                            "Check Command",
                            "Validator command or whetstone/checks/ script.",
                            command.clone(),
                            true,
                        ));
                    }
                    Enforcer::Rubric { scope, .. } => {
                        fields.push(FormField::new(
                            "rubric_scope",
                            "Rubric Scope",
                            "What of a change this rubric judges (e.g. the diff, new public APIs).",
                            scope.clone(),
                            true,
                        ));
                    }
                }
            }

            fields.push(FormField::new(
                "campaign",
                "Campaign",
                "Optional campaign id (leave blank for none).",
                r.campaign.clone().unwrap_or_default(),
                false,
            ));

            if r.validation != "soft" {
                // An inherited value shows as `default`, so saving the form
                // unchanged keeps it inherited.
                let own = |own: bool, value: String| if own { value } else { "default".into() };
                let flagged = &r.when_flagged;
                fields.push(FormField::new(
                    "agents_may",
                    "Agents may",
                    "discuss, confirm_first, draft_pr, merge, or default to inherit.",
                    own(
                        flagged.from.agents_may.is_own(),
                        flagged.agents_may.to_string(),
                    ),
                    false,
                ));
                fields.push(FormField::new(
                    "edit_budget",
                    "Edit budget",
                    "flagged_lines_only, same_file_mechanical, delete_symbol, cross_file, or default to inherit.",
                    own(flagged.from.edit_budget.is_own(), flagged.edit_budget.to_string()),
                    false,
                ));
                fields.push(FormField::new(
                    "priority",
                    "Priority",
                    "0 (most urgent) to 4 (lowest), or default to inherit.",
                    own(flagged.from.priority.is_own(), flagged.priority.to_string()),
                    false,
                ));
                fields.push(FormField::new(
                    "batch",
                    "Batch",
                    "none, by-file, or by-crate.",
                    flagged.batch.unwrap_or("none").to_string(),
                    false,
                ));
            }

            let subtitle = if r.validation == "soft" {
                Some("Tip: press Esc, then Enter on any checklist item to edit criteria.".into())
            } else {
                Some(
                    "Strength (S), when flagged (W), and principle link (V) also have quick pickers on the rule page."
                        .into(),
                )
            };

            Some(InlineEditorState {
                title: format!("Edit Rule · {}", r.id),
                subtitle,
                target: EditorTarget::Rule { id: r.id.clone() },
                fields,
                active: 0,
                raw_editor_initial: raw,
            })
        }
        Page::Category { id } => {
            if id == UNCATEGORIZED_ID || id == UNLINKED_ID {
                return None;
            }
            let existing = page.categories.iter().find(|entry| entry.id == *id);
            Some(InlineEditorState {
                title: format!("Edit Category · {id}"),
                subtitle: None,
                target: EditorTarget::Category { id: id.clone() },
                fields: vec![
                    FormField::new(
                        "statement",
                        "Description",
                        "Optional summary of what belongs in this category.",
                        existing
                            .and_then(|c| c.statement.clone())
                            .unwrap_or_default(),
                        false,
                    ),
                    FormField::new(
                        "owners",
                        "Owners",
                        "Optional comma-separated owner handles (e.g. @alice, @bob); any one may answer. Leave blank to clear.",
                        existing.map(|c| c.owners.join(", ")).unwrap_or_default(),
                        false,
                    ),
                ],
                active: 0,
                raw_editor_initial: raw,
            })
        }
        Page::Campaign { id } => {
            let camp = find_campaign(page, id)?;
            Some(InlineEditorState {
                title: format!("Edit Campaign · {}", camp.id),
                subtitle: None,
                target: EditorTarget::Campaign {
                    id: camp.id.clone(),
                },
                fields: vec![
                    FormField::new(
                        "statement",
                        "Statement",
                        "Tangible target under the purpose.",
                        camp.statement.clone(),
                        true,
                    ),
                    FormField::new(
                        "rationale",
                        "Rationale",
                        "Why this campaign matters right now.",
                        camp.why.clone(),
                        true,
                    ),
                    FormField::new(
                        "status",
                        "Status",
                        "active or retired.",
                        camp.status.to_string(),
                        true,
                    ),
                ],
                active: 0,
                raw_editor_initial: raw,
            })
        }
        Page::Campaigns
        | Page::Changelog
        | Page::Retired
        | Page::Defaults
        | Page::Script { .. } => None,
    }
}

/// Build an inline form editor for creating a new rulebook entry.
pub fn inline_editor_for_new(
    kind: NewRecordKind,
    page: &PageView,
    serves_principle: Option<&str>,
) -> InlineEditorState {
    let raw = Some(template_for_new(kind, serves_principle));
    match kind {
        NewRecordKind::Purpose => inline_editor_for_page(page, &Page::Contents)
            .expect("home purpose inline editor is always available"),
        NewRecordKind::Principle => InlineEditorState {
            title: "New Principle".into(),
            subtitle: None,
            target: EditorTarget::NewPrinciple,
            fields: vec![
                FormField::new(
                    "record_id",
                    "Record ID",
                    "Lowercase id starting with 'principle.' (e.g. principle.clear-errors).",
                    "principle.",
                    true,
                ),
                FormField::new(
                    "statement",
                    "Statement",
                    "State the principle in plain language.",
                    "",
                    true,
                ),
                FormField::new(
                    "rationale",
                    "Rationale",
                    "Optional: why the team holds this principle.",
                    "",
                    false,
                ),
                FormField::new(
                    "category",
                    "Category",
                    "Optional category id (leave blank for uncategorized).",
                    "",
                    false,
                ),
                FormField::new(
                    "campaign",
                    "Campaign",
                    "Optional campaign id (leave blank for none).",
                    "",
                    false,
                ),
            ],
            active: 0,
            raw_editor_initial: raw,
        },
        NewRecordKind::Category => InlineEditorState {
            title: "New Category".into(),
            subtitle: None,
            target: EditorTarget::NewCategory,
            fields: vec![
                FormField::new(
                    "record_id",
                    "Category ID",
                    "Short lowercase tag (e.g. architecture, reliability, clarity).",
                    "",
                    true,
                ),
                FormField::new(
                    "statement",
                    "Description",
                    "Optional summary of what belongs in this category.",
                    "",
                    false,
                ),
                FormField::new(
                    "owners",
                    "Owners",
                    "Optional comma-separated owner handles (e.g. @alice, @bob); any one may answer.",
                    "",
                    false,
                ),
            ],
            active: 0,
            raw_editor_initial: raw,
        },
        NewRecordKind::Campaign => InlineEditorState {
            title: "New Campaign".into(),
            subtitle: None,
            target: EditorTarget::NewCampaign,
            fields: vec![
                FormField::new(
                    "record_id",
                    "Campaign ID",
                    "Lowercase id starting with 'campaign.' (e.g. campaign.zero-dbg).",
                    "campaign.",
                    true,
                ),
                FormField::new(
                    "statement",
                    "Statement",
                    "Tangible target under the purpose.",
                    "",
                    true,
                ),
                FormField::new(
                    "rationale",
                    "Rationale",
                    "Why this campaign matters right now.",
                    "",
                    true,
                ),
            ],
            active: 0,
            raw_editor_initial: raw,
        },
        NewRecordKind::SoftRubric => InlineEditorState {
            title: "New Soft Rubric Rule".into(),
            subtitle: Some(
                "Creates a 3-criterion starter rubric you can customize right on the rule page."
                    .into(),
            ),
            target: EditorTarget::NewSoftRubric {
                serves: serves_principle.map(str::to_string),
            },
            fields: vec![
                FormField::new(
                    "record_id",
                    "Rule ID",
                    "Lowercase id starting with 'rule.' (e.g. rule.clear-names).",
                    "rule.",
                    true,
                ),
                FormField::new(
                    "statement",
                    "Statement",
                    "State the soft standard a host judges after mechanical checks.",
                    "",
                    true,
                ),
                FormField::new(
                    "rationale",
                    "Rationale",
                    "Why this judgment matters (never blocks; judged by host).",
                    "",
                    true,
                ),
                FormField::new(
                    "paths",
                    "Scope (paths)",
                    "Comma-separated globs (e.g. src/**).",
                    "src/**",
                    false,
                ),
                FormField::new(
                    "rubric_scope",
                    "Rubric Scope",
                    "What of a change this rubric judges (e.g. the diff, new public APIs).",
                    "the diff",
                    true,
                ),
            ],
            active: 0,
            raw_editor_initial: raw,
        },
        NewRecordKind::HardRule => InlineEditorState {
            title: "New Hard Rule".into(),
            subtitle: Some(
                "Starts as 'should'; press Ctrl+O anytime for full JSON template in $EDITOR."
                    .into(),
            ),
            target: EditorTarget::NewHardRule {
                serves: serves_principle.map(str::to_string),
            },
            fields: vec![
                FormField::new(
                    "record_id",
                    "Rule ID",
                    "Lowercase id starting with 'rule.' (e.g. rule.no-dbg).",
                    "rule.",
                    true,
                ),
                FormField::new(
                    "statement",
                    "Statement",
                    "State what must hold in one clear sentence.",
                    "",
                    true,
                ),
                FormField::new(
                    "rationale",
                    "Rationale",
                    "Why this rule exists (shown beside every violation).",
                    "",
                    true,
                ),
                FormField::new(
                    "check_kind",
                    "Check Kind",
                    "ast, lint, formatter, test, or validator.",
                    "ast",
                    true,
                ),
                FormField::new(
                    "check_spec",
                    "Check Target",
                    "AST query; lint as tool:code (e.g. clippy:dead_code); formatter tool; or command.",
                    "",
                    true,
                ),
                FormField::new(
                    "language",
                    "Language",
                    "Optional parser language for AST checks (e.g. rust, typescript, python).",
                    "",
                    false,
                ),
                FormField::new(
                    "paths",
                    "Scope (paths)",
                    "Comma-separated globs (e.g. src/**).",
                    "src/**",
                    false,
                ),
                FormField::new(
                    "flag_example",
                    "Flag Example",
                    "Optional code snippet this rule should flag.",
                    "",
                    false,
                ),
                FormField::new(
                    "pass_example",
                    "Pass Example",
                    "Optional code snippet this rule should pass.",
                    "",
                    false,
                ),
            ],
            active: 0,
            raw_editor_initial: raw,
        },
    }
}

fn split_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn starter_rubric_criteria() -> Vec<Criterion> {
    vec![
        Criterion {
            question: "Does each new function name state what it does?".into(),
            unsure: Some("Unsure when matching a third-party trait or wire name.".into()),
            examples: vec![
                RuleExample {
                    input: "fn load_rulebook(root: &Path)".into(),
                    expected: ExampleVerdict::Pass,
                    reason: "Verb phrase naming the action and subject.".into(),
                    path: None,
                    fixture: None,
                    escaped: None,
                },
                RuleExample {
                    input: "fn data(p: &Path)".into(),
                    expected: ExampleVerdict::Flag,
                    reason: "Noun-only name hides behaviour.".into(),
                    path: None,
                    fixture: None,
                    escaped: None,
                },
            ],
        },
        Criterion {
            question: "Is each new error message actionable for the caller?".into(),
            unsure: Some("Unsure for internal unreachable invariants.".into()),
            examples: vec![
                RuleExample {
                    input: "Err(\"whetstone/rulebook.json is missing; run wh init\")".into(),
                    expected: ExampleVerdict::Pass,
                    reason: "Names the missing file and the fix.".into(),
                    path: None,
                    fixture: None,
                    escaped: None,
                },
                RuleExample {
                    input: "Err(\"invalid\")".into(),
                    expected: ExampleVerdict::Flag,
                    reason: "Gives no context or next step.".into(),
                    path: None,
                    fixture: None,
                    escaped: None,
                },
            ],
        },
        Criterion {
            question: "Are edge cases handled without silent fallback?".into(),
            unsure: Some("Unsure when a caller explicitly opts into a default.".into()),
            examples: vec![
                RuleExample {
                    input: "return Err(RulebookError::Invalid(err))".into(),
                    expected: ExampleVerdict::Pass,
                    reason: "Surfaces the failure explicitly.".into(),
                    path: None,
                    fixture: None,
                    escaped: None,
                },
                RuleExample {
                    input: "let book = load().unwrap_or_default();".into(),
                    expected: ExampleVerdict::Flag,
                    reason: "Silently masks a corrupt file as empty.".into(),
                    path: None,
                    fixture: None,
                    escaped: None,
                },
            ],
        },
    ]
}

/// Convert the inline editor's fields into a validated `ChangeRequest`.
pub fn build_inline_change(
    state: &InlineEditorState,
    page: &PageView,
    project_dir: &Path,
    actor: ActorKind,
) -> Result<InlineSavePlan, (usize, String)> {
    for (idx, field) in state.fields.iter().enumerate() {
        if field.required && field.trimmed().is_empty() {
            return Err((idx, format!("{} is required.", field.label)));
        }
    }

    let val = |key: &str| -> String {
        state
            .field(key)
            .map(|f| f.trimmed().to_string())
            .unwrap_or_default()
    };
    let field_idx = |key: &str| -> usize {
        state
            .fields
            .iter()
            .position(|f| f.key == key)
            .unwrap_or(state.active)
    };

    match &state.target {
        EditorTarget::Purpose => {
            let statement = val("statement");
            let rationale = val("rationale");
            Ok(InlineSavePlan {
                request: ChangeRequest {
                    project_dir: project_dir.to_path_buf(),
                    kind: Some(ChangeKind::Purpose),
                    content: Some(statement),
                    rationale: (!rationale.is_empty()).then_some(rationale),
                    actor,
                    ..ChangeRequest::default()
                },
                success_note:
                    "Saved mission draft in whetstone/rulebook.json (press P to review/accept)."
                        .into(),
                navigate_record: None,
                navigate_category: None,
            })
        }
        EditorTarget::Principle { id } => {
            let existing = find_principle(page, id);
            let statement = val("statement");
            let rationale = val("rationale");
            let cat_val = val("category");
            let camp_val = val("campaign");

            let prev_cat = existing.and_then(|p| p.category.as_deref());
            let prev_camp = existing.and_then(|p| p.campaign.as_deref());

            let category = if !cat_val.is_empty() {
                Some(cat_val)
            } else if prev_cat.is_some() {
                Some("none".into())
            } else {
                None
            };
            let campaign = if !camp_val.is_empty() {
                Some(camp_val)
            } else if prev_camp.is_some() {
                Some("none".into())
            } else {
                None
            };

            // Preserve pack provenance (`principle` / `pstack`) while letting
            // `request.rationale` carry the newly edited (or cleared) rationale.
            let definition = existing.and_then(|p| {
                serde_json::from_value::<ChangeDefinition>(p.edit.definition.clone())
                    .ok()
                    .map(|mut def| {
                        if let ChangeDefinition::Principle {
                            rationale: def_rat, ..
                        } = &mut def
                        {
                            *def_rat = None;
                        }
                        Box::new(def)
                    })
            });

            let hierarchy = HierarchyFields {
                category,
                campaign,
                ..HierarchyFields::default()
            };

            Ok(InlineSavePlan {
                request: ChangeRequest {
                    project_dir: project_dir.to_path_buf(),
                    kind: Some(ChangeKind::Principle),
                    record_id: Some(id.clone()),
                    content: Some(statement),
                    rationale: (!rationale.is_empty()).then_some(rationale),
                    definition,
                    hierarchy: (!hierarchy.is_empty()).then(|| Box::new(hierarchy)),
                    actor,
                    ..ChangeRequest::default()
                },
                success_note: format!(
                    "Saved draft for {id} in whetstone/rulebook.json (press P to review/accept)."
                ),
                navigate_record: Some(id.clone()),
                navigate_category: None,
            })
        }
        EditorTarget::Rule { id } => {
            let Some(existing) = find_rule(page, id) else {
                return Err((0, format!("Rule {id} was not found.")));
            };
            let statement = val("statement");
            let rationale = val("rationale");
            let paths = split_csv(&val("paths"));

            let mut rule_fields = RuleFields {
                paths: Some(paths),
                ..RuleFields::default()
            };

            if let Some(ex_field) = state.field("exclude") {
                if ex_field.changed() {
                    rule_fields.exclude = Some(
                        split_csv(ex_field.trimmed())
                            .into_iter()
                            .map(Into::into)
                            .collect(),
                    );
                }
            }

            // Reconstruct enforcer only when one of its inline fields changed.
            if let Ok(ChangeDefinition::Rule {
                enforcer: existing_enforcer,
                ..
            }) = serde_json::from_value::<ChangeDefinition>(existing.edit.definition.clone())
            {
                let updated_enforcer = match existing_enforcer {
                    Enforcer::Ast { .. } => {
                        let q = state.field("ast_query");
                        let l = state.field("ast_language");
                        if q.is_some_and(FormField::changed) || l.is_some_and(FormField::changed) {
                            let lang = val("ast_language");
                            Some(Enforcer::Ast {
                                query: val("ast_query"),
                                language: (!lang.is_empty()).then_some(lang),
                            })
                        } else {
                            None
                        }
                    }
                    Enforcer::Lint { .. } => {
                        let t = state.field("lint_tool");
                        let c = state.field("lint_code");
                        if t.is_some_and(FormField::changed) || c.is_some_and(FormField::changed) {
                            Some(Enforcer::Lint {
                                tool: val("lint_tool"),
                                code: val("lint_code"),
                            })
                        } else {
                            None
                        }
                    }
                    Enforcer::Formatter { .. } => {
                        if state.field("fmt_tool").is_some_and(FormField::changed) {
                            Some(Enforcer::Formatter {
                                tool: val("fmt_tool"),
                            })
                        } else {
                            None
                        }
                    }
                    Enforcer::Test { .. } => {
                        if state.field("command").is_some_and(FormField::changed) {
                            Some(Enforcer::Test {
                                command: val("command"),
                            })
                        } else {
                            None
                        }
                    }
                    Enforcer::Validator { .. } => {
                        if state.field("command").is_some_and(FormField::changed) {
                            Some(Enforcer::Validator {
                                command: val("command"),
                            })
                        } else {
                            None
                        }
                    }
                    Enforcer::Rubric {
                        criteria,
                        graduated,
                        calibration,
                        ..
                    } => {
                        if state.field("rubric_scope").is_some_and(FormField::changed) {
                            Some(Enforcer::Rubric {
                                scope: val("rubric_scope"),
                                criteria,
                                graduated,
                                calibration,
                            })
                        } else {
                            None
                        }
                    }
                };
                rule_fields.enforcer = updated_enforcer;
            }

            if let Some(class_field) = state.field("agents_may") {
                if class_field.changed() {
                    let parsed =
                        match class_field.trimmed().to_ascii_lowercase().as_str() {
                            "discuss" => OrDefault::Value(AgentReach::Discuss),
                            "confirm_first" => OrDefault::Value(AgentReach::ConfirmFirst),
                            "draft_pr" => OrDefault::Value(AgentReach::DraftPr),
                            "merge" => OrDefault::Value(AgentReach::Merge),
                            "default" => OrDefault::DEFAULT,
                            _ => return Err((
                                field_idx("agents_may"),
                                "Agents may must be discuss, confirm_first, draft_pr, merge, or default."
                                    .into(),
                            )),
                        };
                    rule_fields.agents_may = Some(parsed);
                }
            }

            if let Some(budget_field) = state.field("edit_budget") {
                if budget_field.changed() {
                    let raw = budget_field.trimmed().to_ascii_lowercase();
                    if !raw.is_empty() {
                        let parsed = match raw.as_str() {
                            "flagged_lines_only" => OrDefault::Value(EditBudget::FlaggedLinesOnly),
                            "same_file_mechanical" => {
                                OrDefault::Value(EditBudget::SameFileMechanical)
                            }
                            "delete_symbol" => OrDefault::Value(EditBudget::DeleteSymbol),
                            "cross_file" => OrDefault::Value(EditBudget::CrossFile),
                            "default" => OrDefault::DEFAULT,
                            _ => {
                                return Err((
                                    field_idx("edit_budget"),
                                    "Edit budget must be flagged_lines_only, same_file_mechanical, delete_symbol, cross_file, or default."
                                        .into(),
                                ))
                            }
                        };
                        rule_fields.edit_budget = Some(parsed);
                    }
                }
            }

            if let Some(priority_field) = state.field("priority") {
                if priority_field.changed() {
                    let invalid = || {
                        (
                            field_idx("priority"),
                            "Priority must be a whole number from 0 to 4, or default.".into(),
                        )
                    };
                    let parsed = match priority_field.trimmed() {
                        "default" => OrDefault::DEFAULT,
                        raw => OrDefault::Value(
                            raw.parse::<u8>()
                                .ok()
                                .filter(|priority| *priority <= crate::domain::MAX_PRIORITY)
                                .ok_or_else(invalid)?,
                        ),
                    };
                    rule_fields.priority = Some(parsed);
                }
            }

            if let Some(batch_field) = state.field("batch") {
                if batch_field.changed() {
                    let parsed = match batch_field.trimmed().to_ascii_lowercase().as_str() {
                        "" | "none" => BatchField::None,
                        "by-file" => BatchField::ByFile,
                        "by-crate" => BatchField::ByCrate,
                        _ => {
                            return Err((
                                field_idx("batch"),
                                "Batch must be none, by-file, or by-crate.".into(),
                            ))
                        }
                    };
                    rule_fields.batch = Some(parsed);
                }
            }

            let camp_val = val("campaign");
            let campaign = if !camp_val.is_empty() {
                Some(camp_val)
            } else if existing.campaign.is_some() {
                Some("none".into())
            } else {
                None
            };
            let hierarchy = HierarchyFields {
                campaign,
                ..HierarchyFields::default()
            };

            Ok(InlineSavePlan {
                request: ChangeRequest {
                    project_dir: project_dir.to_path_buf(),
                    kind: Some(ChangeKind::Rule),
                    record_id: Some(id.clone()),
                    content: Some(statement),
                    rationale: Some(rationale),
                    rule: Some(Box::new(rule_fields)),
                    hierarchy: (!hierarchy.is_empty()).then(|| Box::new(hierarchy)),
                    actor,
                    ..ChangeRequest::default()
                },
                success_note: format!(
                    "Saved draft for {id} in whetstone/rulebook.json (press P to review/accept)."
                ),
                navigate_record: None,
                navigate_category: None,
            })
        }
        EditorTarget::Category { id } => {
            let existing = page.categories.iter().find(|c| c.id == *id);
            let statement = val("statement");
            let parsed_owners = parse_owners_input(&val("owners"));
            let owners = if !parsed_owners.is_empty() {
                Some(parsed_owners)
            } else if existing.is_some_and(|c| !c.owners.is_empty()) {
                Some(Vec::new())
            } else {
                None
            };
            let hierarchy = HierarchyFields {
                owners,
                ..HierarchyFields::default()
            };
            Ok(InlineSavePlan {
                request: ChangeRequest {
                    project_dir: project_dir.to_path_buf(),
                    kind: Some(ChangeKind::Category),
                    record_id: Some(id.clone()),
                    content: (!statement.is_empty()).then_some(statement),
                    hierarchy: (!hierarchy.is_empty()).then(|| Box::new(hierarchy)),
                    actor,
                    ..ChangeRequest::default()
                },
                success_note: format!(
                    "Saved draft for category {id} in whetstone/rulebook.json (press P to review/accept)."
                ),
                navigate_record: None,
                navigate_category: None,
            })
        }
        EditorTarget::Campaign { id } => {
            let statement = val("statement");
            let rationale = val("rationale");
            let status_raw = val("status").to_ascii_lowercase();
            let status = match status_raw.as_str() {
                "active" => CampaignStatus::Active,
                "retired" => CampaignStatus::Retired,
                _ => {
                    return Err((
                        field_idx("status"),
                        "Status must be 'active' or 'retired'.".into(),
                    ))
                }
            };
            let hierarchy = HierarchyFields {
                status: Some(status),
                ..HierarchyFields::default()
            };
            Ok(InlineSavePlan {
                request: ChangeRequest {
                    project_dir: project_dir.to_path_buf(),
                    kind: Some(ChangeKind::Campaign),
                    record_id: Some(id.clone()),
                    content: Some(statement),
                    rationale: Some(rationale),
                    hierarchy: Some(Box::new(hierarchy)),
                    actor,
                    ..ChangeRequest::default()
                },
                success_note: format!(
                    "Saved draft for {id} in whetstone/rulebook.json (press P to review/accept)."
                ),
                navigate_record: None,
                navigate_category: None,
            })
        }
        EditorTarget::NewPrinciple => {
            let id = val("record_id");
            let statement = val("statement");
            let rationale = val("rationale");
            let cat_val = val("category");
            let camp_val = val("campaign");
            let hierarchy = HierarchyFields {
                category: (!cat_val.is_empty()).then_some(cat_val),
                campaign: (!camp_val.is_empty()).then_some(camp_val),
                ..HierarchyFields::default()
            };
            Ok(InlineSavePlan {
                request: ChangeRequest {
                    project_dir: project_dir.to_path_buf(),
                    kind: Some(ChangeKind::Principle),
                    record_id: Some(id.clone()),
                    content: Some(statement),
                    rationale: (!rationale.is_empty()).then_some(rationale),
                    hierarchy: (!hierarchy.is_empty()).then(|| Box::new(hierarchy)),
                    actor,
                    ..ChangeRequest::default()
                },
                success_note: format!(
                    "Drafted {id} in whetstone/rulebook.json (press P to review/accept)."
                ),
                navigate_record: Some(id),
                navigate_category: None,
            })
        }
        EditorTarget::NewCategory => {
            let id = val("record_id");
            let statement = val("statement");
            let parsed_owners = parse_owners_input(&val("owners"));
            let hierarchy = HierarchyFields {
                owners: (!parsed_owners.is_empty()).then_some(parsed_owners),
                ..HierarchyFields::default()
            };
            Ok(InlineSavePlan {
                request: ChangeRequest {
                    project_dir: project_dir.to_path_buf(),
                    kind: Some(ChangeKind::Category),
                    record_id: Some(id.clone()),
                    content: (!statement.is_empty()).then_some(statement),
                    hierarchy: (!hierarchy.is_empty()).then(|| Box::new(hierarchy)),
                    actor,
                    ..ChangeRequest::default()
                },
                success_note: format!(
                    "Drafted category {id} in whetstone/rulebook.json (press P to review/accept)."
                ),
                navigate_record: None,
                navigate_category: Some(id),
            })
        }
        EditorTarget::NewCampaign => {
            let id = val("record_id");
            let statement = val("statement");
            let rationale = val("rationale");
            let hierarchy = HierarchyFields {
                status: Some(CampaignStatus::Active),
                ..HierarchyFields::default()
            };
            Ok(InlineSavePlan {
                request: ChangeRequest {
                    project_dir: project_dir.to_path_buf(),
                    kind: Some(ChangeKind::Campaign),
                    record_id: Some(id.clone()),
                    content: Some(statement),
                    rationale: Some(rationale),
                    hierarchy: Some(Box::new(hierarchy)),
                    actor,
                    ..ChangeRequest::default()
                },
                success_note: format!(
                    "Drafted {id} in whetstone/rulebook.json (press P to review/accept)."
                ),
                navigate_record: Some(id),
                navigate_category: None,
            })
        }
        EditorTarget::NewSoftRubric { serves } => {
            let id = val("record_id");
            let statement = val("statement");
            let rationale = val("rationale");
            let paths = split_csv(&val("paths"));
            let scope = val("rubric_scope");
            let def = ChangeDefinition::Rule {
                strength: Strength::Should,
                tolerated: None,
                enforcer: Enforcer::Rubric {
                    scope,
                    criteria: starter_rubric_criteria(),
                    graduated: Vec::new(),
                    calibration: None,
                },
                examples: Vec::new(),
                source: None,
                paths,
                exclude: None,
                mode: crate::domain::RuleMode::Tree,
                when_flagged: WhenFlagged {
                    agents_may: Some(AgentReach::Discuss),
                    ..WhenFlagged::default()
                },
            };
            Ok(InlineSavePlan {
                request: ChangeRequest {
                    project_dir: project_dir.to_path_buf(),
                    kind: Some(ChangeKind::Rule),
                    record_id: Some(id.clone()),
                    content: Some(statement),
                    rationale: Some(rationale),
                    serves: serves.clone(),
                    definition: Some(Box::new(def)),
                    actor,
                    ..ChangeRequest::default()
                },
                success_note: format!(
                    "Drafted soft rubric {id} (press Enter on any criterion to customize)."
                ),
                navigate_record: Some(id),
                navigate_category: None,
            })
        }
        EditorTarget::NewHardRule { serves } => {
            let id = val("record_id");
            let statement = val("statement");
            let rationale = val("rationale");
            let kind = val("check_kind").to_ascii_lowercase();
            let spec = val("check_spec");
            let lang = val("language");
            let paths = split_csv(&val("paths"));

            let enforcer = match kind.as_str() {
                "ast" => Enforcer::Ast {
                    query: spec,
                    language: (!lang.is_empty()).then_some(lang),
                },
                "lint" => {
                    let Some((tool, code)) = spec.split_once(':').or_else(|| spec.split_once(' '))
                    else {
                        return Err((
                            field_idx("check_spec"),
                            "Lint target must be 'tool:code' (e.g. clippy:dead_code).".into(),
                        ));
                    };
                    Enforcer::Lint {
                        tool: tool.trim().to_string(),
                        code: code.trim().to_string(),
                    }
                }
                "formatter" => Enforcer::Formatter { tool: spec },
                "test" => Enforcer::Test { command: spec },
                "validator" | "script" | "command" => Enforcer::Validator { command: spec },
                _ => {
                    return Err((
                        field_idx("check_kind"),
                        "Check kind must be ast, lint, formatter, test, or validator.".into(),
                    ))
                }
            };

            let mut examples = Vec::new();
            let flag_ex = val("flag_example");
            if !flag_ex.is_empty() {
                examples.push(RuleExample {
                    input: flag_ex,
                    expected: ExampleVerdict::Flag,
                    reason: "Violates this rule.".into(),
                    path: None,
                    fixture: None,
                    escaped: None,
                });
            }
            let pass_ex = val("pass_example");
            if !pass_ex.is_empty() {
                examples.push(RuleExample {
                    input: pass_ex,
                    expected: ExampleVerdict::Pass,
                    reason: "Satisfies this rule.".into(),
                    path: None,
                    fixture: None,
                    escaped: None,
                });
            }

            let def = ChangeDefinition::Rule {
                strength: Strength::Should,
                tolerated: None,
                enforcer,
                examples,
                source: None,
                paths,
                exclude: None,
                mode: crate::domain::RuleMode::Tree,
                when_flagged: WhenFlagged::default(),
            };
            Ok(InlineSavePlan {
                request: ChangeRequest {
                    project_dir: project_dir.to_path_buf(),
                    kind: Some(ChangeKind::Rule),
                    record_id: Some(id.clone()),
                    content: Some(statement),
                    rationale: Some(rationale),
                    serves: serves.clone(),
                    definition: Some(Box::new(def)),
                    actor,
                    ..ChangeRequest::default()
                },
                success_note: format!(
                    "Drafted {id} in whetstone/rulebook.json (press P to review/accept)."
                ),
                navigate_record: Some(id),
                navigate_category: None,
            })
        }
    }
}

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
            Self::Category => "Category (tag for principles, with owner handles)",
            Self::Purpose => "Purpose (where this project is headed)",
        }
    }
}

fn parse_owners_input(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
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
                "owners": ["@team-handle"]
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
                "when_flagged": {"agents_may": "discuss"}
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
                        "owners": category.owners,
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
                        "owners": [],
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
        Page::Campaigns
        | Page::Changelog
        | Page::Retired
        | Page::Defaults
        | Page::Script { .. } => return None,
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

/// The person's editor: `$VISUAL`, then `$EDITOR`, then `vi`.
fn editor_command() -> String {
    std::env::var("VISUAL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::env::var("EDITOR")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| "vi".into())
}

/// Run the person's editor on `path` and wait for it to exit.
pub fn run_editor_on(path: &Path) -> Result<(), String> {
    let editor = editor_command();
    let mut parts = editor.split_whitespace();
    let Some(program) = parts.next() else {
        return Err("EDITOR is empty".into());
    };
    let status = Command::new(program)
        .args(parts)
        .arg(path)
        .status()
        .map_err(|error| format!("could not launch {program}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with status {status}"))
    }
}

/// Suspend the terminal, open `$VISUAL` / `$EDITOR` on a temporary JSON file,
/// and return the new contents if modified.
pub fn open_in_editor(initial: &str) -> Result<Option<String>, String> {
    let path = std::env::temp_dir().join(format!("whetstone-edit-{}.json", std::process::id()));
    std::fs::write(&path, initial)
        .map_err(|error| format!("could not write temporary edit file: {error}"))?;
    let ran = run_editor_on(&path);
    let after = std::fs::read_to_string(&path);
    let _ = std::fs::remove_file(&path);
    ran?;
    let after = after.map_err(|error| format!("could not read edited file: {error}"))?;
    if after.trim() == initial.trim() {
        Ok(None)
    } else {
        Ok(Some(after))
    }
}
