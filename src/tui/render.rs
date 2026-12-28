//! Minimalist renderer for the `wh dash` TUI.
//!
//! - Home & Setup: 5-row animated 5r×7c levitating diamond logo header +
//!   Option A capitalized editorial project title (`W H E T S T O N E`) +
//!   mission + narrow bordered revolving `CAMPAIGNS ▸` ticker + strictly
//!   aligned sections (`Issues`, `Decisions`, `Categories` or
//!   `Principles`, `Retired`).
//! - Off Home: compact 1-line breadcrumb header (no repeated 5-row logo).
//! - Pre-wrapped prose with exact hanging indents so left-gutter whitespace
//!   never breaks across wrapped lines.
//! - Dynamic screen-wide column rails so sections align cleanly with no dead
//!   void.
//! - Modals auto-size with inner padding, hanging indents, and a pinned bottom
//!   footer bar.

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use ratatui::Frame;

use crate::domain::Origin;
use crate::projection::diff::EntryChange;
use crate::projection::page::{RuleView, WhenFlaggedView};
use crate::proof::ProofState;

use super::anim::{render_gate_pass_stages, render_stone_logo, ticker_slice};
use super::book::{
    chapters, find_campaign, find_principle, find_rule, has_multiple_categories, plural,
    principle_tally, rule_rows, sibling_rule, title_case, Chapter, Page, PageTarget, RuleRow,
    UNCATEGORIZED_ID, UNLINKED_ID,
};
use super::editor::{EditorTarget, InlineEditorState};
use super::theme::Theme;
use super::{App, Overlay, PickerState, PromptState};

/// The widest a paragraph of prose is set. Lists, tables and rules use the
/// terminal's full width; a paragraph wider than this is hard to read.
const MAX_PROSE_WIDTH: usize = 104;

/// One row in a screen-wide aligned table.
struct TableRow {
    section: &'static str,
    selected: bool,
    glyph: &'static str,
    glyph_style: Style,
    title: String,
    title_struck: bool,
    sub: String,
    meta: String,
    meta_style: Style,
}

/// Dynamic column rails computed from the rows visible on a screen so every
/// section lines up cleanly without dead void or premature truncation.
#[derive(Debug, Clone, Copy)]
struct ColumnLayout {
    title_w: usize,
    sub_w: usize,
    meta_w: usize,
}

impl ColumnLayout {
    fn fit(rows: &[TableRow], width: usize) -> Self {
        let max_meta = rows
            .iter()
            .map(|r| r.meta.chars().count())
            .max()
            .unwrap_or(10);
        let meta_w = max_meta.clamp(10, 26).min(width / 3);
        // cursor(2) + glyph(2) + gap(2) + gap(2) + right_margin(2) = 10
        let fixed = 10 + meta_w;
        let avail = width.saturating_sub(fixed);
        let max_title = rows
            .iter()
            .map(|r| r.title.chars().count())
            .max()
            .unwrap_or(16);
        let title_cap = (avail * 46 / 100).clamp(16, 40).min(avail);
        let title_w = max_title.clamp(14, title_cap).min(avail);
        let sub_w = avail.saturating_sub(title_w);
        Self {
            title_w,
            sub_w,
            meta_w,
        }
    }
}

pub fn draw(frame: &mut Frame, app: &App) {
    let full = frame.area();
    if full.width < 24 || full.height < 10 {
        return;
    }

    let sheet = full;

    let show_full_header = matches!(app.current, Page::Contents) || app.in_setup();
    let header_rows: u16 = if show_full_header { 5 } else { 2 };
    let status_rows = u16::from(app.status.is_some());

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_rows), // 5-row logo header on Home, 1-line bar off Home
            Constraint::Min(4),              // Main content
            Constraint::Length(status_rows), // Transient status bar
            Constraint::Length(2),           // Hairline + capitalized footer
        ])
        .split(sheet);

    if show_full_header {
        draw_home_header(frame, rows[0], app);
    } else {
        draw_subpage_header(frame, rows[0], app);
    }

    if let Overlay::InlineEditor(editor) = &app.overlay {
        draw_inline_editor(frame, rows[1], app, editor);
    } else if app.in_setup() {
        draw_setup(frame, rows[1], app);
    } else {
        draw_page_body(frame, rows[1], app);
    }

    if let Some(status) = &app.status {
        let style = if status.warn {
            app.theme.fail()
        } else {
            app.theme.dim()
        };
        let prefix = if status.warn { "! " } else { "· " };
        let line = Line::from(vec![
            Span::raw("  "),
            Span::styled(prefix, style),
            Span::styled(status.text.clone(), style),
        ]);
        frame.render_widget(Paragraph::new(line), rows[2]);
    }

    draw_footer(frame, rows[3], app);

    match &app.overlay {
        Overlay::None | Overlay::InlineEditor(_) => {}
        Overlay::Search => draw_search_bar(frame, rows[0], app, show_full_header),
        Overlay::Pending { scroll } => draw_pending_overlay(frame, full, app, *scroll),
        Overlay::Health { selected } => draw_health_overlay(frame, full, app, *selected),
        Overlay::Picker(picker) => draw_picker_overlay(frame, full, app, picker),
        Overlay::Prompt(prompt) => draw_prompt_overlay(frame, full, app, prompt),
        Overlay::Help { scroll } => draw_help_overlay(frame, full, app, *scroll),
    }
}

fn draw_home_header(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let logo = render_stone_logo(&app.anim, theme);
    let version = env!("CARGO_PKG_VERSION");

    let mut title_row = vec![
        Span::styled("Whetstone", theme.bold()),
        Span::styled(format!(" v{version}"), theme.dim()),
    ];
    if !app.editable() {
        title_row.push(Span::styled("  [Read-only]", theme.dim()));
    }

    let repo = &app.page.header.project;
    let branch = app.page.header.branch.as_deref().unwrap_or("HEAD");
    let path = short_path(&app.project_dir);
    let repo_row = vec![Span::styled(
        format!("{repo} · {branch} · {path}"),
        theme.dim(),
    )];

    let status_row = status_and_date_spans(app, true);

    let filter_row = if !app.search.is_empty() {
        vec![Span::styled(
            format!("Filter: /{}", app.search),
            theme.dim(),
        )]
    } else {
        Vec::new()
    };

    // Row 0 gives headroom for the levitating diamond; metadata aligns with
    // the resting diamond and stationary V-chevron on rows 1..=4.
    let info_rows = [Vec::new(), title_row, repo_row, status_row, filter_row];
    let mut lines = Vec::with_capacity(5);
    for (stone_row, info) in logo.into_iter().zip(info_rows) {
        let mut spans = vec![Span::raw("  ")];
        spans.extend(stone_row.spans);
        spans.push(Span::raw("   "));
        spans.extend(info);
        lines.push(Line::from(spans));
    }

    frame.render_widget(Paragraph::new(lines), area);
}

/// Compact 1-line breadcrumb bar (+ hairline) used on every screen off Home.
/// Collapses earlier crumbs to `…` from the left on narrow screens so the
/// current page name always stays visible in full.
fn draw_subpage_header(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let width = area.width as usize;

    let right_spans = status_and_date_spans(app, false);
    let right_len: usize = right_spans.iter().map(|s| s.content.chars().count()).sum();
    let show_right = width >= right_len + 32;
    let max_left = if show_right {
        width.saturating_sub(right_len + 4)
    } else {
        width.saturating_sub(4)
    };

    let mut trail = vec!["Whetstone".to_string()];
    trail.extend(subpage_breadcrumbs(app));
    let full_len = |parts: &[String]| -> usize {
        4 + parts.iter().map(|s| s.chars().count()).sum::<usize>()
            + parts.len().saturating_sub(1) * 3
    };

    // Collapse from the left into `…` when the full trail exceeds `max_left`.
    let display_trail: Vec<String> = if full_len(&trail) <= max_left || trail.len() <= 1 {
        trail
    } else {
        let mut chosen = vec![trail[trail.len() - 1].clone()];
        for crumb in trail[..trail.len() - 1].iter().rev() {
            let mut candidate = vec!["…".to_string(), crumb.clone()];
            candidate.extend(chosen.iter().cloned());
            if full_len(&candidate) <= max_left {
                chosen.insert(0, crumb.clone());
            } else {
                break;
            }
        }
        let mut out = vec!["…".to_string()];
        out.extend(chosen);
        out
    };

    let last_idx = display_trail.len().saturating_sub(1);
    let mut left_spans = vec![Span::raw("  "), Span::styled("◆ ", theme.accent_bold())];
    let mut used = 4usize;
    for (idx, crumb) in display_trail.into_iter().enumerate() {
        if idx > 0 {
            left_spans.push(Span::styled(" › ", theme.hairline()));
            used += 3;
        }
        let remaining = max_left.saturating_sub(used);
        let label = if idx == last_idx {
            truncate(&crumb, remaining.max(6))
        } else {
            crumb
        };
        let style = if idx == last_idx {
            theme.bold()
        } else {
            theme.dim()
        };
        used += label.chars().count();
        left_spans.push(Span::styled(label, style));
    }

    let mut line_spans = left_spans;
    if show_right && used + right_len + 4 <= width {
        let pad = width.saturating_sub(used + right_len + 2);
        line_spans.push(Span::raw(" ".repeat(pad)));
        line_spans.extend(right_spans);
    }

    let divider = Line::from(vec![
        Span::raw("  "),
        Span::styled(
            "─".repeat(app.anim.plotted_rule_width(width.saturating_sub(4))),
            theme.hairline(),
        ),
    ]);

    frame.render_widget(Paragraph::new(vec![Line::from(line_spans), divider]), area);
}

fn status_and_date_spans(app: &App, verbose_date: bool) -> Vec<Span<'static>> {
    let theme = &app.theme;
    let mut spans: Vec<Span<'static>> = Vec::new();
    let issue_count = app.page.health.items.len();
    let draft_count = app.page.pending.as_ref().map_or(0, |p| p.count);
    let mut needs_sep = false;

    if issue_count > 0 {
        spans.push(Span::styled(
            plural(issue_count, "issue", "issues"),
            theme.warn(),
        ));
        needs_sep = true;
    }
    if draft_count > 0 {
        if needs_sep {
            spans.push(Span::styled(" · ", theme.dim()));
        }
        // Drafts stay crisp white/ink, never orange.
        spans.push(Span::styled(
            plural(draft_count, "draft", "drafts"),
            theme.draft_bold(),
        ));
        needs_sep = true;
    }
    if !needs_sep {
        spans.push(Span::styled("✓ All clean", theme.ok()));
    }

    let date_text = app
        .page
        .header
        .last_change
        .as_ref()
        .map(|c| {
            let md = short_month_day(&c.at);
            if verbose_date {
                format!("Updated {md}")
            } else {
                md
            }
        })
        .unwrap_or_else(|| "Uncommitted".into());
    spans.push(Span::styled(" · ", theme.dim()));
    spans.push(Span::styled(date_text, theme.dim()));
    spans
}

fn subpage_breadcrumbs(app: &App) -> Vec<String> {
    let chap_title = |id: &str| {
        chapters(&app.page)
            .into_iter()
            .find(|c| c.id == id)
            .map_or_else(|| title_case(id), |c| c.title)
    };
    match &app.current {
        Page::Contents => Vec::new(),
        Page::Campaigns => vec!["Campaigns".into()],
        Page::Campaign { id } => vec!["Campaigns".into(), title_case(id)],
        Page::Category { id } => vec![chap_title(id)],
        Page::Principle { category_id, id } => {
            if has_multiple_categories(&app.page) {
                vec![chap_title(category_id), title_case(id)]
            } else {
                vec![title_case(id)]
            }
        }
        Page::Rule {
            category_id,
            principle_id,
            id,
        }
        | Page::Script {
            category_id,
            principle_id,
            id,
        } => {
            let mut crumbs = Vec::new();
            if has_multiple_categories(&app.page) {
                crumbs.push(chap_title(category_id));
            }
            if let Some(pid) = principle_id {
                crumbs.push(title_case(pid));
            }
            crumbs.push(id.clone());
            if matches!(app.current, Page::Script { .. }) {
                crumbs.push("Script".into());
            }
            crumbs
        }
        Page::Changelog => vec!["Changelog".into()],
        Page::Retired => vec!["Retired".into()],
        Page::Defaults => vec!["Defaults".into()],
    }
}

fn draw_page_body(frame: &mut Frame, area: Rect, app: &App) {
    let width = area.width as usize;

    let (lines, selected_line) = match &app.current {
        Page::Contents => render_home_page(app, width),
        Page::Campaigns => render_campaigns_list_page(app, width),
        Page::Campaign { id } => render_campaign_page(app, id, width),
        Page::Category { id } => render_category_page(app, id, width),
        Page::Principle { id, .. } => render_principle_page(app, id, width),
        Page::Rule { id, .. } => render_rule_page(app, id, width),
        Page::Changelog => (render_changelog_page(app, width), None),
        Page::Retired => (render_retired_page(app, width), None),
        Page::Defaults => render_defaults_page(app, width),
        Page::Script { .. } => (render_script_page(app), None),
    };

    // Every line is pre-wrapped with exact left-gutter indentation, so no raw
    // Paragraph wrap is needed and left margins never collapse. Clamp vertical
    // and horizontal scroll strictly to content bounds and auto-scroll so the
    // selected item stays visible on short terminals.
    let max_scroll = (lines.len() as u16).saturating_sub(area.height);
    app.max_scroll.set(Some(max_scroll));

    let max_line_w = lines.iter().map(line_char_width).max().unwrap_or(0);
    let max_scroll_x = max_line_w.saturating_sub(width) as u16;
    app.max_scroll_x.set(Some(max_scroll_x));

    // Follow the selection only when it moved (a key, a page turn or a
    // resize); otherwise the offset a scroll key set holds, so text above the
    // first row and below the last can be read.
    let mut scroll_y = app.scroll.get().min(max_scroll);
    let fresh = app.selected_seen.get().is_none();
    let moved = app.selected_seen.get() != selected_line;
    app.selected_seen.set(selected_line);
    if let (true, true, Page::Contents, Some(sel_y)) =
        (fresh, max_scroll > 0, &app.current, selected_line)
    {
        // Home on a terminal too short for it opens on its lists, under the
        // first section's heading: the purpose is one Up away, and the
        // principles are what the reader came for.
        scroll_y = (sel_y as u16).saturating_sub(1).min(max_scroll);
    } else if let Some(sel_y) = selected_line.filter(|_| moved) {
        let sel = sel_y as u16;
        let view_h = area.height.max(1);
        let pad_below = 2u16.min(view_h.saturating_sub(1));
        if sel < scroll_y {
            scroll_y = sel;
        } else if sel.saturating_add(pad_below) >= scroll_y.saturating_add(view_h) {
            scroll_y = sel
                .saturating_add(pad_below + 1)
                .saturating_sub(view_h)
                .min(max_scroll);
        }
    }
    app.scroll.set(scroll_y);
    let scroll_x = app.scroll_x.min(max_scroll_x);
    let widget = Paragraph::new(lines).scroll((scroll_y, scroll_x));
    frame.render_widget(widget, area);
}

fn line_char_width(line: &Line<'_>) -> usize {
    line.spans
        .iter()
        .map(|span| span.content.chars().count())
        .sum()
}

fn render_home_page(app: &App, width: usize) -> (Vec<Line<'static>>, Option<usize>) {
    let theme = &app.theme;
    let prose_w = width.saturating_sub(4).clamp(20, MAX_PROSE_WIDTH);
    let mut lines = vec![Line::from("")];

    // 1. Option A: Prominent capitalized editorial project title + accent rule + wrapped mission
    let purpose = app.page.purpose.as_ref().or(app.page.mission.as_ref());
    let banner = editorial_project_title(&app.page.header.project, prose_w);
    let underline_len = banner.chars().count().min(prose_w);
    let mut title_spans = vec![Span::raw("  "), Span::styled(banner, theme.bold())];
    if purpose.is_some_and(|p| p.lifecycle != "accepted") {
        title_spans.push(Span::styled("   (draft)", theme.draft()));
    }
    lines.push(Line::from(title_spans));
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled("─".repeat(underline_len), theme.accent()),
    ]));

    if let Some(p) = purpose {
        push_wrapped(&mut lines, &p.statement, prose_w, "  ", "  ", theme.dim());
        if let Some(why) = &p.rationale {
            lines.push(Line::from(""));
            push_wrapped(&mut lines, why, prose_w, "  ", "  ", theme.dim());
        }
    } else {
        push_wrapped(
            &mut lines,
            "No mission set yet. Press E to edit mission.",
            prose_w,
            "  ",
            "  ",
            theme.dim(),
        );
    }

    // 2. Narrow bordered revolving Campaigns ticker (omitted when 0 campaigns)
    if !app.page.campaigns.is_empty() {
        lines.push(Line::from(""));
        lines.push(indented_divider(app, width));
        let label = "  CAMPAIGNS ▸  ";
        let track_width = width.saturating_sub(label.chars().count() + 2);
        let ticker_text = build_campaigns_ticker(&app.page.campaigns);
        let slice = ticker_slice(&ticker_text, &app.anim, track_width);
        lines.push(Line::from(vec![
            Span::styled(label, theme.accent_bold()),
            Span::styled(slice, theme.fg()),
        ]));
        lines.push(indented_divider(app, width));
    }

    // 3. Strictly aligned sections (NO borders between sections, NO Changelog on Home):
    //    Issues -> Decisions -> Categories (if >= 2) or Principles (if 0-1) -> Retired
    let targets = app.targets();
    let chaps = chapters(&app.page);
    let multi_cat = has_multiple_categories(&app.page);
    let mut table_rows = Vec::with_capacity(targets.len());

    for (idx, target) in targets.iter().enumerate() {
        let selected = idx == app.cursor;
        let section = section_name_for_home(target, multi_cat);
        match target {
            PageTarget::HealthItem(h_idx) => {
                if let Some(item) = app.page.health.items.get(*h_idx) {
                    table_rows.push(TableRow {
                        section,
                        selected,
                        glyph: "!",
                        glyph_style: theme.warn(),
                        title: health_title(item),
                        title_struck: false,
                        sub: item.text.clone(),
                        meta: health_tag(item).into(),
                        meta_style: theme.warn(),
                    });
                }
            }
            PageTarget::PendingDraft(change_id) => {
                let action = app
                    .page
                    .pending
                    .as_ref()
                    .and_then(|p| p.changes.iter().find(|c| c.id == *change_id))
                    .map(|c| c.action)
                    .unwrap_or("edited");
                table_rows.push(TableRow {
                    section,
                    selected,
                    glyph: "◦",
                    glyph_style: theme.draft_bold(),
                    title: format!("Draft: {change_id}"),
                    title_struck: false,
                    sub: format!("Uncommitted {action} in whetstone/rulebook.json"),
                    meta: "draft".into(),
                    meta_style: theme.draft(),
                });
            }
            PageTarget::Decision(rule_id) => {
                let owed = app.page.decisions_owed.iter().find(|d| d.id == *rule_id);
                if let (Some(decision), Some(rule)) = (owed, find_rule(&app.page, rule_id)) {
                    table_rows.push(TableRow {
                        section,
                        selected,
                        glyph: "!",
                        glyph_style: theme.warn(),
                        title: rule.statement.clone(),
                        title_struck: false,
                        sub: format!("{} · {}", decision.strength, decision.id),
                        meta: decision.days_overdue.map_or_else(
                            || "exclusion expired".into(),
                            |days| format!("{} overdue", plural(days as usize, "day", "days")),
                        ),
                        meta_style: theme.warn(),
                    });
                }
            }
            PageTarget::Category(cat_id) => {
                if let Some(chap) = chaps.iter().find(|c| c.id == *cat_id) {
                    let rule_count: usize = chap
                        .principle_ids
                        .iter()
                        .filter_map(|pid| find_principle(&app.page, pid))
                        .map(|p| p.served_by.len())
                        .sum::<usize>()
                        + chap.unlinked_rule_ids.len();
                    let has_gap = chap.principle_ids.iter().any(|pid| {
                        find_principle(&app.page, pid).is_some_and(|p| p.served_by.is_empty())
                    });
                    let (glyph, glyph_style) = if has_gap {
                        ("!", theme.warn())
                    } else {
                        ("●", theme.ok())
                    };
                    let meta = if !chap.principle_ids.is_empty() {
                        format!(
                            "{} · {}",
                            plural(chap.principle_ids.len(), "principle", "principles"),
                            plural(rule_count, "rule", "rules")
                        )
                    } else {
                        plural(rule_count, "rule", "rules")
                    };
                    table_rows.push(TableRow {
                        section,
                        selected,
                        glyph,
                        glyph_style,
                        title: chap.title.clone(),
                        title_struck: false,
                        sub: category_summary(chap),
                        meta,
                        meta_style: theme.dim(),
                    });
                }
            }
            PageTarget::Principle { id, .. } => {
                if let Some(p) = find_principle(&app.page, id) {
                    table_rows.push(build_principle_row(section, selected, app, p));
                }
            }
            PageTarget::Rule { id, .. } => {
                if let Some(r) = find_rule(&app.page, id) {
                    table_rows.push(build_rule_row(section, selected, r, theme));
                }
            }
            PageTarget::Retired(ret_id) => {
                if let Some(entry) = app.page.retired.iter().find(|r| r.id == *ret_id) {
                    let date = entry
                        .retired_in
                        .as_ref()
                        .map(|w| short_month_day(&w.at))
                        .unwrap_or_else(|| "retired".into());
                    table_rows.push(TableRow {
                        section,
                        selected,
                        glyph: "·",
                        glyph_style: theme.dim(),
                        title: entry.id.clone(),
                        title_struck: true,
                        sub: entry.reason.clone(),
                        meta: date,
                        meta_style: theme.dim(),
                    });
                }
            }
            PageTarget::Campaign(_) | PageTarget::Default(_) => {}
        }
    }

    let selected_line = if table_rows.is_empty() {
        lines.push(Line::from(""));
        push_wrapped(
            &mut lines,
            "No principles or rules yet. Press N to draft your first entry.",
            prose_w,
            "  ",
            "  ",
            theme.dim(),
        );
        None
    } else {
        render_table_rows(&mut lines, &table_rows, width, theme)
    };

    (lines, selected_line)
}

fn section_name_for_home(target: &PageTarget, multi_cat: bool) -> &'static str {
    match target {
        PageTarget::HealthItem(_) | PageTarget::PendingDraft(_) => "Issues",
        PageTarget::Decision(_) => "Decisions",
        PageTarget::Category(_) => "Categories",
        PageTarget::Principle { .. } => "Principles",
        PageTarget::Rule { .. } => {
            if multi_cat {
                "Rules"
            } else {
                "Unlinked Rules"
            }
        }
        PageTarget::Retired(_) => "Retired",
        PageTarget::Campaign(_) => "Campaigns",
        PageTarget::Default(_) => "Defaults",
    }
}

fn render_campaigns_list_page(app: &App, width: usize) -> (Vec<Line<'static>>, Option<usize>) {
    let theme = &app.theme;
    let prose_w = width.saturating_sub(4).clamp(20, MAX_PROSE_WIDTH);
    let mut lines = Vec::new();

    let targets = app.targets();
    let mut rows = Vec::new();
    for (idx, target) in targets.iter().enumerate() {
        let PageTarget::Campaign(cid) = target else {
            continue;
        };
        let Some(camp) = find_campaign(&app.page, cid) else {
            continue;
        };
        let (glyph, glyph_style, meta_style) = if camp.idle {
            ("!", theme.warn(), theme.warn())
        } else {
            ("▸", theme.accent_bold(), theme.dim())
        };
        rows.push(TableRow {
            section: "Active Campaigns",
            selected: idx == app.cursor,
            glyph,
            glyph_style,
            title: camp.statement.clone(),
            title_struck: false,
            sub: camp.why.clone(),
            meta: campaign_measure_label(camp),
            meta_style,
        });
    }

    let selected_line = if rows.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("Active Campaigns", theme.bold()),
        ]));
        lines.push(Line::from(""));
        push_wrapped(
            &mut lines,
            "No campaigns defined yet. Press N to draft one.",
            prose_w,
            "  ",
            "  ",
            theme.dim(),
        );
        None
    } else {
        render_table_rows(&mut lines, &rows, width, theme)
    };

    (lines, selected_line)
}

fn render_campaign_page(app: &App, id: &str, width: usize) -> (Vec<Line<'static>>, Option<usize>) {
    let theme = &app.theme;
    let prose_w = width.saturating_sub(4).clamp(20, MAX_PROSE_WIDTH);
    let Some(camp) = find_campaign(&app.page, id) else {
        return (
            vec![
                Line::from(""),
                Line::from(Span::styled("  Campaign not found.", theme.dim())),
            ],
            None,
        );
    };

    let mut lines = vec![Line::from("")];
    let title = if camp.lifecycle != "accepted" {
        format!("{}  (draft)", camp.statement)
    } else {
        camp.statement.clone()
    };
    push_wrapped(&mut lines, &title, prose_w, "  ", "  ", theme.bold());
    lines.push(Line::from(""));
    push_wrapped(&mut lines, &camp.why, prose_w, "  ", "  ", theme.dim());

    if !camp.measures.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("Measures", theme.bold()),
        ]));
        for m in &camp.measures {
            let progress = match m.count {
                Some(c) => format!("{c} → {}", m.target),
                None => format!("→ {}", m.target),
            };
            let (status, s_style) = match m.met {
                Some(true) => ("✓ Met", theme.ok()),
                Some(false) => ("In progress", theme.dim()),
                None => ("Tracked", theme.dim()),
            };
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(format!("{}  ", m.rule), theme.code()),
                Span::styled(format!("{progress}  "), theme.bold()),
                Span::styled(status, s_style),
            ]));
        }
    }

    let targets = app.targets();
    let mut rows = Vec::new();
    for (idx, target) in targets.iter().enumerate() {
        let selected = idx == app.cursor;
        match target {
            PageTarget::Principle { id, .. } => {
                if let Some(p) = find_principle(&app.page, id) {
                    rows.push(build_principle_row(
                        "Serving This Campaign",
                        selected,
                        app,
                        p,
                    ));
                }
            }
            PageTarget::Rule { id, .. } => {
                if let Some(r) = find_rule(&app.page, id) {
                    rows.push(build_rule_row("Serving This Campaign", selected, r, theme));
                }
            }
            _ => {}
        }
    }

    let selected_line = if rows.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("Serving This Campaign", theme.bold()),
        ]));
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("! Nothing serves this campaign yet.", theme.warn()),
        ]));
        None
    } else {
        render_table_rows(&mut lines, &rows, width, theme)
    };

    (lines, selected_line)
}

fn render_category_page(app: &App, id: &str, width: usize) -> (Vec<Line<'static>>, Option<usize>) {
    let theme = &app.theme;
    let prose_w = width.saturating_sub(4).clamp(20, MAX_PROSE_WIDTH);
    let Some(chap): Option<Chapter> = chapters(&app.page).into_iter().find(|c| c.id == id) else {
        return (
            vec![
                Line::from(""),
                Line::from(Span::styled("  Category not found.", theme.dim())),
            ],
            None,
        );
    };

    let mut head = vec![
        Span::raw("  "),
        Span::styled(chap.title.clone(), theme.bold()),
    ];
    if !chap.owners.is_empty() {
        head.push(Span::styled(
            format!(" · {}", chap.owners.join(", ")),
            theme.dim(),
        ));
    }

    let mut lines = vec![Line::from(""), Line::from(head)];
    if let Some(stmt) = &chap.statement {
        lines.push(Line::from(""));
        push_wrapped(&mut lines, stmt, prose_w, "  ", "  ", theme.dim());
    }

    let heading = if !chap.principle_ids.is_empty() {
        "Principles"
    } else {
        "Rules"
    };

    let targets = app.targets();
    let mut rows = Vec::new();
    for (idx, target) in targets.iter().enumerate() {
        let selected = idx == app.cursor;
        match target {
            PageTarget::Principle { id, .. } => {
                if let Some(p) = find_principle(&app.page, id) {
                    rows.push(build_principle_row(heading, selected, app, p));
                }
            }
            PageTarget::Rule { id, .. } => {
                if let Some(r) = find_rule(&app.page, id) {
                    rows.push(build_rule_row(heading, selected, r, theme));
                }
            }
            _ => {}
        }
    }

    let selected_line = if rows.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(heading, theme.bold()),
        ]));
        push_wrapped(
            &mut lines,
            "No entries in this category yet. Press N to draft one.",
            prose_w,
            "  ",
            "  ",
            theme.dim(),
        );
        None
    } else {
        render_table_rows(&mut lines, &rows, width, theme)
    };

    (lines, selected_line)
}

fn render_principle_page(app: &App, id: &str, width: usize) -> (Vec<Line<'static>>, Option<usize>) {
    let theme = &app.theme;
    let prose_w = width.saturating_sub(4).clamp(20, MAX_PROSE_WIDTH);
    let Some(p) = find_principle(&app.page, id) else {
        return (
            vec![
                Line::from(""),
                Line::from(Span::styled("  Principle not found.", theme.dim())),
            ],
            None,
        );
    };

    let mut lines = vec![Line::from("")];
    let title = if p.lifecycle != "accepted" {
        format!("{}  (draft)", p.statement)
    } else {
        p.statement.clone()
    };
    push_wrapped(&mut lines, &title, prose_w, "  ", "  ", theme.bold());

    if let Some(why) = &p.rationale {
        lines.push(Line::from(""));
        push_wrapped(&mut lines, why, prose_w, "  ", "  ", theme.dim());
    }

    if !p.yields_to.is_empty() {
        lines.push(Line::from(""));
        for y in &p.yields_to {
            let text = format!("Yields to {} — {}", y.principle, y.reason);
            push_wrapped_styled_prefix(
                &mut lines,
                &text,
                prose_w.saturating_sub(2),
                Span::styled("  │ ", theme.hairline()),
                Span::styled("  │ ", theme.hairline()),
                theme.dim(),
            );
        }
    }

    let targets = app.targets();
    let mut rules: Vec<(bool, &RuleView)> = Vec::new();
    for (idx, target) in targets.iter().enumerate() {
        let PageTarget::Rule { id: rid, .. } = target else {
            continue;
        };
        if let Some(r) = find_rule(&app.page, rid) {
            rules.push((idx == app.cursor, r));
        }
    }

    let selected_line = if rules.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("Rules", theme.bold()),
        ]));
        push_wrapped(
            &mut lines,
            &format!("! No rule serves this principle yet. {}", p.hint),
            prose_w,
            "  ",
            "    ",
            theme.warn(),
        );
        if app.editable() {
            lines.push(Line::from(""));
            push_wrapped(
                &mut lines,
                "Press N to draft a hard check or a 3-criterion soft rubric.",
                prose_w,
                "  ",
                "  ",
                theme.dim(),
            );
        }
        None
    } else {
        render_stacked_rule_list(&mut lines, &rules, width, theme)
    };

    if app.show_details {
        const LABEL_W: usize = 12;
        let value_w = width.saturating_sub(2 + LABEL_W + 2).max(16);
        let hang_pad = " ".repeat(2 + LABEL_W);
        lines.push(Line::from(""));
        lines.push(indented_divider(app, width));
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(pad_right("ID", LABEL_W), theme.dim()),
            Span::styled(format!("{}  ({})", p.id, p.source), theme.dim()),
        ]));
        for (idx, cmd) in p.commands.values().enumerate() {
            let label = if idx == 0 {
                Span::styled(format!("  {}", pad_right("CLI", LABEL_W)), theme.dim())
            } else {
                Span::raw(hang_pad.clone())
            };
            push_wrapped_styled_prefix(
                &mut lines,
                cmd,
                value_w,
                label,
                Span::raw(hang_pad.clone()),
                theme.code(),
            );
        }
    }

    (lines, selected_line)
}

fn render_rule_page(app: &App, id: &str, width: usize) -> (Vec<Line<'static>>, Option<usize>) {
    const LABEL_W: usize = 14;
    let theme = &app.theme;
    let prose_w = width.saturating_sub(4).clamp(20, MAX_PROSE_WIDTH);
    let value_w = width.saturating_sub(2 + LABEL_W + 2).max(16);
    let hang_pad = " ".repeat(2 + LABEL_W);
    let Some(r) = find_rule(&app.page, id) else {
        return (
            vec![
                Line::from(""),
                Line::from(Span::styled("  Rule not found.", theme.dim())),
            ],
            None,
        );
    };

    let mut lines = vec![Line::from("")];

    // 1. Statement + right-aligned proof/status badge on line 1, rationale underneath.
    let title = if r.lifecycle != "accepted" {
        format!("{}  (draft)", r.statement)
    } else {
        r.statement.clone()
    };
    let (proof_glyph, proof_label, proof_style) = proof_parts(r, theme);
    let badge = format!("{proof_glyph} {proof_label}");
    let badge_w = badge.chars().count();
    let title_line1_w = prose_w.saturating_sub(badge_w + 3);
    if title_line1_w >= 24 {
        let wrapped = wrap_words(&title, title_line1_w);
        for (idx, seg) in wrapped.into_iter().enumerate() {
            if idx == 0 {
                let pad = width
                    .saturating_sub(4)
                    .saturating_sub(seg.chars().count() + badge_w);
                lines.push(Line::from(vec![
                    Span::raw("  "),
                    Span::styled(seg, theme.bold()),
                    Span::raw(" ".repeat(pad.max(2))),
                    Span::styled(badge.clone(), proof_style),
                ]));
            } else {
                lines.push(Line::from(vec![
                    Span::raw("  "),
                    Span::styled(seg, theme.bold()),
                ]));
            }
        }
    } else {
        push_wrapped(&mut lines, &title, prose_w, "  ", "  ", theme.bold());
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(badge, proof_style),
        ]));
    }
    push_wrapped(&mut lines, &r.rationale, prose_w, "  ", "  ", theme.dim());
    lines.push(Line::from(""));

    // 2. The specification grid. On an editable mechanical rule its rows
    //    (`rule_rows`) are selectable, and Enter edits the selected one.
    let rows = if app.editable() {
        rule_rows(r)
    } else {
        Vec::new()
    };
    let selected_row = (!rows.is_empty()).then(|| rows[app.cursor.min(rows.len() - 1)]);
    let mut selected_line: Option<usize> = None;
    let mut push_row = |lines: &mut Vec<Line<'static>>,
                        label: &str,
                        row: Option<RuleRow>,
                        value_lines: Vec<Vec<Span<'static>>>| {
        let is_sel = row.is_some() && row == selected_row;
        if is_sel {
            selected_line = Some(lines.len());
        }
        for (idx, value) in value_lines.into_iter().enumerate() {
            let mut spans = if idx == 0 {
                vec![
                    if is_sel {
                        Span::styled("› ", theme.selected_cursor())
                    } else {
                        Span::raw("  ")
                    },
                    Span::styled(
                        pad_right(label, LABEL_W),
                        if is_sel {
                            theme.selected()
                        } else {
                            theme.dim()
                        },
                    ),
                ]
            } else {
                vec![Span::raw(hang_pad.clone())]
            };
            spans.extend(value);
            lines.push(Line::from(spans));
        }
    };

    let (enforce_text, enforce_style) = rule_enforce_summary(r, theme);
    if let Some(rubric) = &r.rubric {
        let rubric_note = format!(
            "Host Rubric ({})",
            plural(rubric.criteria.len(), "criterion", "criteria")
        );
        let enforce_w = enforce_text.chars().count();
        let note_w = rubric_note.chars().count();
        let mut value = vec![vec![Span::styled(enforce_text, enforce_style)]];
        if enforce_w + 2 + note_w <= value_w {
            let pad = value_w.saturating_sub(enforce_w + note_w);
            value[0].push(Span::raw(" ".repeat(pad.max(2))));
            value[0].push(Span::styled(rubric_note, theme.dim()));
        } else {
            value.extend(styled_lines(&rubric_note, value_w, theme.dim()));
        }
        push_row(&mut lines, "Enforces", None, value);
        push_row(
            &mut lines,
            "Judges",
            None,
            styled_lines(&rubric.scope, value_w, theme.fg()),
        );
    } else {
        let stage_pairs: Vec<(bool, &str)> = r.stages.iter().map(|s| (s.runs, s.label)).collect();
        let stage_spans = render_gate_pass_stages(&stage_pairs, &app.anim, theme);
        let enforce_w = enforce_text.chars().count();
        let stages_w: usize = stage_spans.iter().map(|s| s.content.chars().count()).sum();
        let mut value = vec![vec![Span::styled(enforce_text, enforce_style)]];
        if enforce_w + 2 + stages_w <= value_w {
            let pad = value_w.saturating_sub(enforce_w + stages_w);
            value[0].push(Span::raw(" ".repeat(pad.max(2))));
            value[0].extend(stage_spans);
        } else {
            value.push(stage_spans);
        }
        push_row(&mut lines, "Enforces", Some(RuleRow::Enforces), value);

        let check_kind = check_kind_label(&r.check);
        let mut value = vec![vec![Span::styled(check_kind.clone(), theme.fg())]];
        if r.check.kind == "ast" {
            let query_w = value_w.saturating_sub(2).max(16);
            for seg in wrap_words(&r.check.command, query_w) {
                value.push(vec![
                    Span::styled("│ ", theme.hairline()),
                    Span::styled(seg, theme.dim()),
                ]);
            }
        } else {
            let command = format!("({})", r.check.command.trim_start_matches("./"));
            if check_kind.chars().count() + 1 + command.chars().count() <= value_w {
                value[0].push(Span::styled(format!(" {command}"), theme.dim()));
            } else {
                value.extend(styled_lines(&command, value_w, theme.dim()));
            }
        }
        push_row(&mut lines, "Check", Some(RuleRow::Check), value);
    }

    let count_part = r.files_in_scope.map(|count| {
        if count == 0 {
            (
                "0 files: these paths match nothing (scope rot)".to_string(),
                theme.warn(),
            )
        } else {
            (plural(count, "file", "files"), theme.dim())
        }
    });
    let scope_row = (r.rubric.is_none()).then_some(RuleRow::Scope);
    let scope_value = path_list_lines(
        &r.paths,
        "Whole repo",
        count_part,
        value_w,
        theme.fg(),
        theme,
    );
    push_row(&mut lines, "Scope", scope_row, scope_value);
    if !r.exclude.is_empty() {
        let except_row = (r.rubric.is_none()).then_some(RuleRow::Except);
        let except = r
            .exclude
            .iter()
            .map(|glob| {
                r.exclusion_reasons
                    .iter()
                    .find(|entry| entry.glob == *glob)
                    .map_or_else(|| glob.clone(), crate::domain::Exclusion::line)
            })
            .collect::<Vec<_>>();
        let except_value = path_list_lines(&except, "", None, value_w, theme.dim(), theme);
        push_row(&mut lines, "Except", except_row, except_value);
    }
    if let Some(review) = &r.review {
        let style = if review.days_overdue.is_some() {
            theme.warn()
        } else {
            theme.dim()
        };
        push_row(
            &mut lines,
            "Review",
            None,
            styled_lines(&review.line(), value_w, style),
        );
    }
    if let Some(line) = crate::projection::decisions::expired_line(&r.expired_exclusions) {
        push_row(
            &mut lines,
            "Expired",
            None,
            styled_lines(&line, value_w, theme.warn()),
        );
    }
    if let Some(prose) = &r.source.prose {
        push_row(
            &mut lines,
            "From",
            None,
            styled_lines(
                &format!("{} · \u{201c}{}\u{201d}", prose.at, prose.text),
                value_w,
                theme.dim(),
            ),
        );
    }
    if r.rubric.is_some() {
        push_row(
            &mut lines,
            "Pre-land",
            None,
            styled_lines(
                "Host-judged on matching diffs (wh explain --base / wh check --json)",
                value_w,
                theme.dim(),
            ),
        );
    } else {
        if r.strength != "must" {
            push_row(
                &mut lines,
                "When flagged",
                Some(RuleRow::AgentsMay),
                when_flagged_value(&r.when_flagged, value_w, theme),
            );
        }
        for (idx, unsure) in r.when_flagged.unsure.iter().enumerate() {
            let target = if !unsure.paths.is_empty() {
                unsure.paths.join(", ")
            } else if let Some(pattern) = &unsure.matching {
                format!("/{pattern}/")
            } else {
                "flagged lines".into()
            };
            let value = styled_lines(
                &format!("{target} — {}", unsure.reason),
                value_w,
                theme.dim(),
            );
            push_row(
                &mut lines,
                if idx == 0 { "Unsure" } else { "" },
                None,
                value,
            );
        }

        // When the rule last flagged: the grid's last row. While its replay
        // runs the row holds its place, so Test Cases never moves down late.
        let replayable = r.check.kind == "ast" || r.check.script.is_some();
        if let Some(note) = app.last_flagged.note(&r.digest) {
            use crate::service::check::history::{not_in_last, short_sha, LastFlaggedNote};
            let value = match note {
                LastFlaggedNote::Flagged {
                    commit,
                    at,
                    subject,
                    ..
                } => {
                    let text = format!(
                        "{} · {} · {subject}",
                        commit_day(at, current_year()),
                        short_sha(commit)
                    );
                    vec![vec![Span::styled(truncate(&text, value_w), theme.fg())]]
                }
                LastFlaggedNote::NotFlagged {
                    commits_inspected,
                    commits_no_verdict,
                } => {
                    let text =
                        not_in_last(*commits_inspected, *commits_no_verdict).replacen('n', "N", 1);
                    vec![vec![Span::styled(text, theme.dim())]]
                }
                LastFlaggedNote::NotReplayed { command } => {
                    styled_lines(command, value_w, theme.code())
                }
            };
            push_row(&mut lines, "Last flagged", None, value);
        } else if replayable && app.last_flagged.waiting_for(&r.digest) {
            use crate::service::check::history::LAST_FLAGGED_WINDOW;
            push_row(
                &mut lines,
                "Last flagged",
                None,
                vec![vec![Span::styled(
                    format!("Checking the last {LAST_FLAGGED_WINDOW} commits…"),
                    theme.dim(),
                )]],
            );
        }
    }
    lines.push(Line::from(""));

    // 3. Soft Rubric Checklist (interactive!) OR Mechanical Test Cases.
    if let Some(rubric) = &r.rubric {
        let rubric_hint = if app.editable() {
            format!(
                "{}  ·  Enter to edit, A to add, X to remove",
                plural(rubric.criteria.len(), "criterion", "criteria")
            )
        } else {
            plural(rubric.criteria.len(), "criterion", "criteria")
        };
        push_wrapped_styled_prefix(
            &mut lines,
            &rubric_hint,
            value_w,
            Span::styled(
                format!("  {}", pad_right("Checklist", LABEL_W)),
                theme.bold(),
            ),
            Span::raw(hang_pad.clone()),
            theme.dim(),
        );
        lines.push(Line::from(""));

        let sel_idx = app.cursor.min(rubric.criteria.len().saturating_sub(1));
        for (index, criterion) in rubric.criteria.iter().enumerate() {
            let is_sel = index == sel_idx;
            if is_sel {
                selected_line = Some(lines.len());
            }
            let prefix = if is_sel {
                format!("› {}. ", index + 1)
            } else {
                format!("  {}. ", index + 1)
            };
            push_wrapped_styled_prefix(
                &mut lines,
                &criterion.question,
                prose_w.saturating_sub(3),
                Span::styled(
                    prefix,
                    if is_sel {
                        theme.selected_cursor()
                    } else {
                        theme.accent_bold()
                    },
                ),
                Span::raw("     "),
                if is_sel {
                    theme.selected()
                } else {
                    theme.bold()
                },
            );
            for example in &criterion.examples {
                let snippet = compact_snippet(&example.input);
                let (tag, tag_style) = if example.expected == "flag" {
                    ("     ✗ Flag  ", theme.fail())
                } else {
                    ("     ✓ Pass  ", theme.proven())
                };
                let body = format!("{snippet}  — {}", example.reason);
                push_wrapped_styled_prefix(
                    &mut lines,
                    &body,
                    prose_w.saturating_sub(11),
                    Span::styled(tag, tag_style),
                    Span::raw("             "),
                    theme.dim(),
                );
            }
            if let Some(unsure) = &criterion.unsure {
                push_wrapped_styled_prefix(
                    &mut lines,
                    unsure,
                    prose_w.saturating_sub(11),
                    Span::styled("     Unsure  ", theme.dim()),
                    Span::raw("             "),
                    theme.dim(),
                );
            }
            if index + 1 < rubric.criteria.len() {
                lines.push(Line::from(""));
            }
        }
    } else {
        let (ex_summary, ex_style) = match &r.proof {
            Some(proof) if !proof.examples.is_empty() => {
                let total = proof.examples.len();
                let held = proof.examples.iter().filter(|e| e.holds).count();
                let style = if held == total {
                    theme.proven()
                } else {
                    theme.fail()
                };
                (format!("{held}/{total} passed"), style)
            }
            _ => ("Not run · Press F to test".into(), theme.dim()),
        };
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(pad_right("Test Cases", LABEL_W), theme.bold()),
            Span::styled(ex_summary, ex_style),
        ]));
        if let Some(allowance) = &r.proof_allowance {
            push_wrapped_styled_prefix(
                &mut lines,
                &allowance.line(),
                value_w,
                Span::raw(format!("  {}", pad_right("", LABEL_W))),
                Span::raw(format!("  {}", pad_right("", LABEL_W))),
                theme.dim(),
            );
        }

        if let Some(proof) = &r.proof {
            let status_col = 8usize;
            let snip_w = value_w.saturating_sub(status_col + 2).max(16);
            for (idx, ex) in proof.examples.iter().enumerate() {
                let is_flag = ex.expected == crate::domain::ExampleVerdict::Flag;
                let (tag, tag_style) = if is_flag {
                    ("✗ Flag", theme.fail())
                } else {
                    ("✓ Pass", theme.proven())
                };
                let (mark, mark_style) = if ex.holds {
                    ("✓ Passed", theme.proven())
                } else {
                    ("✗ Failed", theme.fail())
                };
                let snippet = r
                    .examples
                    .get(idx)
                    .and_then(|v| v.get("input"))
                    .and_then(|v| v.as_str())
                    .map(compact_snippet)
                    .filter(|s| !s.is_empty())
                    .or_else(|| ex.fixture.clone())
                    .or_else(|| ex.path.clone())
                    .unwrap_or_else(|| ex.reason.clone());
                let wrapped = wrap_words(&snippet, snip_w);
                for (li, seg) in wrapped.into_iter().enumerate() {
                    if li == 0 {
                        let pad =
                            value_w.saturating_sub(seg.chars().count() + mark.chars().count());
                        lines.push(Line::from(vec![
                            Span::raw("  "),
                            Span::styled(pad_right(tag, LABEL_W), tag_style),
                            Span::styled(seg, theme.code()),
                            Span::raw(" ".repeat(pad.max(2))),
                            Span::styled(mark, mark_style),
                        ]));
                    } else {
                        lines.push(Line::from(vec![
                            Span::raw(hang_pad.clone()),
                            Span::styled(seg, theme.code()),
                        ]));
                    }
                }
                if !ex.holds && !ex.detail.is_empty() {
                    push_wrapped(
                        &mut lines,
                        &ex.detail,
                        value_w,
                        &hang_pad,
                        &hang_pad,
                        theme.fail(),
                    );
                }
            }
        }
    }

    // 4. Optional Metadata & CLI block — toggled quietly via `D` in the footer.
    if app.show_details {
        lines.push(Line::from(""));
        lines.push(indented_divider(app, width));
        lines.push(Line::from(""));

        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(pad_right("Mode", LABEL_W), theme.dim()),
            Span::styled(r.mode, theme.fg()),
        ]));
        if r.rubric.is_none() && r.strength == "must" {
            let flagged = &r.when_flagged;
            let tag = |own: bool| if own { "" } else { " · default" };
            push_wrapped_styled_prefix(
                &mut lines,
                &format!(
                    "{} ({}){} · {}{} · P{}{}",
                    flagged.agents_may_label,
                    flagged.agents_may,
                    tag(flagged.from.agents_may.is_own()),
                    flagged.edit_budget,
                    tag(flagged.from.edit_budget.is_own()),
                    flagged.priority,
                    tag(flagged.from.priority.is_own()),
                ),
                value_w,
                Span::styled(
                    format!("  {}", pad_right("When flagged", LABEL_W)),
                    theme.dim(),
                ),
                Span::raw(hang_pad.clone()),
                theme.fg(),
            );
        }
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(pad_right("Digest", LABEL_W), theme.dim()),
            Span::styled(r.digest[..r.digest.len().min(16)].to_string(), theme.dim()),
        ]));

        if let Some(trajectory) = &r.trajectory {
            let style = if trajectory.scope_rot {
                theme.warn()
            } else {
                theme.fg()
            };
            push_wrapped_styled_prefix(
                &mut lines,
                &trajectory.summary_line(),
                value_w,
                Span::styled(
                    format!("  {}", pad_right("Trajectory", LABEL_W)),
                    theme.dim(),
                ),
                Span::raw(hang_pad.clone()),
                style,
            );
        }

        if !r.history.is_empty() {
            for (idx, event) in r.history.iter().take(3).enumerate() {
                let label = if idx == 0 {
                    Span::styled(format!("  {}", pad_right("History", LABEL_W)), theme.dim())
                } else {
                    Span::raw(hang_pad.clone())
                };
                let text = format!(
                    "{} · {} · {}",
                    short_month_day(&event.at),
                    event.author,
                    event.subject
                );
                push_wrapped_styled_prefix(
                    &mut lines,
                    &text,
                    value_w,
                    label,
                    Span::raw(hang_pad.clone()),
                    theme.dim(),
                );
            }
        }

        for (idx, cmd) in r.commands.values().enumerate() {
            let label = if idx == 0 {
                Span::styled(format!("  {}", pad_right("CLI", LABEL_W)), theme.dim())
            } else {
                Span::raw(hang_pad.clone())
            };
            push_wrapped_styled_prefix(
                &mut lines,
                cmd,
                value_w,
                label,
                Span::raw(hang_pad.clone()),
                theme.code(),
            );
        }
    }

    (lines, selected_line)
}

fn render_changelog_page(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let prose_w = width.saturating_sub(4).clamp(20, MAX_PROSE_WIDTH);
    let mut lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled("Changelog", theme.bold()),
        ]),
        Line::from(""),
    ];

    if app.page.history.is_empty() {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("No commit has touched the rulebook yet.", theme.dim()),
        ]));
        return lines;
    }

    for entry in &app.page.history {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(format!("{:<7} ", short_month_day(&entry.at)), theme.dim()),
            Span::styled(
                truncate(&entry.subject, prose_w.saturating_sub(28).max(20)),
                theme.bold(),
            ),
            Span::styled(
                format!("  ·  {} · {}", entry.author, entry.short),
                theme.dim(),
            ),
        ]));
        if let Some(note) = entry
            .body
            .split("\n\n")
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            push_wrapped_styled_prefix(
                &mut lines,
                note,
                prose_w.saturating_sub(2),
                Span::styled("  │ ", theme.hairline()),
                Span::styled("  │ ", theme.hairline()),
                theme.fg(),
            );
        }
        push_wrapped_styled_prefix(
            &mut lines,
            &entry.summary,
            prose_w.saturating_sub(2),
            Span::styled("  │ ", theme.hairline()),
            Span::styled("  │ ", theme.hairline()),
            theme.dim(),
        );
        append_diff_lines(&mut lines, &entry.changes, prose_w, theme);
    }

    lines
}

fn render_retired_page(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let prose_w = width.saturating_sub(4).clamp(20, MAX_PROSE_WIDTH);
    let mut lines = vec![
        Line::from(""),
        Line::from(vec![Span::raw("  "), Span::styled("Retired", theme.bold())]),
        Line::from(""),
    ];

    if app.page.retired.is_empty() {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("No retired entries.", theme.dim()),
        ]));
        return lines;
    }

    for entry in &app.page.retired {
        let when = entry
            .retired_in
            .as_ref()
            .map(|w| format!("  ·  {} · {}", short_month_day(&w.at), w.author))
            .unwrap_or_default();
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(entry.id.clone(), theme.struck()),
            Span::styled(when, theme.dim()),
        ]));
        push_wrapped(
            &mut lines,
            &entry.reason,
            prose_w.saturating_sub(2),
            "    ",
            "    ",
            theme.dim(),
        );
        lines.push(Line::from(""));
    }

    lines
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let width = area.width as usize;
    let top_rule = Line::from(vec![
        Span::raw("  "),
        Span::styled("─".repeat(width.saturating_sub(4)), theme.hairline()),
    ]);

    let has_targets = !app.targets().is_empty();
    let mut hints: Vec<(&str, &str)> = if let Overlay::InlineEditor(editor) = &app.overlay {
        let mut h = vec![
            ("Enter", "Save Draft"),
            ("Esc", "Back to Dash"),
            ("Tab / ↑↓", "Field"),
            ("←→", "Cursor"),
        ];
        if editor.raw_editor_initial.is_some() {
            h.push(("Ctrl+O", "$EDITOR"));
        }
        h
    } else if app.in_setup() {
        let mut h = vec![("↑↓", "Select")];
        if app.editable() {
            h.push(("Enter", "Act"));
            h.push(("A", "Accept"));
        }
        h.push(("Esc", "Home"));
        h.push(("Q", "Quit"));
        h
    } else if matches!(app.current, Page::Contents) {
        let mut h = Vec::new();
        if has_targets {
            h.push(("↑↓", "Select"));
            h.push(("Enter", "Open"));
        }
        if !app.page.campaigns.is_empty() {
            h.push(("M", "Campaigns"));
        }
        h.push(("C", "Changelog"));
        h.push(("T", "Defaults"));
        if app.page.pending.is_some() {
            h.push(("P", "Pending"));
        }
        if app.editable() {
            h.push(("E", "Edit Mission"));
            h.push(("N", "New"));
        }
        h.push(("?", "Help"));
        h.push(("Q", "Quit"));
        h
    } else if matches!(app.current, Page::Defaults) {
        let mut h = vec![("←", "Back")];
        if app.editable() {
            h.push(("↑↓", "Select"));
            h.push(("Enter", "Edit"));
        }
        h.push(("H", "Home"));
        h.push(("?", "Help"));
        h.push(("Q", "Quit"));
        h
    } else if let Page::Rule { id, .. } = &app.current {
        // Hints drop from the end on a narrow terminal, so the order is the
        // priority.
        let rule = find_rule(&app.page, id);
        let is_soft = rule.is_some_and(|r| r.validation == "soft");
        let has_script = rule.is_some_and(|r| r.check.script.is_some());
        let has_siblings = sibling_rule(&app.page, &app.current, -1).is_some()
            || sibling_rule(&app.page, &app.current, 1).is_some();
        let details = if app.show_details {
            "Hide Metadata"
        } else {
            "Metadata"
        };
        let mut h = vec![("←", "Back")];
        if is_soft {
            h.push(("↑↓", "Criterion"));
            if app.editable() {
                h.push(("Enter", "Edit"));
                h.push(("A", "Add"));
                h.push(("X", "Remove"));
                h.push(("E", "Rule"));
            }
            if has_siblings {
                h.push(("[ ]", "Prev/Next"));
            }
            h.push(("D", details));
        } else {
            if app.editable() {
                h.push(("↑↓", "Select"));
                h.push(("Enter", "Edit Row"));
                h.push(("E", "Edit Rule"));
            }
            if has_script {
                h.push(("O", "Script"));
            }
            h.push(("F", "Test"));
            if has_siblings {
                h.push(("[ ]", "Prev/Next"));
            }
            h.push(("D", details));
        }
        h.push(("?", "Help"));
        h
    } else if matches!(app.current, Page::Script { .. }) {
        let mut h = vec![("←", "Back"), ("↑↓", "Scroll")];
        if app.editable() {
            h.push(("E", "Edit Script"));
        }
        h.push(("H", "Home"));
        h.push(("?", "Help"));
        h
    } else if matches!(
        app.current,
        Page::Changelog | Page::Retired | Page::Campaigns
    ) {
        let mut h = vec![("←", "Back")];
        if matches!(app.current, Page::Campaigns) && has_targets {
            h.push(("↑↓", "Select"));
            h.push(("Enter", "Open"));
        }
        h.push(("H", "Home"));
        if matches!(app.current, Page::Campaigns) && app.editable() {
            h.push(("N", "New"));
        }
        h.push(("?", "Help"));
        h.push(("Q", "Quit"));
        h
    } else {
        let mut h = vec![("←", "Back")];
        if has_targets {
            h.push(("↑↓", "Select"));
            h.push(("Enter", "Open"));
        }
        if matches!(app.current, Page::Principle { .. }) {
            h.push((
                "D",
                if app.show_details {
                    "Hide Metadata"
                } else {
                    "Metadata"
                },
            ));
        }
        h.push(("C", "Changelog"));
        if app.editable() {
            let can_edit = !matches!(
                &app.current,
                Page::Category { id } if id == UNCATEGORIZED_ID || id == UNLINKED_ID
            );
            if can_edit {
                h.push(("E", "Edit"));
            }
            h.push(("N", "New"));
        }
        h.push(("?", "Help"));
        h
    };

    let max_v = app.max_scroll.get().unwrap_or(0);
    let at = app.scroll.get().min(max_v);
    let can_h = app.max_scroll_x.get().unwrap_or(0) > 0;
    let scroll_badge = match (at > 0, at < max_v, can_h) {
        (_, _, true) if max_v > 0 => Some("↕ ↔"),
        (true, true, _) => Some("↑↓ More"),
        (false, true, _) => Some("↓ More"),
        (true, false, _) => Some("↑ More"),
        (false, false, true) => Some("< > Pan"),
        (false, false, false) => None,
    };
    let badge_reserve = scroll_badge.map_or(0, |b| b.chars().count() + 3);
    let avail = width.saturating_sub(4 + badge_reserve);
    while hints.len() > 2 {
        let total: usize = hints
            .iter()
            .map(|(k, v)| k.chars().count() + 1 + v.chars().count())
            .sum::<usize>()
            + hints.len().saturating_sub(1) * 3;
        if total <= avail {
            break;
        }
        hints.pop();
    }

    let mut spans = vec![Span::raw("  ")];
    let mut used = 2usize;
    for (idx, (k, v)) in hints.into_iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw("   "));
            used += 3;
        }
        used += k.chars().count() + 1 + v.chars().count();
        spans.push(Span::styled(k, theme.key()));
        spans.push(Span::styled(format!(" {v}"), theme.dim()));
    }
    if let Some(badge) = scroll_badge {
        let b_len = badge.chars().count();
        if used + b_len + 4 <= width {
            let pad = width.saturating_sub(used + b_len + 2);
            spans.push(Span::raw(" ".repeat(pad)));
            spans.push(Span::styled(badge, theme.dim()));
        }
    }

    frame.render_widget(Paragraph::new(vec![top_rule, Line::from(spans)]), area);
}

fn build_principle_row(
    section: &'static str,
    selected: bool,
    app: &App,
    p: &crate::projection::page::PrincipleView,
) -> TableRow {
    let theme = &app.theme;
    let tally = principle_tally(&app.page, p);
    let (glyph, glyph_style, meta_style) = if tally.failing > 0 {
        ("✗", theme.fail(), theme.fail())
    } else if p.served_by.is_empty() {
        ("!", theme.warn(), theme.warn())
    } else if tally.mechanical_total > 0 && tally.mechanical_proven == tally.mechanical_total {
        ("●", theme.ok(), theme.ok())
    } else {
        ("●", theme.ok(), theme.dim())
    };
    TableRow {
        section,
        selected,
        glyph,
        glyph_style,
        title: title_case(&p.id),
        title_struck: false,
        sub: p.statement.clone(),
        meta: tally.summary(),
        meta_style,
    }
}

fn build_rule_row(section: &'static str, selected: bool, r: &RuleView, theme: &Theme) -> TableRow {
    let (glyph, glyph_style) = if r.validation == "soft" {
        ("◆", theme.accent_bold())
    } else if r.proof.as_ref().map(|p| p.state) == Some(ProofState::Failing) {
        ("✗", theme.fail())
    } else {
        ("●", theme.ok())
    };
    let (enforce, _) = rule_enforce_summary(r, theme);
    let check = rule_check_summary(r);
    let (p_glyph, p_label, p_style) = proof_parts(r, theme);
    TableRow {
        section,
        selected,
        glyph,
        glyph_style,
        title: r.statement.clone(),
        title_struck: false,
        sub: format!("{enforce} · {check}"),
        meta: format!("{p_glyph} {p_label}"),
        meta_style: p_style,
    }
}

/// Stacked 2-line rule list used on the Principle page so the full rule
/// statement is never truncated behind its enforcement/check metadata.
fn render_stacked_rule_list(
    lines: &mut Vec<Line<'static>>,
    rules: &[(bool, &RuleView)],
    width: usize,
    theme: &Theme,
) -> Option<usize> {
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled("Rules", theme.bold()),
    ]));

    let mut selected_line = None;
    let inner_w = width.saturating_sub(6).max(20);
    for (idx, (selected, r)) in rules.iter().enumerate() {
        if *selected {
            selected_line = Some(lines.len());
        }
        let (glyph, glyph_style) = if r.validation == "soft" {
            ("◆", theme.accent_bold())
        } else if r.proof.as_ref().map(|p| p.state) == Some(ProofState::Failing) {
            ("✗", theme.fail())
        } else {
            ("●", theme.ok())
        };
        let (enforce, _) = rule_enforce_summary(r, theme);
        let check = rule_check_summary(r);
        let (p_glyph, p_label, p_style) = proof_parts(r, theme);
        let badge = format!("{p_glyph} {p_label}");
        let badge_w = badge.chars().count();

        let cursor = if *selected {
            Span::styled("› ", theme.selected_cursor())
        } else {
            Span::raw("  ")
        };
        let title_style = if *selected {
            theme.selected()
        } else {
            theme.fg()
        };

        let line1_max = inner_w.saturating_sub(badge_w + 2).max(16);
        let wrapped = wrap_words(&r.statement, line1_max);
        for (li, seg) in wrapped.into_iter().enumerate() {
            if li == 0 {
                let pad = inner_w.saturating_sub(seg.chars().count() + badge_w);
                lines.push(Line::from(vec![
                    cursor.clone(),
                    Span::styled(format!("{glyph} "), glyph_style),
                    Span::styled(seg, title_style),
                    Span::raw(" ".repeat(pad.max(2))),
                    Span::styled(badge.clone(), p_style),
                ]));
            } else {
                lines.push(Line::from(vec![
                    Span::raw("    "),
                    Span::styled(seg, title_style),
                ]));
            }
        }

        let subtitle = format!("{enforce} · {check}");
        push_wrapped(lines, &subtitle, inner_w, "    ", "    ", theme.dim());

        if idx + 1 < rules.len() {
            lines.push(Line::from(""));
        }
    }
    selected_line
}

fn render_table_rows(
    lines: &mut Vec<Line<'static>>,
    rows: &[TableRow],
    width: usize,
    theme: &Theme,
) -> Option<usize> {
    let mut selected_line = None;
    let mut current_sec: Option<&'static str> = None;

    // On narrower panes (< 84 cols), stack title + meta on line 1 and wrap the
    // subtitle underneath so text is never squeezed or cut off.
    if width < 84 {
        let inner_w = width.saturating_sub(6).max(16);
        for (idx, row) in rows.iter().enumerate() {
            if current_sec != Some(row.section) {
                lines.push(Line::from(""));
                lines.push(Line::from(vec![
                    Span::raw("  "),
                    Span::styled(row.section, theme.bold()),
                ]));
                current_sec = Some(row.section);
            }
            if row.selected {
                selected_line = Some(lines.len());
            }
            let cursor = if row.selected {
                Span::styled("› ", theme.selected_cursor())
            } else {
                Span::raw("  ")
            };
            let title_style = if row.selected {
                theme.selected()
            } else if row.title_struck {
                theme.struck()
            } else {
                theme.fg()
            };
            let meta_w = row.meta.chars().count();
            let line1_max = inner_w.saturating_sub(meta_w + 2).max(14);
            let wrapped = wrap_words(&row.title, line1_max);
            for (li, seg) in wrapped.into_iter().enumerate() {
                if li == 0 {
                    let pad = inner_w.saturating_sub(seg.chars().count() + meta_w);
                    lines.push(Line::from(vec![
                        cursor.clone(),
                        Span::styled(format!("{} ", row.glyph), row.glyph_style),
                        Span::styled(seg, title_style),
                        Span::raw(" ".repeat(pad.max(2))),
                        Span::styled(row.meta.clone(), row.meta_style),
                    ]));
                } else {
                    lines.push(Line::from(vec![
                        Span::raw("    "),
                        Span::styled(seg, title_style),
                    ]));
                }
            }
            if !row.sub.trim().is_empty() {
                push_wrapped(lines, &row.sub, inner_w, "    ", "    ", theme.dim());
            }
            if idx + 1 < rows.len() && rows[idx + 1].section == row.section {
                lines.push(Line::from(""));
            }
        }
        return selected_line;
    }

    let cols = ColumnLayout::fit(rows, width);
    for row in rows {
        if current_sec != Some(row.section) {
            lines.push(Line::from(""));
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(row.section, theme.bold()),
            ]));
            current_sec = Some(row.section);
        }
        if row.selected {
            selected_line = Some(lines.len());
        }

        let cursor = if row.selected {
            Span::styled("› ", theme.selected_cursor())
        } else {
            Span::raw("  ")
        };
        let title_style = if row.selected {
            theme.selected()
        } else if row.title_struck {
            theme.struck()
        } else {
            theme.fg()
        };
        let title_cell = pad_right(&truncate(&row.title, cols.title_w), cols.title_w);
        let sub_cell = pad_right(&truncate(&row.sub, cols.sub_w), cols.sub_w);
        let meta_cell = pad_left(&truncate(&row.meta, cols.meta_w), cols.meta_w);

        lines.push(Line::from(vec![
            cursor,
            Span::styled(format!("{} ", row.glyph), row.glyph_style),
            Span::styled(title_cell, title_style),
            Span::raw("  "),
            Span::styled(sub_cell, theme.dim()),
            Span::raw("  "),
            Span::styled(meta_cell, row.meta_style),
        ]));
    }
    selected_line
}

fn rule_enforce_summary(r: &RuleView, theme: &Theme) -> (String, Style) {
    match r.strength {
        "must" => {
            let active: Vec<&str> = r
                .stages
                .iter()
                .filter(|s| s.runs)
                .map(|s| match s.key {
                    "commit" => "Commit",
                    "push" => "Push",
                    "ci" => "CI",
                    other => other,
                })
                .collect();
            let text = if active.is_empty() {
                "Blocks gate".into()
            } else if active.len() == 1 {
                format!("Blocks {}", active[0])
            } else if active.len() == 2 {
                format!("Blocks {} & {}", active[0], active[1])
            } else {
                format!("Blocks {}, {} & {}", active[0], active[1], active[2])
            };
            (text, theme.accent_bold())
        }
        "tolerate" => (
            format!("Blocks if > {} breaks", r.tolerated.unwrap_or(0)),
            theme.bold(),
        ),
        _ => ("Advisory only".into(), theme.dim()),
    }
}

fn language_label(lang: &str) -> String {
    match lang.to_ascii_lowercase().as_str() {
        "rust" | "rs" => "Rust".into(),
        "typescript" | "ts" => "TypeScript".into(),
        "tsx" => "TSX".into(),
        "javascript" | "js" => "JavaScript".into(),
        "jsx" => "JSX".into(),
        "python" | "py" => "Python".into(),
        "go" => "Go".into(),
        "java" => "Java".into(),
        "c" => "C".into(),
        "cpp" | "c++" => "C++".into(),
        "csharp" | "c#" => "C#".into(),
        "ruby" | "rb" => "Ruby".into(),
        "bash" | "sh" | "shell" => "Shell".into(),
        "json" => "JSON".into(),
        "yaml" | "yml" => "YAML".into(),
        "toml" => "TOML".into(),
        _ => title_case(lang),
    }
}

fn check_kind_label(check: &crate::projection::page::Check) -> String {
    match check.kind {
        "ast" => match check.language.as_deref() {
            Some(lang) if !lang.trim().is_empty() => format!("{} AST query", language_label(lang)),
            _ => "AST query".into(),
        },
        "lint" => "Linter".into(),
        "formatter" => "Formatter".into(),
        "test" => "Test suite".into(),
        "validator" if check.label == "a script" => "Script".into(),
        "validator" => "Command".into(),
        other => title_case(other),
    }
}

fn rule_check_summary(r: &RuleView) -> String {
    if r.validation == "soft" {
        let count = r.rubric.as_ref().map_or(0, |rb| rb.criteria.len());
        format!("Host Rubric ({})", plural(count, "criterion", "criteria"))
    } else {
        check_kind_label(&r.check)
    }
}

fn build_campaigns_ticker(campaigns: &[crate::projection::page::CampaignView]) -> String {
    let mut parts = Vec::with_capacity(campaigns.len());
    for camp in campaigns {
        let measure = campaign_measure_label(camp);
        parts.push(format!(
            "{} ({measure})",
            camp.statement.trim_end_matches('.')
        ));
    }
    format!("{}   ·   ", parts.join("   ·   "))
}

fn campaign_measure_label(camp: &crate::projection::page::CampaignView) -> String {
    camp.measures
        .first()
        .map(|m| match m.count {
            Some(c) => format!("{c}→{}", m.target),
            None => format!("→{}", m.target),
        })
        .unwrap_or_else(|| {
            if camp.idle {
                "idle".into()
            } else {
                plural(camp.rules.len(), "rule", "rules")
            }
        })
}

/// A Home category row's text: the statement only. Owners are often opaque
/// ids; they stay on the Category page and in Home's search.
fn category_summary(chap: &Chapter) -> String {
    chap.statement.clone().unwrap_or_default()
}

fn health_title(item: &crate::projection::page::HealthItem) -> String {
    if let Some(rec) = item.records.first() {
        match item.kind {
            "principles" => format!("Unserved: {}", title_case(rec)),
            "retire" if item.records.len() > 1 => {
                format!(
                    "Worth retiring: {} and {} more",
                    title_case(rec),
                    item.records.len() - 1
                )
            }
            "retire" => format!("Worth retiring: {}", title_case(rec)),
            _ => title_case(rec),
        }
    } else {
        match item.kind {
            "gates" => "Git hooks not wired".into(),
            "ci" => "CI workflow missing".into(),
            "coverage" => "Uncovered source files".into(),
            "rulebook" => "Rulebook issue".into(),
            _ => title_case(item.kind),
        }
    }
}

fn health_tag(item: &crate::projection::page::HealthItem) -> &'static str {
    match item.kind {
        "principles" => "unserved",
        "coverage" => "uncovered",
        "retire" => "retire",
        "gates" => "hooks",
        "ci" => "ci",
        _ => "to fix",
    }
}

fn indented_divider(app: &App, width: usize) -> Line<'static> {
    let plotted = app.anim.plotted_rule_width(width.saturating_sub(4));
    Line::from(vec![
        Span::raw("  "),
        Span::styled("─".repeat(plotted), app.theme.hairline()),
    ])
}

/// Option A: Prominent capitalized editorial banner (`whetstone` -> `W H E T S T O N E`).
fn editorial_project_title(project: &str, max_width: usize) -> String {
    let upper = project.trim().to_ascii_uppercase();
    let spaced: String = upper
        .chars()
        .enumerate()
        .flat_map(|(idx, ch)| {
            let mut buf = Vec::with_capacity(2);
            if idx > 0 {
                buf.push(' ');
            }
            buf.push(ch);
            buf
        })
        .collect();
    if spaced.chars().count() <= max_width {
        spaced
    } else {
        truncate(&upper, max_width)
    }
}

fn append_diff_lines(
    lines: &mut Vec<Line<'static>>,
    changes: &[EntryChange],
    prose_w: usize,
    theme: &Theme,
) {
    let inner = prose_w.saturating_sub(10).max(16);
    for change in changes {
        lines.push(Line::from(vec![
            Span::styled("  │ ", theme.hairline()),
            Span::styled(format!("{} ", change.action.to_uppercase()), theme.bold()),
            Span::styled(change.id.clone(), theme.fg()),
        ]));
        for field in &change.fields {
            if let Some(before) = &field.before {
                push_wrapped_styled_prefix(
                    lines,
                    before,
                    inner,
                    Span::styled(format!("  │   - {}: ", field.field), theme.dim()),
                    Span::styled("  │       ", theme.dim()),
                    theme.struck(),
                );
            }
            if let Some(after) = &field.after {
                push_wrapped_styled_prefix(
                    lines,
                    after,
                    inner,
                    Span::styled(format!("  │   + {}: ", field.field), theme.fg()),
                    Span::styled("  │       ", theme.fg()),
                    theme.fg(),
                );
            }
        }
        if let Some(reason) = &change.reason {
            push_wrapped_styled_prefix(
                lines,
                reason,
                inner,
                Span::styled("  │     Reason: ", theme.dim()),
                Span::styled("  │             ", theme.dim()),
                theme.dim(),
            );
        }
    }
    lines.push(Line::from(""));
}

fn draw_setup(frame: &mut Frame, area: Rect, app: &App) {
    let Some(setup) = &app.page.setup else {
        return;
    };
    let theme = &app.theme;
    let prose_w = (area.width.saturating_sub(4) as usize).clamp(20, MAX_PROSE_WIDTH);
    let mut lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled("Setup — Start Your Rulebook", theme.bold()),
        ]),
    ];
    push_wrapped(
        &mut lines,
        "Draft your purpose, adopt starter checks, wire Git hooks & CI, then commit once.",
        prose_w,
        "  ",
        "  ",
        theme.dim(),
    );
    lines.push(Line::from(""));

    let row = |idx: usize, selected: usize, done: &str, title: String, sub: String| {
        let cursor = if idx == selected {
            Span::styled("› ", theme.selected_cursor())
        } else {
            Span::raw("  ")
        };
        let style = if idx == selected {
            theme.selected()
        } else {
            theme.fg()
        };
        Line::from(vec![
            cursor,
            Span::styled(format!("{done} "), theme.draft_bold()),
            Span::styled(title, style),
            Span::styled(format!("  {sub}"), theme.dim()),
        ])
    };

    let purpose = app
        .page
        .purpose
        .as_ref()
        .or(app.page.mission.as_ref())
        .map(|p| p.statement.clone())
        .unwrap_or_else(|| "(press Enter to write one sentence)".into());
    let p_state = if app.page.purpose.is_some() || app.page.mission.is_some() {
        "◦"
    } else {
        "○"
    };
    lines.push(row(
        0,
        app.setup_cursor,
        p_state,
        "1. Purpose".into(),
        purpose,
    ));
    if !setup.guidance.is_empty() {
        let guidance = &setup.guidance;
        lines.push(Line::from(""));
        push_wrapped(
            &mut lines,
            &format!(
                "Existing guidance: {} · {} bytes · {} candidate rules{} — compile it with wh change --from-file (wh init --json lists the command).",
                plural(guidance.total_files, "file", "files"),
                guidance.total_bytes,
                guidance.total_candidates,
                if guidance.left_out > 0 {
                    format!(" ({} more not listed)", guidance.left_out)
                } else {
                    String::new()
                }
            ),
            prose_w,
            "  ",
            "  ",
            theme.dim(),
        );
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled("2. Detected Starter Rules", theme.dim()),
    ]));
    for (i, starter) in setup.starters.iter().enumerate() {
        let mark = if starter.accepted { "◦" } else { "○" };
        lines.push(row(
            i + 1,
            app.setup_cursor,
            mark,
            starter.title.clone(),
            format!("[{} · {}]", starter.strength, starter.enforcer),
        ));
    }
    let wire_idx = setup.starters.len() + 1;
    let gates_state =
        setup
            .steps
            .get(2)
            .map_or("○", |s| if s.state == "done" { "✓" } else { "○" });
    lines.push(Line::from(""));
    lines.push(row(
        wire_idx,
        app.setup_cursor,
        gates_state,
        "3. Wire Git Hooks & CI".into(),
        "wh init --action wire --hooks --ci".into(),
    ));
    let accept_idx = setup.starters.len() + 2;
    let ready = app.page.pending.is_some();
    lines.push(Line::from(""));
    lines.push(row(
        accept_idx,
        app.setup_cursor,
        if ready { "◦" } else { "○" },
        "4. Commit whetstone/rulebook.json".into(),
        if ready {
            "Press Enter or A to accept".into()
        } else {
            "Draft a purpose and rule first".into()
        },
    ));

    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_search_bar(frame: &mut Frame, header_area: Rect, app: &App, full_header: bool) {
    let y = if full_header {
        header_area
            .y
            .saturating_add(header_area.height.saturating_sub(1))
    } else {
        header_area.y
    };
    let bar = Rect {
        x: header_area.x,
        y,
        width: header_area.width,
        height: 1,
    };
    frame.render_widget(Clear, bar);
    let line = Line::from(vec![
        Span::styled("  / ", app.theme.accent_bold()),
        Span::styled(app.search.clone(), app.theme.bold()),
        Span::styled("▌  (Enter Apply · Esc Clear)", app.theme.dim()),
    ]);
    frame.render_widget(Paragraph::new(line), bar);
}

/// Visible body line capacity inside `draw_modal_frame` for a given area and line count.
fn modal_body_height(area: Rect, line_count: usize) -> u16 {
    let desired_h = (line_count as u16).saturating_add(6);
    let max_h = area.height.saturating_sub(4).max(8).min(area.height);
    let modal_h = desired_h.clamp(8, max_h);
    // borders(2) + top_pad(1) + divider(1) + footer(1) = 5
    modal_h.saturating_sub(5).max(1)
}

/// Shared modal shell: orange title, clean border, inner padding, auto-sized
/// height, clamped scroll, and a pinned bottom footer row separated by a hairline.
/// Returns the measured maximum vertical scroll offset for the modal body.
#[allow(clippy::too_many_arguments)]
fn draw_modal_frame(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    lines: Vec<Line<'static>>,
    footer_hints: &[(&str, &str)],
    scroll: u16,
    max_width: u16,
    theme: &Theme,
) -> u16 {
    let modal_w = area
        .width
        .saturating_sub(4)
        .min(max_width)
        .max(36)
        .min(area.width);
    // borders(2) + top_pad(1) + content + divider(1) + footer(1)
    let desired_h = (lines.len() as u16).saturating_add(6);
    let max_h = area.height.saturating_sub(4).max(8).min(area.height);
    let modal_h = desired_h.clamp(8, max_h);
    let rect = Rect {
        x: area.x + (area.width.saturating_sub(modal_w)) / 2,
        y: area.y + (area.height.saturating_sub(modal_h)) / 2,
        width: modal_w,
        height: modal_h,
    };

    frame.render_widget(Clear, rect);
    // Explicitly strip DIM inherited from `border_style(theme.hairline())` so
    // modal titles always render vivid Whetstone orange.
    let title_style = theme.accent_bold().remove_modifier(Modifier::DIM);
    let block = Block::default()
        .title(Span::styled(format!(" {title} "), title_style))
        .title_style(title_style)
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(theme.hairline());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Top breathing row inside modal
            Constraint::Min(1),    // Scrollable modal content
            Constraint::Length(1), // Divider above pinned footer
            Constraint::Length(1), // Pinned modal footer commands
        ])
        .split(inner);

    let body_rect = Rect {
        x: sections[1].x.saturating_add(2),
        y: sections[1].y,
        width: sections[1].width.saturating_sub(4),
        height: sections[1].height,
    };
    let max_scroll = (lines.len() as u16).saturating_sub(body_rect.height);
    frame.render_widget(
        Paragraph::new(lines).scroll((scroll.min(max_scroll), 0)),
        body_rect,
    );

    let div_w = sections[2].width.saturating_sub(2) as usize;
    let div_line = Line::from(vec![
        Span::raw(" "),
        Span::styled("─".repeat(div_w), theme.hairline()),
    ]);
    frame.render_widget(Paragraph::new(div_line), sections[2]);

    let foot_avail = sections[3].width.saturating_sub(4) as usize;
    let mut shown_hints = footer_hints.to_vec();
    while shown_hints.len() > 2 {
        let total: usize = shown_hints
            .iter()
            .map(|(k, v)| k.chars().count() + 1 + v.chars().count())
            .sum::<usize>()
            + shown_hints.len().saturating_sub(1) * 3;
        if total <= foot_avail {
            break;
        }
        shown_hints.pop();
    }
    let mut foot_spans = vec![Span::raw("  ")];
    for (idx, (k, v)) in shown_hints.into_iter().enumerate() {
        if idx > 0 {
            foot_spans.push(Span::raw("   "));
        }
        foot_spans.push(Span::styled(k.to_string(), theme.key()));
        foot_spans.push(Span::styled(format!(" {v}"), theme.dim()));
    }
    frame.render_widget(Paragraph::new(Line::from(foot_spans)), sections[3]);
    max_scroll
}

fn modal_inner_width(area: Rect, max_width: u16) -> usize {
    let modal_w = area
        .width
        .saturating_sub(4)
        .min(max_width)
        .max(36)
        .min(area.width);
    // border(2) + horizontal padding(4)
    modal_w.saturating_sub(6) as usize
}

fn draw_pending_overlay(frame: &mut Frame, area: Rect, app: &App, scroll: u16) {
    let Some(pending) = &app.page.pending else {
        return;
    };
    let theme = &app.theme;
    let max_w = 88;
    let inner_w = modal_inner_width(area, max_w);

    let mut lines = Vec::new();
    push_wrapped(&mut lines, &pending.summary, inner_w, "", "", theme.bold());
    lines.push(Line::from(""));
    append_diff_lines(&mut lines, &pending.changes, inner_w, theme);

    if !pending.links.added.is_empty()
        || !pending.links.removed.is_empty()
        || !pending.links.reaimed.is_empty()
        || !pending.links.unserved.is_empty()
        || !pending.links.unlinked.is_empty()
    {
        lines.push(Line::from(Span::styled("Principle Links", theme.bold())));
        for link in &pending.links.added {
            lines.push(Line::from(format!(
                "  + {} serves {}",
                link.rule, link.principle
            )));
        }
        for link in &pending.links.removed {
            lines.push(Line::from(format!(
                "  - {} no longer serves {}",
                link.rule, link.principle
            )));
        }
        for reaim in &pending.links.reaimed {
            lines.push(Line::from(format!(
                "  ~ {} serves {} (was {})",
                reaim.rule, reaim.to, reaim.from
            )));
        }
        for id in &pending.links.unserved {
            lines.push(Line::from(Span::styled(
                format!("  ! {id} would have no rule serving it"),
                theme.warn(),
            )));
        }
        for id in &pending.links.unlinked {
            lines.push(Line::from(Span::styled(
                format!("  ! {id} would serve no principle"),
                theme.warn(),
            )));
        }
        lines.push(Line::from(""));
    }

    lines.push(Line::from(Span::styled("Commit Message", theme.bold())));
    push_wrapped(
        &mut lines,
        &pending.message.subject,
        inner_w.saturating_sub(2),
        "  ",
        "  ",
        theme.code(),
    );
    for body_line in pending.message.body.lines() {
        push_wrapped(
            &mut lines,
            body_line,
            inner_w.saturating_sub(2),
            "  ",
            "  ",
            theme.dim(),
        );
    }

    let footer: Vec<(&str, &str)> = if app.editable() {
        vec![
            ("A", "Accept"),
            ("W", "Withdraw"),
            ("↑↓", "Scroll"),
            ("Esc", "Close"),
        ]
    } else {
        vec![("↑↓", "Scroll"), ("Esc", "Close")]
    };
    let max_scroll = draw_modal_frame(
        frame,
        area,
        "Pending Drafts",
        lines,
        &footer,
        scroll,
        max_w,
        theme,
    );
    app.modal_max_scroll.set(Some(max_scroll));
}

fn draw_health_overlay(frame: &mut Frame, area: Rect, app: &App, selected: usize) {
    let theme = &app.theme;
    let max_w = 88;
    let inner_w = modal_inner_width(area, max_w);
    let mut lines = Vec::new();
    let mut selected_line: Option<usize> = None;

    if app.page.health.items.is_empty() {
        let msg = app
            .page
            .health
            .healthy
            .as_deref()
            .unwrap_or("All checks and coverage look clean.");
        push_wrapped(&mut lines, msg, inner_w, "", "", theme.ok());
    } else {
        for (index, item) in app.page.health.items.iter().enumerate() {
            let is_sel = index == selected;
            if is_sel {
                selected_line = Some(lines.len());
            }
            let cursor = if is_sel { "› " } else { "  " };
            let bang_style = if is_sel {
                theme.accent_bold()
            } else {
                theme.warn()
            };
            let wrapped_text = wrap_words(&item.text, inner_w.saturating_sub(4).max(16));
            for (li, seg) in wrapped_text.into_iter().enumerate() {
                if li == 0 {
                    lines.push(Line::from(vec![
                        Span::styled(
                            cursor,
                            if is_sel {
                                theme.selected_cursor()
                            } else {
                                theme.dim()
                            },
                        ),
                        Span::styled("! ", bang_style),
                        Span::styled(seg, theme.bold()),
                    ]));
                } else {
                    lines.push(Line::from(vec![
                        Span::raw("    "),
                        Span::styled(seg, theme.bold()),
                    ]));
                }
            }

            // Show up to 3 detail lines (e.g. uncovered directories) cleanly indented.
            for detail in item.detail.iter().take(3) {
                push_wrapped(
                    &mut lines,
                    &format!("· {detail}"),
                    inner_w.saturating_sub(4).max(16),
                    "    ",
                    "      ",
                    theme.dim(),
                );
            }

            if let Some(fix) = &item.fix {
                push_wrapped_styled_prefix(
                    &mut lines,
                    fix,
                    inner_w.saturating_sub(9).max(16),
                    Span::styled("    Fix: ", theme.dim()),
                    Span::raw("         "),
                    theme.code(),
                );
            }

            if index + 1 < app.page.health.items.len() {
                lines.push(Line::from(""));
            }
        }
    }

    let mut footer: Vec<(&str, &str)> = Vec::new();
    if app.page.health.items.len() > 1 {
        footer.push(("↑↓", "Select"));
    }
    if let Some(item) = app.page.health.items.get(selected) {
        if !item.records.is_empty() {
            footer.push(("Enter", "Open Record"));
        } else if app.editable() && matches!(item.kind, "gates" | "ci") {
            footer.push(("Enter", "Wire Hooks & CI"));
        }
    }
    footer.push(("Esc", "Close"));

    let body_h = modal_body_height(area, lines.len());
    let scroll = selected_line
        .map(|sel| {
            let sel = sel as u16;
            if sel.saturating_add(3) > body_h {
                sel.saturating_add(3).saturating_sub(body_h)
            } else {
                0
            }
        })
        .unwrap_or(0);
    let max_scroll = draw_modal_frame(
        frame,
        area,
        "Issues To Fix",
        lines,
        &footer,
        scroll,
        max_w,
        theme,
    );
    app.modal_max_scroll.set(Some(max_scroll));
}

fn draw_picker_overlay(frame: &mut Frame, area: Rect, app: &App, picker: &PickerState) {
    let theme = &app.theme;
    let max_w = 80;
    let inner_w = modal_inner_width(area, max_w);
    let mut lines = Vec::new();
    let mut selected_line: Option<usize> = None;

    for (index, option) in picker.options.iter().enumerate() {
        let selected = index == picker.selected;
        if selected {
            selected_line = Some(lines.len());
        }
        let label_style = if selected {
            theme.selected()
        } else {
            theme.fg()
        };
        let cursor = if selected {
            Span::styled("› ", theme.selected_cursor())
        } else {
            Span::raw("  ")
        };
        if inner_w >= 46 {
            let label_part = format!("{:<15} ", option.label);
            let hint_w = inner_w.saturating_sub(18).max(12);
            let wrapped = wrap_words(&option.hint, hint_w);
            for (li, seg) in wrapped.into_iter().enumerate() {
                if li == 0 {
                    lines.push(Line::from(vec![
                        cursor.clone(),
                        Span::styled(label_part.clone(), label_style),
                        Span::styled(seg, theme.dim()),
                    ]));
                } else {
                    lines.push(Line::from(vec![
                        Span::raw("                  "),
                        Span::styled(seg, theme.dim()),
                    ]));
                }
            }
        } else {
            lines.push(Line::from(vec![
                cursor,
                Span::styled(option.label.clone(), label_style),
            ]));
            push_wrapped(
                &mut lines,
                &option.hint,
                inner_w.saturating_sub(2),
                "  ",
                "  ",
                theme.dim(),
            );
        }
    }

    let body_h = modal_body_height(area, lines.len());
    let scroll = selected_line
        .map(|sel| {
            let sel = sel as u16;
            if sel.saturating_add(2) > body_h {
                sel.saturating_add(2).saturating_sub(body_h)
            } else {
                0
            }
        })
        .unwrap_or(0);
    let footer = [("↑↓", "Choose"), ("Enter", "Confirm"), ("Esc", "Cancel")];
    let max_scroll = draw_modal_frame(
        frame,
        area,
        &picker.title,
        lines,
        &footer,
        scroll,
        max_w,
        theme,
    );
    app.modal_max_scroll.set(Some(max_scroll));
}

fn draw_prompt_overlay(frame: &mut Frame, area: Rect, app: &App, prompt: &PromptState) {
    let theme = &app.theme;
    let max_w = 78;
    let inner_w = modal_inner_width(area, max_w);
    let mut lines = Vec::new();
    push_wrapped(&mut lines, &prompt.hint, inner_w, "", "", theme.dim());
    lines.push(Line::from(""));

    let input_w = inner_w.saturating_sub(3).max(12);
    let with_caret = format!("{}▌", prompt.input);
    let wrapped = wrap_words(&with_caret, input_w);
    for (idx, seg) in wrapped.into_iter().enumerate() {
        let prefix = if idx == 0 {
            Span::styled("› ", theme.accent_bold())
        } else {
            Span::raw("  ")
        };
        if let Some(body) = seg.strip_suffix('▌') {
            lines.push(Line::from(vec![
                prefix,
                Span::styled(body.to_string(), theme.bold()),
                Span::styled("▌", theme.accent()),
            ]));
        } else {
            lines.push(Line::from(vec![prefix, Span::styled(seg, theme.bold())]));
        }
    }

    let footer = [("Enter", "Submit"), ("Esc", "Cancel")];
    let max_scroll = draw_modal_frame(frame, area, &prompt.title, lines, &footer, 0, max_w, theme);
    app.modal_max_scroll.set(Some(max_scroll));
}

/// Inline bordered editor block rendered right inside the Whetstone page body
/// so the header/breadcrumbs above and the footer below stay visible and it is
/// always unmistakable how to save or escape back to the dash.
fn draw_inline_editor(frame: &mut Frame, area: Rect, app: &App, editor: &InlineEditorState) {
    let theme = &app.theme;
    let width = area.width as usize;

    // On Home while editing the Mission, keep the editorial project
    // title + orange underline right above the inline editor block.
    let top_offset: u16 = if matches!(app.current, Page::Contents)
        && editor.target == EditorTarget::Purpose
        && area.height >= 13
    {
        let prose_w = width.saturating_sub(4).clamp(20, MAX_PROSE_WIDTH);
        let banner = editorial_project_title(&app.page.header.project, prose_w);
        let underline_len = banner.chars().count().min(prose_w);
        let banner_lines = vec![
            Line::from(""),
            Line::from(vec![Span::raw("  "), Span::styled(banner, theme.bold())]),
            Line::from(vec![
                Span::raw("  "),
                Span::styled("─".repeat(underline_len), theme.accent()),
            ]),
        ];
        frame.render_widget(
            Paragraph::new(banner_lines),
            Rect {
                x: area.x,
                y: area.y,
                width: area.width,
                height: 3,
            },
        );
        4
    } else if area.height >= 11 {
        1
    } else {
        0
    };

    let box_x = area.x.saturating_add(2);
    let box_w = area.width.saturating_sub(4).max(24).min(area.width);
    let box_y = area.y.saturating_add(top_offset);
    let max_box_h = area.height.saturating_sub(top_offset).max(6);
    // border(2) + inner horizontal padding(4)
    let inner_w = (box_w as usize).saturating_sub(6).max(16);
    let value_w = inner_w.saturating_sub(2).max(12);

    let mut lines: Vec<Line<'static>> = Vec::new();
    if let Some(sub) = &editor.subtitle {
        push_wrapped(&mut lines, sub, inner_w, "", "", theme.dim());
        lines.push(Line::from(""));
    }

    let mut active_range: Option<(usize, usize)> = None;
    for (idx, field) in editor.fields.iter().enumerate() {
        let is_active = idx == editor.active;
        let start_line = lines.len();

        let mut label_spans = vec![Span::styled(
            field.label.clone(),
            if is_active { theme.bold() } else { theme.dim() },
        )];
        if field.required {
            label_spans.push(Span::styled(" *", theme.accent_bold()));
        }
        lines.push(Line::from(label_spans));

        if is_active {
            let wrapped =
                wrap_editable_text(&field.value, field.cursor, value_w.saturating_sub(1).max(8));
            for (li, (seg, caret_col)) in wrapped.into_iter().enumerate() {
                let prefix = if li == 0 {
                    Span::styled("› ", theme.selected_cursor())
                } else {
                    Span::raw("  ")
                };
                if let Some(col) = caret_col {
                    let split_byte = seg
                        .char_indices()
                        .nth(col)
                        .map_or(seg.len(), |(byte_idx, _)| byte_idx);
                    let (before, after) = seg.split_at(split_byte);
                    let mut spans = vec![prefix];
                    if !before.is_empty() {
                        spans.push(Span::styled(before.to_string(), theme.bold()));
                    }
                    spans.push(Span::styled("▌", theme.accent()));
                    if !after.is_empty() {
                        spans.push(Span::styled(after.to_string(), theme.bold()));
                    }
                    lines.push(Line::from(spans));
                } else {
                    lines.push(Line::from(vec![prefix, Span::styled(seg, theme.bold())]));
                }
            }
            push_wrapped(&mut lines, &field.hint, value_w, "  ", "  ", theme.dim());
        } else if field.value.trim().is_empty() {
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled("(none)", theme.dim()),
            ]));
        } else {
            push_wrapped(&mut lines, &field.value, value_w, "  ", "  ", theme.fg());
        }

        let end_line = lines.len();
        if is_active {
            active_range = Some((start_line, end_line));
        }
        if idx + 1 < editor.fields.len() {
            lines.push(Line::from(""));
        }
    }

    // borders(2) + top_pad(1) + content + divider(1) + action_bar(1) = content + 5
    let desired_h = (lines.len() as u16).saturating_add(5);
    let box_h = desired_h.clamp(7, max_box_h);
    let rect = Rect {
        x: box_x,
        y: box_y,
        width: box_w,
        height: box_h,
    };

    let title_style = theme.accent_bold().remove_modifier(Modifier::DIM);
    let title_text = truncate(&editor.title, (box_w as usize).saturating_sub(6).max(12));
    let block = Block::default()
        .title(Span::styled(format!(" {title_text} "), title_style))
        .title_style(title_style)
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(theme.hairline());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Top breathing row inside inline block
            Constraint::Min(1),    // Scrollable form fields
            Constraint::Length(1), // Divider above action strip
            Constraint::Length(1), // Action strip inside block
        ])
        .split(inner);

    let body_rect = Rect {
        x: sections[1].x.saturating_add(2),
        y: sections[1].y,
        width: sections[1].width.saturating_sub(4),
        height: sections[1].height,
    };
    let max_scroll = (lines.len() as u16).saturating_sub(body_rect.height);
    let scroll_y = active_range
        .map(|(start, end)| {
            let start = start as u16;
            let end = end as u16;
            let view_h = body_rect.height.max(1);
            if end > view_h {
                end.saturating_sub(view_h).min(start).min(max_scroll)
            } else {
                0
            }
        })
        .unwrap_or(0);
    frame.render_widget(Paragraph::new(lines).scroll((scroll_y, 0)), body_rect);

    let div_w = sections[2].width.saturating_sub(2) as usize;
    let div_line = Line::from(vec![
        Span::raw(" "),
        Span::styled("─".repeat(div_w), theme.hairline()),
    ]);
    frame.render_widget(Paragraph::new(div_line), sections[2]);

    // Always keep Save and Esc Back visible first, even on narrow terminals.
    let compact = sections[3].width < 56;
    let mut actions: Vec<(&str, &str)> = if compact {
        vec![("Enter", "Save"), ("Esc", "Back"), ("Tab", "Field")]
    } else {
        let mut a = vec![
            ("Enter", "Save Draft"),
            ("Esc", "Back to Dash"),
            ("Tab", "Next Field"),
        ];
        if editor.raw_editor_initial.is_some() {
            a.push(("Ctrl+O", "$EDITOR"));
        }
        a
    };
    let scroll_badge = (max_scroll > 0).then_some("↕");
    let badge_reserve = scroll_badge.map_or(0, |b| b.chars().count() + 3);
    let foot_avail = (sections[3].width as usize).saturating_sub(4 + badge_reserve);
    while actions.len() > 2 {
        let total: usize = actions
            .iter()
            .map(|(k, v)| k.chars().count() + 1 + v.chars().count())
            .sum::<usize>()
            + actions.len().saturating_sub(1) * 3;
        if total <= foot_avail {
            break;
        }
        actions.pop();
    }
    let mut foot_spans = vec![Span::raw("  ")];
    let mut used = 2usize;
    for (idx, (k, v)) in actions.into_iter().enumerate() {
        if idx > 0 {
            foot_spans.push(Span::raw("   "));
            used += 3;
        }
        used += k.chars().count() + 1 + v.chars().count();
        foot_spans.push(Span::styled(k.to_string(), theme.key()));
        foot_spans.push(Span::styled(format!(" {v}"), theme.dim()));
    }
    if let Some(badge) = scroll_badge {
        let b_len = badge.chars().count();
        let row_w = sections[3].width as usize;
        if used + b_len + 4 <= row_w {
            let pad = row_w.saturating_sub(used + b_len + 2);
            foot_spans.push(Span::raw(" ".repeat(pad)));
            foot_spans.push(Span::styled(badge, theme.dim()));
        }
    }
    frame.render_widget(Paragraph::new(Line::from(foot_spans)), sections[3]);
}

/// Wrap an editable single-paragraph value while preserving spaces and
/// reporting the exact `(line, char_col)` where the insertion caret lands.
fn wrap_editable_text(text: &str, cursor: usize, max_width: usize) -> Vec<(String, Option<usize>)> {
    let width = max_width.max(8);
    let chars: Vec<char> = text.chars().collect();
    let caret = cursor.min(chars.len());
    if chars.is_empty() {
        return vec![(String::new(), Some(0))];
    }

    let mut out: Vec<(String, Option<usize>)> = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let remaining = chars.len() - start;
        let end = if remaining <= width {
            chars.len()
        } else {
            // Prefer breaking right after the last space within `width`.
            let limit = start + width;
            let mut break_at = None;
            for i in (start..limit).rev() {
                if chars[i] == ' ' {
                    break_at = Some(i + 1);
                    break;
                }
            }
            break_at.unwrap_or(limit)
        };
        let seg: String = chars[start..end].iter().collect();
        let caret_in_seg =
            if caret >= start && (caret < end || (end == chars.len() && caret == end)) {
                Some(caret - start)
            } else {
                None
            };
        out.push((seg, caret_in_seg));
        start = end;
    }
    out
}

fn draw_help_overlay(frame: &mut Frame, area: Rect, app: &App, scroll: u16) {
    let theme = &app.theme;
    let max_w = 80;
    let inner_w = modal_inner_width(area, max_w);
    let sections: &[(&str, &[(&str, &str)])] = &[
        (
            "Navigation",
            &[
                ("↑↓ / J K", "Move selection or scroll vertically"),
                ("Enter / →", "Open item, edit criterion, or jump with 1–9"),
                ("Enter", "Edit the selected row of a rule's grid"),
                (
                    "← / Esc",
                    "Go back one level or dismiss (also h / Backspace)",
                ),
                ("H", "Jump straight to Home (Shift+H)"),
                ("[ ]", "Previous or next sibling rule"),
                ("< >", "Pan horizontally (also Shift+←→)"),
            ],
        ),
        (
            "Views & Checks",
            &[
                ("M / C / T", "Open Campaigns, Changelog or Defaults"),
                ("P / !", "Review pending drafts or open Issues modal"),
                ("/", "Filter the current list"),
                ("D", "Toggle metadata, history, and CLI commands"),
                ("F", "Run fixture checks live (wh check --fixtures)"),
                ("O", "View a script rule's whetstone/checks/ script"),
            ],
        ),
        (
            "Editing & Rubrics",
            &[
                (
                    "E",
                    "Edit mission, principle, rule, or category inline; on a Script page, the script in $EDITOR",
                ),
                (
                    "N",
                    "Draft a new rule, rubric, principle, or campaign inline",
                ),
                ("A / X", "Add or remove criterion on a soft rubric"),
                ("S / V", "Change rule strength or link to a principle"),
                (
                    "W",
                    "Set what happens when a rule flags: agents may, edit budget, priority, batch, or use the default",
                ),
                ("Ctrl+O", "Open raw JSON in $EDITOR from any inline editor"),
                (
                    "r / Shift+R",
                    "Retire entry (r) or reload from disk (Shift+R)",
                ),
                ("Q", "Quit Whetstone"),
            ],
        ),
    ];

    const KEY_W: usize = 16;
    let desc_w = inner_w.saturating_sub(KEY_W).max(16);
    let mut lines = Vec::new();
    for (s_idx, (heading, rows)) in sections.iter().enumerate() {
        if s_idx > 0 {
            lines.push(Line::from(""));
        }
        lines.push(Line::from(Span::styled(*heading, theme.bold())));
        for (keys, desc) in *rows {
            let wrapped = wrap_words(desc, desc_w);
            for (li, seg) in wrapped.into_iter().enumerate() {
                if li == 0 {
                    lines.push(Line::from(vec![
                        Span::styled(pad_right(keys, KEY_W), theme.key()),
                        Span::styled(seg, theme.fg()),
                    ]));
                } else {
                    lines.push(Line::from(vec![
                        Span::raw(" ".repeat(KEY_W)),
                        Span::styled(seg, theme.fg()),
                    ]));
                }
            }
        }
    }

    let scrollable = lines.len() > modal_body_height(area, lines.len()) as usize;
    let mut footer: Vec<(&str, &str)> = Vec::new();
    if scrollable {
        footer.push(("↑↓", "Scroll"));
    }
    footer.push(("Esc", "Close"));
    footer.push(("?", "Close"));

    let max_scroll = draw_modal_frame(frame, area, "Keymap", lines, &footer, scroll, max_w, theme);
    app.modal_max_scroll.set(Some(max_scroll));
}

fn proof_parts(rule: &RuleView, theme: &Theme) -> (&'static str, &'static str, Style) {
    if rule.validation == "soft" {
        return ("◆", "Judged by host", theme.accent_bold());
    }
    match rule.proof.as_ref().map(|p| p.state) {
        Some(ProofState::Proven) => ("✓", "Verified", theme.proven()),
        Some(ProofState::Failing) => ("✗", "Failing", theme.fail()),
        Some(ProofState::Unknown) => ("?", "Unknown", theme.warn()),
        Some(ProofState::JudgedByHost) => ("◆", "Judged by host", theme.accent_bold()),
        Some(ProofState::NoEvidence) => ("○", "No evidence", theme.dim()),
        Some(ProofState::NotRun) | None => ("○", "Not run", theme.dim()),
    }
}

/// Format an ISO-8601 date (`YYYY-MM-DD...`) as concise `"Dec 5"`.
fn short_month_day(iso: &str) -> String {
    let day_part = iso.get(..10).unwrap_or(iso);
    let mut parts = day_part.split('-');
    let (_year, Some(month), Some(day)) = (parts.next(), parts.next(), parts.next()) else {
        return day_part.to_string();
    };
    let month_name = match month {
        "01" => "Jan",
        "02" => "Feb",
        "03" => "Mar",
        "04" => "Apr",
        "05" => "May",
        "06" => "Jun",
        "07" => "Jul",
        "08" => "Aug",
        "09" => "Sep",
        "10" => "Oct",
        "11" => "Nov",
        "12" => "Dec",
        _ => return day_part.to_string(),
    };
    let clean_day = day.trim_start_matches('0');
    let clean_day = if clean_day.is_empty() { "0" } else { clean_day };
    format!("{month_name} {clean_day}")
}

/// Canonicalize `.` or relative paths and shorten `$HOME` to `~`.
fn short_path(path: &std::path::Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let full = resolved.display().to_string();
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            if let Some(rest) = full.strip_prefix(&home) {
                return format!("~{rest}");
            }
        }
    }
    full
}

/// Word-wrap `text` to `max_width` character columns without dropping whitespace
/// or breaking left-gutter indentation.
fn wrap_words(text: &str, max_width: usize) -> Vec<String> {
    let width = max_width.max(8);
    let mut out = Vec::new();
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut cur_len = 0usize;
        for word in trimmed.split_whitespace() {
            let w_len = word.chars().count();
            if cur_len == 0 {
                if w_len <= width {
                    current.push_str(word);
                    cur_len = w_len;
                } else {
                    for chunk in chunk_chars(word, width) {
                        out.push(chunk);
                    }
                }
            } else if cur_len + 1 + w_len <= width {
                current.push(' ');
                current.push_str(word);
                cur_len += 1 + w_len;
            } else {
                out.push(current);
                if w_len <= width {
                    current = word.to_string();
                    cur_len = w_len;
                } else {
                    for chunk in chunk_chars(word, width) {
                        out.push(chunk);
                    }
                    current = String::new();
                    cur_len = 0;
                }
            }
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn chunk_chars(word: &str, width: usize) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    chars
        .chunks(width.max(1))
        .map(|chunk| chunk.iter().collect())
        .collect()
}

fn push_wrapped(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    max_width: usize,
    first_prefix: &str,
    hang_prefix: &str,
    style: Style,
) {
    for (idx, seg) in wrap_words(text, max_width).into_iter().enumerate() {
        let prefix = if idx == 0 { first_prefix } else { hang_prefix };
        lines.push(Line::from(vec![
            Span::raw(prefix.to_string()),
            Span::styled(seg, style),
        ]));
    }
}

fn push_wrapped_styled_prefix(
    lines: &mut Vec<Line<'static>>,
    text: &str,
    max_width: usize,
    first_prefix: Span<'static>,
    hang_prefix: Span<'static>,
    style: Style,
) {
    for (idx, seg) in wrap_words(text, max_width).into_iter().enumerate() {
        let prefix = if idx == 0 {
            first_prefix.clone()
        } else {
            hang_prefix.clone()
        };
        lines.push(Line::from(vec![prefix, Span::styled(seg, style)]));
    }
}

/// Collapse a multi-line code example into one scannable line (`fn f() { dbg!(1) }`)
/// so the body of multi-line examples is never hidden behind line 1.
fn compact_snippet(raw: &str) -> String {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn truncate(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else if max_chars == 1 {
        "…".into()
    } else {
        let mut out = text.chars().take(max_chars - 1).collect::<String>();
        out.push('…');
        out
    }
}

fn pad_right(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        format!("{text}{}", " ".repeat(width - len))
    }
}

fn pad_left(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        format!("{}{text}", " ".repeat(width - len))
    }
}

/// `text` word-wrapped to `width`, one span per line, in `style`.
fn styled_lines(text: &str, width: usize, style: Style) -> Vec<Vec<Span<'static>>> {
    wrap_words(text, width)
        .into_iter()
        .map(|seg| vec![Span::styled(seg, style)])
        .collect()
}

/// Parts of differing style joined by single spaces and word-wrapped to
/// `width`, each word keeping its part's style. A ` · ` clause wraps whole
/// (`· Priority P2`) when it fits a line, and a clause that starts a wrapped
/// line drops its `·`.
/// The rule page's When flagged value. A value the rule does not set
/// itself is dim and tagged `default`; when it sets none of the three the
/// row is one line.
fn when_flagged_value(
    flagged: &WhenFlaggedView,
    width: usize,
    theme: &Theme,
) -> Vec<Vec<Span<'static>>> {
    let style = |own: bool| if own { theme.fg() } else { theme.dim() };
    let tag = |own: bool| (!own).then(|| ("· default".to_string(), theme.dim()));
    let batch = match flagged.batch {
        Some("by-file") => Some(("· one finding per file".to_string(), theme.dim())),
        Some("by-crate") => Some(("· one finding per crate".to_string(), theme.dim())),
        _ => None,
    };
    let from = &flagged.from;
    let (class_own, budget_own, priority_own) = (
        from.agents_may.is_own(),
        from.edit_budget.is_own(),
        from.priority.is_own(),
    );
    if !class_own && !budget_own && !priority_own {
        let mut parts = vec![(flagged.agents_may_label.to_string(), theme.dim())];
        parts.extend(tag(false));
        parts.extend(batch);
        return wrap_styled(&parts, width);
    }
    let mut first = vec![
        (flagged.agents_may_label.to_string(), style(class_own)),
        (format!("({})", flagged.agents_may), theme.dim()),
    ];
    first.extend(tag(class_own));
    let mut second = vec![
        (flagged.edit_budget_label.to_string(), style(budget_own)),
        (format!("({})", flagged.edit_budget), theme.dim()),
    ];
    second.extend(tag(budget_own));
    second.push((
        format!("· Priority P{}", flagged.priority),
        style(priority_own),
    ));
    second.extend(tag(priority_own));
    second.extend(batch);
    let mut lines = wrap_styled(&first, width);
    lines.extend(wrap_styled(&second, width));
    lines
}

fn render_defaults_page(app: &App, width: usize) -> (Vec<Line<'static>>, Option<usize>) {
    const LABEL_W: usize = 14;
    let theme = &app.theme;
    let prose_w = width.saturating_sub(4).clamp(20, MAX_PROSE_WIDTH);
    let value_w = width.saturating_sub(2 + LABEL_W + 2).max(16);
    let defaults = &app.page.defaults.when_flagged;
    let mut lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled("When flagged", theme.bold()),
        ]),
    ];
    push_wrapped(
        &mut lines,
        "What a rule inherits when it does not say what happens to its flags itself.",
        prose_w,
        "  ",
        "  ",
        theme.dim(),
    );
    lines.push(Line::from(""));
    let tag =
        |from: Origin| (from == Origin::BuiltIn).then(|| ("· built-in".to_string(), theme.dim()));
    let style = |from: Origin| {
        if from == Origin::BuiltIn {
            theme.dim()
        } else {
            theme.fg()
        }
    };
    let rows = [
        (
            "Agents may",
            vec![
                (
                    defaults.agents_may_label.to_string(),
                    style(defaults.from.agents_may),
                ),
                (format!("({})", defaults.agents_may), theme.dim()),
            ],
            tag(defaults.from.agents_may),
        ),
        (
            "Edit budget",
            vec![
                (
                    defaults.edit_budget_label.to_string(),
                    style(defaults.from.edit_budget),
                ),
                (format!("({})", defaults.edit_budget), theme.dim()),
            ],
            tag(defaults.from.edit_budget),
        ),
        (
            "Priority",
            vec![(
                format!("P{}", defaults.priority),
                style(defaults.from.priority),
            )],
            tag(defaults.from.priority),
        ),
    ];
    let selectable = app.editable();
    let mut selected_line = None;
    for (idx, (label, mut parts, tagged)) in rows.into_iter().enumerate() {
        parts.extend(tagged);
        let is_sel = selectable && idx == app.cursor;
        if is_sel {
            selected_line = Some(lines.len());
        }
        for (line_idx, value) in wrap_styled(&parts, value_w).into_iter().enumerate() {
            let mut spans = if line_idx == 0 {
                vec![
                    if is_sel {
                        Span::styled("› ", theme.selected_cursor())
                    } else {
                        Span::raw("  ")
                    },
                    Span::styled(
                        pad_right(label, LABEL_W),
                        if is_sel {
                            theme.selected()
                        } else {
                            theme.dim()
                        },
                    ),
                ]
            } else {
                vec![Span::raw(" ".repeat(2 + LABEL_W))]
            };
            spans.extend(value);
            lines.push(Line::from(spans));
        }
    }
    (lines, selected_line)
}

fn wrap_styled(parts: &[(String, Style)], width: usize) -> Vec<Vec<Span<'static>>> {
    let width = width.max(8);
    let mut out: Vec<Vec<Span<'static>>> = Vec::new();
    let mut line: Vec<Span<'static>> = Vec::new();
    let mut used = 0usize;
    for (text, style) in parts {
        let mut units: Vec<String> = Vec::new();
        for (idx, clause) in text.split(" · ").enumerate() {
            let clause = if idx == 0 {
                clause.to_string()
            } else {
                format!("· {clause}")
            };
            if (idx > 0 || clause.starts_with("· ")) && clause.chars().count() <= width {
                units.push(clause);
            } else {
                units.extend(clause.split_whitespace().map(str::to_string));
            }
        }
        for word in &units {
            for piece in chunk_chars(word, width) {
                let piece_w = piece.chars().count();
                if used > 0 && used + 1 + piece_w > width {
                    out.push(std::mem::take(&mut line));
                    used = 0;
                }
                let piece = match piece.strip_prefix("· ") {
                    Some(rest) if used == 0 && !out.is_empty() => rest.to_string(),
                    _ => piece,
                };
                if used > 0 {
                    line.push(Span::styled(" ", *style));
                    used += 1;
                }
                used += piece.chars().count();
                line.push(Span::styled(piece, *style));
            }
        }
    }
    if !line.is_empty() || out.is_empty() {
        out.push(line);
    }
    out
}

/// A list of paths as a grid value: `empty` when there are none, the one
/// path on the row, or one `• path` per line. `count` (the matched files)
/// follows a single path after ` · `, or a bullet list on a line of its own.
fn path_list_lines(
    paths: &[String],
    empty: &str,
    count: Option<(String, Style)>,
    width: usize,
    style: Style,
    theme: &Theme,
) -> Vec<Vec<Span<'static>>> {
    let mut out = Vec::new();
    if paths.len() <= 1 {
        let text = paths.first().map_or(empty, String::as_str);
        out = styled_lines(text, width, style);
        if let Some((count_text, count_style)) = count {
            let last_w: usize = out.last().map_or(0, |spans| {
                spans.iter().map(|s| s.content.chars().count()).sum()
            });
            let suffix_w = 3 + count_text.chars().count();
            if last_w + suffix_w <= width {
                if let Some(last) = out.last_mut() {
                    last.push(Span::styled(" · ", theme.dim()));
                    last.push(Span::styled(count_text, count_style));
                }
            } else {
                out.extend(styled_lines(&count_text, width, count_style));
            }
        }
        return out;
    }
    for path in paths {
        for (idx, seg) in wrap_words(path, width.saturating_sub(2))
            .into_iter()
            .enumerate()
        {
            out.push(vec![
                Span::styled(if idx == 0 { "• " } else { "  " }, theme.dim()),
                Span::styled(seg, style),
            ]);
        }
    }
    if let Some((count_text, count_style)) = count {
        out.extend(styled_lines(&count_text, width, count_style));
    }
    out
}

/// A commit's day as `Dec 3`, with the year (`Dec 3, 2025`) when it is not
/// `this_year`.
fn commit_day(at: &str, this_year: i64) -> String {
    let day = short_month_day(at);
    match at.get(..4).and_then(|year| year.parse::<i64>().ok()) {
        Some(year) if year != this_year => format!("{day}, {year}"),
        _ => day,
    }
}

/// The current UTC year, from the system clock.
fn current_year() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    // Civil-from-days (proleptic Gregorian), after Howard Hinnant.
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + i64::from(month <= 2)
}

/// The Script page: the path and line count, then the file's lines behind
/// a line-number gutter, never wrapped (long lines are reached by panning).
fn render_script_page(app: &App) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let mut lines = vec![Line::from("")];
    let Some(file) = &app.script else {
        return lines;
    };
    if let Some(problem) = &file.problem {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(problem.clone(), theme.warn()),
        ]));
        return lines;
    }
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(
            format!(
                "{} · {}",
                file.path,
                plural(file.total_lines(), "line", "lines")
            ),
            theme.dim(),
        ),
    ]));
    lines.push(Line::from(""));
    let gutter = file.lines.len().max(1).to_string().len();
    for (idx, text) in file.lines.iter().enumerate() {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(pad_left(&(idx + 1).to_string(), gutter), theme.dim()),
            Span::raw("  "),
            Span::styled(text.clone(), theme.code()),
        ]));
    }
    if file.more_lines > 0 {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                format!(
                    "… {} more {} not shown",
                    file.more_lines,
                    if file.more_lines == 1 {
                        "line"
                    } else {
                        "lines"
                    }
                ),
                theme.dim(),
            ),
        ]));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_day_names_the_year_only_when_it_is_not_this_one() {
        assert_eq!(commit_day("2026-12-03T10:00:00+01:00", 2026), "Dec 3");
        assert_eq!(commit_day("2025-12-03T10:00:00Z", 2026), "Dec 3, 2025");
        assert!(current_year() >= 2025);
    }
}
