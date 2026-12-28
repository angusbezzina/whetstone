//! Interactive `wh dash` TUI (`ratatui`).
//!
//! Renders `PageView` directly from `crate::service::load_page`:
//!   Home       Logo + dynamic header + Project Name & Mission + revolving
//!              Campaigns ticker + aligned sections (Issues, Categories or
//!              Principles, Retired).
//!   Drill-down Category -> Principle -> Rule (Hard check or Soft rubric)
//!              -> Script (`O`, a rule's `whetstone/checks/` script).
//!   Shortcuts  `M` Campaigns, `C` Changelog, `P` Pending drafts, `H` Home.
//!
//! Every rulebook write goes through
//! `CommandService::execute(ServiceRequest::Change(...))` so CLI-first parity
//! is enforced at compile time. The one other write is the person's own
//! editor on a script (`StepAction::EditFile`).

pub mod anim;
pub mod book;
pub mod editor;
pub mod render;
pub mod script;
pub mod theme;

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::Frame;

use crate::domain::{
    ActorKind, AgentReach, Criterion, EditBudget, Enforcer, ExampleVerdict, OrDefault, Origin,
    RuleExample, Strength, RUBRIC_CRITERIA,
};
use crate::projection::page::PageView;
use crate::service::check::history::LastFlaggedNote;
use crate::service::{
    AllowanceField, BatchField, ChangeDefinition, ChangeKind, ChangeRequest, CheckRequest,
    CommandService, GateMode, InitAction, InitRequest, RenewedExclusions, RuleFields,
    ServiceRequest, ServiceResponse, ServiceState,
};

use self::anim::{Animator, TurnDir};
use self::book::{
    find_rule, page_for_record, page_targets, parent_page, rule_rows, sibling_rule, Page,
    PageTarget, RuleRow, UNCATEGORIZED_ID, UNLINKED_ID,
};
use self::editor::{
    build_inline_change, inline_editor_for_new, inline_editor_for_page, open_in_editor,
    parse_draft, run_editor_on, InlineEditorState, NewRecordKind,
};
use self::theme::Theme;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusBanner {
    pub text: String,
    pub warn: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerKind {
    NewRecord,
    /// The outcomes of a rule owed a decision.
    Decision {
        rule_id: String,
    },
    Strength {
        rule_id: String,
    },
    Serves {
        rule_id: String,
    },
    RubricCriterion {
        rule_id: String,
        index: usize,
    },
    WhenFlaggedMenu {
        rule_id: String,
    },
    /// A `when_flagged` value of a rule, or of the rulebook's defaults when
    /// `rule_id` is none.
    AgentsMay {
        rule_id: Option<String>,
    },
    EditBudget {
        rule_id: Option<String>,
    },
    Priority {
        rule_id: Option<String>,
    },
    Batch {
        rule_id: String,
    },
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
    RetireReason {
        id: String,
    },
    /// Why a rule's review date moves to `review_by`.
    ExtendReason {
        rule_id: String,
        review_by: crate::date::Date,
    },
    TolerateCount {
        rule_id: String,
    },
    SetupPurpose,
    RubricScope {
        rule_id: String,
    },
    RubricQuestion {
        rule_id: String,
        index: usize,
    },
    RubricUnsure {
        rule_id: String,
        index: usize,
    },
    RubricExample {
        rule_id: String,
        index: usize,
        flag: bool,
    },
    RubricAddCriterion {
        rule_id: String,
    },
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
    InlineEditor(InlineEditorState),
    Help { scroll: u16 },
}

/// When each rule last flagged (`wh explain <rule>`'s `last_flagged`, the
/// same function), keyed by rule digest. The replay takes up to a second per
/// AST rule and up to `LAST_FLAGGED_SCRIPT_BUDGET` per script rule, so it
/// never runs as the dashboard opens: it runs on a thread when a rule's own
/// view is opened, and the view holds the row's place with a placeholder
/// until it is back.
#[derive(Debug, Default)]
pub struct LastFlaggedCache {
    notes: HashMap<String, Option<LastFlaggedNote>>,
    pending: Option<(String, mpsc::Receiver<Option<LastFlaggedNote>>)>,
}

impl LastFlaggedCache {
    /// The note for a rule's digest, when it has come back with one.
    pub fn note(&self, digest: &str) -> Option<&LastFlaggedNote> {
        self.notes.get(digest).and_then(Option::as_ref)
    }

    /// Whether a replay is still running.
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// Whether the replay still running is the one for `digest`.
    pub fn waiting_for(&self, digest: &str) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|(pending, _)| pending == digest)
    }

    /// Take a finished replay, then start one for the rule on view
    /// (`id` at `digest`) when it has none and none is running.
    fn refresh(&mut self, project_dir: &Path, on_view: Option<(&str, &str)>) {
        if let Some((digest, receiver)) = &self.pending {
            match receiver.try_recv() {
                Ok(note) => {
                    self.notes.insert(digest.clone(), note);
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.notes.insert(digest.clone(), None);
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }
        let Some((id, digest)) = on_view else {
            return;
        };
        if self.notes.contains_key(digest) {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let root = project_dir.to_path_buf();
        let id = id.to_string();
        std::thread::spawn(move || {
            let note = crate::rulebook::load(&root).ok().and_then(|book| {
                let entry = book.rules.iter().find(|entry| entry.id.as_str() == id)?;
                crate::service::check::history::last_flagged(&root, &entry.id, &entry.rule)
            });
            let _ = sender.send(note);
        });
        self.pending = Some((digest.to_string(), receiver));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepAction {
    Continue,
    Quit,
    LaunchEditor {
        initial: String,
    },
    /// Run the person's editor on a `whetstone/checks/` script, then hand
    /// the outcome to [`App::finish_edit_file`].
    EditFile {
        path: PathBuf,
    },
}

pub struct App {
    pub project_dir: PathBuf,
    pub read_only: bool,
    pub actor: ActorKind,
    pub theme: Theme,
    pub page: PageView,
    pub current: Page,
    pub cursor: usize,
    /// The page body's vertical offset. The renderer writes back the offset
    /// it drew, so a scroll key starts from what is on screen.
    pub scroll: Cell<u16>,
    /// The selected line the renderer last followed; the view follows the
    /// selection only when it moves, so scrolling away from it holds.
    pub selected_seen: Cell<Option<usize>>,
    pub scroll_x: u16,
    /// Last measured maximum vertical scroll offset for the active page viewport.
    pub max_scroll: Cell<Option<u16>>,
    /// Last measured maximum horizontal scroll offset for the active page viewport.
    pub max_scroll_x: Cell<Option<u16>>,
    /// Last measured maximum vertical scroll offset for the active modal viewport.
    pub modal_max_scroll: Cell<Option<u16>>,
    pub search: String,
    pub show_details: bool,
    pub overlay: Overlay,
    pub setup_cursor: usize,
    pub setup_dismissed: bool,
    pub status: Option<StatusBanner>,
    pub refused_draft: Option<String>,
    pub anim: Animator,
    pub last_flagged: LastFlaggedCache,
    /// The Script page's file, read when the page opens, after an edit and
    /// on reload; `None` off the Script page.
    pub script: Option<script::ScriptFile>,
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
            Animator::live(),
        ))
    }

    pub fn from_page(
        project_dir: PathBuf,
        page: PageView,
        read_only: bool,
        actor: ActorKind,
        theme: Theme,
        anim: Animator,
    ) -> Self {
        Self {
            project_dir,
            read_only,
            actor,
            theme,
            page,
            current: Page::Contents,
            cursor: 0,
            scroll: Cell::new(0),
            selected_seen: Cell::new(None),
            scroll_x: 0,
            max_scroll: Cell::new(None),
            max_scroll_x: Cell::new(None),
            modal_max_scroll: Cell::new(None),
            search: String::new(),
            show_details: false,
            overlay: Overlay::None,
            setup_cursor: 0,
            setup_dismissed: false,
            status: None,
            refused_draft: None,
            anim,
            last_flagged: LastFlaggedCache::default(),
            script: None,
        }
    }

    /// Take a finished last-flagged replay and start one for the rule on
    /// view, when it is a rule's own view (never a list or the overview).
    pub fn refresh_last_flagged(&mut self) {
        let on_view = match &self.current {
            Page::Rule { id, .. } => {
                find_rule(&self.page, id).map(|r| (r.id.clone(), r.digest.clone()))
            }
            _ => None,
        };
        self.last_flagged.refresh(
            &self.project_dir,
            on_view
                .as_ref()
                .map(|(id, digest)| (id.as_str(), digest.as_str())),
        );
    }

    pub fn editable(&self) -> bool {
        !self.read_only
    }

    /// Scroll the page body by `delta` lines, within the measured content.
    fn scroll_by(&self, delta: i16) {
        let from = self.scroll.get();
        let next = if delta < 0 {
            from.saturating_sub(delta.unsigned_abs())
        } else {
            from.saturating_add(delta.unsigned_abs())
        };
        self.scroll.set(match self.max_scroll.get() {
            Some(max) => next.min(max),
            None => next,
        });
    }

    fn clamp_scroll_x(&self, next: u16) -> u16 {
        match self.max_scroll_x.get() {
            Some(max) => next.min(max),
            None => next,
        }
    }

    fn clamp_modal_scroll(&self, next: u16) -> u16 {
        match self.modal_max_scroll.get() {
            Some(max) => next.min(max),
            None => next,
        }
    }

    /// Number of rubric criteria when viewing a soft-rubric rule page, else 0.
    pub fn active_rubric_len(&self) -> usize {
        let Page::Rule { id, .. } = &self.current else {
            return 0;
        };
        find_rule(&self.page, id)
            .and_then(|rule| rule.rubric.as_ref())
            .map_or(0, |rubric| rubric.criteria.len())
    }

    /// The selectable grid rows of the mechanical rule on view, when the
    /// dashboard can edit; none otherwise.
    pub fn active_rule_rows(&self) -> Vec<RuleRow> {
        let Page::Rule { id, .. } = &self.current else {
            return Vec::new();
        };
        if !self.editable() {
            return Vec::new();
        }
        find_rule(&self.page, id).map_or_else(Vec::new, rule_rows)
    }

    pub fn in_setup(&self) -> bool {
        self.page.setup.is_some() && !self.setup_dismissed
    }

    pub fn targets(&self) -> Vec<PageTarget> {
        page_targets(&self.page, &self.current, &self.search)
    }

    pub fn turn_to(&mut self, next: Page, dir: TurnDir) {
        self.current = next;
        self.cursor = 0;
        self.scroll.set(0);
        self.selected_seen.set(None);
        self.scroll_x = 0;
        self.max_scroll.set(None);
        self.max_scroll_x.set(None);
        self.search.clear();
        self.show_details = false;
        self.status = None;
        self.script = None;
        self.anim.trigger_turn(dir);
        self.read_script();
    }

    /// Read the Script page's file into `script`, when the Script page is
    /// on view.
    fn read_script(&mut self) {
        let Page::Script { id, .. } = &self.current else {
            self.script = None;
            return;
        };
        let path = find_rule(&self.page, id).and_then(|rule| rule.check.script.clone());
        self.script = Some(match path {
            Some(path) => script::read(&self.project_dir, &path),
            None => script::ScriptFile {
                path: String::new(),
                lines: Vec::new(),
                more_lines: 0,
                problem: Some(format!("{id} runs no whetstone/checks/ script.")),
            },
        });
    }

    /// Finish an [`StepAction::EditFile`]: `before` is the file's bytes as
    /// the editor opened it and `outcome` what running the editor gave.
    pub fn finish_edit_file(&mut self, path: &Path, before: &[u8], outcome: Result<(), String>) {
        let shown = path
            .strip_prefix(&self.project_dir)
            .unwrap_or(path)
            .display()
            .to_string();
        self.reload();
        match outcome {
            Err(error) => self.set_status(error, true),
            Ok(()) => match std::fs::read(path) {
                Ok(after) if after == before => self.set_status("No change saved.", false),
                Ok(_) => self.set_status(
                    format!("Edited {shown}. Press F on the rule to run its test cases again."),
                    false,
                ),
                Err(error) => self.set_status(format!("Could not read {shown}: {error}"), true),
            },
        }
    }

    pub fn reload(&mut self) {
        match crate::service::load_page(&self.project_dir) {
            Ok(page) => {
                self.page = page;
                self.read_script();
                let total = self
                    .targets()
                    .len()
                    .max(self.active_rubric_len())
                    .max(self.active_rule_rows().len());
                if total == 0 {
                    self.cursor = 0;
                } else {
                    self.cursor = self.cursor.min(total - 1);
                }
            }
            Err(error) => {
                self.set_status(format!("Could not reload rulebook: {error}"), true);
            }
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
                    "Saved as a draft in whetstone/rulebook.json (press P to review/accept).",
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
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c' | 'C'))
        {
            return StepAction::Quit;
        }

        match self.overlay.clone() {
            Overlay::Help { scroll } => return self.handle_help_key(key, scroll),
            Overlay::Search => return self.handle_search_key(key),
            Overlay::Pending { scroll } => return self.handle_pending_key(key, scroll),
            Overlay::Health { selected } => return self.handle_health_key(key, selected),
            Overlay::Picker(picker) => return self.handle_picker_key(key, picker),
            Overlay::Prompt(prompt) => return self.handle_prompt_key(key, prompt),
            Overlay::InlineEditor(editor) => return self.handle_inline_editor_key(key, editor),
            Overlay::None => {}
        }

        if self.in_setup() {
            return self.handle_setup_key(key);
        }

        self.handle_page_key(key)
    }

    fn handle_search_key(&mut self, key: KeyEvent) -> StepAction {
        match key.code {
            KeyCode::Esc => {
                self.search.clear();
                self.cursor = 0;
                self.overlay = Overlay::None;
            }
            KeyCode::Enter => {
                self.overlay = Overlay::None;
            }
            KeyCode::Backspace => {
                self.search.pop();
                self.cursor = 0;
            }
            KeyCode::Char(ch) => {
                self.search.push(ch);
                self.cursor = 0;
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn handle_help_key(&mut self, key: KeyEvent, scroll: u16) -> StepAction {
        match key.code {
            KeyCode::Esc | KeyCode::Char('?' | 'q' | 'Q') => {
                self.modal_max_scroll.set(None);
                self.overlay = Overlay::None;
            }
            KeyCode::Down | KeyCode::Char('j' | 'J') => {
                self.overlay = Overlay::Help {
                    scroll: self.clamp_modal_scroll(scroll.saturating_add(1)),
                };
            }
            KeyCode::Up | KeyCode::Char('k' | 'K') => {
                self.overlay = Overlay::Help {
                    scroll: self.clamp_modal_scroll(scroll).saturating_sub(1),
                };
            }
            KeyCode::PageDown => {
                self.overlay = Overlay::Help {
                    scroll: self.clamp_modal_scroll(scroll.saturating_add(8)),
                };
            }
            KeyCode::PageUp => {
                self.overlay = Overlay::Help {
                    scroll: self.clamp_modal_scroll(scroll).saturating_sub(8),
                };
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn handle_pending_key(&mut self, key: KeyEvent, scroll: u16) -> StepAction {
        match key.code {
            KeyCode::Esc | KeyCode::Char('p' | 'P' | 'q' | 'Q') => {
                self.modal_max_scroll.set(None);
                self.overlay = Overlay::None;
            }
            KeyCode::Down | KeyCode::Char('j' | 'J') => {
                self.overlay = Overlay::Pending {
                    scroll: self.clamp_modal_scroll(scroll.saturating_add(1)),
                };
            }
            KeyCode::Up | KeyCode::Char('k' | 'K') => {
                self.overlay = Overlay::Pending {
                    scroll: self.clamp_modal_scroll(scroll).saturating_sub(1),
                };
            }
            KeyCode::PageDown => {
                self.overlay = Overlay::Pending {
                    scroll: self.clamp_modal_scroll(scroll.saturating_add(8)),
                };
            }
            KeyCode::PageUp => {
                self.overlay = Overlay::Pending {
                    scroll: self.clamp_modal_scroll(scroll).saturating_sub(8),
                };
            }
            KeyCode::Char('a' | 'A') if self.editable() && self.page.pending.is_some() => {
                self.modal_max_scroll.set(None);
                self.overlay = Overlay::Prompt(PromptState {
                    title: "Accept pending changes".into(),
                    hint: "Optional commit rationale (Enter commits whetstone/rulebook.json and nothing else)".into(),
                    kind: PromptKind::AcceptRationale,
                    input: String::new(),
                    required: false,
                });
            }
            KeyCode::Char('w' | 'W') if self.editable() && self.page.pending.is_some() => {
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
                    self.modal_max_scroll.set(None);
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
            KeyCode::Esc | KeyCode::Char('!' | 'q' | 'Q') => {
                self.modal_max_scroll.set(None);
                self.overlay = Overlay::None;
            }
            KeyCode::Down | KeyCode::Char('j' | 'J') if total > 0 => {
                self.overlay = Overlay::Health {
                    selected: (selected + 1).min(total - 1),
                };
            }
            KeyCode::Up | KeyCode::Char('k' | 'K') if total > 0 => {
                self.overlay = Overlay::Health {
                    selected: selected.saturating_sub(1),
                };
            }
            KeyCode::Enter => {
                if let Some(item) = self.page.health.items.get(selected).cloned() {
                    if let Some(record_id) = item.records.first() {
                        self.modal_max_scroll.set(None);
                        self.overlay = Overlay::None;
                        if let Some(dest) = page_for_record(&self.page, record_id) {
                            self.turn_to(dest, TurnDir::Forward);
                        } else {
                            self.set_status(format!("Record {record_id} was not found."), true);
                        }
                    } else if matches!(item.kind, "gates" | "ci") {
                        if self.editable() {
                            let response =
                                CommandService.execute(ServiceRequest::Init(InitRequest {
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
                            self.set_status(
                                response.summary,
                                response.state != ServiceState::Success,
                            );
                            if self.page.health.items.is_empty() {
                                self.modal_max_scroll.set(None);
                                self.overlay = Overlay::None;
                            } else {
                                self.overlay = Overlay::Health {
                                    selected: selected.min(self.page.health.items.len() - 1),
                                };
                            }
                        } else {
                            self.set_status("Read-only mode: cannot wire Git hooks & CI.", true);
                        }
                    } else if let Some(fix) = &item.fix {
                        self.set_status(format!("Fix: {fix}"), false);
                    } else {
                        self.set_status("No record to open for this issue.", false);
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
            KeyCode::Esc | KeyCode::Char('q' | 'Q') => {
                self.modal_max_scroll.set(None);
                self.overlay = Overlay::None;
            }
            KeyCode::Down | KeyCode::Char('j' | 'J') if total > 0 => {
                picker.selected = (picker.selected + 1).min(total - 1);
                self.overlay = Overlay::Picker(picker);
            }
            KeyCode::Up | KeyCode::Char('k' | 'K') if total > 0 => {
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
                        let serves = match &self.current {
                            Page::Principle { id, .. } => Some(id.as_str()),
                            Page::Rule {
                                principle_id: Some(pid),
                                ..
                            } => Some(pid.as_str()),
                            _ => None,
                        };
                        self.status = None;
                        self.overlay =
                            Overlay::InlineEditor(inline_editor_for_new(kind, &self.page, serves));
                        return StepAction::Continue;
                    }
                    PickerKind::Decision { rule_id } => {
                        self.decide(&rule_id, &chosen.value);
                        return StepAction::Continue;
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
                        self.draft_strength(&rule_id, strength);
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
                    PickerKind::RubricCriterion { rule_id, index } => {
                        return self.handle_rubric_picker_choice(&rule_id, index, &chosen.value);
                    }
                    PickerKind::WhenFlaggedMenu { rule_id } => {
                        self.open_when_flagged_field_picker(Some(&rule_id), &chosen.value);
                        return StepAction::Continue;
                    }
                    PickerKind::AgentsMay { rule_id } => {
                        let class = match chosen.value.as_str() {
                            "discuss" => OrDefault::Value(AgentReach::Discuss),
                            "confirm_first" => OrDefault::Value(AgentReach::ConfirmFirst),
                            "draft_pr" => OrDefault::Value(AgentReach::DraftPr),
                            "merge" => OrDefault::Value(AgentReach::Merge),
                            "default" => OrDefault::DEFAULT,
                            _ => return StepAction::Continue,
                        };
                        let fields = RuleFields {
                            agents_may: Some(class),
                            ..RuleFields::default()
                        };
                        let value = class.held().map_or("default", AgentReach::label);
                        self.draft_when_flagged(rule_id, fields, "agents may", value);
                    }
                    PickerKind::EditBudget { rule_id } => {
                        let budget = match chosen.value.as_str() {
                            "flagged_lines_only" => OrDefault::Value(EditBudget::FlaggedLinesOnly),
                            "same_file_mechanical" => {
                                OrDefault::Value(EditBudget::SameFileMechanical)
                            }
                            "delete_symbol" => OrDefault::Value(EditBudget::DeleteSymbol),
                            "cross_file" => OrDefault::Value(EditBudget::CrossFile),
                            "default" => OrDefault::DEFAULT,
                            _ => return StepAction::Continue,
                        };
                        let fields = RuleFields {
                            edit_budget: Some(budget),
                            ..RuleFields::default()
                        };
                        let value = budget.held().map_or("default", EditBudget::label);
                        self.draft_when_flagged(rule_id, fields, "edit budget", value);
                    }
                    PickerKind::Priority { rule_id } => {
                        let priority = match chosen.value.as_str() {
                            "default" => OrDefault::DEFAULT,
                            value => match value.parse::<u8>() {
                                Ok(priority) => OrDefault::Value(priority),
                                Err(_) => return StepAction::Continue,
                            },
                        };
                        let fields = RuleFields {
                            priority: Some(priority),
                            ..RuleFields::default()
                        };
                        let value = priority
                            .held()
                            .map_or_else(|| "default".to_string(), |p| format!("P{p}"));
                        self.draft_when_flagged(rule_id, fields, "priority", &value);
                    }
                    PickerKind::Batch { rule_id } => {
                        let batch = match chosen.value.as_str() {
                            "none" => BatchField::None,
                            "by-file" => BatchField::ByFile,
                            "by-crate" => BatchField::ByCrate,
                            _ => return StepAction::Continue,
                        };
                        let request = ChangeRequest {
                            project_dir: self.project_dir.clone(),
                            kind: Some(ChangeKind::Rule),
                            record_id: Some(rule_id.clone()),
                            rule: Some(Box::new(RuleFields {
                                batch: Some(batch),
                                ..RuleFields::default()
                            })),
                            actor: self.actor,
                            ..ChangeRequest::default()
                        };
                        self.apply_change(
                            request,
                            &format!("Drafted {rule_id} batch as {}.", chosen.value),
                        );
                    }
                }
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn handle_prompt_key(&mut self, key: KeyEvent, mut prompt: PromptState) -> StepAction {
        match key.code {
            KeyCode::Esc => self.overlay = Overlay::None,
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
                        let response =
                            self.apply_change(request, &format!("Retired {id} in the draft."));
                        if response.state == ServiceState::Success {
                            if let Some(parent) = parent_page(&self.page, &self.current) {
                                self.turn_to(parent, TurnDir::Back);
                            }
                        }
                    }
                    PromptKind::ExtendReason { rule_id, review_by } => {
                        let request = ChangeRequest {
                            project_dir: self.project_dir.clone(),
                            kind: Some(ChangeKind::Rule),
                            record_id: Some(rule_id.clone()),
                            rule: Some(Box::new(RuleFields {
                                review_by: Some(review_by),
                                review_note: Some(text),
                                ..RuleFields::default()
                            })),
                            actor: self.actor,
                            ..ChangeRequest::default()
                        };
                        self.apply_change(
                            request,
                            &format!("Drafted {rule_id}'s review date as {review_by}."),
                        );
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
                    PromptKind::RubricScope { rule_id } => {
                        self.mutate_rubric(&rule_id, |scope, _criteria| {
                            *scope = text;
                            Ok(format!("Updated rubric scope for {rule_id}."))
                        });
                    }
                    PromptKind::RubricQuestion { rule_id, index } => {
                        self.mutate_rubric(&rule_id, |_scope, criteria| {
                            let Some(crit) = criteria.get_mut(index) else {
                                return Err("Criterion not found.".into());
                            };
                            crit.question = text;
                            Ok(format!("Updated criterion {} question.", index + 1))
                        });
                    }
                    PromptKind::RubricUnsure { rule_id, index } => {
                        self.mutate_rubric(&rule_id, |_scope, criteria| {
                            let Some(crit) = criteria.get_mut(index) else {
                                return Err("Criterion not found.".into());
                            };
                            crit.unsure = (!text.is_empty()).then_some(text);
                            Ok(format!("Updated criterion {} unsure note.", index + 1))
                        });
                    }
                    PromptKind::RubricExample {
                        rule_id,
                        index,
                        flag,
                    } => {
                        let (input, reason) = split_example_input_reason(&text, flag);
                        let verdict = if flag {
                            ExampleVerdict::Flag
                        } else {
                            ExampleVerdict::Pass
                        };
                        self.mutate_rubric(&rule_id, |_scope, criteria| {
                            let Some(crit) = criteria.get_mut(index) else {
                                return Err("Criterion not found.".into());
                            };
                            if let Some(ex) =
                                crit.examples.iter_mut().find(|e| e.expected == verdict)
                            {
                                ex.input = input;
                                ex.reason = reason;
                            } else {
                                crit.examples.push(RuleExample {
                                    input,
                                    expected: verdict,
                                    reason,
                                    path: None,
                                    fixture: None,
                                    escaped: None,
                                });
                            }
                            let label = if flag { "flag" } else { "pass" };
                            Ok(format!("Updated criterion {} {label} example.", index + 1))
                        });
                    }
                    PromptKind::RubricAddCriterion { rule_id } => {
                        let mut new_idx = None;
                        self.mutate_rubric(&rule_id, |_scope, criteria| {
                            if criteria.len() >= *RUBRIC_CRITERIA.end() {
                                return Err(format!(
                                    "A rubric can hold at most {} criteria.",
                                    RUBRIC_CRITERIA.end()
                                ));
                            }
                            criteria.push(Criterion {
                                question: text,
                                unsure: None,
                                examples: vec![
                                    RuleExample {
                                        input: "// passing example".into(),
                                        expected: ExampleVerdict::Pass,
                                        reason: "Satisfies this criterion.".into(),
                                        path: None,
                                        fixture: None,
                                        escaped: None,
                                    },
                                    RuleExample {
                                        input: "// failing example".into(),
                                        expected: ExampleVerdict::Flag,
                                        reason: "Violates this criterion.".into(),
                                        path: None,
                                        fixture: None,
                                        escaped: None,
                                    },
                                ],
                            });
                            let n = criteria.len();
                            new_idx = Some(n - 1);
                            Ok(format!(
                                "Added criterion {n} — press Enter to refine its examples."
                            ))
                        });
                        if let Some(idx) = new_idx {
                            self.cursor = idx;
                        }
                    }
                }
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn handle_inline_editor_key(
        &mut self,
        key: KeyEvent,
        mut editor: InlineEditorState,
    ) -> StepAction {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
                if self.status.as_ref().is_some_and(|s| s.warn) {
                    self.status = None;
                }
                return StepAction::Continue;
            }
            KeyCode::Tab => {
                editor.next_field();
                self.overlay = Overlay::InlineEditor(editor);
                return StepAction::Continue;
            }
            KeyCode::BackTab => {
                editor.prev_field();
                self.overlay = Overlay::InlineEditor(editor);
                return StepAction::Continue;
            }
            KeyCode::Down => {
                editor.step_down();
                self.overlay = Overlay::InlineEditor(editor);
                return StepAction::Continue;
            }
            KeyCode::Up => {
                editor.step_up();
                self.overlay = Overlay::InlineEditor(editor);
                return StepAction::Continue;
            }
            KeyCode::Char('o' | 'O') if ctrl => {
                if let Some(initial) = editor.raw_editor_initial.take() {
                    self.overlay = Overlay::None;
                    return StepAction::LaunchEditor { initial };
                }
                self.overlay = Overlay::InlineEditor(editor);
                return StepAction::Continue;
            }
            KeyCode::Enter => {
                return self.submit_inline_editor(editor);
            }
            KeyCode::Char('s' | 'S') if ctrl => {
                return self.submit_inline_editor(editor);
            }
            KeyCode::Left => {
                if let Some(field) = editor.active_field_mut() {
                    field.move_left();
                }
            }
            KeyCode::Right => {
                if let Some(field) = editor.active_field_mut() {
                    field.move_right();
                }
            }
            KeyCode::Home => {
                if let Some(field) = editor.active_field_mut() {
                    field.move_home();
                }
            }
            KeyCode::Char('a' | 'A') if ctrl => {
                if let Some(field) = editor.active_field_mut() {
                    field.move_home();
                }
            }
            KeyCode::End => {
                if let Some(field) = editor.active_field_mut() {
                    field.move_end();
                }
            }
            KeyCode::Char('e' | 'E') if ctrl => {
                if let Some(field) = editor.active_field_mut() {
                    field.move_end();
                }
            }
            KeyCode::Backspace => {
                if let Some(field) = editor.active_field_mut() {
                    field.backspace();
                }
            }
            KeyCode::Delete => {
                if let Some(field) = editor.active_field_mut() {
                    field.delete();
                }
            }
            KeyCode::Char('u' | 'U') if ctrl => {
                if let Some(field) = editor.active_field_mut() {
                    field.clear();
                }
            }
            KeyCode::Char('w' | 'W') if ctrl => {
                if let Some(field) = editor.active_field_mut() {
                    field.delete_prev_word();
                }
            }
            KeyCode::Char(ch) if !ctrl && !alt => {
                if let Some(field) = editor.active_field_mut() {
                    field.insert_char(ch);
                }
            }
            _ => {}
        }
        self.overlay = Overlay::InlineEditor(editor);
        StepAction::Continue
    }

    fn submit_inline_editor(&mut self, mut editor: InlineEditorState) -> StepAction {
        match build_inline_change(&editor, &self.page, &self.project_dir, self.actor) {
            Ok(plan) => {
                let response = self.apply_change(plan.request, &plan.success_note);
                if response.state == ServiceState::Success {
                    self.overlay = Overlay::None;
                    if let Some(record_id) = plan.navigate_record {
                        if let Some(dest) = page_for_record(&self.page, &record_id) {
                            if dest != self.current {
                                self.current = dest;
                                self.cursor = 0;
                                self.scroll.set(0);
                                self.selected_seen.set(None);
                                self.scroll_x = 0;
                                self.max_scroll.set(None);
                                self.max_scroll_x.set(None);
                                self.anim.trigger_turn(TurnDir::Forward);
                            }
                        }
                    } else if let Some(cat_id) = plan.navigate_category {
                        let dest = Page::Category { id: cat_id };
                        if dest != self.current {
                            self.current = dest;
                            self.cursor = 0;
                            self.scroll.set(0);
                            self.selected_seen.set(None);
                            self.scroll_x = 0;
                            self.max_scroll.set(None);
                            self.max_scroll_x.set(None);
                            self.anim.trigger_turn(TurnDir::Forward);
                        }
                    }
                } else {
                    self.overlay = Overlay::InlineEditor(editor);
                }
            }
            Err((bad_idx, msg)) => {
                editor.active = bad_idx.min(editor.fields.len().saturating_sub(1));
                self.set_status(msg, true);
                self.overlay = Overlay::InlineEditor(editor);
            }
        }
        StepAction::Continue
    }

    fn handle_setup_key(&mut self, key: KeyEvent) -> StepAction {
        let starters_len = self
            .page
            .setup
            .as_ref()
            .map_or(0, |setup| setup.starters.len());
        let total = starters_len + 3;
        match key.code {
            KeyCode::Char('q' | 'Q') => return StepAction::Quit,
            KeyCode::Char('?') => {
                self.modal_max_scroll.set(None);
                self.overlay = Overlay::Help { scroll: 0 };
            }
            KeyCode::Esc => {
                if self.status.is_some() {
                    self.status = None;
                } else {
                    self.setup_dismissed = true;
                    self.anim.trigger_turn(TurnDir::Forward);
                }
            }
            KeyCode::Down | KeyCode::Char('j' | 'J') => {
                self.setup_cursor = (self.setup_cursor + 1).min(total.saturating_sub(1));
            }
            KeyCode::Up | KeyCode::Char('k' | 'K') => {
                self.setup_cursor = self.setup_cursor.saturating_sub(1);
            }
            KeyCode::Char('p' | 'P') => {
                if self.page.pending.is_some() {
                    self.modal_max_scroll.set(None);
                    self.overlay = Overlay::Pending { scroll: 0 };
                } else {
                    self.set_status(
                        "No pending changes yet; draft a purpose or starter rule first.",
                        false,
                    );
                }
            }
            KeyCode::Char('a' | 'A') if self.editable() => {
                if self.page.pending.is_some() {
                    self.modal_max_scroll.set(None);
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
                        let allowance = crate::starter::allowance(&self.project_dir, &starter.id);
                        let until = allowance
                            .as_ref()
                            .map(|held| format!(" It may block unproven until {}.", held.until))
                            .unwrap_or_default();
                        let definition: Option<ChangeDefinition> =
                            serde_json::from_value(starter.edit.definition.clone()).ok();
                        let request = ChangeRequest {
                            project_dir: self.project_dir.clone(),
                            kind: Some(ChangeKind::Rule),
                            record_id: starter.edit.record_id,
                            content: Some(starter.edit.content),
                            rationale: starter.edit.rationale,
                            definition: definition.map(Box::new),
                            rule: allowance.map(|allowance| {
                                Box::new(RuleFields {
                                    proof_allowance: Some(AllowanceField::Given(allowance)),
                                    ..RuleFields::default()
                                })
                            }),
                            actor: self.actor,
                            ..ChangeRequest::default()
                        };
                        self.apply_change(
                            request,
                            &format!("Adopted starter {}.{until}", starter.id),
                        );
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

    fn handle_page_key(&mut self, key: KeyEvent) -> StepAction {
        let targets = self.targets();
        let has_list = !targets.is_empty();
        let rubric_len = self.active_rubric_len();
        let rule_rows = self.active_rule_rows();

        match key.code {
            KeyCode::Char('q' | 'Q') => return StepAction::Quit,
            KeyCode::Esc => {
                if self.status.is_some() {
                    self.status = None;
                    self.refused_draft = None;
                } else if !self.search.is_empty() {
                    self.search.clear();
                    self.cursor = 0;
                } else if let Some(parent) = parent_page(&self.page, &self.current) {
                    self.turn_to(parent, TurnDir::Back);
                }
            }
            KeyCode::Left if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.scroll_x = self.clamp_scroll_x(self.scroll_x).saturating_sub(6);
            }
            KeyCode::Right if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.scroll_x = self.clamp_scroll_x(self.scroll_x.saturating_add(6));
            }
            KeyCode::Char('<') => {
                self.scroll_x = self.clamp_scroll_x(self.scroll_x).saturating_sub(6);
            }
            KeyCode::Char('>') => {
                self.scroll_x = self.clamp_scroll_x(self.scroll_x.saturating_add(6));
            }
            KeyCode::Left | KeyCode::Backspace | KeyCode::Char('h') => {
                if let Some(parent) = parent_page(&self.page, &self.current) {
                    self.turn_to(parent, TurnDir::Back);
                }
            }
            KeyCode::Char('H') => {
                if self.current != Page::Contents {
                    self.turn_to(Page::Contents, TurnDir::Back);
                }
            }
            KeyCode::Enter if rubric_len > 0 && self.editable() => {
                self.open_rubric_criterion_picker();
            }
            KeyCode::Enter if !rule_rows.is_empty() => {
                let row = rule_rows[self.cursor.min(rule_rows.len() - 1)];
                self.edit_rule_row(row);
            }
            KeyCode::Char('a' | 'A') if rubric_len > 0 && self.editable() => {
                self.open_add_rubric_criterion_prompt();
            }
            KeyCode::Char('x' | 'X') if rubric_len > 0 && self.editable() => {
                self.remove_selected_rubric_criterion();
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l' | 'L') if has_list => {
                if let Some(target) = targets.get(self.cursor).cloned() {
                    self.open_target(target);
                }
            }
            KeyCode::Char(ch) if ('1'..='9').contains(&ch) && has_list => {
                let idx = (ch as usize) - ('1' as usize);
                if let Some(target) = targets.get(idx).cloned() {
                    self.open_target(target);
                }
            }
            KeyCode::Down | KeyCode::Char('j' | 'J') => {
                // Past the last selectable row the key scrolls, so text
                // below it can be reached.
                let rows = if has_list {
                    targets.len()
                } else if rubric_len > 0 {
                    rubric_len
                } else {
                    rule_rows.len()
                };
                if self.cursor + 1 < rows {
                    self.cursor += 1;
                } else {
                    self.scroll_by(2);
                }
            }
            KeyCode::Up | KeyCode::Char('k' | 'K') => {
                // Above the first selectable row the key scrolls, so text
                // above it can be reached.
                if self.cursor > 0 && (has_list || rubric_len > 0 || !rule_rows.is_empty()) {
                    self.cursor -= 1;
                } else {
                    self.scroll_by(-2);
                }
            }
            KeyCode::PageDown => {
                self.scroll_by(10);
            }
            KeyCode::PageUp => {
                self.scroll_by(-10);
            }
            KeyCode::Char('[') => {
                if let Some(prev) = sibling_rule(&self.page, &self.current, -1) {
                    self.turn_to(prev, TurnDir::Back);
                }
            }
            KeyCode::Char(']') => {
                if let Some(next) = sibling_rule(&self.page, &self.current, 1) {
                    self.turn_to(next, TurnDir::Forward);
                }
            }
            KeyCode::Char('c' | 'C' | 'g') => {
                if self.current != Page::Changelog {
                    self.turn_to(Page::Changelog, TurnDir::Forward);
                }
            }
            KeyCode::Char('t' | 'T') => {
                if self.current != Page::Defaults {
                    self.turn_to(Page::Defaults, TurnDir::Forward);
                }
            }
            KeyCode::Char('m' | 'M') => {
                if self.page.campaigns.is_empty() {
                    self.set_status("No active campaigns yet. Press N to draft one.", false);
                } else if self.current != Page::Campaigns {
                    self.turn_to(Page::Campaigns, TurnDir::Forward);
                }
            }
            KeyCode::Char('d' | 'D') => {
                self.show_details = !self.show_details;
                self.max_scroll.set(None);
            }
            KeyCode::Char('/') => {
                self.overlay = Overlay::Search;
            }
            KeyCode::Char('p' | 'P') => {
                if self.page.pending.is_some() {
                    self.modal_max_scroll.set(None);
                    self.overlay = Overlay::Pending { scroll: 0 };
                } else {
                    self.set_status(
                        "No pending changes; whetstone/rulebook.json matches HEAD.",
                        false,
                    );
                }
            }
            KeyCode::Char('!') => {
                self.modal_max_scroll.set(None);
                self.overlay = Overlay::Health { selected: 0 };
            }
            KeyCode::Char('?') => {
                self.modal_max_scroll.set(None);
                self.overlay = Overlay::Help { scroll: 0 };
            }
            KeyCode::Char('f' | 'F') => {
                self.run_fixtures();
            }
            KeyCode::Char('R') => {
                self.reload();
                self.set_status("Reloaded whetstone/rulebook.json.", false);
            }
            KeyCode::Char('u' | 'U') if self.editable() => {
                if let Some(draft) = self.refused_draft.take() {
                    self.apply_editor_text(draft, true);
                }
            }
            KeyCode::Char('s' | 'S') if self.editable() => {
                self.open_strength_picker();
            }
            KeyCode::Char('w' | 'W') if self.editable() => {
                self.open_when_flagged_picker();
            }
            KeyCode::Char('o' | 'O') => self.open_script_page(),
            KeyCode::Char('v' | 'V') if self.editable() => {
                self.open_serves_picker();
            }
            KeyCode::Char('n' | 'N') if self.editable() => {
                self.open_new_picker();
            }
            KeyCode::Char('e' | 'E') if self.editable() => {
                if let Page::Script { id, .. } = &self.current {
                    let script = find_rule(&self.page, id).and_then(|r| r.check.script.clone());
                    let readable = self.script.as_ref().is_some_and(|s| s.problem.is_none());
                    match script {
                        Some(rel) if readable => {
                            return StepAction::EditFile {
                                path: self.project_dir.join(rel),
                            };
                        }
                        _ => {
                            self.set_status("This script cannot be opened here.", true);
                            return StepAction::Continue;
                        }
                    }
                }
                if let Some(editor) = inline_editor_for_page(&self.page, &self.current) {
                    self.status = None;
                    self.overlay = Overlay::InlineEditor(editor);
                    return StepAction::Continue;
                }
                if matches!(
                    &self.current,
                    Page::Category { id } if id == UNCATEGORIZED_ID || id == UNLINKED_ID
                ) {
                    self.set_status(
                        "This is a synthetic grouping; press N to create a named category.",
                        true,
                    );
                } else {
                    self.set_status(
                        "Turn to Home, a Campaign, a Category, a Principle or a Rule to edit.",
                        true,
                    );
                }
            }
            KeyCode::Char('r') if self.editable() => {
                let target = match &self.current {
                    Page::Rule { id, .. } | Page::Principle { id, .. } => Some(id.clone()),
                    _ => None,
                };
                if let Some(id) = target {
                    self.open_retire_prompt(id);
                } else {
                    self.set_status(
                        "Open a principle or rule to retire it, or press Shift+R to reload.",
                        false,
                    );
                }
            }
            _ => {}
        }
        StepAction::Continue
    }

    fn open_retire_prompt(&mut self, id: String) {
        self.modal_max_scroll.set(None);
        self.overlay = Overlay::Prompt(PromptState {
            title: format!("Retire {id}"),
            hint: "Why retire it? The reason stays in the rulebook and commit.".into(),
            kind: PromptKind::RetireReason { id },
            input: String::new(),
            required: true,
        });
    }

    fn draft_strength(&mut self, rule_id: &str, strength: Strength) {
        let request = ChangeRequest {
            project_dir: self.project_dir.clone(),
            kind: Some(ChangeKind::Rule),
            record_id: Some(rule_id.to_string()),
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

    /// Enter on a rule owed a decision: the outcomes the projection offers
    /// for it, or its page when the dashboard is read-only.
    fn open_decision_picker(&mut self, rule_id: &str) {
        if !self.editable() {
            if let Some(page) = page_for_record(&self.page, rule_id) {
                self.turn_to(page, TurnDir::Forward);
            }
            return;
        }
        let Some(decision) = self.page.decisions_owed.iter().find(|d| d.id == rule_id) else {
            return;
        };
        let option = |label: &str, hint: String| PickerOption {
            label: label.into(),
            hint,
            value: label.to_ascii_lowercase(),
        };
        let mut options = vec![option(
            "Open",
            "Read the rule before deciding; nothing changes".into(),
        )];
        if decision.commands.promote.is_some() {
            options.push(option(
                "Promote",
                "Make it a must rule, which blocks commit, push and CI".into(),
            ));
        }
        options.push(option(
            "Tighten",
            format!("Edit it: {}", decision.tighten_note),
        ));
        if decision.commands.extend.is_some() {
            options.push(option(
                "Extend",
                format!("Decide by {} instead, and say why", decision.extend_to),
            ));
        }
        if !decision.expired_exclusions.is_empty() {
            let globs = decision
                .expired_exclusions
                .iter()
                .map(|entry| entry.glob.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            options.extend([
                option(
                    "Renew",
                    format!("Exclude {globs} until {} instead", decision.extend_to),
                ),
                option("Drop", format!("Check {globs} again")),
            ]);
        }
        options.push(option("Retire", "Take it out, and say why".into()));
        self.modal_max_scroll.set(None);
        self.overlay = Overlay::Picker(PickerState {
            title: format!("Decide {rule_id}"),
            kind: PickerKind::Decision {
                rule_id: rule_id.to_string(),
            },
            options,
            selected: 0,
        });
    }

    /// Give the rule's expired exclusions a later last day, or take them
    /// off and keep the others with their reasons.
    fn draft_exclusions(&mut self, rule_id: &str, renew: bool) {
        let owed = self.page.decisions_owed.iter().find(|d| d.id == rule_id);
        let (Some(decision), Some(rule)) = (owed, find_rule(&self.page, rule_id)) else {
            return;
        };
        let expired = decision
            .expired_exclusions
            .iter()
            .map(|entry| entry.glob.clone())
            .collect::<Vec<_>>();
        let until = decision.extend_to;
        let (fields, done) = if renew {
            (
                RuleFields {
                    renew_exclude: Some(RenewedExclusions {
                        globs: expired,
                        until,
                        reason: None,
                    }),
                    ..RuleFields::default()
                },
                format!("Drafted {rule_id}'s expired exclusions until {until}."),
            )
        } else {
            (
                RuleFields {
                    exclude: Some(
                        rule.exclude
                            .iter()
                            .filter(|glob| !expired.contains(glob))
                            .map(|glob| glob.as_str().into())
                            .collect(),
                    ),
                    ..RuleFields::default()
                },
                format!("Drafted {rule_id} without its expired exclusions."),
            )
        };
        let request = ChangeRequest {
            project_dir: self.project_dir.clone(),
            kind: Some(ChangeKind::Rule),
            record_id: Some(rule_id.to_string()),
            rule: Some(Box::new(fields)),
            actor: self.actor,
            ..ChangeRequest::default()
        };
        self.apply_change(request, &done);
    }

    /// Carry out the outcome chosen for a rule owed a decision.
    fn decide(&mut self, rule_id: &str, outcome: &str) {
        match outcome {
            "promote" => self.draft_strength(rule_id, Strength::Must),
            "extend" => {
                let owed = self.page.decisions_owed.iter().find(|d| d.id == rule_id);
                let Some(review_by) = owed.map(|decision| decision.extend_to) else {
                    return;
                };
                self.overlay = Overlay::Prompt(PromptState {
                    title: format!("Extend {rule_id} to {review_by}"),
                    hint: "Why decide later? The reason stays on the rule.".into(),
                    kind: PromptKind::ExtendReason {
                        rule_id: rule_id.to_string(),
                        review_by,
                    },
                    input: String::new(),
                    required: true,
                });
            }
            "renew" | "drop" => self.draft_exclusions(rule_id, outcome == "renew"),
            "retire" => self.open_retire_prompt(rule_id.to_string()),
            _ => {
                let Some(page) = page_for_record(&self.page, rule_id) else {
                    return;
                };
                self.turn_to(page, TurnDir::Forward);
                if outcome == "tighten" {
                    if let Some(editor) = inline_editor_for_page(&self.page, &self.current) {
                        self.overlay = Overlay::InlineEditor(editor);
                    }
                }
            }
        }
    }

    fn open_target(&mut self, target: PageTarget) {
        match target {
            PageTarget::HealthItem(index) => {
                if let Some(item) = self.page.health.items.get(index) {
                    if let Some(record_id) = item.records.first() {
                        if let Some(dest) = page_for_record(&self.page, record_id) {
                            self.turn_to(dest, TurnDir::Forward);
                            return;
                        }
                    }
                }
                self.overlay = Overlay::Health { selected: index };
            }
            PageTarget::PendingDraft(_) => {
                if self.page.pending.is_some() {
                    self.overlay = Overlay::Pending { scroll: 0 };
                }
            }
            PageTarget::Decision(rule_id) => self.open_decision_picker(&rule_id),
            PageTarget::Campaign(id) => self.turn_to(Page::Campaign { id }, TurnDir::Forward),
            PageTarget::Category(id) => self.turn_to(Page::Category { id }, TurnDir::Forward),
            PageTarget::Principle { category_id, id } => {
                self.turn_to(Page::Principle { category_id, id }, TurnDir::Forward)
            }
            PageTarget::Rule {
                category_id,
                principle_id,
                id,
            } => self.turn_to(
                Page::Rule {
                    category_id,
                    principle_id,
                    id,
                },
                TurnDir::Forward,
            ),
            PageTarget::Retired(_) => self.turn_to(Page::Retired, TurnDir::Forward),
            PageTarget::Default(field) => {
                if self.editable() {
                    self.open_when_flagged_field_picker(None, field);
                } else {
                    self.set_status("This dashboard is read-only.", true);
                }
            }
        }
    }

    /// Enter on a rule's grid row: the picker or the form field that row's
    /// value is written with.
    fn edit_rule_row(&mut self, row: RuleRow) {
        let field = match row {
            RuleRow::Enforces => return self.open_strength_picker(),
            RuleRow::AgentsMay => return self.open_when_flagged_picker(),
            RuleRow::Check => None,
            RuleRow::Scope => Some("paths"),
            RuleRow::Except => Some("exclude"),
        };
        let Some(mut editor) = inline_editor_for_page(&self.page, &self.current) else {
            return;
        };
        let active = match field {
            Some(key) => editor.fields.iter().position(|f| f.key == key),
            None => ["ast_query", "lint_tool", "fmt_tool", "command"]
                .iter()
                .find_map(|key| editor.fields.iter().position(|f| f.key == *key)),
        };
        if let Some(active) = active {
            editor.active = active;
        }
        self.status = None;
        self.overlay = Overlay::InlineEditor(editor);
    }

    /// `O` on a rule page: its `whetstone/checks/` script as a page of its own.
    fn open_script_page(&mut self) {
        let Page::Rule {
            category_id,
            principle_id,
            id,
        } = &self.current
        else {
            return;
        };
        let has_script = find_rule(&self.page, id).is_some_and(|r| r.check.script.is_some());
        if !has_script {
            self.set_status("This rule runs no whetstone/checks/ script.", false);
            return;
        }
        let next = Page::Script {
            category_id: category_id.clone(),
            principle_id: principle_id.clone(),
            id: id.clone(),
        };
        self.turn_to(next, TurnDir::Forward);
    }

    fn run_fixtures(&mut self) {
        let rules = match &self.current {
            Page::Rule { id, .. } => vec![id.clone()],
            _ => Vec::new(),
        };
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
        let Page::Rule { id: rule_id, .. } = &self.current else {
            self.set_status(
                "Turn to a rule page first to change its gate strength.",
                true,
            );
            return;
        };
        let rule_id = rule_id.clone();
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

    /// Draft one `when_flagged` value of a rule, or of the rulebook's
    /// defaults when `rule_id` is none, through `wh change`.
    fn draft_when_flagged(
        &mut self,
        rule_id: Option<String>,
        fields: RuleFields,
        what: &str,
        value: &str,
    ) {
        let note = match &rule_id {
            Some(id) if value == "default" => format!("Drafted {id} to inherit its {what}."),
            Some(id) => format!("Drafted {id}: {what} {value}."),
            None if value == "default" => format!("Drafted the {what} default as built-in."),
            None => format!("Drafted the {what} default as {value}."),
        };
        let request = ChangeRequest {
            project_dir: self.project_dir.clone(),
            kind: Some(if rule_id.is_some() {
                ChangeKind::Rule
            } else {
                ChangeKind::Defaults
            }),
            record_id: rule_id,
            rule: Some(Box::new(fields)),
            actor: self.actor,
            ..ChangeRequest::default()
        };
        self.apply_change(request, &note);
    }

    fn open_when_flagged_picker(&mut self) {
        let Page::Rule { id: rule_id, .. } = &self.current else {
            self.set_status(
                "Turn to a rule page first to set what happens when it flags.",
                true,
            );
            return;
        };
        let rule_id = rule_id.clone();
        let Some(rule) = find_rule(&self.page, &rule_id) else {
            return;
        };
        if rule.validation == "soft" {
            self.set_status(
                "Soft rubrics are host-judged and cannot take an edit_budget, a batch, or agents may merge.",
                true,
            );
            return;
        }
        let flagged = &rule.when_flagged;
        let tag = |own: bool| if own { "" } else { " · default" };
        let batch_now = flagged.batch.unwrap_or("none");
        let options = vec![
            PickerOption {
                label: "Agents may".into(),
                hint: format!(
                    "Currently: {}{} (discuss, confirm_first, draft_pr, merge, default)",
                    flagged.agents_may,
                    tag(flagged.from.agents_may.is_own())
                ),
                value: "class".into(),
            },
            PickerOption {
                label: "Edit budget".into(),
                hint: format!(
                    "Currently: {}{}",
                    flagged.edit_budget,
                    tag(flagged.from.edit_budget.is_own())
                ),
                value: "scope".into(),
            },
            PickerOption {
                label: "Priority".into(),
                hint: format!(
                    "Currently: P{}{} (0 urgent .. 4 low)",
                    flagged.priority,
                    tag(flagged.from.priority.is_own())
                ),
                value: "priority".into(),
            },
            PickerOption {
                label: "Batch".into(),
                hint: format!("Currently: {batch_now} (none, by-file, by-crate)"),
                value: "batch".into(),
            },
        ];
        self.overlay = Overlay::Picker(PickerState {
            title: format!("When {rule_id} flags"),
            kind: PickerKind::WhenFlaggedMenu { rule_id },
            options,
            selected: 0,
        });
    }

    /// The picker for one `when_flagged` value of a rule, or of the
    /// rulebook's defaults when `rule_id` is none. Its first choice drops
    /// the value: a rule then inherits the default, the defaults the
    /// built-in value.
    fn open_when_flagged_field_picker(&mut self, rule_id: Option<&str>, field: &str) {
        let (agents_may, edit_budget, priority, batch, inherited) = match rule_id {
            Some(id) => {
                let Some(rule) = find_rule(&self.page, id) else {
                    return;
                };
                let flagged = &rule.when_flagged;
                let inherited = match field {
                    "class" => !flagged.from.agents_may.is_own(),
                    "scope" => !flagged.from.edit_budget.is_own(),
                    "priority" => !flagged.from.priority.is_own(),
                    _ => false,
                };
                (
                    flagged.agents_may,
                    flagged.edit_budget,
                    flagged.priority,
                    flagged.batch.unwrap_or("none"),
                    inherited,
                )
            }
            None => {
                let defaults = &self.page.defaults.when_flagged;
                let inherited = match field {
                    "class" => defaults.from.agents_may == Origin::BuiltIn,
                    "scope" => defaults.from.edit_budget == Origin::BuiltIn,
                    "priority" => defaults.from.priority == Origin::BuiltIn,
                    _ => false,
                };
                (
                    defaults.agents_may,
                    defaults.edit_budget,
                    defaults.priority,
                    "none",
                    inherited,
                )
            }
        };
        let for_whom =
            rule_id.map_or_else(|| "the rulebook's default".to_string(), |id| id.to_string());
        let fallback = PickerOption {
            label: if rule_id.is_some() {
                "Use default".into()
            } else {
                "Use built-in".into()
            },
            hint: if rule_id.is_some() {
                "Drop this rule's own value and inherit the rulebook's default".into()
            } else {
                "Drop the rulebook's value and use Whetstone's built-in one".into()
            },
            value: "default".into(),
        };
        let option = |label: &str, hint: &str| PickerOption {
            label: label.into(),
            hint: hint.into(),
            value: label.into(),
        };
        let selected = |options: &[PickerOption], current: &str| {
            if inherited {
                0
            } else {
                options
                    .iter()
                    .position(|opt| opt.value == current)
                    .unwrap_or(0)
            }
        };
        match field {
            "class" => {
                let mut options = vec![fallback];
                options.extend([
                    option("discuss", "Post the flag and ask; never fix it"),
                    option("confirm_first", "Fix it once a person approves the plan"),
                    option("draft_pr", "Open the fix as a draft PR"),
                    option(
                        "merge",
                        "Open the fix and hand it to the host's merge gate with no person",
                    ),
                ]);
                let selected = selected(&options, agents_may);
                self.overlay = Overlay::Picker(PickerState {
                    title: format!("Agents may for {for_whom}"),
                    kind: PickerKind::AgentsMay {
                        rule_id: rule_id.map(str::to_string),
                    },
                    options,
                    selected,
                });
            }
            "scope" => {
                let mut options = vec![fallback];
                options.extend([
                    option("flagged_lines_only", "Edit the flagged lines only"),
                    option(
                        "same_file_mechanical",
                        "Make mechanical edits within the flagged file",
                    ),
                    option(
                        "delete_symbol",
                        "Delete the flagged symbol and its local bindings",
                    ),
                    option("cross_file", "Edit across files"),
                ]);
                let selected = selected(&options, edit_budget);
                self.overlay = Overlay::Picker(PickerState {
                    title: format!("Edit budget for {for_whom}"),
                    kind: PickerKind::EditBudget {
                        rule_id: rule_id.map(str::to_string),
                    },
                    options,
                    selected,
                });
            }
            "priority" => {
                let mut options = vec![fallback];
                for (value, hint) in [
                    ("0", "Most urgent"),
                    ("1", "High urgency"),
                    ("2", "The built-in priority"),
                    ("3", "Low urgency"),
                    ("4", "Lowest urgency"),
                ] {
                    options.push(PickerOption {
                        label: format!("P{value}"),
                        hint: hint.into(),
                        value: value.into(),
                    });
                }
                let selected = selected(&options, &priority.to_string());
                self.overlay = Overlay::Picker(PickerState {
                    title: format!("Priority for {for_whom}"),
                    kind: PickerKind::Priority {
                        rule_id: rule_id.map(str::to_string),
                    },
                    options,
                    selected,
                });
            }
            "batch" => {
                let Some(rule_id) = rule_id else {
                    return;
                };
                let options = vec![
                    option("none", "One finding per flag"),
                    option("by-file", "Group flags into one finding per file"),
                    option(
                        "by-crate",
                        "Group flags into one finding per crate or package",
                    ),
                ];
                let selected = options
                    .iter()
                    .position(|opt| opt.value == batch)
                    .unwrap_or(0);
                self.overlay = Overlay::Picker(PickerState {
                    title: format!("Batch for {rule_id}"),
                    kind: PickerKind::Batch {
                        rule_id: rule_id.to_string(),
                    },
                    options,
                    selected,
                });
            }
            _ => {}
        }
    }

    fn open_serves_picker(&mut self) {
        let Page::Rule { id: rule_id, .. } = &self.current else {
            self.set_status("Turn to a rule page first to link it to a principle.", true);
            return;
        };
        let rule_id = rule_id.clone();
        if self.page.principles.is_empty() {
            self.set_status("No principles held yet; press N to add one.", true);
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
            title: "Draft a New Rulebook Entry".into(),
            kind: PickerKind::NewRecord,
            options,
            selected: 0,
        });
    }

    fn open_rubric_criterion_picker(&mut self) {
        let Page::Rule { id: rule_id, .. } = &self.current else {
            return;
        };
        let rule_id = rule_id.clone();
        let Some(rule) = find_rule(&self.page, &rule_id) else {
            return;
        };
        let Some(rubric) = &rule.rubric else {
            return;
        };
        if rubric.criteria.is_empty() {
            return;
        }
        let index = self.cursor.min(rubric.criteria.len() - 1);
        let crit = &rubric.criteria[index];
        let options = vec![
            PickerOption {
                label: "Question".into(),
                hint: crit.question.clone(),
                value: "question".into(),
            },
            PickerOption {
                label: "Pass example".into(),
                hint: crit
                    .examples
                    .iter()
                    .find(|e| e.expected == "pass")
                    .map(|e| format!("{} — {}", e.input, e.reason))
                    .unwrap_or_else(|| "Set passing example".into()),
                value: "pass".into(),
            },
            PickerOption {
                label: "Flag example".into(),
                hint: crit
                    .examples
                    .iter()
                    .find(|e| e.expected == "flag")
                    .map(|e| format!("{} — {}", e.input, e.reason))
                    .unwrap_or_else(|| "Set flagging example".into()),
                value: "flag".into(),
            },
            PickerOption {
                label: "Unsure note".into(),
                hint: crit
                    .unsure
                    .clone()
                    .unwrap_or_else(|| "(none — press Enter to add)".into()),
                value: "unsure".into(),
            },
            PickerOption {
                label: "Rubric scope".into(),
                hint: rubric.scope.clone(),
                value: "scope".into(),
            },
            PickerOption {
                label: "Edit rule details".into(),
                hint: "Edit statement, rationale, scope, or rubric scope inline".into(),
                value: "rule_edit".into(),
            },
        ];
        self.overlay = Overlay::Picker(PickerState {
            title: format!("Edit Criterion {}", index + 1),
            kind: PickerKind::RubricCriterion { rule_id, index },
            options,
            selected: 0,
        });
    }

    fn handle_rubric_picker_choice(
        &mut self,
        rule_id: &str,
        index: usize,
        choice: &str,
    ) -> StepAction {
        if choice == "rule_edit" {
            if let Some(editor) = inline_editor_for_page(&self.page, &self.current) {
                self.status = None;
                self.overlay = Overlay::InlineEditor(editor);
            }
            return StepAction::Continue;
        }
        let Some(rule) = find_rule(&self.page, rule_id) else {
            return StepAction::Continue;
        };
        let Some(rubric) = &rule.rubric else {
            return StepAction::Continue;
        };
        let Some(crit) = rubric.criteria.get(index) else {
            return StepAction::Continue;
        };

        let prompt = match choice {
            "question" => PromptState {
                title: format!("Criterion {} Question", index + 1),
                hint: "Yes/no question a host judges (at most 300 characters)".into(),
                kind: PromptKind::RubricQuestion {
                    rule_id: rule_id.to_string(),
                    index,
                },
                input: crit.question.clone(),
                required: true,
            },
            "pass" | "flag" => {
                let flag = choice == "flag";
                let expected = if flag { "flag" } else { "pass" };
                let current = crit
                    .examples
                    .iter()
                    .find(|e| e.expected == expected)
                    .map(|e| format!("{} — {}", e.input, e.reason))
                    .unwrap_or_default();
                let label = if flag { "Flag" } else { "Pass" };
                PromptState {
                    title: format!("Criterion {} {label} Example", index + 1),
                    hint: "Format: <code or snippet> — <why it passes/flags>".into(),
                    kind: PromptKind::RubricExample {
                        rule_id: rule_id.to_string(),
                        index,
                        flag,
                    },
                    input: current,
                    required: true,
                }
            }
            "unsure" => PromptState {
                title: format!("Criterion {} Unsure Note", index + 1),
                hint: "When the judge should answer unsure (leave empty to clear)".into(),
                kind: PromptKind::RubricUnsure {
                    rule_id: rule_id.to_string(),
                    index,
                },
                input: crit.unsure.clone().unwrap_or_default(),
                required: false,
            },
            _ => PromptState {
                title: format!("Rubric Scope for {rule_id}"),
                hint: "What of a change this rubric judges (e.g. 'the diff', 'new public APIs')"
                    .into(),
                kind: PromptKind::RubricScope {
                    rule_id: rule_id.to_string(),
                },
                input: rubric.scope.clone(),
                required: true,
            },
        };
        self.overlay = Overlay::Prompt(prompt);
        StepAction::Continue
    }

    fn open_add_rubric_criterion_prompt(&mut self) {
        let Page::Rule { id: rule_id, .. } = &self.current else {
            return;
        };
        let rule_id = rule_id.clone();
        let current_len = self.active_rubric_len();
        if current_len >= *RUBRIC_CRITERIA.end() {
            self.set_status(
                format!(
                    "A rubric can hold at most {} criteria.",
                    RUBRIC_CRITERIA.end()
                ),
                true,
            );
            return;
        }
        self.overlay = Overlay::Prompt(PromptState {
            title: format!("Add Criterion {}", current_len + 1),
            hint: "Yes/no question for the new criterion (starter Pass/Flag examples are created)"
                .into(),
            kind: PromptKind::RubricAddCriterion { rule_id },
            input: String::new(),
            required: true,
        });
    }

    fn remove_selected_rubric_criterion(&mut self) {
        let Page::Rule { id: rule_id, .. } = &self.current else {
            return;
        };
        let rule_id = rule_id.clone();
        let index = self.cursor;
        self.mutate_rubric(&rule_id, |_scope, criteria| {
            if criteria.len() <= *RUBRIC_CRITERIA.start() {
                return Err(format!(
                    "A rubric must keep at least {} criteria.",
                    RUBRIC_CRITERIA.start()
                ));
            }
            if index >= criteria.len() {
                return Err("Criterion not found.".into());
            }
            criteria.remove(index);
            Ok(format!("Removed criterion {}.", index + 1))
        });
    }

    fn mutate_rubric(
        &mut self,
        rule_id: &str,
        mutate: impl FnOnce(&mut String, &mut Vec<Criterion>) -> Result<String, String>,
    ) {
        let Some(rule) = find_rule(&self.page, rule_id).cloned() else {
            self.set_status(format!("Rule {rule_id} not found."), true);
            return;
        };
        let mut def: ChangeDefinition = match serde_json::from_value(rule.edit.definition.clone()) {
            Ok(def) => def,
            Err(error) => {
                self.set_status(format!("Could not read rule definition: {error}"), true);
                return;
            }
        };
        let note = match &mut def {
            ChangeDefinition::Rule {
                enforcer:
                    Enforcer::Rubric {
                        scope, criteria, ..
                    },
                ..
            } => match mutate(scope, criteria) {
                Ok(note) => note,
                Err(error) => {
                    self.set_status(error, true);
                    return;
                }
            },
            _ => {
                self.set_status("This rule does not use a rubric.", true);
                return;
            }
        };
        let request = ChangeRequest {
            project_dir: self.project_dir.clone(),
            kind: Some(ChangeKind::Rule),
            record_id: Some(rule.id),
            content: Some(rule.statement),
            rationale: Some(rule.rationale),
            serves: rule.serves.map(|s| s.id),
            definition: Some(Box::new(def)),
            actor: self.actor,
            ..ChangeRequest::default()
        };
        self.apply_change(request, &note);
    }
}

fn split_example_input_reason(text: &str, flag: bool) -> (String, String) {
    let default_reason = if flag {
        "Violates this criterion.".to_string()
    } else {
        "Satisfies this criterion.".to_string()
    };
    for sep in [" — ", " -- ", " | "] {
        if let Some((left, right)) = text.split_once(sep) {
            let input = left.trim();
            let reason = right.trim();
            if !input.is_empty() && !reason.is_empty() {
                return (input.to_string(), reason.to_string());
            }
        }
    }
    (text.trim().to_string(), default_reason)
}

/// Run the interactive Notebook TUI until the user quits (`q` / `Ctrl-C`).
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
        app.refresh_last_flagged();
        if let Err(error) = terminal.draw(|frame| app.draw(frame)) {
            break Err(error.to_string());
        }
        let has_ticker = app.current == Page::Contents && !app.page.campaigns.is_empty();
        match event::poll(app.anim.poll_interval(has_ticker)) {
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
                    StepAction::EditFile { path } => {
                        let before = std::fs::read(&path).unwrap_or_default();
                        ratatui::restore();
                        let outcome = run_editor_on(&path);
                        terminal = ratatui::init();
                        app.finish_edit_file(&path, &before, outcome);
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
