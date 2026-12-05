//! Interactive `wh dash` terminal dashboard (`ratatui`).
//!
//! Reads `PageView` directly from `crate::service::load_page` and dispatches
//! every write through `CommandService::execute(ServiceRequest::Change(...))`
//! so CLI-first parity is enforced at compile time.

pub mod editor;
pub mod render;
pub mod theme;
pub mod tree;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::Frame;

use crate::domain::{ActorKind, Strength};
use crate::projection::page::PageView;
use crate::service::{
    ChangeDefinition, ChangeKind, ChangeRequest, CheckRequest, CommandService, GateMode,
    InitAction, InitRequest, RuleFields, ServiceRequest, ServiceResponse, ServiceState,
};

use self::editor::{
    open_in_editor, parse_draft, template_for_edit, template_for_new, NewRecordKind,
};
use self::theme::Theme;
use self::tree::{
    build_tree, default_collapsed, find_principle, find_rule, NodeKind, TreeFilter, TreeRow,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Tree,
    Detail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusBanner {
    pub text: String,
    pub warn: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerKind {
    NewRecord,
    Strength { rule_id: String },
    Serves { rule_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerOption {
    pub label: String,
    pub hint: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerState {
    pub title: String,
    pub kind: PickerKind,
    pub options: Vec<PickerOption>,
    pub selected: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptKind {
    AcceptRationale,
    RetireReason { id: String },
    TolerateCount { rule_id: String },
    SetupPurpose,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptState {
    pub title: String,
    pub hint: String,
    pub kind: PromptKind,
    pub input: String,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Overlay {
    None,
    Search,
    Pending { scroll: u16 },
    Health { selected: usize },
    Picker(PickerState),
    Prompt(PromptState),
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepAction {
    Continue,
    Quit,
    LaunchEditor { initial: String },
}

pub struct App {
    pub project_dir: PathBuf,
    pub read_only: bool,
    pub actor: ActorKind,
    pub theme: Theme,
    pub page: PageView,
    pub collapsed: BTreeSet<String>,
    pub filter: TreeFilter,
    pub rows: Vec<TreeRow>,
    pub selected: usize,
    pub detail_scroll: u16,
    pub pane: Pane,
    pub show_details: bool,
    pub overlay: Overlay,
    pub setup_cursor: usize,
    pub setup_dismissed: bool,
    pub status: Option<StatusBanner>,
    pub refused_draft: Option<String>,
}

impl App {
    pub fn open(project_dir: &Path, read_only: bool, actor: ActorKind) -> Result<Self, String> {
        let page = crate::service::load_page(project_dir)?;
        Ok(Self::from_page(
            project_dir.to_path_buf(),
            page,
            read_only,
            actor,
            Theme::detect(),
        ))
    }

    pub fn from_page(
        project_dir: PathBuf,
        page: PageView,
        read_only: bool,
        actor: ActorKind,
        theme: Theme,
    ) -> Self {
        let collapsed = default_collapsed();
        let filter = TreeFilter::default();
        let rows = build_tree(&page, &collapsed, &filter);
        Self {
            project_dir,
            read_only,
            actor,
            theme,
            page,
            collapsed,
            filter,
            rows,
            selected: 0,
            detail_scroll: 0,
            pane: Pane::Tree,
            show_details: false,
            overlay: Overlay::None,
            setup_cursor: 0,
            setup_dismissed: false,
            status: None,
            refused_draft: None,
        }
    }

    pub fn editable(&self) -> bool {
        !self.read_only
    }

    pub fn in_setup(&self) -> bool {
        self.page.setup.is_some() && !self.setup_dismissed
    }

    pub fn selected_node(&self) -> Option<&NodeKind> {
        self.rows.get(self.selected).map(|row| &row.kind)
    }

    pub fn reload(&mut self) {
        let anchor = self.selected_node().cloned();
        match crate::service::load_page(&self.project_dir) {
            Ok(page) => {
                self.page = page;
                self.rebuild_tree(anchor);
            }
            Err(error) => {
                self.set_status(format!("Could not reload rulebook: {error}"), true);
            }
        }
    }

    pub fn rebuild_tree(&mut self, anchor: Option<NodeKind>) {
        self.rows = build_tree(&self.page, &self.collapsed, &self.filter);
        if let Some(target) = anchor {
            if let Some(index) = self.rows.iter().position(|row| row.kind == target) {
                self.selected = index;
                return;
            }
        }
        if self.rows.is_empty() {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(self.rows.len() - 1);
        }
    }

    pub fn set_status(&mut self, text: impl Into<String>, warn: bool) {
        self.status = Some(StatusBanner {
            text: text.into(),
            warn,
        });
    }

    pub fn draw(&self, frame: &mut Frame) {
        render::draw(frame, self);
    }

    /// Apply a `ChangeRequest` through `CommandService` and reload `PageView`.
    pub fn apply_change(&mut self, request: ChangeRequest, success_note: &str) -> ServiceResponse {
        let response = CommandService.execute(ServiceRequest::Change(request));
        if response.state == ServiceState::Success {
            self.refused_draft = None;
            self.reload();
            self.set_status(success_note, false);
        } else {
            let detail = response
                .blocking_questions
                .first()
                .cloned()
                .unwrap_or_else(|| response.summary.clone());
            self.set_status(detail, true);
        }
        response
    }

    /// Apply an edited JSON buffer returned by `$EDITOR`.
    pub fn apply_editor_text(&mut self, text: String, allow_unvalidated: bool) {
        match parse_draft(&text, &self.project_dir, self.actor, allow_unvalidated) {
            Ok(request) => {
                let response = self.apply_change(
                    request,
                    "Saved as a draft in whetstone/rulebook.json (press p to review/accept).",
                );
                if response.state == ServiceState::NeedsInput && !allow_unvalidated {
                    self.refused_draft = Some(text);
                    let detail = response
                        .blocking_questions
                        .first()
                        .cloned()
                        .unwrap_or(response.summary);
                    self.set_status(
                        format!("{detail} — press U to save unvalidated, or Esc to dismiss."),
                        true,
                    );
                }
            }
            Err(error) => {
                self.set_status(format!("Draft not saved: {error}"), true);
            }
        }
    }

    /// Handle one keyboard event. Ignores non-Press events for Windows/Unix parity.
    pub fn handle_key(&mut self, key: KeyEvent) -> StepAction {
        if key.kind != KeyEventKind::Press {
            return StepAction::Continue;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return StepAction::Quit;
        }

        // Handle active overlays first.
        match self.overlay.clone() {
            Overlay::Help => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Char('?' | 'q')) {
                    self.overlay = Overlay::None;
                }
                return StepAction::Continue;
            }
            Overlay::Search => return self.handle_search_key(key),
            Overlay::Pending { scroll } => return self.handle_pending_key(key, scroll),
            Overlay::Health { selected } => return self.handle_health_key(key, selected),
            Overlay::Picker(picker) => return self.handle_picker_key(key, picker),
            Overlay::Prompt(prompt) => return self.handle_prompt_key(key, prompt),
            Overlay::None => {}
        }

        if self.in_setup() {
            return self.handle_setup_key(key);
        }

        self.handle_main_key(key)
    }

    fn handle_search_key(&mut self, key: KeyEvent) -> StepAction {
        match key.code {
            KeyCode::Esc => {
                self.filter.query.clear();
                self.overlay = Overlay::None;
                self.rebuild_tree(None);
            }
            KeyCode::Enter => {
                self.overlay = Overlay::None;
            }
            KeyCode::Backspace => {
                self.filter.query.pop();
                self.rebuild_tree(None);
            }
            KeyCode::Char(ch) => {
                self.filter.query.push(ch);
                self.rebuild_tree(None);
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn handle_pending_key(&mut self, key: KeyEvent, scroll: u16) -> StepAction {
        match key.code {
            KeyCode::Esc | KeyCode::Char('p' | 'q') => self.overlay = Overlay::None,
            KeyCode::Down | KeyCode::Char('j') => {
                self.overlay = Overlay::Pending {
                    scroll: scroll.saturating_add(1),
                };
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.overlay = Overlay::Pending {
                    scroll: scroll.saturating_sub(1),
                };
            }
            KeyCode::Char('a') if self.editable() && self.page.pending.is_some() => {
                self.overlay = Overlay::Prompt(PromptState {
                    title: "Accept pending changes".into(),
                    hint: "Optional commit rationale (Enter commits whetstone/rulebook.json and nothing else)".into(),
                    kind: PromptKind::AcceptRationale,
                    input: String::new(),
                    required: false,
                });
            }
            KeyCode::Char('w') if self.editable() && self.page.pending.is_some() => {
                let request = ChangeRequest {
                    project_dir: self.project_dir.clone(),
                    withdraw: true,
                    actor: self.actor,
                    ..ChangeRequest::default()
                };
                let response = self.apply_change(
                    request,
                    "Withdrawn: whetstone/rulebook.json restored to its last commit.",
                );
                if response.state == ServiceState::Success {
                    self.overlay = Overlay::None;
                }
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn handle_health_key(&mut self, key: KeyEvent, selected: usize) -> StepAction {
        let total = self.page.health.items.len();
        match key.code {
            KeyCode::Esc | KeyCode::Char('!' | 'q') => self.overlay = Overlay::None,
            KeyCode::Down | KeyCode::Char('j') if total > 0 => {
                self.overlay = Overlay::Health {
                    selected: (selected + 1).min(total - 1),
                };
            }
            KeyCode::Up | KeyCode::Char('k') if total > 0 => {
                self.overlay = Overlay::Health {
                    selected: selected.saturating_sub(1),
                };
            }
            KeyCode::Enter => {
                if let Some(item) = self.page.health.items.get(selected) {
                    if let Some(record_id) = item.records.first().cloned() {
                        self.overlay = Overlay::None;
                        self.jump_to_record(&record_id);
                    }
                }
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn handle_picker_key(&mut self, key: KeyEvent, mut picker: PickerState) -> StepAction {
        let total = picker.options.len();
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.overlay = Overlay::None;
            }
            KeyCode::Down | KeyCode::Char('j') if total > 0 => {
                picker.selected = (picker.selected + 1).min(total - 1);
                self.overlay = Overlay::Picker(picker);
            }
            KeyCode::Up | KeyCode::Char('k') if total > 0 => {
                picker.selected = picker.selected.saturating_sub(1);
                self.overlay = Overlay::Picker(picker);
            }
            KeyCode::Enter => {
                let Some(chosen) = picker.options.get(picker.selected).cloned() else {
                    self.overlay = Overlay::None;
                    return StepAction::Continue;
                };
                self.overlay = Overlay::None;
                match picker.kind {
                    PickerKind::NewRecord => {
                        let kind = match chosen.value.as_str() {
                            "hard_rule" => NewRecordKind::HardRule,
                            "soft_rubric" => NewRecordKind::SoftRubric,
                            "principle" => NewRecordKind::Principle,
                            "campaign" => NewRecordKind::Campaign,
                            "category" => NewRecordKind::Category,
                            _ => NewRecordKind::Purpose,
                        };
                        let serves = match self.selected_node() {
                            Some(NodeKind::Principle(id)) => Some(id.as_str()),
                            Some(NodeKind::Rule(id)) => find_rule(&self.page, id)
                                .and_then(|rule| rule.serves.as_ref())
                                .map(|serves| serves.id.as_str()),
                            _ => None,
                        };
                        return StepAction::LaunchEditor {
                            initial: template_for_new(kind, serves),
                        };
                    }
                    PickerKind::Strength { rule_id } => {
                        if chosen.value == "tolerate" {
                            let current = find_rule(&self.page, &rule_id)
                                .and_then(|rule| rule.tolerated)
                                .map(|count| count.to_string())
                                .unwrap_or_else(|| "1".into());
                            self.overlay = Overlay::Prompt(PromptState {
                                title: format!("Tolerated count for {rule_id}"),
                                hint: "Number of existing breaks to tolerate (0 writes must)"
                                    .into(),
                                kind: PromptKind::TolerateCount { rule_id },
                                input: current,
                                required: true,
                            });
                            return StepAction::Continue;
                        }
                        let strength = if chosen.value == "must" {
                            Strength::Must
                        } else {
                            Strength::Should
                        };
                        let request = ChangeRequest {
                            project_dir: self.project_dir.clone(),
                            kind: Some(ChangeKind::Rule),
                            record_id: Some(rule_id.clone()),
                            rule: Some(Box::new(RuleFields {
                                strength: Some(strength),
                                ..RuleFields::default()
                            })),
                            actor: self.actor,
                            ..ChangeRequest::default()
                        };
                        self.apply_change(
                            request,
                            &format!("Drafted {rule_id} as {}.", strength.label()),
                        );
                    }
                    PickerKind::Serves { rule_id } => {
                        let serves = (!chosen.value.is_empty()).then_some(chosen.value.clone());
                        let request = ChangeRequest {
                            project_dir: self.project_dir.clone(),
                            kind: Some(ChangeKind::Rule),
                            record_id: Some(rule_id.clone()),
                            serves,
                            actor: self.actor,
                            ..ChangeRequest::default()
                        };
                        let note = if chosen.value.is_empty() {
                            format!("Drafted {rule_id} to serve no named principle.")
                        } else {
                            format!("Drafted {rule_id} to serve {}.", chosen.value)
                        };
                        self.apply_change(request, &note);
                    }
                }
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn handle_prompt_key(&mut self, key: KeyEvent, mut prompt: PromptState) -> StepAction {
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
            }
            KeyCode::Backspace => {
                prompt.input.pop();
                self.overlay = Overlay::Prompt(prompt);
            }
            KeyCode::Char(ch) => {
                prompt.input.push(ch);
                self.overlay = Overlay::Prompt(prompt);
            }
            KeyCode::Enter => {
                let text = prompt.input.trim().to_string();
                if prompt.required && text.is_empty() {
                    self.set_status("A value is required.", true);
                    self.overlay = Overlay::Prompt(prompt);
                    return StepAction::Continue;
                }
                self.overlay = Overlay::None;
                match prompt.kind {
                    PromptKind::AcceptRationale => {
                        let request = ChangeRequest {
                            project_dir: self.project_dir.clone(),
                            accept: true,
                            rationale: (!text.is_empty()).then_some(text),
                            actor: self.actor,
                            ..ChangeRequest::default()
                        };
                        self.apply_change(request, "Accepted: whetstone/rulebook.json committed.");
                    }
                    PromptKind::RetireReason { id } => {
                        let request = ChangeRequest {
                            project_dir: self.project_dir.clone(),
                            retire: Some(id.clone()),
                            rationale: Some(text),
                            actor: self.actor,
                            ..ChangeRequest::default()
                        };
                        self.apply_change(request, &format!("Retired {id} in the draft."));
                    }
                    PromptKind::TolerateCount { ref rule_id } => match text.parse::<u32>() {
                        Ok(count) => {
                            let rule_id = rule_id.clone();
                            let request = ChangeRequest {
                                project_dir: self.project_dir.clone(),
                                kind: Some(ChangeKind::Rule),
                                record_id: Some(rule_id.clone()),
                                rule: Some(Box::new(RuleFields {
                                    strength: Some(Strength::Tolerate),
                                    tolerated: Some(count),
                                    ..RuleFields::default()
                                })),
                                actor: self.actor,
                                ..ChangeRequest::default()
                            };
                            self.apply_change(
                                request,
                                &format!("Drafted {rule_id} as tolerate (<= {count})."),
                            );
                        }
                        Err(_) => {
                            self.set_status("Enter a non-negative integer count.", true);
                            self.overlay = Overlay::Prompt(PromptState {
                                input: text,
                                ..prompt
                            });
                        }
                    },
                    PromptKind::SetupPurpose => {
                        let request = ChangeRequest {
                            project_dir: self.project_dir.clone(),
                            kind: Some(ChangeKind::Purpose),
                            content: Some(text),
                            actor: self.actor,
                            ..ChangeRequest::default()
                        };
                        self.apply_change(request, "Drafted the purpose.");
                    }
                }
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn handle_setup_key(&mut self, key: KeyEvent) -> StepAction {
        let starters_len = self
            .page
            .setup
            .as_ref()
            .map_or(0, |setup| setup.starters.len());
        // Items: 0 = Purpose, 1..=starters_len = detected starters, next = Wire hooks & CI, next = Accept first commit
        let total = starters_len + 3;
        match key.code {
            KeyCode::Char('q') => return StepAction::Quit,
            KeyCode::Char('?') => self.overlay = Overlay::Help,
            KeyCode::Esc => {
                if self.status.is_some() {
                    self.status = None;
                } else {
                    self.setup_dismissed = true;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.setup_cursor = (self.setup_cursor + 1).min(total.saturating_sub(1));
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.setup_cursor = self.setup_cursor.saturating_sub(1);
            }
            KeyCode::Char('p') if self.page.pending.is_some() => {
                self.overlay = Overlay::Pending { scroll: 0 };
            }
            KeyCode::Char('a') if self.editable() && self.page.pending.is_some() => {
                self.overlay = Overlay::Prompt(PromptState {
                    title: "Accept first rulebook".into(),
                    hint: "Optional commit rationale (Enter commits whetstone/rulebook.json)"
                        .into(),
                    kind: PromptKind::AcceptRationale,
                    input: String::new(),
                    required: false,
                });
            }
            KeyCode::Enter if self.editable() => {
                if self.setup_cursor == 0 {
                    let current = self
                        .page
                        .purpose
                        .as_ref()
                        .or(self.page.mission.as_ref())
                        .map(|purpose| purpose.statement.clone())
                        .unwrap_or_default();
                    self.overlay = Overlay::Prompt(PromptState {
                        title: "Project purpose".into(),
                        hint: "One sentence saying what this project exists to do".into(),
                        kind: PromptKind::SetupPurpose,
                        input: current,
                        required: true,
                    });
                } else if self.setup_cursor <= starters_len {
                    let starter = self
                        .page
                        .setup
                        .as_ref()
                        .and_then(|setup| setup.starters.get(self.setup_cursor - 1))
                        .cloned();
                    if let Some(starter) = starter {
                        let definition: Option<ChangeDefinition> =
                            serde_json::from_value(starter.edit.definition.clone()).ok();
                        let request = ChangeRequest {
                            project_dir: self.project_dir.clone(),
                            kind: Some(ChangeKind::Rule),
                            record_id: starter.edit.record_id,
                            content: Some(starter.edit.content),
                            rationale: starter.edit.rationale,
                            definition: definition.map(Box::new),
                            actor: self.actor,
                            ..ChangeRequest::default()
                        };
                        self.apply_change(request, &format!("Adopted starter {}.", starter.id));
                    }
                } else if self.setup_cursor == starters_len + 1 {
                    let response = CommandService.execute(ServiceRequest::Init(InitRequest {
                        project_dir: self.project_dir.clone(),
                        request_id: None,
                        action: InitAction::Wire,
                        mission: None,
                        principles: Vec::new(),
                        custom_principles: Vec::new(),
                        starters: Vec::new(),
                        dry_run: false,
                        hooks: true,
                        ci: true,
                    }));
                    self.reload();
                    self.set_status(response.summary, response.state != ServiceState::Success);
                } else if self.page.pending.is_some() {
                    self.overlay = Overlay::Prompt(PromptState {
                        title: "Accept first rulebook".into(),
                        hint: "Optional commit rationale (Enter commits whetstone/rulebook.json)"
                            .into(),
                        kind: PromptKind::AcceptRationale,
                        input: String::new(),
                        required: false,
                    });
                } else {
                    self.set_status("Draft a purpose and at least one rule first.", true);
                }
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn handle_main_key(&mut self, key: KeyEvent) -> StepAction {
        match key.code {
            KeyCode::Char('q') => return StepAction::Quit,
            KeyCode::Esc => {
                if self.status.is_some() {
                    self.status = None;
                    self.refused_draft = None;
                } else if self.pane == Pane::Detail {
                    self.pane = Pane::Tree;
                } else if self.filter.is_active() {
                    self.filter.clear();
                    self.rebuild_tree(None);
                }
            }
            KeyCode::Backspace if self.pane == Pane::Detail => {
                self.pane = Pane::Tree;
            }
            KeyCode::Tab => {
                self.pane = match self.pane {
                    Pane::Tree => Pane::Detail,
                    Pane::Detail => Pane::Tree,
                };
            }
            KeyCode::Down | KeyCode::Char('j') => match self.pane {
                Pane::Tree => {
                    if !self.rows.is_empty() && self.selected + 1 < self.rows.len() {
                        self.selected += 1;
                        self.detail_scroll = 0;
                    }
                }
                Pane::Detail => {
                    self.detail_scroll = self.detail_scroll.saturating_add(1);
                }
            },
            KeyCode::Up | KeyCode::Char('k') => match self.pane {
                Pane::Tree => {
                    if self.selected > 0 {
                        self.selected -= 1;
                        self.detail_scroll = 0;
                    }
                }
                Pane::Detail => {
                    self.detail_scroll = self.detail_scroll.saturating_sub(1);
                }
            },
            KeyCode::PageDown => {
                if self.pane == Pane::Detail {
                    self.detail_scroll = self.detail_scroll.saturating_add(10);
                } else if !self.rows.is_empty() {
                    self.selected = (self.selected + 10).min(self.rows.len() - 1);
                    self.detail_scroll = 0;
                }
            }
            KeyCode::PageUp => {
                if self.pane == Pane::Detail {
                    self.detail_scroll = self.detail_scroll.saturating_sub(10);
                } else {
                    self.selected = self.selected.saturating_sub(10);
                    self.detail_scroll = 0;
                }
            }
            KeyCode::Left | KeyCode::Char('h') => {
                if self.pane == Pane::Detail {
                    self.pane = Pane::Tree;
                } else {
                    self.collapse_selected();
                }
            }
            KeyCode::Right | KeyCode::Char('l') => {
                self.expand_selected();
            }
            KeyCode::Enter => {
                if self.pane == Pane::Tree {
                    if let Some(row) = self.rows.get(self.selected) {
                        if matches!(
                            row.kind,
                            NodeKind::RetiredGroup
                                | NodeKind::ChangelogGroup
                                | NodeKind::UnlinkedGroup
                        ) {
                            self.toggle_selected_collapse();
                        } else {
                            self.pane = Pane::Detail;
                        }
                    }
                }
            }
            KeyCode::Char(' ') => match self.selected_node().cloned() {
                Some(NodeKind::Campaign(id)) => {
                    if self.filter.campaign.as_deref() == Some(id.as_str()) {
                        self.filter.campaign = None;
                        self.set_status("Cleared campaign filter.", false);
                    } else {
                        self.filter.campaign = Some(id.clone());
                        self.set_status(format!("Filtered tree to campaign {id}."), false);
                    }
                    self.rebuild_tree(Some(NodeKind::Campaign(id)));
                }
                _ => self.toggle_selected_collapse(),
            },
            KeyCode::Char('d') => {
                self.show_details = !self.show_details;
            }
            KeyCode::Char('/') => {
                self.overlay = Overlay::Search;
            }
            KeyCode::Char('c') => {
                self.cycle_category_filter();
            }
            KeyCode::Char('p') => {
                if self.page.pending.is_some() {
                    self.overlay = Overlay::Pending { scroll: 0 };
                } else {
                    self.set_status(
                        "No pending changes; whetstone/rulebook.json matches HEAD.",
                        false,
                    );
                }
            }
            KeyCode::Char('!') => {
                self.overlay = Overlay::Health { selected: 0 };
            }
            KeyCode::Char('?') => {
                self.overlay = Overlay::Help;
            }
            KeyCode::Char('f') => {
                self.run_selected_fixtures();
            }
            KeyCode::Char('R') => {
                self.reload();
                self.set_status("Reloaded whetstone/rulebook.json.", false);
            }
            KeyCode::Char('U') if self.editable() => {
                if let Some(draft) = self.refused_draft.take() {
                    self.apply_editor_text(draft, true);
                }
            }
            KeyCode::Char('s') if self.editable() => {
                self.open_strength_picker();
            }
            KeyCode::Char('v') if self.editable() => {
                self.open_serves_picker();
            }
            KeyCode::Char('n') if self.editable() => {
                self.open_new_picker();
            }
            KeyCode::Char('e') if self.editable() => {
                if let Some(node) = self.selected_node() {
                    if let Some(initial) = template_for_edit(&self.page, node) {
                        return StepAction::LaunchEditor { initial };
                    }
                }
                self.set_status(
                    "Select Purpose, a Campaign, a Principle or a Rule to edit.",
                    true,
                );
            }
            KeyCode::Char('r') if self.editable() => {
                let target = match self.selected_node() {
                    Some(NodeKind::Rule(id)) | Some(NodeKind::Principle(id)) => Some(id.clone()),
                    _ => None,
                };
                if let Some(id) = target {
                    self.overlay = Overlay::Prompt(PromptState {
                        title: format!("Retire {id}"),
                        hint: "Why retire it? The reason stays in the rulebook and commit.".into(),
                        kind: PromptKind::RetireReason { id },
                        input: String::new(),
                        required: true,
                    });
                }
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn collapse_selected(&mut self) {
        let Some(row) = self.rows.get(self.selected) else {
            return;
        };
        if let Some(key) = row.kind.collapse_key() {
            if self.collapsed.insert(key) {
                let anchor = row.kind.clone();
                self.rebuild_tree(Some(anchor));
            }
        } else if let NodeKind::Rule(rule_id) = &row.kind {
            if let Some(parent_id) = find_rule(&self.page, rule_id)
                .and_then(|rule| rule.serves.as_ref())
                .map(|serves| serves.id.clone())
            {
                self.rebuild_tree(Some(NodeKind::Principle(parent_id)));
            }
        }
    }

    fn expand_selected(&mut self) {
        let Some(row) = self.rows.get(self.selected) else {
            return;
        };
        if let Some(key) = row.kind.collapse_key() {
            if self.collapsed.remove(&key) {
                let anchor = row.kind.clone();
                self.rebuild_tree(Some(anchor));
            }
        }
    }

    fn toggle_selected_collapse(&mut self) {
        let Some(row) = self.rows.get(self.selected) else {
            return;
        };
        if let Some(key) = row.kind.collapse_key() {
            if !self.collapsed.remove(&key) {
                self.collapsed.insert(key);
            }
            let anchor = row.kind.clone();
            self.rebuild_tree(Some(anchor));
        }
    }

    fn cycle_category_filter(&mut self) {
        let categories = self
            .page
            .categories
            .iter()
            .map(|cat| cat.id.clone())
            .collect::<Vec<_>>();
        if categories.is_empty() {
            self.set_status("No categories defined in this rulebook.", false);
            return;
        }
        let next = match self.filter.category.as_deref() {
            None => Some(categories[0].clone()),
            Some(current) => categories
                .iter()
                .position(|id| id == current)
                .and_then(|index| categories.get(index + 1).cloned()),
        };
        self.filter.category = next.clone();
        match next {
            Some(category) => self.set_status(format!("Filtered to category [{category}]."), false),
            None => self.set_status("Showing all categories.", false),
        }
        self.rebuild_tree(None);
    }

    fn jump_to_record(&mut self, record_id: &str) {
        // Clear filters and expand the target's parent principle if needed.
        self.filter.clear();
        if let Some(rule) = find_rule(&self.page, record_id) {
            if let Some(serves) = &rule.serves {
                self.collapsed.remove(&format!("principle:{}", serves.id));
            } else {
                self.collapsed.remove("group:unlinked");
            }
            self.rebuild_tree(Some(NodeKind::Rule(record_id.to_string())));
            return;
        }
        if find_principle(&self.page, record_id).is_some() {
            self.rebuild_tree(Some(NodeKind::Principle(record_id.to_string())));
            return;
        }
        if self.page.campaigns.iter().any(|c| c.id == record_id) {
            self.rebuild_tree(Some(NodeKind::Campaign(record_id.to_string())));
        }
    }

    fn run_selected_fixtures(&mut self) {
        let rule_id = match self.selected_node() {
            Some(NodeKind::Rule(id)) => Some(id.clone()),
            _ => None,
        };
        let rules = rule_id.into_iter().collect::<Vec<_>>();
        let response = CommandService.execute(ServiceRequest::Check(CheckRequest {
            project_dir: self.project_dir.clone(),
            rules,
            gate_mode: GateMode::All,
            fixtures: true,
            ..CheckRequest::default()
        }));
        self.reload();
        self.set_status(response.summary, response.state != ServiceState::Success);
    }

    fn open_strength_picker(&mut self) {
        let Some(NodeKind::Rule(rule_id)) = self.selected_node().cloned() else {
            self.set_status("Select a rule first to change its gate strength.", true);
            return;
        };
        let Some(rule) = find_rule(&self.page, &rule_id) else {
            return;
        };
        if rule.validation == "soft" {
            self.set_status(
                "A soft rubric rule is always 'should' (never blocks the gate).",
                true,
            );
            return;
        }
        let options = vec![
            PickerOption {
                label: "must".into(),
                hint: "Blocks pre-commit, pre-push and CI on any violation".into(),
                value: "must".into(),
            },
            PickerOption {
                label: "tolerate".into(),
                hint: "Holds a break count; blocks only when breaks rise above it".into(),
                value: "tolerate".into(),
            },
            PickerOption {
                label: "should".into(),
                hint: "Reports findings for review; never blocks".into(),
                value: "should".into(),
            },
        ];
        let selected = options
            .iter()
            .position(|opt| opt.value == rule.strength)
            .unwrap_or(0);
        self.overlay = Overlay::Picker(PickerState {
            title: format!("Gate strength for {rule_id}"),
            kind: PickerKind::Strength { rule_id },
            options,
            selected,
        });
    }

    fn open_serves_picker(&mut self) {
        let Some(NodeKind::Rule(rule_id)) = self.selected_node().cloned() else {
            self.set_status("Select a rule first to link it to a principle.", true);
            return;
        };
        if self.page.principles.is_empty() {
            self.set_status("No principles held yet; press n to add one.", true);
            return;
        }
        let current = find_rule(&self.page, &rule_id)
            .and_then(|rule| rule.serves.as_ref())
            .map(|serves| serves.id.as_str())
            .unwrap_or("");
        let mut options = vec![PickerOption {
            label: "(none)".into(),
            hint: "Unlink from any principle".into(),
            value: String::new(),
        }];
        for principle in &self.page.principles {
            let tag = principle
                .category
                .as_deref()
                .map(|cat| format!("[{cat}] "))
                .unwrap_or_default();
            options.push(PickerOption {
                label: format!("{tag}{}", principle.id),
                hint: principle.statement.clone(),
                value: principle.id.clone(),
            });
        }
        let selected = options
            .iter()
            .position(|opt| opt.value == current)
            .unwrap_or(0);
        self.overlay = Overlay::Picker(PickerState {
            title: format!("Principle served by {rule_id}"),
            kind: PickerKind::Serves { rule_id },
            options,
            selected,
        });
    }

    fn open_new_picker(&mut self) {
        let options = NewRecordKind::ALL
            .iter()
            .map(|kind| {
                let value = match kind {
                    NewRecordKind::HardRule => "hard_rule",
                    NewRecordKind::SoftRubric => "soft_rubric",
                    NewRecordKind::Principle => "principle",
                    NewRecordKind::Campaign => "campaign",
                    NewRecordKind::Category => "category",
                    NewRecordKind::Purpose => "purpose",
                };
                PickerOption {
                    label: value.replace('_', " "),
                    hint: kind.label().into(),
                    value: value.into(),
                }
            })
            .collect();
        self.overlay = Overlay::Picker(PickerState {
            title: "Draft a new rulebook entry (opens in $EDITOR)".into(),
            kind: PickerKind::NewRecord,
            options,
            selected: 0,
        });
    }
}

/// Run the interactive `wh dash` TUI until the user quits (`q` / `Ctrl-C`).
pub fn run(project_dir: &Path, read_only: bool, actor: ActorKind) -> i32 {
    let mut app = match App::open(project_dir, read_only, actor) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("Whetstone dashboard could not open: {error}");
            return 4;
        }
    };
    let mut terminal = ratatui::init();
    let result = loop {
        if let Err(error) = terminal.draw(|frame| app.draw(frame)) {
            break Err(error.to_string());
        }
        match event::poll(Duration::from_millis(250)) {
            Ok(true) => match event::read() {
                Ok(Event::Key(key)) => match app.handle_key(key) {
                    StepAction::Continue => {}
                    StepAction::Quit => break Ok(()),
                    StepAction::LaunchEditor { initial } => {
                        ratatui::restore();
                        let edited = open_in_editor(&initial);
                        terminal = ratatui::init();
                        match edited {
                            Ok(Some(text)) => app.apply_editor_text(text, false),
                            Ok(None) => app.set_status("No change saved.", false),
                            Err(error) => app.set_status(error, true),
                        }
                    }
                },
                Ok(_) => {}
                Err(error) => break Err(error.to_string()),
            },
            Ok(false) => {}
            Err(error) => break Err(error.to_string()),
        }
    };
    ratatui::restore();
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("Whetstone dashboard stopped: {error}");
            4
        }
    }
}
