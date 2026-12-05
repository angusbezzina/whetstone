//! Minimalist renderer for the `wh dash` TUI.
//!
//! Layout hierarchy:
//! - 4-row dynamic header: animated 4r×7c square diamond logo beside app name,
//!   context/breadcrumb line, and status + shorthand date (drafts in white).
//! - Home (`Page::Contents`): Project Name + Mission, narrow bordered revolving
//!   Campaigns ticker, and strictly aligned sections with no borders between
//!   them: Issues -> Categories (if >= 2) or Principles (if 0-1) -> Retired.
//! - Sub-pages: Category, Principle, simplified Hard/Soft Rule, Campaigns (`M`),
//!   Changelog (`C`), and Retired.
//! - Capitalized footer shortcuts.

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use crate::projection::diff::EntryChange;
use crate::projection::page::RuleView;
use crate::proof::ProofState;

use super::anim::{render_gate_pass_stages, render_stone_logo, ticker_slice};
use super::book::{
    chapters, find_campaign, find_principle, find_rule, has_multiple_categories, plural,
    principle_tally, sibling_rule, title_case, Chapter, Page, PageTarget,
};
use super::theme::Theme;
use super::{App, Overlay, PickerState, PromptState};

const MAX_SHEET_WIDTH: u16 = 108;

/// Shared horizontal column widths so every section on a screen aligns on
/// crisp vertical rails.
#[derive(Debug, Clone, Copy)]
struct ColumnLayout {
    title_w: usize,
    sub_w: usize,
    meta_w: usize,
}

impl ColumnLayout {
    fn for_width(width: usize) -> Self {
        let meta_w = if width >= 90 {
            24
        } else if width >= 76 {
            22
        } else {
            16
        };
        let fixed = 8 + meta_w; // cursor(2) + glyph(2) + gaps(4) + meta_w
        let avail = width.saturating_sub(fixed);
        let title_w = (avail * 38 / 100).clamp(18, 30).min(avail);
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

    let sheet_width = full.width.min(MAX_SHEET_WIDTH);
    let side_margin = (full.width.saturating_sub(sheet_width)) / 2;
    let sheet = Rect {
        x: full.x + side_margin,
        y: full.y,
        width: sheet_width,
        height: full.height,
    };

    let status_rows = u16::from(app.status.is_some());
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4), // Animated diamond logo + dynamic 3-line header
            Constraint::Min(4),    // Main content
            Constraint::Length(status_rows), // Transient status bar
            Constraint::Length(2), // Hairline + capitalized footer
        ])
        .split(sheet);

    draw_header(frame, rows[0], app);

    if app.in_setup() {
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
            Span::raw(" "),
            Span::styled(prefix, style),
            Span::styled(status.text.clone(), style),
        ]);
        frame.render_widget(Paragraph::new(line), rows[2]);
    }

    draw_footer(frame, rows[3], app);

    match &app.overlay {
        Overlay::None => {}
        Overlay::Search => draw_search_bar(frame, rows[0], app),
        Overlay::Pending { scroll } => draw_pending_overlay(frame, full, app, *scroll),
        Overlay::Health { selected } => draw_health_overlay(frame, full, app, *selected),
        Overlay::Picker(picker) => draw_picker_overlay(frame, full, app, picker),
        Overlay::Prompt(prompt) => draw_prompt_overlay(frame, full, app, prompt),
        Overlay::Help => draw_help_overlay(frame, full, app),
    }
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let logo = render_stone_logo(&app.anim, theme);
    let version = env!("CARGO_PKG_VERSION");

    // Row 0: Whetstone vX.Y.Z (+ read-only indicator when applicable)
    let mut row0 = vec![
        Span::styled("Whetstone", theme.bold()),
        Span::styled(format!(" v{version}"), theme.dim()),
    ];
    if !app.editable() {
        row0.push(Span::styled("  [Read-only]", theme.dim()));
    }

    // Row 1: Dynamic context line (repo/branch/path on Home, breadcrumbs on sub-pages)
    let row1_text = dynamic_header_context(app);
    let row1 = vec![Span::styled(row1_text, theme.dim())];

    // Row 2: Issues (amber) · Drafts (WHITE, never orange) · Updated <Mon D>
    let mut row2: Vec<Span<'static>> = Vec::new();
    let issue_count = app.page.health.items.len();
    let draft_count = app.page.pending.as_ref().map_or(0, |p| p.count);
    let mut needs_sep = false;

    if issue_count > 0 {
        row2.push(Span::styled(
            plural(issue_count, "issue", "issues"),
            theme.warn(),
        ));
        needs_sep = true;
    }
    if draft_count > 0 {
        if needs_sep {
            row2.push(Span::styled(" · ", theme.dim()));
        }
        row2.push(Span::styled(
            plural(draft_count, "draft", "drafts"),
            theme.draft_bold(),
        ));
        needs_sep = true;
    }
    if !needs_sep {
        row2.push(Span::styled("All clean", theme.ok()));
    }

    let date_text = app
        .page
        .header
        .last_change
        .as_ref()
        .map(|c| format!("Updated {}", short_month_day(&c.at)))
        .unwrap_or_else(|| "Not committed yet".into());
    row2.push(Span::styled(" · ", theme.dim()));
    row2.push(Span::styled(date_text, theme.dim()));

    // Row 3: Active filter indicator (when filtering) or clean breathing row
    let row3 = if !app.search.is_empty() {
        vec![Span::styled(
            format!("Filter: /{}", app.search),
            theme.dim(),
        )]
    } else {
        Vec::new()
    };

    let info_rows = [row0, row1, row2, row3];
    let mut lines = Vec::with_capacity(4);
    for (stone_row, info) in logo.into_iter().zip(info_rows) {
        let mut spans = vec![Span::raw(" ")];
        spans.extend(stone_row.spans);
        spans.push(Span::raw("   "));
        spans.extend(info);
        lines.push(Line::from(spans));
    }

    frame.render_widget(Paragraph::new(lines), area);
}

fn dynamic_header_context(app: &App) -> String {
    let chap_title = |id: &str| {
        chapters(&app.page)
            .into_iter()
            .find(|c| c.id == id)
            .map_or_else(|| title_case(id), |c| c.title)
    };
    match &app.current {
        Page::Contents => {
            let repo = &app.page.header.project;
            let branch = app.page.header.branch.as_deref().unwrap_or("HEAD");
            let path = short_path(&app.project_dir);
            format!("{repo} · {branch} · {path}")
        }
        Page::Campaigns => format!("Campaigns · {} active", app.page.campaigns.len()),
        Page::Campaign { id } => format!("Campaigns › {id}"),
        Page::Category { id } => {
            let owner = chapters(&app.page)
                .into_iter()
                .find(|c| c.id == *id)
                .and_then(|c| c.owner);
            match owner {
                Some(o) => format!("{} · {o}", chap_title(id)),
                None => chap_title(id),
            }
        }
        Page::Principle { category_id, id } => {
            let pname = title_case(id);
            if has_multiple_categories(&app.page) {
                format!("{} › {pname}", chap_title(category_id))
            } else {
                pname
            }
        }
        Page::Rule {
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
            crumbs.join(" › ")
        }
        Page::Changelog => format!(
            "Changelog · {}",
            plural(app.page.history.len(), "commit", "commits")
        ),
        Page::Retired => format!(
            "Retired · {}",
            plural(app.page.retired.len(), "entry", "entries")
        ),
    }
}

fn draw_page_body(frame: &mut Frame, area: Rect, app: &App) {
    let body_area = Rect {
        x: area.x.saturating_add(1),
        y: area.y,
        width: area.width.saturating_sub(2),
        height: area.height,
    };
    let width = body_area.width as usize;

    let lines = match &app.current {
        Page::Contents => render_home_page(app, width),
        Page::Campaigns => render_campaigns_list_page(app, width),
        Page::Campaign { id } => render_campaign_page(app, id, width),
        Page::Category { id } => render_category_page(app, id, width),
        Page::Principle { id, .. } => render_principle_page(app, id, width),
        Page::Rule { id, .. } => render_rule_page(app, id, width),
        Page::Changelog => render_changelog_page(app, width),
        Page::Retired => render_retired_page(app, width),
    };

    let widget = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((app.scroll, 0));
    frame.render_widget(widget, body_area);
}

fn render_home_page(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let cols = ColumnLayout::for_width(width);
    let mut lines = vec![Line::from("")];

    // 1. Project Name + Mission directly at top
    let purpose = app.page.purpose.as_ref().or(app.page.mission.as_ref());
    let mut title_spans = vec![
        Span::raw("  "),
        Span::styled(app.page.header.project.clone(), theme.bold()),
    ];
    if purpose.is_some_and(|p| p.lifecycle != "accepted") {
        title_spans.push(Span::styled("  (draft)", theme.draft()));
    }
    lines.push(Line::from(title_spans));
    if let Some(p) = purpose {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(p.statement.clone(), theme.dim()),
        ]));
        if let Some(why) = &p.rationale {
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(why.clone(), theme.dim()),
            ]));
        }
    } else {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                "No mission set yet. Press E or N to draft one.",
                theme.dim(),
            ),
        ]));
    }

    // 2. Narrow bordered revolving Campaigns ticker (omitted when 0 campaigns)
    if !app.page.campaigns.is_empty() {
        lines.push(Line::from(""));
        lines.push(plotted_divider(app, width));
        let label = "  CAMPAIGNS ▸  ";
        let track_width = width.saturating_sub(label.chars().count());
        let ticker_text = build_campaigns_ticker(&app.page.campaigns);
        let slice = ticker_slice(&ticker_text, &app.anim, track_width);
        lines.push(Line::from(vec![
            Span::styled(label, theme.accent_bold()),
            Span::styled(slice, theme.fg()),
        ]));
        lines.push(plotted_divider(app, width));
    }

    // 3. Aligned sections directly underneath (NO borders between sections, NO Changelog):
    //    Issues -> Categories (if >= 2) or Principles (if 0-1) -> Retired
    let targets = app.targets();
    let chaps = chapters(&app.page);
    let mut current_section: Option<&'static str> = None;

    for (idx, target) in targets.iter().enumerate() {
        let selected = idx == app.cursor;
        let sec = section_name_for_home(target, has_multiple_categories(&app.page));
        if current_section != Some(sec) {
            lines.push(Line::from(""));
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(sec, theme.bold()),
            ]));
            current_section = Some(sec);
        }

        match target {
            PageTarget::HealthItem(h_idx) => {
                if let Some(item) = app.page.health.items.get(*h_idx) {
                    let title = health_title(item);
                    let meta = health_tag(item);
                    lines.push(aligned_row(
                        selected,
                        "*",
                        theme.warn(),
                        &title,
                        &item.text,
                        meta,
                        theme.warn(),
                        cols,
                        theme,
                    ));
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
                lines.push(aligned_row(
                    selected,
                    "◦",
                    theme.draft_bold(),
                    &format!("Draft: {change_id}"),
                    &format!("Uncommitted {action} in whetstone/rulebook.json"),
                    "draft",
                    theme.draft(),
                    cols,
                    theme,
                ));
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
                    let (glyph, g_style) = if has_gap {
                        ("*", theme.warn())
                    } else {
                        ("●", theme.ok())
                    };
                    let sub = category_summary(chap);
                    let meta = if !chap.principle_ids.is_empty() {
                        format!(
                            "{} · {}",
                            plural(chap.principle_ids.len(), "principle", "principles"),
                            plural(rule_count, "rule", "rules")
                        )
                    } else {
                        plural(rule_count, "rule", "rules")
                    };
                    lines.push(aligned_row(
                        selected,
                        glyph,
                        g_style,
                        &chap.title,
                        &sub,
                        &meta,
                        theme.dim(),
                        cols,
                        theme,
                    ));
                }
            }
            PageTarget::Principle { id, .. } => {
                if let Some(p) = find_principle(&app.page, id) {
                    let tally = principle_tally(&app.page, p);
                    let (glyph, g_style, meta_style) = if tally.failing > 0 {
                        ("✗", theme.fail(), theme.fail())
                    } else if p.served_by.is_empty() {
                        ("*", theme.warn(), theme.warn())
                    } else {
                        ("●", theme.ok(), theme.dim())
                    };
                    lines.push(aligned_row(
                        selected,
                        glyph,
                        g_style,
                        &title_case(&p.id),
                        &p.statement,
                        &tally.summary(),
                        meta_style,
                        cols,
                        theme,
                    ));
                }
            }
            PageTarget::Rule { id, .. } => {
                if let Some(r) = find_rule(&app.page, id) {
                    lines.push(render_rule_list_row(selected, r, cols, theme));
                }
            }
            PageTarget::Retired(ret_id) => {
                if let Some(entry) = app.page.retired.iter().find(|r| r.id == *ret_id) {
                    let date = entry
                        .retired_in
                        .as_ref()
                        .map(|w| short_month_day(&w.at))
                        .unwrap_or_else(|| "retired".into());
                    lines.push(aligned_row_struck(
                        selected,
                        &entry.id,
                        &entry.reason,
                        &date,
                        cols,
                        theme,
                    ));
                }
            }
            PageTarget::Campaign(_) => {}
        }
    }

    if targets.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                "No principles or rules yet. Press N to draft your first entry.",
                theme.dim(),
            ),
        ]));
    }

    lines
}

fn section_name_for_home(target: &PageTarget, multi_cat: bool) -> &'static str {
    match target {
        PageTarget::HealthItem(_) | PageTarget::PendingDraft(_) => "Issues",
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
    }
}

fn render_campaigns_list_page(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let cols = ColumnLayout::for_width(width);
    let mut lines = vec![
        plotted_divider(app, width),
        Line::from(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled("Active Campaigns", theme.bold()),
        ]),
    ];

    let targets = app.targets();
    if targets.is_empty() {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                "No campaigns defined yet. Press N to draft one.",
                theme.dim(),
            ),
        ]));
        return lines;
    }

    for (idx, target) in targets.iter().enumerate() {
        let PageTarget::Campaign(cid) = target else {
            continue;
        };
        let Some(camp) = find_campaign(&app.page, cid) else {
            continue;
        };
        let selected = idx == app.cursor;
        let meta = campaign_measure_label(camp);
        let (glyph, g_style, meta_style) = if camp.idle {
            ("*", theme.warn(), theme.warn())
        } else {
            ("▸", theme.accent_bold(), theme.dim())
        };
        lines.push(aligned_row(
            selected,
            glyph,
            g_style,
            &camp.statement,
            &camp.why,
            &meta,
            meta_style,
            cols,
            theme,
        ));
    }

    lines
}

fn render_campaign_page(app: &App, id: &str, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let cols = ColumnLayout::for_width(width);
    let Some(camp) = find_campaign(&app.page, id) else {
        return vec![Line::from(Span::styled(
            "  Campaign not found.",
            theme.dim(),
        ))];
    };

    let mut head = vec![
        Span::raw("  "),
        Span::styled(camp.statement.clone(), theme.bold()),
    ];
    if camp.lifecycle != "accepted" {
        head.push(Span::styled("  (draft)", theme.draft()));
    }

    let mut lines = vec![
        plotted_divider(app, width),
        Line::from(""),
        Line::from(head),
        Line::from(vec![
            Span::raw("  "),
            Span::styled(camp.why.clone(), theme.dim()),
        ]),
    ];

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
            let status = match m.met {
                Some(true) => "✓ Met",
                Some(false) => "In progress",
                None => "Tracked",
            };
            lines.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(format!("{}  ", m.rule), theme.code()),
                Span::styled(format!("{progress}  "), theme.bold()),
                Span::styled(status, theme.dim()),
            ]));
        }
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled("Serving This Campaign", theme.bold()),
    ]));

    let targets = app.targets();
    if targets.is_empty() {
        lines.push(Line::from(vec![
            Span::raw("    "),
            Span::styled("Nothing serves this campaign yet.", theme.warn()),
        ]));
    } else {
        for (idx, target) in targets.iter().enumerate() {
            let selected = idx == app.cursor;
            match target {
                PageTarget::Principle { id, .. } => {
                    if let Some(p) = find_principle(&app.page, id) {
                        let tally = principle_tally(&app.page, p);
                        lines.push(aligned_row(
                            selected,
                            "●",
                            theme.ok(),
                            &title_case(&p.id),
                            &p.statement,
                            &tally.summary(),
                            theme.dim(),
                            cols,
                            theme,
                        ));
                    }
                }
                PageTarget::Rule { id, .. } => {
                    if let Some(r) = find_rule(&app.page, id) {
                        lines.push(render_rule_list_row(selected, r, cols, theme));
                    }
                }
                _ => {}
            }
        }
    }

    lines
}

fn render_category_page(app: &App, id: &str, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let cols = ColumnLayout::for_width(width);
    let Some(chap): Option<Chapter> = chapters(&app.page).into_iter().find(|c| c.id == id) else {
        return vec![Line::from(Span::styled(
            "  Category not found.",
            theme.dim(),
        ))];
    };

    let mut head = vec![
        Span::raw("  "),
        Span::styled(chap.title.clone(), theme.bold()),
    ];
    if let Some(owner) = &chap.owner {
        head.push(Span::styled(format!(" · {owner}"), theme.dim()));
    }

    let mut lines = vec![
        plotted_divider(app, width),
        Line::from(""),
        Line::from(head),
    ];
    if let Some(stmt) = &chap.statement {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(stmt.clone(), theme.dim()),
        ]));
    }

    let heading = if !chap.principle_ids.is_empty() {
        "Principles"
    } else {
        "Rules"
    };
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(heading, theme.bold()),
    ]));

    let targets = app.targets();
    if targets.is_empty() {
        lines.push(Line::from(vec![
            Span::raw("    "),
            Span::styled(
                "No entries in this category yet. Press N to draft one.",
                theme.dim(),
            ),
        ]));
        return lines;
    }

    for (idx, target) in targets.iter().enumerate() {
        let selected = idx == app.cursor;
        match target {
            PageTarget::Principle { id, .. } => {
                if let Some(p) = find_principle(&app.page, id) {
                    let tally = principle_tally(&app.page, p);
                    let (glyph, g_style, meta_style) = if tally.failing > 0 {
                        ("✗", theme.fail(), theme.fail())
                    } else if p.served_by.is_empty() {
                        ("*", theme.warn(), theme.warn())
                    } else {
                        ("●", theme.ok(), theme.dim())
                    };
                    lines.push(aligned_row(
                        selected,
                        glyph,
                        g_style,
                        &title_case(&p.id),
                        &p.statement,
                        &tally.summary(),
                        meta_style,
                        cols,
                        theme,
                    ));
                }
            }
            PageTarget::Rule { id, .. } => {
                if let Some(r) = find_rule(&app.page, id) {
                    lines.push(render_rule_list_row(selected, r, cols, theme));
                }
            }
            _ => {}
        }
    }

    lines
}

fn render_principle_page(app: &App, id: &str, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let cols = ColumnLayout::for_width(width);
    let Some(p) = find_principle(&app.page, id) else {
        return vec![Line::from(Span::styled(
            "  Principle not found.",
            theme.dim(),
        ))];
    };

    let mut head = vec![
        Span::raw("  "),
        Span::styled(p.statement.clone(), theme.bold()),
    ];
    if p.lifecycle != "accepted" {
        head.push(Span::styled("  (draft)", theme.draft()));
    }

    let mut lines = vec![
        plotted_divider(app, width),
        Line::from(""),
        Line::from(head),
    ];
    if let Some(why) = &p.rationale {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(why.clone(), theme.dim()),
        ]));
    }
    if !p.yields_to.is_empty() {
        lines.push(Line::from(""));
        for y in &p.yields_to {
            lines.push(Line::from(vec![
                Span::styled("  │ ", theme.hairline()),
                Span::styled("Yields to ", theme.bold()),
                Span::styled(format!("{} — ", y.principle), theme.fg()),
                Span::styled(y.reason.clone(), theme.dim()),
            ]));
        }
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled("Rules", theme.bold()),
    ]));

    let targets = app.targets();
    if targets.is_empty() {
        lines.push(Line::from(vec![
            Span::raw("    "),
            Span::styled(
                format!("No rule serves this principle yet. {}", p.hint),
                theme.warn(),
            ),
        ]));
        if app.editable() {
            lines.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(
                    "Press N to draft a hard check or a 3-criterion soft rubric.",
                    theme.dim(),
                ),
            ]));
        }
    } else {
        for (idx, target) in targets.iter().enumerate() {
            let PageTarget::Rule { id: rid, .. } = target else {
                continue;
            };
            if let Some(r) = find_rule(&app.page, rid) {
                lines.push(render_rule_list_row(idx == app.cursor, r, cols, theme));
            }
        }
    }

    if app.show_details {
        lines.push(Line::from(""));
        lines.push(plotted_divider(app, width));
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("▾ Details (D)", theme.dim()),
        ]));
        lines.push(Line::from(vec![
            Span::raw("    "),
            Span::styled(format!("ID: {} · Source: {}", p.id, p.source), theme.dim()),
        ]));
        for cmd in p.commands.values() {
            lines.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(cmd.clone(), theme.code()),
            ]));
        }
    }

    lines
}

fn render_rule_page(app: &App, id: &str, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let Some(r) = find_rule(&app.page, id) else {
        return vec![Line::from(Span::styled("  Rule not found.", theme.dim()))];
    };

    let mut head = vec![
        Span::raw("  "),
        Span::styled(r.statement.clone(), theme.bold()),
    ];
    if r.lifecycle != "accepted" {
        head.push(Span::styled("  (draft)", theme.draft()));
    }

    // Plain-English 3-part summary strip: Enforcement · How it checks · Status
    let (enforce_text, enforce_style) = rule_enforce_summary(r, theme);
    let check_text = rule_check_summary(r);
    let (proof_glyph, proof_label, proof_style) = proof_parts(r, theme);

    let mut lines = vec![
        plotted_divider(app, width),
        Line::from(""),
        Line::from(head),
        Line::from(vec![
            Span::raw("  "),
            Span::styled(r.rationale.clone(), theme.dim()),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled(enforce_text, enforce_style),
            Span::styled("  ·  ", theme.dim()),
            Span::styled(check_text, theme.fg()),
            Span::styled("  ·  ", theme.dim()),
            Span::styled(format!("{proof_glyph} {proof_label}"), proof_style),
        ]),
        Line::from(""),
        plotted_divider(app, width),
        Line::from(""),
    ];

    if let Some(rubric) = &r.rubric {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("Checklist", theme.bold()),
            Span::styled(format!("  ·  Judges: {}", rubric.scope), theme.dim()),
        ]));
        lines.push(Line::from(""));

        for (index, criterion) in rubric.criteria.iter().enumerate() {
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(format!("{}. ", index + 1), theme.accent_bold()),
                Span::styled(criterion.question.clone(), theme.bold()),
            ]));
            for example in &criterion.examples {
                let snippet = example.input.lines().next().unwrap_or_default().trim();
                let (tag, tag_style) = if example.expected == "flag" {
                    ("✗ Flag", theme.fail())
                } else {
                    ("✓ Pass", theme.proven())
                };
                lines.push(Line::from(vec![
                    Span::raw("     "),
                    Span::styled(format!("{tag}  "), tag_style),
                    Span::styled(snippet.to_string(), theme.code()),
                    Span::styled(format!("  — {}", example.reason), theme.dim()),
                ]));
            }
            if let Some(unsure) = &criterion.unsure {
                lines.push(Line::from(vec![
                    Span::raw("     "),
                    Span::styled(format!("Unsure: {unsure}"), theme.dim()),
                ]));
            }
            lines.push(Line::from(""));
        }
    } else {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("How It Checks", theme.bold()),
        ]));
        lines.push(Line::from(vec![
            Span::styled("  │ ", theme.accent()),
            Span::styled(r.check.command.clone(), theme.code()),
        ]));
        lines.push(Line::from(""));

        let stage_pairs: Vec<(bool, &str)> = r.stages.iter().map(|s| (s.runs, s.label)).collect();
        let (stage_line, sweep_line) = render_gate_pass_stages(&stage_pairs, &app.anim, theme);
        let mut indented_stage = vec![Span::raw("  ")];
        indented_stage.extend(stage_line.spans);
        let mut indented_sweep = vec![Span::raw("  ")];
        indented_sweep.extend(sweep_line.spans);
        lines.push(Line::from(indented_stage));
        lines.push(Line::from(indented_sweep));
        lines.push(Line::from(""));

        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("Examples", theme.bold()),
            Span::styled(
                format!(
                    "  ·  {}",
                    r.proof
                        .as_ref()
                        .map(|p| p.summary.as_str())
                        .unwrap_or("Press F to run tests")
                ),
                theme.dim(),
            ),
        ]));

        if let Some(proof) = &r.proof {
            for (idx, ex) in proof.examples.iter().enumerate() {
                let is_flag = ex.expected == crate::domain::ExampleVerdict::Flag;
                let (tag, tag_style) = if is_flag {
                    ("✗ Flag", theme.fail())
                } else {
                    ("✓ Pass", theme.proven())
                };
                let (mark, mark_style) = if ex.holds {
                    ("✓ Held", theme.proven())
                } else {
                    ("✗ Failed", theme.fail())
                };
                let snippet = r
                    .examples
                    .get(idx)
                    .and_then(|v| v.get("input"))
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.lines().next())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .or(ex.fixture.as_deref())
                    .or(ex.path.as_deref())
                    .unwrap_or(&ex.reason);
                let max_snip = width.saturating_sub(24).max(20);
                lines.push(Line::from(vec![
                    Span::raw("  "),
                    Span::styled(format!("{tag:<7} "), tag_style),
                    Span::styled(
                        pad_right(&truncate(snippet, max_snip), max_snip),
                        theme.code(),
                    ),
                    Span::raw("  "),
                    Span::styled(mark, mark_style),
                ]));
                if !ex.holds && !ex.detail.is_empty() {
                    lines.push(Line::from(vec![
                        Span::raw("          "),
                        Span::styled(ex.detail.clone(), theme.fail()),
                    ]));
                }
            }
        }
        lines.push(Line::from(""));
    }

    // Folded Details (D)
    let scope_summary = if r.paths.is_empty() {
        "Whole repo".to_string()
    } else {
        r.paths.join(", ")
    };
    if !app.show_details {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("▸ Details (D)   ", theme.dim()),
            Span::styled(
                format!(
                    "{scope_summary} · {} · P{} · {}",
                    r.sweep.class,
                    r.sweep.priority,
                    plural(r.history.len(), "commit", "commits")
                ),
                theme.hairline(),
            ),
        ]));
    } else {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("▾ Details (D)", theme.dim()),
        ]));
        lines.push(Line::from(vec![
            Span::raw("    "),
            Span::styled(format!("Applies to: {scope_summary}"), theme.dim()),
        ]));
        if !r.exclude.is_empty() {
            lines.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(format!("Except: {}", r.exclude.join(", ")), theme.dim()),
            ]));
        }
        lines.push(Line::from(vec![
            Span::raw("    "),
            Span::styled(
                format!(
                    "Sweep: {} (P{}) · Mode: {}",
                    r.sweep.label, r.sweep.priority, r.mode
                ),
                theme.dim(),
            ),
        ]));
        if let Some(serves) = &r.serves {
            lines.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(format!("Serves: {}", serves.id), theme.dim()),
            ]));
        }
        lines.push(Line::from(vec![
            Span::raw("    "),
            Span::styled(
                format!("Digest: {}", &r.digest[..r.digest.len().min(16)]),
                theme.dim(),
            ),
        ]));
        for cmd in r.commands.values() {
            lines.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(cmd.clone(), theme.code()),
            ]));
        }
    }

    lines
}

fn render_changelog_page(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let mut lines = vec![
        plotted_divider(app, width),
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
            Span::styled(entry.subject.clone(), theme.bold()),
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
            lines.push(Line::from(vec![
                Span::styled("  │ ", theme.hairline()),
                Span::styled(note.to_string(), theme.fg()),
            ]));
        }
        lines.push(Line::from(vec![
            Span::styled("  │ ", theme.hairline()),
            Span::styled(entry.summary.clone(), theme.dim()),
        ]));
        append_diff_lines(&mut lines, &entry.changes, theme);
    }

    lines
}

fn render_retired_page(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let mut lines = vec![
        plotted_divider(app, width),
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
        lines.push(Line::from(vec![
            Span::raw("    "),
            Span::styled(entry.reason.clone(), theme.dim()),
        ]));
        lines.push(Line::from(""));
    }

    lines
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let width = area.width as usize;
    let top_rule = Line::from(Span::styled("─".repeat(width), theme.hairline()));

    let mut hints: Vec<(&str, &str)> = if app.in_setup() {
        vec![
            ("↑↓", "Select"),
            ("Enter", "Act"),
            ("A", "Accept"),
            ("Esc", "Home"),
            ("Q", "Quit"),
        ]
    } else if matches!(app.current, Page::Contents) {
        let mut h = vec![("↑↓", "Select"), ("Enter", "Open")];
        if !app.page.campaigns.is_empty() {
            h.push(("M", "Campaigns"));
        }
        h.push(("C", "Changelog"));
        if app.page.pending.is_some() {
            h.push(("P", "Pending"));
        }
        if app.editable() {
            h.push(("E", "Edit"));
            h.push(("N", "New"));
        }
        h.push(("?", "Help"));
        h.push(("Q", "Quit"));
        h
    } else if matches!(app.current, Page::Rule { .. }) {
        let mut h = vec![("←", "Back")];
        if sibling_rule(&app.page, &app.current, -1).is_some()
            || sibling_rule(&app.page, &app.current, 1).is_some()
        {
            h.push(("[ ]", "Prev/Next"));
        }
        h.push((
            "D",
            if app.show_details {
                "Hide Details"
            } else {
                "Details"
            },
        ));
        h.push(("F", "Test"));
        if app.editable() {
            h.push(("S", "Strength"));
            h.push(("E", "Edit"));
        }
        h.push(("?", "Help"));
        h
    } else if matches!(
        app.current,
        Page::Changelog | Page::Retired | Page::Campaigns
    ) {
        let mut h = vec![("←", "Back")];
        if matches!(app.current, Page::Campaigns) {
            h.push(("Enter", "Open"));
        }
        h.push(("H", "Home"));
        h.push(("?", "Help"));
        h.push(("Q", "Quit"));
        h
    } else {
        let mut h = vec![("←", "Back"), ("↑↓", "Select"), ("Enter", "Open")];
        h.push(("C", "Changelog"));
        if app.editable() {
            h.push(("E", "Edit"));
            h.push(("N", "New"));
        }
        h.push(("?", "Help"));
        h
    };

    // Trim trailing secondary hints gracefully if terminal is narrow
    while hints.len() > 4 {
        let total: usize = 1
            + hints
                .iter()
                .map(|(k, v)| k.chars().count() + 1 + v.chars().count())
                .sum::<usize>()
            + hints.len().saturating_sub(1) * 3;
        if total <= width {
            break;
        }
        hints.pop();
    }

    let mut spans = vec![Span::raw(" ")];
    for (idx, (k, v)) in hints.into_iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw("   "));
        }
        spans.push(Span::styled(k, theme.key()));
        spans.push(Span::styled(format!(" {v}"), theme.dim()));
    }

    frame.render_widget(Paragraph::new(vec![top_rule, Line::from(spans)]), area);
}

#[allow(clippy::too_many_arguments)]
fn aligned_row(
    selected: bool,
    glyph: &str,
    glyph_style: Style,
    title: &str,
    sub: &str,
    meta: &str,
    meta_style: Style,
    cols: ColumnLayout,
    theme: &Theme,
) -> Line<'static> {
    let cursor = if selected {
        Span::styled("› ", theme.selected_cursor())
    } else {
        Span::raw("  ")
    };
    let title_style = if selected {
        theme.selected()
    } else {
        theme.fg()
    };
    let title_cell = pad_right(&truncate(title, cols.title_w), cols.title_w);
    let sub_cell = pad_right(&truncate(sub, cols.sub_w), cols.sub_w);
    let meta_cell = pad_left(&truncate(meta, cols.meta_w), cols.meta_w);

    Line::from(vec![
        cursor,
        Span::styled(format!("{glyph} "), glyph_style),
        Span::styled(title_cell, title_style),
        Span::raw("  "),
        Span::styled(sub_cell, theme.dim()),
        Span::raw("  "),
        Span::styled(meta_cell, meta_style),
    ])
}

fn aligned_row_struck(
    selected: bool,
    title: &str,
    sub: &str,
    meta: &str,
    cols: ColumnLayout,
    theme: &Theme,
) -> Line<'static> {
    let cursor = if selected {
        Span::styled("› ", theme.selected_cursor())
    } else {
        Span::raw("  ")
    };
    let title_cell = pad_right(&truncate(title, cols.title_w), cols.title_w);
    let sub_cell = pad_right(&truncate(sub, cols.sub_w), cols.sub_w);
    let meta_cell = pad_left(&truncate(meta, cols.meta_w), cols.meta_w);

    Line::from(vec![
        cursor,
        Span::styled("· ", theme.dim()),
        Span::styled(
            title_cell,
            if selected {
                theme.selected()
            } else {
                theme.struck()
            },
        ),
        Span::raw("  "),
        Span::styled(sub_cell, theme.dim()),
        Span::raw("  "),
        Span::styled(meta_cell, theme.dim()),
    ])
}

fn render_rule_list_row(
    selected: bool,
    r: &RuleView,
    cols: ColumnLayout,
    theme: &Theme,
) -> Line<'static> {
    let (glyph, g_style) = if r.validation == "soft" {
        ("◆", theme.accent_bold())
    } else if r.proof.as_ref().map(|p| p.state) == Some(ProofState::Failing) {
        ("✗", theme.fail())
    } else {
        ("●", theme.ok())
    };
    let (enforce, _) = rule_enforce_summary(r, theme);
    let check = rule_check_summary(r);
    let sub = format!("{enforce} · {check}");
    let (_, status, status_style) = proof_parts(r, theme);

    aligned_row(
        selected,
        glyph,
        g_style,
        &r.statement,
        &sub,
        status,
        status_style,
        cols,
        theme,
    )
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

fn rule_check_summary(r: &RuleView) -> String {
    if r.validation == "soft" {
        let count = r.rubric.as_ref().map_or(0, |rb| rb.criteria.len());
        format!("Host Rubric ({})", plural(count, "criterion", "criteria"))
    } else {
        format!("Automatic ({})", r.check.kind)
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

fn category_summary(chap: &Chapter) -> String {
    match (&chap.owner, &chap.statement) {
        (Some(owner), Some(stmt)) => format!("{owner} · {stmt}"),
        (Some(owner), None) => owner.clone(),
        (None, Some(stmt)) => stmt.clone(),
        (None, None) => String::new(),
    }
}

fn health_title(item: &crate::projection::page::HealthItem) -> String {
    if let Some(rec) = item.records.first() {
        match item.kind {
            "coverage" | "principles" => format!("Unserved: {}", title_case(rec)),
            _ => title_case(rec),
        }
    } else {
        match item.kind {
            "gates" => "Git hooks not wired".into(),
            "ci" => "CI workflow missing".into(),
            "rulebook" => "Rulebook issue".into(),
            _ => title_case(item.kind),
        }
    }
}

fn health_tag(item: &crate::projection::page::HealthItem) -> &'static str {
    match item.kind {
        "coverage" | "principles" => "unserved",
        "gates" => "hooks",
        "ci" => "ci",
        _ => "to fix",
    }
}

fn plotted_divider(app: &App, width: usize) -> Line<'static> {
    let plotted = app.anim.plotted_rule_width(width);
    Line::from(Span::styled("─".repeat(plotted), app.theme.hairline()))
}

fn append_diff_lines(lines: &mut Vec<Line<'static>>, changes: &[EntryChange], theme: &Theme) {
    for change in changes {
        lines.push(Line::from(vec![
            Span::styled("  │ ", theme.hairline()),
            Span::styled(format!("{} ", change.action.to_uppercase()), theme.bold()),
            Span::styled(change.id.clone(), theme.fg()),
        ]));
        for field in &change.fields {
            if let Some(before) = &field.before {
                lines.push(Line::from(vec![
                    Span::styled(format!("  │   - {}: ", field.field), theme.dim()),
                    Span::styled(before.clone(), theme.struck()),
                ]));
            }
            if let Some(after) = &field.after {
                lines.push(Line::from(vec![
                    Span::styled(format!("  │   + {}: ", field.field), theme.fg()),
                    Span::styled(after.clone(), theme.fg()),
                ]));
            }
        }
        if let Some(reason) = &change.reason {
            lines.push(Line::from(Span::styled(
                format!("  │     Reason: {reason}"),
                theme.dim(),
            )));
        }
    }
    lines.push(Line::from(""));
}

fn draw_setup(frame: &mut Frame, area: Rect, app: &App) {
    let Some(setup) = &app.page.setup else {
        return;
    };
    let theme = &app.theme;
    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled("Setup — Start Your Rulebook", theme.bold())),
        Line::from(Span::styled(
            "Draft your purpose, adopt starter checks, wire Git hooks & CI, then commit once.",
            theme.dim(),
        )),
        Line::from(""),
    ];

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
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "2. Detected Starter Rules",
        theme.dim(),
    )));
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

    let padded = Rect {
        x: area.x.saturating_add(2),
        y: area.y,
        width: area.width.saturating_sub(4),
        height: area.height,
    };
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), padded);
}

fn draw_search_bar(frame: &mut Frame, header_area: Rect, app: &App) {
    let bar = Rect {
        x: header_area.x,
        y: header_area.y.saturating_add(3),
        width: header_area.width,
        height: 1,
    };
    frame.render_widget(Clear, bar);
    let line = Line::from(vec![
        Span::styled(" / ", app.theme.accent_bold()),
        Span::styled(app.search.clone(), app.theme.bold()),
        Span::styled("▌  (Enter Apply · Esc Clear)", app.theme.dim()),
    ]);
    frame.render_widget(Paragraph::new(line), bar);
}

fn draw_pending_overlay(frame: &mut Frame, area: Rect, app: &App, scroll: u16) {
    let rect = centered_rect(area, 82, 80);
    frame.render_widget(Clear, rect);
    let theme = &app.theme;
    let block = Block::default()
        .title(Span::styled(" Pending Drafts ", theme.draft_bold()))
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(theme.hairline());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let Some(pending) = &app.page.pending else {
        return;
    };
    let mut lines = vec![
        Line::from(Span::styled(pending.summary.clone(), theme.bold())),
        Line::from(""),
    ];
    append_diff_lines(&mut lines, &pending.changes, theme);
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
    lines.push(Line::from(Span::styled(
        format!("  {}", pending.message.subject),
        theme.code(),
    )));
    for body_line in pending.message.body.lines() {
        lines.push(Line::from(Span::styled(
            format!("  {body_line}"),
            theme.dim(),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        if app.editable() {
            "A Accept (Commit) · W Withdraw · ↑↓ Scroll · Esc Close"
        } else {
            "Read-only · ↑↓ Scroll · Esc Close"
        },
        theme.dim(),
    )));
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0)),
        inner,
    );
}

fn draw_health_overlay(frame: &mut Frame, area: Rect, app: &App, selected: usize) {
    let rect = centered_rect(area, 82, 70);
    frame.render_widget(Clear, rect);
    let theme = &app.theme;
    let block = Block::default()
        .title(Span::styled(" Issues To Fix ", theme.warn()))
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(theme.hairline());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let mut lines = Vec::new();
    if app.page.health.items.is_empty() {
        lines.push(Line::from(Span::styled(
            app.page
                .health
                .healthy
                .clone()
                .unwrap_or_else(|| "Nothing to fix.".into()),
            theme.fg(),
        )));
    } else {
        for (index, item) in app.page.health.items.iter().enumerate() {
            let cursor = if index == selected {
                Span::styled("› ", theme.selected_cursor())
            } else {
                Span::raw("  ")
            };
            lines.push(Line::from(vec![
                cursor,
                Span::styled("* ", theme.warn()),
                Span::styled(
                    item.text.clone(),
                    if index == selected {
                        theme.selected()
                    } else {
                        theme.fg()
                    },
                ),
            ]));
            if let Some(fix) = &item.fix {
                lines.push(Line::from(Span::styled(format!("    {fix}"), theme.code())));
            }
            lines.push(Line::from(""));
        }
    }
    lines.push(Line::from(Span::styled(
        "↑↓ Select · Enter Open Record · Esc Close",
        theme.dim(),
    )));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn draw_picker_overlay(frame: &mut Frame, area: Rect, app: &App, picker: &PickerState) {
    let rect = centered_rect(area, 76, 55);
    frame.render_widget(Clear, rect);
    let theme = &app.theme;
    let block = Block::default()
        .title(Span::styled(format!(" {} ", picker.title), theme.bold()))
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(theme.hairline());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let mut lines = Vec::new();
    for (index, option) in picker.options.iter().enumerate() {
        let selected = index == picker.selected;
        lines.push(Line::from(vec![
            if selected {
                Span::styled("› ", theme.selected_cursor())
            } else {
                Span::raw("  ")
            },
            Span::styled(
                option.label.clone(),
                if selected {
                    theme.selected()
                } else {
                    theme.fg()
                },
            ),
            Span::styled(format!("  {}", option.hint), theme.dim()),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "↑↓ Choose · Enter Confirm · Esc Cancel",
        theme.dim(),
    )));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn draw_prompt_overlay(frame: &mut Frame, area: Rect, app: &App, prompt: &PromptState) {
    let rect = centered_rect(area, 72, 26);
    frame.render_widget(Clear, rect);
    let theme = &app.theme;
    let block = Block::default()
        .title(Span::styled(format!(" {} ", prompt.title), theme.bold()))
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(theme.hairline());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let lines = vec![
        Line::from(Span::styled(prompt.hint.clone(), theme.dim())),
        Line::from(""),
        Line::from(vec![
            Span::styled("› ", theme.accent_bold()),
            Span::styled(prompt.input.clone(), theme.bold()),
            Span::styled("▌", theme.accent()),
        ]),
        Line::from(""),
        Line::from(Span::styled("Enter Submit · Esc Cancel", theme.dim())),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn draw_help_overlay(frame: &mut Frame, area: Rect, app: &App) {
    let rect = centered_rect(area, 76, 74);
    frame.render_widget(Clear, rect);
    let theme = &app.theme;
    let block = Block::default()
        .title(Span::styled(" Keymap ", theme.bold()))
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(theme.hairline());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let rows = [
        ("↑↓ / J K", "Move selection or scroll"),
        ("Enter / → / 1–9", "Open selected item"),
        ("← / Backspace", "Go back one level"),
        ("H", "Jump straight to Home"),
        ("M  ·  C", "Open Campaigns · Open Changelog"),
        ("[  ·  ]", "Previous / Next sibling rule"),
        ("D", "Toggle Details (paths, sweep, CLI commands)"),
        (
            "/  ·  P  ·  !",
            "Filter list · Pending drafts · Issues overlay",
        ),
        ("F", "Run wh check --fixtures live"),
        (
            "S  ·  V",
            "Change rule strength (must/tolerate/should) · link principle",
        ),
        (
            "E  ·  N  ·  R",
            "Edit in $EDITOR · New entry/rubric · Retire",
        ),
        (
            "Shift+R · Esc · Q",
            "Reload from disk · Back/Dismiss · Quit",
        ),
    ];
    let mut lines = rows
        .iter()
        .map(|(keys, desc)| {
            Line::from(vec![
                Span::styled(format!("  {keys:<18}"), theme.key()),
                Span::styled((*desc).to_string(), theme.fg()),
            ])
        })
        .collect::<Vec<_>>();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Press Esc or ? to close.",
        theme.dim(),
    )));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn centered_rect(area: Rect, percent_x: u16, percent_y: u16) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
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

fn short_path(path: &std::path::Path) -> String {
    let full = path.display().to_string();
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            if let Some(rest) = full.strip_prefix(&home) {
                return format!("~{rest}");
            }
        }
    }
    full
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
