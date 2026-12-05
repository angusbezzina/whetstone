//! Pure Notebook-style renderer for the `wh dash` TUI.
//!
//! Centered single-page field book (max 94 cols, clean down to 80×24):
//! - Page 1: Animated isometric Whetstone logo + Purpose/Mission + Campaigns +
//!   dotted-leader Table of Contents (Categories + Changelog).
//! - Category page: Principles listed cleanly with tallies.
//! - Principle page: Principle + Why + Yields-to at top, Rules underneath.
//! - Rule page: Hard check + animated gate-pass stage sweep + examples, OR
//!   Soft rubric checklist with numbered yes/no criteria & pass/flag.
//! - Changelog page: Dated commit log with diffs + retired entries.

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use crate::projection::diff::EntryChange;
use crate::projection::page::RuleView;
use crate::proof::ProofState;

use super::anim::{render_gate_pass_stages, render_stone_logo};
use super::book::{
    changelog_page_num, chapters, find_campaign, find_principle, find_rule, page_number,
    parent_page, principle_tally, sibling_rule, Chapter, Page, PageTarget,
};
use super::{App, Overlay, PickerState, PromptState};

const MAX_NOTEBOOK_WIDTH: u16 = 94;

pub fn draw(frame: &mut Frame, app: &App) {
    let full = frame.area();
    if full.width < 24 || full.height < 10 {
        return;
    }

    // Center the notebook sheet gracefully on wide terminals while filling
    // cleanly on standard 80-column panes.
    let sheet_width = full.width.min(MAX_NOTEBOOK_WIDTH);
    let side_margin = (full.width.saturating_sub(sheet_width)) / 2;
    let sheet = Rect {
        x: full.x + side_margin,
        y: full.y,
        width: sheet_width,
        height: full.height,
    };

    // Subtle notebook spine on the left edge when room allows.
    let (spine_col, inner_sheet) = if sheet.width >= 60 {
        (
            Some(Rect {
                x: sheet.x,
                y: sheet.y,
                width: 2,
                height: sheet.height,
            }),
            Rect {
                x: sheet.x + 2,
                y: sheet.y,
                width: sheet.width - 2,
                height: sheet.height,
            },
        )
    } else {
        (None, sheet)
    };

    if let Some(spine) = spine_col {
        let spine_lines = (0..spine.height)
            .map(|_| Line::from(Span::styled("┃ ", app.theme.hairline())))
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(spine_lines), spine);
    }

    let status_rows = u16::from(app.status.is_some());
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),           // Running notebook header + plotted hairline
            Constraint::Min(4),              // Single calm page body
            Constraint::Length(status_rows), // Persistent status / alert bar
            Constraint::Length(2),           // Bottom hairline + folio & hints
        ])
        .split(inner_sheet);

    draw_running_header(frame, rows[0], app);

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
            Span::styled(prefix, style),
            Span::styled(status.text.clone(), style),
        ]);
        frame.render_widget(Paragraph::new(line), rows[2]);
    }

    draw_folio_footer(frame, rows[3], app);

    // Overlays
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

fn draw_running_header(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let width = area.width as usize;

    let mut left_spans = Vec::new();
    if app.current == Page::Contents {
        left_spans.push(Span::styled("◈ ", theme.accent_bold()));
        left_spans.push(Span::styled(app.page.header.project.clone(), theme.bold()));
        let branch = app.page.header.branch.as_deref().unwrap_or("HEAD");
        let rev = app
            .page
            .header
            .revision
            .as_deref()
            .map(|r| &r[..r.len().min(7)])
            .unwrap_or("uncommitted");
        left_spans.push(Span::styled(format!("  {branch}@{rev}"), theme.dim()));
    } else {
        left_spans.push(Span::styled("◈ ", theme.accent_bold()));
        left_spans.push(Span::styled("Contents", theme.dim()));
        for crumb in breadcrumbs(app) {
            left_spans.push(Span::styled(" › ", theme.hairline()));
            left_spans.push(Span::styled(crumb, theme.bold()));
        }
    }

    // Right side: pending Δ / health ! + page number
    let pnum = format!("p. {}", page_number(&app.page, &app.current));
    let mut right_parts = Vec::new();
    if let Some(pending) = &app.page.pending {
        right_parts.push((format!("Δ {} pending  ", pending.count), theme.delta()));
    }
    if !app.page.health.items.is_empty() {
        right_parts.push((
            format!("! {} to fix  ", app.page.health.items.len()),
            theme.fail(),
        ));
    }
    right_parts.push((pnum, theme.dim()));

    let left_len: usize = left_spans.iter().map(|s| s.content.chars().count()).sum();
    let right_len: usize = right_parts.iter().map(|(s, _)| s.chars().count()).sum();
    let pad = width.saturating_sub(left_len + right_len);

    let mut line1 = left_spans;
    if pad > 0 {
        line1.push(Span::raw(" ".repeat(pad)));
    }
    for (text, style) in right_parts {
        line1.push(Span::styled(text, style));
    }

    let plotted = app.anim.plotted_rule_width(width);
    let rule_line = Line::from(vec![
        Span::styled("─".repeat(plotted), theme.hairline()),
        Span::raw(" ".repeat(width.saturating_sub(plotted))),
    ]);

    frame.render_widget(Paragraph::new(vec![Line::from(line1), rule_line]), area);
}

fn breadcrumbs(app: &App) -> Vec<String> {
    let chap_title = |id: &str| {
        chapters(&app.page)
            .into_iter()
            .find(|c| c.id == id)
            .map_or_else(|| id.to_string(), |c| c.title)
    };
    match &app.current {
        Page::Contents => Vec::new(),
        Page::Campaign { id } => vec![format!("Campaign: {id}")],
        Page::Category { id } => vec![chap_title(id)],
        Page::Principle { category_id, .. } => vec![chap_title(category_id), "Principle".into()],
        Page::Rule {
            category_id,
            principle_id,
            id,
        } => {
            if principle_id.is_some() {
                vec![chap_title(category_id), "Principle".into(), id.clone()]
            } else {
                vec![chap_title(category_id), id.clone()]
            }
        }
        Page::Changelog => vec!["Changelog".into()],
    }
}

fn draw_page_body(frame: &mut Frame, area: Rect, app: &App) {
    let slide = app.anim.turn_offset_cols() as u16;
    let body_area = Rect {
        x: area.x.saturating_add(1 + slide),
        y: area.y,
        width: area.width.saturating_sub(2 + slide),
        height: area.height,
    };
    let width = body_area.width as usize;

    let mut lines = match &app.current {
        Page::Contents => render_contents_page(app, width),
        Page::Campaign { id } => render_campaign_page(app, id, width),
        Page::Category { id } => render_category_page(app, id, width),
        Page::Principle { category_id, id } => render_principle_page(app, category_id, id, width),
        Page::Rule { id, .. } => render_rule_page(app, id, width),
        Page::Changelog => render_changelog_page(app, width),
    };

    // Subtle staggered cascade during the 200ms page-turn wipe.
    for (idx, line) in lines.iter_mut().enumerate() {
        if !app.anim.row_visible(idx) {
            *line = Line::from("");
        }
    }

    let widget = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((app.scroll, 0));
    frame.render_widget(widget, body_area);
}

fn render_contents_page(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let mut lines = Vec::new();
    lines.push(Line::from(""));

    // 1. Animated Isometric Whetstone Logo beside Wordmark & Metadata
    let logo = render_stone_logo(&app.anim, theme);
    let mode = if app.editable() {
        "EDITING"
    } else {
        "READ-ONLY"
    };
    let strict = if app.page.principle_coverage.require_served {
        " · strict"
    } else {
        ""
    };
    let counts_line = format!(
        "{} · {} principle(s){strict}",
        app.page.header.summary, app.page.header.counts.principles
    );
    let last_line = app
        .page
        .header
        .last_change
        .as_ref()
        .map(|c| format!("Last updated {} by {}", short_day(&c.at), c.author))
        .unwrap_or_else(|| "Not committed yet".into());

    let meta_rows: [Line<'static>; 5] = [
        Line::from(vec![
            Span::styled("W H E T ", theme.bold()),
            Span::styled("S T O N E", theme.accent_bold()),
            Span::styled(format!("    [{mode}]"), theme.dim()),
        ]),
        Line::from(Span::styled(counts_line, theme.fg())),
        Line::from(Span::styled(last_line, theme.dim())),
        Line::from(Span::styled(
            if app.page.health.items.is_empty() {
                "✓ Gates & coverage look clean".to_string()
            } else {
                format!(
                    "! {} item(s) to fix (press ! to inspect)",
                    app.page.health.items.len()
                )
            },
            if app.page.health.items.is_empty() {
                theme.dim()
            } else {
                theme.fail()
            },
        )),
        Line::from(""),
    ];

    for (stone_row, info_row) in logo.into_iter().zip(meta_rows) {
        let mut combined = stone_row.spans;
        combined.push(Span::raw("   "));
        combined.extend(info_row.spans);
        lines.push(Line::from(combined));
    }

    lines.push(Line::from(""));
    lines.push(plotted_divider(app, width));
    lines.push(Line::from(""));

    // 2. Purpose / Mission right up top
    let purpose = app.page.purpose.as_ref().or(app.page.mission.as_ref());
    let drafted = purpose.is_some_and(|p| p.lifecycle != "accepted");
    let mut eyebrow = vec![Span::styled("PURPOSE", theme.accent_bold())];
    if drafted {
        eyebrow.push(Span::styled("  Δ drafted", theme.delta()));
    }
    lines.push(Line::from(eyebrow));
    lines.push(Line::from(""));
    if let Some(p) = purpose {
        lines.push(Line::from(Span::styled(p.statement.clone(), theme.bold())));
        if let Some(why) = &p.rationale {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(why.clone(), theme.dim())));
        }
    } else {
        lines.push(Line::from(Span::styled(
            "No purpose set yet. Press e or n to draft one.",
            theme.dim(),
        )));
    }

    let targets = app.targets();
    let chaps = chapters(&app.page);

    // 3. Active Campaigns listed clearly beneath Purpose
    if !app.page.campaigns.is_empty() {
        lines.push(Line::from(""));
        lines.push(plotted_divider(app, width));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("CAMPAIGNS", theme.dim())));
        lines.push(Line::from(""));

        for (target_idx, target) in targets.iter().enumerate() {
            let PageTarget::Campaign(cid) = target else {
                continue;
            };
            let Some(camp) = find_campaign(&app.page, cid) else {
                continue;
            };
            let selected = target_idx == app.cursor;
            let num = format!("{}.", target_idx + 1);
            let pnum = page_number(&app.page, &Page::Campaign { id: cid.clone() });
            let measure_str = camp
                .measures
                .first()
                .map(|m| match m.count {
                    Some(c) if m.met == Some(true) => format!("✓ {}: {c}→{}", m.rule, m.target),
                    Some(c) => format!("{}: {c}→{}", m.rule, m.target),
                    None => format!("{}: →{}", m.rule, m.target),
                })
                .unwrap_or_else(|| {
                    if camp.idle {
                        "idle (nothing serves it)".into()
                    } else {
                        format!(
                            "{} principle(s) · {} rule(s)",
                            camp.principles.len(),
                            camp.rules.len()
                        )
                    }
                });
            lines.push(dotted_toc_row(
                selected,
                &num,
                &camp.statement,
                &format!("p. {pnum} →"),
                width,
                theme,
            ));
            lines.push(Line::from(vec![
                Span::raw("      "),
                Span::styled(camp.status.to_uppercase(), theme.dim()),
                Span::styled("  ·  ", theme.hairline()),
                Span::styled(
                    measure_str,
                    if camp.idle {
                        theme.fail()
                    } else {
                        theme.accent()
                    },
                ),
            ]));
            lines.push(Line::from(""));
        }
    } else {
        lines.push(Line::from(""));
    }

    // 4. Table of Contents — Categories + Changelog
    lines.push(plotted_divider(app, width));
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("TABLE OF CONTENTS", theme.dim()),
        Span::styled(
            if app.search.is_empty() {
                "    (1–9 or Enter to turn page)".to_string()
            } else {
                format!("    filter: /{}", app.search)
            },
            theme.hairline(),
        ),
    ]));
    lines.push(Line::from(""));

    for (target_idx, target) in targets.iter().enumerate() {
        let selected = target_idx == app.cursor;
        let num = format!("{}.", target_idx + 1);
        match target {
            PageTarget::Category(cat_id) => {
                let Some(chap) = chaps.iter().find(|c| c.id == *cat_id) else {
                    continue;
                };
                let rule_count: usize = chap
                    .principle_ids
                    .iter()
                    .filter_map(|pid| find_principle(&app.page, pid))
                    .map(|p| p.served_by.len())
                    .sum::<usize>()
                    + chap.unlinked_rule_ids.len();
                lines.push(dotted_toc_row(
                    selected,
                    &num,
                    &chap.title,
                    &format!("p. {} →", chap.page_num),
                    width,
                    theme,
                ));
                let mut sub = Vec::new();
                if let Some(owner) = &chap.owner {
                    sub.push(owner.clone());
                }
                if !chap.principle_ids.is_empty() {
                    let n = chap.principle_ids.len();
                    sub.push(format!(
                        "{n} {}",
                        if n == 1 { "principle" } else { "principles" }
                    ));
                }
                sub.push(format!(
                    "{rule_count} {}",
                    if rule_count == 1 { "rule" } else { "rules" }
                ));
                lines.push(Line::from(vec![
                    Span::raw("      "),
                    Span::styled(sub.join(" · "), theme.dim()),
                ]));
                lines.push(Line::from(""));
            }
            PageTarget::Changelog => {
                let c_page = changelog_page_num(&app.page);
                lines.push(dotted_toc_row(
                    selected,
                    &num,
                    "Changelog & Retired",
                    &format!("p. {c_page} →"),
                    width,
                    theme,
                ));
                let mut sub = vec![format!(
                    "{} {}",
                    app.page.history.len(),
                    if app.page.history.len() == 1 {
                        "commit"
                    } else {
                        "commits"
                    }
                )];
                if let Some(latest) = app.page.history.first() {
                    sub.push(format!(
                        "last {} by {}",
                        short_day(&latest.at),
                        latest.author
                    ));
                }
                if !app.page.retired.is_empty() {
                    sub.push(format!("{} retired", app.page.retired.len()));
                }
                lines.push(Line::from(vec![
                    Span::raw("      "),
                    Span::styled(sub.join(" · "), theme.dim()),
                ]));
                lines.push(Line::from(""));
            }
            _ => {}
        }
    }

    lines
}

fn render_campaign_page(app: &App, id: &str, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let Some(camp) = find_campaign(&app.page, id) else {
        return vec![Line::from(Span::styled("Campaign not found.", theme.dim()))];
    };
    let mut lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("CAMPAIGN  ", theme.accent_bold()),
            Span::styled(camp.status.to_uppercase(), theme.dim()),
            if camp.lifecycle != "accepted" {
                Span::styled("  Δ drafted", theme.delta())
            } else {
                Span::raw("")
            },
        ]),
        Line::from(""),
        Line::from(Span::styled(camp.statement.clone(), theme.bold())),
        Line::from(""),
        Line::from(Span::styled(camp.why.clone(), theme.dim())),
    ];

    if !camp.measures.is_empty() {
        lines.push(Line::from(""));
        lines.push(plotted_divider(app, width));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("MEASURES", theme.dim())));
        lines.push(Line::from(""));
        for m in &camp.measures {
            let count = m.count.map_or_else(|| "no count".into(), |c| c.to_string());
            let status = match m.met {
                Some(true) => "  ✓ met",
                Some(false) => "  in progress",
                None => "",
            };
            lines.push(Line::from(vec![
                Span::styled("  │ ", theme.accent()),
                Span::styled(format!("{}   ", m.rule), theme.code()),
                Span::styled(format!("{count} → {}{status}", m.target), theme.bold()),
            ]));
        }
    }

    lines.push(Line::from(""));
    lines.push(plotted_divider(app, width));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "SERVING THIS CAMPAIGN",
        theme.dim(),
    )));
    lines.push(Line::from(""));

    let targets = app.targets();
    if targets.is_empty() {
        lines.push(Line::from(Span::styled(
            "  ! Nothing serves this campaign yet.",
            theme.fail(),
        )));
    } else {
        for (idx, target) in targets.iter().enumerate() {
            let selected = idx == app.cursor;
            let num = format!("{}.", idx + 1);
            match target {
                PageTarget::Principle { category_id, id } => {
                    if let Some(p) = find_principle(&app.page, id) {
                        let pnum = page_number(
                            &app.page,
                            &Page::Principle {
                                category_id: category_id.clone(),
                                id: id.clone(),
                            },
                        );
                        lines.push(dotted_toc_row(
                            selected,
                            &num,
                            &p.statement,
                            &format!("p. {pnum} →"),
                            width,
                            theme,
                        ));
                        lines.push(Line::from(vec![
                            Span::raw("      "),
                            Span::styled(
                                format!("principle · {}", principle_tally(&app.page, p).summary()),
                                theme.dim(),
                            ),
                        ]));
                        lines.push(Line::from(""));
                    }
                }
                PageTarget::Rule {
                    category_id,
                    principle_id,
                    id,
                } => {
                    if let Some(r) = find_rule(&app.page, id) {
                        let pnum = page_number(
                            &app.page,
                            &Page::Rule {
                                category_id: category_id.clone(),
                                principle_id: principle_id.clone(),
                                id: id.clone(),
                            },
                        );
                        lines.push(dotted_toc_row(
                            selected,
                            &num,
                            &r.statement,
                            &format!("p. {pnum} →"),
                            width,
                            theme,
                        ));
                        lines.push(rule_subtitle_line(r, theme));
                        lines.push(Line::from(""));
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
    let Some(chap): Option<Chapter> = chapters(&app.page).into_iter().find(|c| c.id == id) else {
        return vec![Line::from(Span::styled("Category not found.", theme.dim()))];
    };

    let mut eyebrow = vec![Span::styled("CATEGORY", theme.accent_bold())];
    if let Some(owner) = &chap.owner {
        eyebrow.push(Span::styled(format!("  ·  {owner}"), theme.dim()));
    }

    let mut lines = vec![
        Line::from(""),
        Line::from(eyebrow),
        Line::from(""),
        Line::from(Span::styled(chap.title.clone(), theme.bold())),
    ];
    if let Some(stmt) = &chap.statement {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(stmt.clone(), theme.dim())));
    }

    lines.push(Line::from(""));
    lines.push(plotted_divider(app, width));
    lines.push(Line::from(""));

    let targets = app.targets();
    let heading = if !chap.principle_ids.is_empty() {
        format!("PRINCIPLES ({})", chap.principle_ids.len())
    } else {
        format!("RULES ({})", chap.unlinked_rule_ids.len())
    };
    lines.push(Line::from(vec![
        Span::styled(heading, theme.dim()),
        Span::styled("    (choose one to turn the page)", theme.hairline()),
    ]));
    lines.push(Line::from(""));

    if targets.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No entries in this category yet. Press n to draft one.",
            theme.dim(),
        )));
    } else {
        for (idx, target) in targets.iter().enumerate() {
            let selected = idx == app.cursor;
            let num = format!("{}.", idx + 1);
            match target {
                PageTarget::Principle { category_id, id } => {
                    let Some(p) = find_principle(&app.page, id) else {
                        continue;
                    };
                    let pnum = page_number(
                        &app.page,
                        &Page::Principle {
                            category_id: category_id.clone(),
                            id: id.clone(),
                        },
                    );
                    let tally = principle_tally(&app.page, p);
                    lines.push(dotted_toc_row(
                        selected,
                        &num,
                        &p.statement,
                        &format!("p. {pnum} →"),
                        width,
                        theme,
                    ));
                    let mut sub = vec![Span::raw("      ")];
                    if p.lifecycle != "accepted" {
                        sub.push(Span::styled("Δ drafted  ·  ", theme.delta()));
                    }
                    sub.push(Span::styled(
                        tally.summary(),
                        if tally.failing > 0 {
                            theme.fail()
                        } else {
                            theme.dim()
                        },
                    ));
                    if let Some(y) = p.yields_to.first() {
                        sub.push(Span::styled(
                            format!("  ·  yields to {}", y.principle),
                            theme.dim(),
                        ));
                    }
                    lines.push(Line::from(sub));
                    lines.push(Line::from(""));
                }
                PageTarget::Rule {
                    category_id,
                    principle_id,
                    id,
                } => {
                    let Some(r) = find_rule(&app.page, id) else {
                        continue;
                    };
                    let pnum = page_number(
                        &app.page,
                        &Page::Rule {
                            category_id: category_id.clone(),
                            principle_id: principle_id.clone(),
                            id: id.clone(),
                        },
                    );
                    lines.push(dotted_toc_row(
                        selected,
                        &num,
                        &r.statement,
                        &format!("p. {pnum} →"),
                        width,
                        theme,
                    ));
                    lines.push(rule_subtitle_line(r, theme));
                    lines.push(Line::from(""));
                }
                _ => {}
            }
        }
    }

    lines
}

fn render_principle_page(
    app: &App,
    category_id: &str,
    id: &str,
    width: usize,
) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let Some(p) = find_principle(&app.page, id) else {
        return vec![Line::from(Span::styled(
            "Principle not found.",
            theme.dim(),
        ))];
    };
    let tally = principle_tally(&app.page, p);

    let mut eyebrow = vec![Span::styled("PRINCIPLE", theme.accent_bold())];
    if let Some(cat) = &p.category {
        eyebrow.push(Span::styled(format!("  ·  {cat}"), theme.dim()));
    }
    if let Some(owner) = &p.owner {
        eyebrow.push(Span::styled(format!("  ·  {owner}"), theme.dim()));
    }
    if p.lifecycle != "accepted" {
        eyebrow.push(Span::styled("  Δ drafted", theme.delta()));
    }

    let mut lines = vec![
        Line::from(""),
        Line::from(eyebrow),
        Line::from(""),
        Line::from(Span::styled(p.statement.clone(), theme.bold())),
    ];
    if let Some(why) = &p.rationale {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(why.clone(), theme.dim())));
    }
    if !p.yields_to.is_empty() {
        lines.push(Line::from(""));
        for y in &p.yields_to {
            lines.push(Line::from(vec![
                Span::styled("│ ", theme.hairline()),
                Span::styled("YIELDS TO  ", theme.dim()),
                Span::styled(format!("{} — ", y.principle), theme.bold()),
                Span::styled(y.reason.clone(), theme.dim()),
            ]));
        }
    }

    lines.push(Line::from(""));
    lines.push(plotted_divider(app, width));
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled(
            format!("RULES SERVING THIS PRINCIPLE ({})", p.served_by.len()),
            theme.dim(),
        ),
        Span::styled(format!("    {}", tally.summary()), theme.hairline()),
    ]));
    lines.push(Line::from(""));

    let targets = app.targets();
    if targets.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("  ! No rule serves this principle yet. {}", p.hint),
            theme.fail(),
        )));
        if app.editable() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "  Press n to draft a hard check or a 3-criterion soft rubric serving this principle.",
                theme.dim(),
            )));
        }
    } else {
        for (idx, target) in targets.iter().enumerate() {
            let PageTarget::Rule { id: rid, .. } = target else {
                continue;
            };
            let Some(r) = find_rule(&app.page, rid) else {
                continue;
            };
            let selected = idx == app.cursor;
            let num = format!("{}.", idx + 1);
            let pnum = page_number(
                &app.page,
                &Page::Rule {
                    category_id: category_id.to_string(),
                    principle_id: Some(id.to_string()),
                    id: rid.clone(),
                },
            );
            lines.push(dotted_toc_row(
                selected,
                &num,
                &r.statement,
                &format!("p. {pnum} →"),
                width,
                theme,
            ));
            lines.push(rule_subtitle_line(r, theme));
            lines.push(Line::from(""));
        }
    }

    if app.show_details {
        lines.push(plotted_divider(app, width));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "MARGIN NOTES (d to hide)",
            theme.dim(),
        )));
        lines.push(Line::from(Span::styled(
            format!("  id: {}  ·  source: {}", p.id, p.source),
            theme.dim(),
        )));
        for cmd in p.commands.values() {
            lines.push(Line::from(Span::styled(format!("  {cmd}"), theme.code())));
        }
    }

    lines
}

fn render_rule_page(app: &App, id: &str, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let Some(r) = find_rule(&app.page, id) else {
        return vec![Line::from(Span::styled("Rule not found.", theme.dim()))];
    };

    let mut eyebrow = vec![
        Span::styled("RULE  ·  ", theme.accent_bold()),
        Span::styled(r.id.clone(), theme.dim()),
    ];
    if r.lifecycle != "accepted" {
        eyebrow.push(Span::styled("   Δ drafted", theme.delta()));
    }

    let mut lines = vec![
        Line::from(""),
        Line::from(eyebrow),
        Line::from(""),
        Line::from(Span::styled(r.statement.clone(), theme.bold())),
        Line::from(""),
        Line::from(Span::styled(r.rationale.clone(), theme.dim())),
        Line::from(""),
    ];

    // Crisp 3-stamp status row: Gate strength | Validation | Proof
    let gate_stamp = match r.strength {
        "must" => ("MUST · blocks gate".to_string(), theme.accent_bold()),
        "tolerate" => (
            format!("TOLERATE ≤ {} · blocks rises", r.tolerated.unwrap_or(0)),
            theme.bold(),
        ),
        _ => ("SHOULD · reports".to_string(), theme.dim()),
    };
    let val_stamp = if r.validation == "soft" {
        let count = r.rubric.as_ref().map_or(0, |rb| rb.criteria.len());
        (format!("SOFT RUBRIC ({count} criteria)"), theme.bold())
    } else {
        (format!("HARD · {}", r.check.kind), theme.bold())
    };
    let (proof_glyph, proof_label, proof_style) = proof_parts(r, theme);

    lines.push(Line::from(vec![
        Span::styled("[ ", theme.hairline()),
        Span::styled(gate_stamp.0, gate_stamp.1),
        Span::styled(" ]   [ ", theme.hairline()),
        Span::styled(val_stamp.0, val_stamp.1),
        Span::styled(" ]   [ ", theme.hairline()),
        Span::styled(format!("{proof_glyph} {proof_label}"), proof_style),
        Span::styled(" ]", theme.hairline()),
    ]));

    lines.push(Line::from(""));
    lines.push(plotted_divider(app, width));
    lines.push(Line::from(""));

    // Validation Body: Soft Rubric checklist OR Hard check + Gate Pass + Examples/CLI tests
    if let Some(rubric) = &r.rubric {
        lines.push(Line::from(vec![
            Span::styled("SOFT VALIDATION  ·  RUBRIC", theme.dim()),
            Span::styled("    (judged by host, never blocks)", theme.hairline()),
        ]));
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("Judges: ", theme.dim()),
            Span::styled(rubric.scope.clone(), theme.bold()),
        ]));
        lines.push(Line::from(""));

        for (index, criterion) in rubric.criteria.iter().enumerate() {
            lines.push(Line::from(vec![
                Span::styled(format!("{}. ", index + 1), theme.accent_bold()),
                Span::styled(criterion.question.clone(), theme.bold()),
            ]));
            for example in &criterion.examples {
                let snippet = example.input.lines().next().unwrap_or_default().trim();
                let (tag, tag_style) = if example.expected == "flag" {
                    ("FLAG", theme.fail())
                } else {
                    ("PASS", theme.proven())
                };
                lines.push(Line::from(vec![
                    Span::styled("   │ ", theme.hairline()),
                    Span::styled(format!("{tag:<4}  "), tag_style),
                    Span::styled(snippet.to_string(), theme.code()),
                    Span::styled(format!("  — {}", example.reason), theme.dim()),
                ]));
            }
            if let Some(unsure) = &criterion.unsure {
                lines.push(Line::from(vec![
                    Span::styled("   │ ", theme.hairline()),
                    Span::styled("unsure: ", theme.dim()),
                    Span::styled(unsure.clone(), theme.dim()),
                ]));
            }
            lines.push(Line::from(""));
        }
    } else {
        let lang = r
            .check
            .language
            .as_deref()
            .map(|l| format!(" ({l})"))
            .unwrap_or_default();
        lines.push(Line::from(Span::styled(
            format!("HARD VALIDATION  ·  {}{lang}", r.check.label.to_uppercase()),
            theme.dim(),
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("│ ", theme.accent()),
            Span::styled(r.check.command.clone(), theme.code()),
        ]));
        lines.push(Line::from(""));

        // Signature animated Gate-Pass stage sweep (commit -> push -> CI)
        let stage_pairs: Vec<(bool, &str)> = r.stages.iter().map(|s| (s.runs, s.label)).collect();
        let (stage_line, sweep_line) = render_gate_pass_stages(&stage_pairs, &app.anim, theme);
        lines.push(stage_line);
        lines.push(sweep_line);
        lines.push(Line::from(""));

        // Proof & Examples / CLI tests
        lines.push(Line::from(vec![
            Span::styled("PROOF & EXAMPLES", theme.dim()),
            Span::styled(
                format!(
                    "    {}",
                    r.proof
                        .as_ref()
                        .map(|p| p.summary.as_str())
                        .unwrap_or("press f to run fixtures")
                ),
                theme.hairline(),
            ),
        ]));
        lines.push(Line::from(""));

        if let Some(proof) = &r.proof {
            for (idx, ex) in proof.examples.iter().enumerate() {
                let is_flag = ex.expected == crate::domain::ExampleVerdict::Flag;
                let (tag, tag_style) = if is_flag {
                    ("MUST FLAG", theme.fail())
                } else {
                    ("MUST PASS", theme.proven())
                };
                let (mark, mark_style) = if ex.holds {
                    ("✓ held", theme.proven())
                } else {
                    ("✗ did not hold", theme.fail())
                };
                let loc = ex
                    .path
                    .as_deref()
                    .or(ex.fixture.as_deref())
                    .map(|p| format!("  {p}"))
                    .unwrap_or_default();
                lines.push(Line::from(vec![
                    Span::styled(
                        "┃ ",
                        if is_flag {
                            theme.accent()
                        } else {
                            theme.hairline()
                        },
                    ),
                    Span::styled(format!("{tag}  "), tag_style),
                    Span::styled(mark, mark_style),
                    Span::styled(loc, theme.dim()),
                    Span::styled(format!("  — {}", ex.reason), theme.dim()),
                ]));
                if let Some(raw) = r
                    .examples
                    .get(idx)
                    .and_then(|v| v.get("input"))
                    .and_then(|v| v.as_str())
                {
                    for code_line in raw.lines().take(4) {
                        lines.push(Line::from(vec![
                            Span::styled("│   ", theme.hairline()),
                            Span::styled(code_line.to_string(), theme.code()),
                        ]));
                    }
                }
                if !ex.holds && !ex.detail.is_empty() {
                    lines.push(Line::from(vec![
                        Span::styled("│   ", theme.fail()),
                        Span::styled(ex.detail.clone(), theme.fail()),
                    ]));
                }
                lines.push(Line::from(""));
            }
        }
    }

    // Quiet folded Margin notes at bottom (paths, exclusions, sweep, history, CLI)
    let scope_summary = if r.paths.is_empty() {
        "whole repo".to_string()
    } else {
        r.paths.join(", ")
    };
    lines.push(plotted_divider(app, width));
    lines.push(Line::from(""));
    if !app.show_details {
        lines.push(Line::from(vec![
            Span::styled("▸ Margin notes (press d): ", theme.dim()),
            Span::styled(
                format!(
                    "{scope_summary} · {} · {} · P{} · {} commit(s)",
                    r.mode,
                    r.sweep.class,
                    r.sweep.priority,
                    r.history.len()
                ),
                theme.hairline(),
            ),
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            "▾ MARGIN NOTES (press d to fold)",
            theme.dim(),
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(format!("  Applies to   {scope_summary}")));
        if !r.exclude.is_empty() {
            lines.push(Line::from(format!(
                "  Except       {}",
                r.exclude.join(", ")
            )));
        }
        lines.push(Line::from(format!(
            "  Mode         {}  ·  Batch: {}",
            r.mode,
            r.batch.unwrap_or("one per flag")
        )));
        lines.push(Line::from(format!(
            "  Sweep        {} (P{})",
            r.sweep.label, r.sweep.priority
        )));
        if let Some(serves) = &r.serves {
            lines.push(Line::from(format!("  Serves       {}", serves.id)));
        }
        if let Some(campaign) = &r.campaign {
            lines.push(Line::from(format!("  Campaign     {campaign}")));
        }
        lines.push(Line::from(format!(
            "  Digest       {}",
            &r.digest[..r.digest.len().min(16)]
        )));
        if !r.history.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled("  History", theme.dim())));
            for ev in r.history.iter().take(4) {
                lines.push(Line::from(Span::styled(
                    format!(
                        "    {}  {}  {}  {}",
                        short_day(&ev.at),
                        ev.action,
                        ev.author,
                        ev.subject
                    ),
                    theme.dim(),
                )));
            }
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("  Terminal", theme.dim())));
        for cmd in r.commands.values() {
            lines.push(Line::from(Span::styled(format!("    {cmd}"), theme.code())));
        }
    }

    lines
}

fn render_changelog_page(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "DECISION LOG  ·  GIT HISTORY",
            theme.accent_bold(),
        )),
        Line::from(""),
        Line::from(Span::styled("Changelog", theme.bold())),
        Line::from(Span::styled(
            "Every commit that touched whetstone/rulebook.json, newest first.",
            theme.dim(),
        )),
        Line::from(""),
        plotted_divider(app, width),
        Line::from(""),
    ];

    if app.page.history.is_empty() {
        lines.push(Line::from(Span::styled(
            "No commit has touched the rulebook yet.",
            theme.dim(),
        )));
    } else {
        for entry in &app.page.history {
            lines.push(Line::from(vec![
                Span::styled(format!("{}  ", short_day(&entry.at)), theme.dim()),
                Span::styled(entry.subject.clone(), theme.bold()),
                Span::styled(
                    format!("   {} · {}", entry.author, entry.short),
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
    }

    if !app.page.retired.is_empty() {
        lines.push(plotted_divider(app, width));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("RETIRED ENTRIES ({})", app.page.retired.len()),
            theme.dim(),
        )));
        lines.push(Line::from(""));
        for entry in &app.page.retired {
            let when = entry
                .retired_in
                .as_ref()
                .map(|w| format!("  ({} · {})", short_day(&w.at), w.author))
                .unwrap_or_default();
            lines.push(Line::from(vec![
                Span::styled(entry.id.clone(), theme.struck()),
                Span::styled(when, theme.dim()),
            ]));
            lines.push(Line::from(vec![
                Span::styled("  ", theme.dim()),
                Span::styled(entry.reason.clone(), theme.dim()),
            ]));
            lines.push(Line::from(""));
        }
    }

    lines
}

fn draw_folio_footer(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let width = area.width as usize;
    let top_rule = Line::from(Span::styled("─".repeat(width), theme.hairline()));

    let back_label = match parent_page(&app.current) {
        None => "Start of rulebook".to_string(),
        Some(Page::Contents) => "← Contents".to_string(),
        Some(Page::Category { id }) => {
            let name = chapters(&app.page)
                .into_iter()
                .find(|c| c.id == id)
                .map_or(id, |c| c.title);
            format!("← {name}")
        }
        Some(Page::Principle { .. }) => "← Principle".to_string(),
        Some(_) => "← Back".to_string(),
    };

    let mut right_hints: Vec<(&str, &str)> = if app.in_setup() {
        vec![
            ("↑↓", "move"),
            ("Enter", "act"),
            ("a", "accept"),
            ("Esc", "contents"),
            ("q", "quit"),
        ]
    } else if matches!(app.current, Page::Rule { .. }) {
        let mut h = Vec::new();
        if sibling_rule(&app.page, &app.current, -1).is_some()
            || sibling_rule(&app.page, &app.current, 1).is_some()
        {
            h.push(("[ ]", "prev/next"));
        }
        h.push(("d", if app.show_details { "less" } else { "notes" }));
        h.push(("f", "fixtures"));
        if app.editable() {
            h.push(("s", "strength"));
            h.push(("e", "edit"));
        }
        h.push(("?", "help"));
        h.push(("q", "quit"));
        h
    } else if matches!(app.current, Page::Changelog) {
        vec![
            ("↑↓", "scroll"),
            ("c", "contents"),
            ("?", "help"),
            ("q", "quit"),
        ]
    } else {
        let mut h = vec![("↑↓", "move"), ("1-9/Enter", "turn")];
        if app.editable() {
            h.push(("e", "edit"));
            h.push(("n", "new"));
        }
        if app.page.pending.is_some() {
            h.push(("p", "pending"));
        }
        h.push(("?", "help"));
        h.push(("q", "quit"));
        h
    };

    let mut spans = vec![Span::styled(back_label.clone(), theme.dim())];
    let right_text_len: usize = right_hints
        .iter()
        .map(|(k, v)| k.chars().count() + 1 + v.chars().count())
        .sum::<usize>()
        + right_hints.len().saturating_sub(1) * 3;
    let pad = width.saturating_sub(back_label.chars().count() + right_text_len);
    if pad > 1 {
        spans.push(Span::raw(" ".repeat(pad)));
    } else {
        spans.push(Span::raw("  "));
        right_hints.truncate(4);
    }

    for (idx, (k, v)) in right_hints.into_iter().enumerate() {
        if idx > 0 {
            spans.push(Span::styled(" · ", theme.hairline()));
        }
        spans.push(Span::styled(k, theme.key()));
        spans.push(Span::styled(format!(" {v}"), theme.dim()));
    }

    frame.render_widget(Paragraph::new(vec![top_rule, Line::from(spans)]), area);
}

fn dotted_toc_row(
    selected: bool,
    index: &str,
    title: &str,
    right: &str,
    max_width: usize,
    theme: &super::theme::Theme,
) -> Line<'static> {
    let cursor = if selected {
        Span::styled("› ", theme.selected_cursor())
    } else {
        Span::styled("  ", theme.dim())
    };
    let title_style = if selected {
        theme.accent_bold()
    } else {
        theme.bold()
    };
    let right_style = if selected {
        theme.accent_bold()
    } else {
        theme.dim()
    };
    let idx_text = format!("{index:<3} ");
    let fixed = 2 + idx_text.chars().count() + 2 + right.chars().count();
    let max_title = max_width.saturating_sub(fixed + 4).max(12);
    let shown_title = truncate(title, max_title);
    let dots = max_width.saturating_sub(fixed + shown_title.chars().count());
    let leader = if dots >= 2 {
        format!(" {} ", "·".repeat(dots.saturating_sub(2)))
    } else {
        "  ".to_string()
    };

    Line::from(vec![
        cursor,
        Span::styled(idx_text, theme.dim()),
        Span::styled(shown_title, title_style),
        Span::styled(leader, theme.hairline()),
        Span::styled(right.to_string(), right_style),
    ])
}

fn rule_subtitle_line(r: &RuleView, theme: &super::theme::Theme) -> Line<'static> {
    let gate = match r.strength {
        "must" => ("must · blocks".to_string(), theme.accent()),
        "tolerate" => (
            format!("tolerate ≤ {}", r.tolerated.unwrap_or(0)),
            theme.fg(),
        ),
        _ => ("should · reports".to_string(), theme.dim()),
    };
    let val = if r.validation == "soft" {
        let count = r.rubric.as_ref().map_or(0, |rb| rb.criteria.len());
        format!("soft · rubric ({count})")
    } else {
        format!("hard · {}", r.check.kind)
    };
    let (glyph, plabel, pstyle) = proof_parts(r, theme);

    let mut spans = vec![Span::raw("      ")];
    if r.lifecycle != "accepted" {
        spans.push(Span::styled("Δ  ", theme.delta()));
    }
    spans.push(Span::styled(gate.0, gate.1));
    spans.push(Span::styled("  ·  ", theme.hairline()));
    spans.push(Span::styled(val, theme.dim()));
    spans.push(Span::styled("  ·  ", theme.hairline()));
    spans.push(Span::styled(format!("{glyph} {plabel}"), pstyle));
    Line::from(spans)
}

fn plotted_divider(app: &App, width: usize) -> Line<'static> {
    let plotted = app.anim.plotted_rule_width(width);
    Line::from(Span::styled("─".repeat(plotted), app.theme.hairline()))
}

fn append_diff_lines(
    lines: &mut Vec<Line<'static>>,
    changes: &[EntryChange],
    theme: &super::theme::Theme,
) {
    for change in changes {
        lines.push(Line::from(vec![
            Span::styled("  │ ", theme.hairline()),
            Span::styled(
                format!("{} ", change.action.to_uppercase()),
                theme.accent_bold(),
            ),
            Span::styled(change.id.clone(), theme.bold()),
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
                    Span::styled(format!("  │   + {}: ", field.field), theme.accent()),
                    Span::styled(after.clone(), theme.fg()),
                ]));
            }
        }
        if let Some(reason) = &change.reason {
            lines.push(Line::from(Span::styled(
                format!("  │     reason: {reason}"),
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
    let mut lines = vec![Line::from("")];
    for logo_line in render_stone_logo(&app.anim, theme) {
        lines.push(logo_line);
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "SETUP — START YOUR RULEBOOK",
        theme.accent_bold(),
    )));
    lines.push(Line::from(Span::styled(
        "Draft your purpose, adopt starter checks, wire Git hooks & CI, then commit once.",
        theme.dim(),
    )));
    lines.push(Line::from(""));

    let row = |idx: usize, selected: usize, done: &str, title: String, sub: String| {
        let cursor = if idx == selected {
            Span::styled("› ", theme.selected_cursor())
        } else {
            Span::styled("  ", theme.dim())
        };
        let style = if idx == selected {
            theme.selected()
        } else {
            theme.fg()
        };
        Line::from(vec![
            cursor,
            Span::styled(format!("{done} "), theme.accent()),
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
        "Δ"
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
        "2. Detected starter rules",
        theme.dim(),
    )));
    for (i, starter) in setup.starters.iter().enumerate() {
        let mark = if starter.accepted { "Δ" } else { "○" };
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
        "3. Wire Git hooks & CI".into(),
        "wh init --action wire --hooks --ci".into(),
    ));
    let accept_idx = setup.starters.len() + 2;
    let ready = app.page.pending.is_some();
    lines.push(Line::from(""));
    lines.push(row(
        accept_idx,
        app.setup_cursor,
        if ready { "Δ" } else { "○" },
        "4. Commit whetstone/rulebook.json".into(),
        if ready {
            "press Enter or a to accept".into()
        } else {
            "draft a purpose and rule first".into()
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
        y: header_area.y,
        width: header_area.width,
        height: 1,
    };
    frame.render_widget(Clear, bar);
    let line = Line::from(vec![
        Span::styled("/ ", app.theme.accent_bold()),
        Span::styled(app.search.clone(), app.theme.bold()),
        Span::styled("▌  (Enter apply · Esc clear)", app.theme.dim()),
    ]);
    frame.render_widget(Paragraph::new(line), bar);
}

fn draw_pending_overlay(frame: &mut Frame, area: Rect, app: &App, scroll: u16) {
    let rect = centered_rect(area, 82, 80);
    frame.render_widget(Clear, rect);
    let theme = &app.theme;
    let block = Block::default()
        .title(Span::styled(" Δ Pending changes ", theme.accent_bold()))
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
        lines.push(Line::from(Span::styled("PRINCIPLE LINKS", theme.dim())));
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
                theme.fail(),
            )));
        }
        for id in &pending.links.unlinked {
            lines.push(Line::from(Span::styled(
                format!("  ! {id} would serve no principle"),
                theme.fail(),
            )));
        }
        lines.push(Line::from(""));
    }
    lines.push(Line::from(Span::styled("COMMIT MESSAGE", theme.dim())));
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
            "a Accept (commit) · w Withdraw · ↑↓ scroll · Esc close"
        } else {
            "Read-only mode · ↑↓ scroll · Esc close"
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
        .title(Span::styled(" ! To fix ", theme.accent_bold()))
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
                Span::styled("  ", theme.dim())
            };
            lines.push(Line::from(vec![
                cursor,
                Span::styled("! ", theme.fail()),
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
        "↑↓ move · Enter turn to record · Esc close",
        theme.dim(),
    )));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn draw_picker_overlay(frame: &mut Frame, area: Rect, app: &App, picker: &PickerState) {
    let rect = centered_rect(area, 76, 55);
    frame.render_widget(Clear, rect);
    let theme = &app.theme;
    let block = Block::default()
        .title(Span::styled(
            format!(" {} ", picker.title),
            theme.accent_bold(),
        ))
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
                Span::styled("  ", theme.dim())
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
        "↑↓ choose · Enter confirm · Esc cancel",
        theme.dim(),
    )));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn draw_prompt_overlay(frame: &mut Frame, area: Rect, app: &App, prompt: &PromptState) {
    let rect = centered_rect(area, 72, 26);
    frame.render_widget(Clear, rect);
    let theme = &app.theme;
    let block = Block::default()
        .title(Span::styled(
            format!(" {} ", prompt.title),
            theme.accent_bold(),
        ))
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
        Line::from(Span::styled("Enter submit · Esc cancel", theme.dim())),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn draw_help_overlay(frame: &mut Frame, area: Rect, app: &App) {
    let rect = centered_rect(area, 76, 74);
    frame.render_widget(Clear, rect);
    let theme = &app.theme;
    let block = Block::default()
        .title(Span::styled(" Notebook Keymap ", theme.accent_bold()))
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(theme.hairline());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let rows = [
        ("↑↓ / j k", "Move cursor or scroll the current page"),
        ("Enter / → / 1–9", "Turn page forward into selected item"),
        ("← / Backspace", "Flip back to previous page"),
        ("[  ·  ]", "Flip to previous / next sibling rule"),
        ("c  ·  g", "Jump to Contents (p. 1) · jump to Changelog"),
        (
            "d",
            "Toggle Margin notes (paths, sweep, history, wh commands)",
        ),
        (
            "/  ·  p  ·  !",
            "Filter page · Pending diffs (Accept/Withdraw) · To fix",
        ),
        ("f", "Run wh check --fixtures live"),
        (
            "s  ·  v",
            "Change rule strength (must/tolerate/should) · link principle",
        ),
        (
            "e  ·  n  ·  r",
            "Edit page in $EDITOR · draft new entry/rubric · retire",
        ),
        ("R  ·  Esc  ·  q", "Reload from disk · dismiss/back · quit"),
    ];
    let mut lines = rows
        .iter()
        .map(|(keys, desc)| {
            Line::from(vec![
                Span::styled(format!("  {keys:<17}"), theme.key()),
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

fn proof_parts(
    rule: &RuleView,
    theme: &super::theme::Theme,
) -> (&'static str, &'static str, ratatui::style::Style) {
    if rule.validation == "soft" {
        return ("◆", "judged by host", theme.dim());
    }
    match rule.proof.as_ref().map(|p| p.state) {
        Some(ProofState::Proven) => ("✓", "proven", theme.proven()),
        Some(ProofState::Failing) => ("✗", "failing", theme.fail()),
        Some(ProofState::Unknown) => ("?", "unknown", theme.fail()),
        Some(ProofState::JudgedByHost) => ("◆", "judged by host", theme.dim()),
        Some(ProofState::NoEvidence) => ("○", "no evidence", theme.dim()),
        Some(ProofState::NotRun) | None => ("○", "not run", theme.dim()),
    }
}

fn short_day(iso: &str) -> &str {
    iso.get(..10).unwrap_or(iso)
}

fn truncate(text: &str, max_chars: usize) -> String {
    if max_chars <= 3 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else {
        let mut out = text.chars().take(max_chars - 1).collect::<String>();
        out.push('…');
        out
    }
}
