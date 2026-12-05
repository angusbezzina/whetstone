//! Pure rendering for the `wh dash` Standards Sheet TUI.
//!
//! Layout grammar:
//! - Calm borderless-first hierarchy using whitespace, bold/dim weights,
//!   thin Unicode hairlines (`─`, `│`, `├`, `└`) and restrained orange.
//! - Wide (`width >= 100`): 42% trickle-down tree | `│` | 58% reading sheet.
//! - Narrow (`width < 100`): single-pane drilldown (Tree <-> Reading sheet).

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use crate::projection::diff::EntryChange;
use crate::projection::page::{CampaignView, PrincipleView, RuleView};
use crate::proof::ProofState;

use super::tree::{find_principle, find_rule, principle_tally, NodeKind, TreeRow};
use super::{App, Overlay, Pane, PickerState, PromptState};

const WIDE_THRESHOLD: u16 = 100;

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    if area.width < 20 || area.height < 8 {
        return;
    }

    let status_rows = u16::from(app.status.is_some());
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),           // Header (2 lines + hairline)
            Constraint::Min(3),              // Body (Setup or Trickle-down Sheet)
            Constraint::Length(status_rows), // Persistent status / alert bar
            Constraint::Length(1),           // Context-aware footer hint bar
        ])
        .split(area);

    draw_header(frame, chunks[0], app);

    if app.in_setup() {
        draw_setup(frame, chunks[1], app);
    } else if chunks[1].width >= WIDE_THRESHOLD {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(42),
                Constraint::Length(1),
                Constraint::Percentage(58),
            ])
            .split(chunks[1]);
        draw_tree(frame, cols[0], app);
        draw_vertical_hairline(frame, cols[1], app);
        draw_detail(frame, cols[2], app);
    } else {
        match app.pane {
            Pane::Tree => draw_tree(frame, chunks[1], app),
            Pane::Detail => draw_detail(frame, chunks[1], app),
        }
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
        frame.render_widget(Paragraph::new(line), chunks[2]);
    }

    draw_footer(frame, chunks[3], app);

    // Overlays render cleanly above the sheet.
    match &app.overlay {
        Overlay::None => {}
        Overlay::Search => draw_search_bar(frame, chunks[0], app),
        Overlay::Pending { scroll } => draw_pending_overlay(frame, area, app, *scroll),
        Overlay::Health { selected } => draw_health_overlay(frame, area, app, *selected),
        Overlay::Picker(picker) => draw_picker_overlay(frame, area, app, picker),
        Overlay::Prompt(prompt) => draw_prompt_overlay(frame, area, app, prompt),
        Overlay::Help => draw_help_overlay(frame, area, app),
    }
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App) {
    let header = &app.page.header;
    let theme = &app.theme;
    let rev = header
        .revision
        .as_deref()
        .map(|rev| &rev[..rev.len().min(7)])
        .unwrap_or("uncommitted");
    let branch = header.branch.as_deref().unwrap_or("HEAD");

    let mut row1 = vec![
        Span::styled("WHET", theme.bold()),
        Span::styled("STONE", theme.accent_bold()),
        Span::styled("  ", theme.dim()),
        Span::styled(header.project.clone(), theme.bold()),
        Span::styled(format!("  {branch}@{rev}"), theme.dim()),
        Span::styled(
            if app.editable() {
                "  [EDIT]"
            } else {
                "  [READ-ONLY]"
            },
            theme.dim(),
        ),
    ];

    if let Some(pending) = &app.page.pending {
        row1.push(Span::styled("   ", theme.dim()));
        row1.push(Span::styled(
            format!("Δ {} pending", pending.count),
            theme.delta(),
        ));
    }
    let issues = app.page.health.items.len();
    if issues > 0 {
        row1.push(Span::styled("   ", theme.dim()));
        row1.push(Span::styled(format!("! {issues} to fix"), theme.fail()));
    } else if app.page.health.healthy.is_some() {
        row1.push(Span::styled("   ✓ healthy", theme.dim()));
    }

    let row2 = if app.filter.is_active() {
        let mut parts = Vec::new();
        if !app.filter.query.trim().is_empty() {
            parts.push(format!("/{}", app.filter.query));
        }
        if let Some(campaign) = &app.filter.campaign {
            parts.push(format!("campaign:{campaign}"));
        }
        if let Some(category) = &app.filter.category {
            parts.push(format!("category:{category}"));
        }
        Line::from(vec![
            Span::styled("Filter: ", theme.accent_bold()),
            Span::styled(parts.join(" · "), theme.bold()),
            Span::styled("   (Esc to clear)", theme.dim()),
        ])
    } else {
        let strict = if app.page.principle_coverage.require_served {
            " · strict"
        } else {
            ""
        };
        let campaigns = if app.page.campaigns.is_empty() {
            String::new()
        } else {
            format!(" · {} campaign(s)", app.page.campaigns.len())
        };
        Line::from(Span::styled(
            format!(
                "{}{} · {} principle(s){strict}",
                header.summary, campaigns, header.counts.principles
            ),
            theme.dim(),
        ))
    };

    let hairline = Line::from(Span::styled(
        "─".repeat(area.width as usize),
        theme.hairline(),
    ));
    let widget = Paragraph::new(vec![Line::from(row1), row2, hairline]);
    frame.render_widget(widget, area);
}

fn draw_vertical_hairline(frame: &mut Frame, area: Rect, app: &App) {
    let lines = (0..area.height)
        .map(|_| Line::from(Span::styled("│", app.theme.hairline())))
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_tree(frame: &mut Frame, area: Rect, app: &App) {
    let height = area.height as usize;
    if height == 0 {
        return;
    }
    let start = if app.selected >= height {
        app.selected + 1 - height
    } else {
        0
    };
    let end = (start + height).min(app.rows.len());
    let mut lines = Vec::with_capacity(end.saturating_sub(start));
    for (idx, row) in app.rows[start..end].iter().enumerate() {
        let absolute = start + idx;
        let is_selected = absolute == app.selected;
        lines.push(render_tree_row(app, row, is_selected, area.width as usize));
    }
    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No entries match this filter (press Esc to clear).",
            app.theme.dim(),
        )));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_tree_row(app: &App, row: &TreeRow, selected: bool, max_width: usize) -> Line<'static> {
    let theme = &app.theme;
    let cursor = if selected {
        Span::styled("› ", theme.selected_cursor())
    } else {
        Span::styled("  ", theme.dim())
    };
    let text_style = if selected {
        theme.selected()
    } else {
        theme.fg()
    };

    match &row.kind {
        NodeKind::Purpose => {
            let purpose = app.page.purpose.as_ref().or(app.page.mission.as_ref());
            let drafted = purpose.is_some_and(|p| p.lifecycle != "accepted");
            let statement = purpose
                .map(|p| p.statement.as_str())
                .unwrap_or("No purpose set yet");
            let mut spans = vec![cursor, Span::styled("PURPOSE ", theme.accent_bold())];
            if drafted {
                spans.push(Span::styled("Δ ", theme.delta()));
            }
            spans.push(Span::styled(
                truncate(statement, max_width.saturating_sub(14)),
                text_style,
            ));
            Line::from(spans)
        }
        NodeKind::Campaign(id) => {
            let Some(campaign) = app.page.campaigns.iter().find(|c| c.id == *id) else {
                return Line::from(vec![cursor, Span::raw(id.clone())]);
            };
            let active_filter = app.filter.campaign.as_deref() == Some(id.as_str());
            let mut spans = vec![
                cursor,
                Span::styled(
                    if active_filter { "● " } else { "○ " },
                    if active_filter {
                        theme.accent_bold()
                    } else {
                        theme.dim()
                    },
                ),
                Span::styled("CAMPAIGN ", theme.dim()),
            ];
            if campaign.lifecycle != "accepted" {
                spans.push(Span::styled("Δ ", theme.delta()));
            }
            spans.push(Span::styled(
                truncate(&campaign.statement, max_width.saturating_sub(26)),
                text_style,
            ));
            if let Some(measure) = campaign.measures.first() {
                let progress = match measure.count {
                    Some(count) if measure.met == Some(true) => {
                        format!(" ✓ {count}→{}", measure.target)
                    }
                    Some(count) => format!(" {count}→{}", measure.target),
                    None => format!(" →{}", measure.target),
                };
                spans.push(Span::styled(progress, theme.accent()));
            } else if campaign.idle {
                spans.push(Span::styled(" idle", theme.fail()));
            }
            Line::from(spans)
        }
        NodeKind::Principle(id) => {
            let Some(principle) = find_principle(&app.page, id) else {
                return Line::from(vec![cursor, Span::raw(id.clone())]);
            };
            let caret = if !row.collapsible {
                "· "
            } else if row.expanded {
                "▾ "
            } else {
                "▸ "
            };
            let tally = principle_tally(&app.page, principle);
            let mut spans = vec![cursor, Span::styled(caret, theme.dim())];
            if principle.lifecycle != "accepted" {
                spans.push(Span::styled("Δ ", theme.delta()));
            }
            if let Some(category) = &principle.category {
                spans.push(Span::styled(format!("[{category}] "), theme.dim()));
            }
            let badge = format_tally(&tally);
            let reserve = 8 + principle.category.as_ref().map_or(0, |c| c.len() + 3) + badge.len();
            spans.push(Span::styled(
                truncate(&principle.statement, max_width.saturating_sub(reserve)),
                text_style,
            ));
            spans.push(Span::styled(
                format!(" {badge}"),
                if tally.failing > 0 {
                    theme.fail()
                } else {
                    theme.dim()
                },
            ));
            Line::from(spans)
        }
        NodeKind::UnlinkedGroup => {
            let caret = if row.expanded { "▾ " } else { "▸ " };
            Line::from(vec![
                cursor,
                Span::styled(caret, theme.dim()),
                Span::styled("Unlinked rules", text_style),
            ])
        }
        NodeKind::Rule(id) => {
            let Some(rule) = find_rule(&app.page, id) else {
                return Line::from(vec![cursor, Span::raw(id.clone())]);
            };
            let (glyph, glyph_style) = proof_glyph(rule, theme);
            let strength_tag = match rule.strength {
                "must" => "must".to_string(),
                "tolerate" => format!("tol≤{}", rule.tolerated.unwrap_or(0)),
                _ => "should".to_string(),
            };
            let strength_style = if rule.strength == "must" {
                theme.accent()
            } else {
                theme.dim()
            };
            let kind_tag = if rule.validation == "soft" {
                "rubric"
            } else {
                rule.check.kind
            };
            let mut spans = vec![
                cursor,
                Span::styled(format!("  {}", row.prefix), theme.hairline()),
                Span::styled(format!("{glyph} "), glyph_style),
            ];
            if rule.lifecycle != "accepted" {
                spans.push(Span::styled("Δ ", theme.delta()));
            }
            let tail = format!("  {strength_tag} · {kind_tag}");
            spans.push(Span::styled(
                truncate(&rule.statement, max_width.saturating_sub(tail.len() + 8)),
                text_style,
            ));
            spans.push(Span::styled(format!("  {strength_tag}"), strength_style));
            spans.push(Span::styled(format!(" · {kind_tag}"), theme.dim()));
            Line::from(spans)
        }
        NodeKind::RetiredGroup => {
            let caret = if row.expanded { "▾ " } else { "▸ " };
            Line::from(vec![
                cursor,
                Span::styled(caret, theme.dim()),
                Span::styled(format!("Retired ({})", app.page.retired.len()), theme.dim()),
            ])
        }
        NodeKind::Retired(id) => Line::from(vec![
            cursor,
            Span::styled(format!("  {}", row.prefix), theme.hairline()),
            Span::styled(id.clone(), theme.struck()),
        ]),
        NodeKind::ChangelogGroup => {
            let caret = if row.expanded { "▾ " } else { "▸ " };
            Line::from(vec![
                cursor,
                Span::styled(caret, theme.dim()),
                Span::styled(
                    format!("Changelog ({})", app.page.history.len()),
                    theme.dim(),
                ),
            ])
        }
        NodeKind::Commit(commit) => {
            let entry = app.page.history.iter().find(|h| h.commit == *commit);
            let label = entry.map_or_else(
                || commit[..commit.len().min(7)].to_string(),
                |h| format!("{}  {}", short_day(&h.at), h.subject),
            );
            Line::from(vec![
                cursor,
                Span::styled(format!("  {}", row.prefix), theme.hairline()),
                Span::styled(truncate(&label, max_width.saturating_sub(8)), text_style),
            ])
        }
    }
}

fn draw_detail(frame: &mut Frame, area: Rect, app: &App) {
    let padded = Rect {
        x: area.x.saturating_add(1),
        y: area.y,
        width: area.width.saturating_sub(2),
        height: area.height,
    };
    let lines = match app.selected_node() {
        Some(NodeKind::Purpose) => purpose_detail(app),
        Some(NodeKind::Campaign(id)) => app
            .page
            .campaigns
            .iter()
            .find(|c| c.id == *id)
            .map(|c| campaign_detail(app, c))
            .unwrap_or_default(),
        Some(NodeKind::Principle(id)) => find_principle(&app.page, id)
            .map(|p| principle_detail(app, p))
            .unwrap_or_default(),
        Some(NodeKind::Rule(id)) => find_rule(&app.page, id)
            .map(|r| rule_detail(app, r))
            .unwrap_or_default(),
        Some(NodeKind::UnlinkedGroup) => vec![
            Line::from(Span::styled("UNLINKED RULES", app.theme.bold())),
            Line::from(""),
            Line::from(Span::styled(
                "These rules serve no named principle yet. Select a rule and press v to link it to a principle.",
                app.theme.fg(),
            )),
        ],
        Some(NodeKind::RetiredGroup) => vec![
            Line::from(Span::styled("RETIRED ENTRIES", app.theme.bold())),
            Line::from(""),
            Line::from(Span::styled(
                "Retired rules and principles stay on record with their reason. Press Enter or Space to expand.",
                app.theme.dim(),
            )),
        ],
        Some(NodeKind::Retired(id)) => retired_detail(app, id),
        Some(NodeKind::ChangelogGroup) => vec![
            Line::from(Span::styled("CHANGELOG", app.theme.bold())),
            Line::from(""),
            Line::from(Span::styled(
                "Every commit that touched whetstone/rulebook.json, newest first. Press Enter or Space to expand.",
                app.theme.dim(),
            )),
        ],
        Some(NodeKind::Commit(commit)) => commit_detail(app, commit),
        None => vec![Line::from(Span::styled(
            "Select an entry in the tree.",
            app.theme.dim(),
        ))],
    };

    let paragraph = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((app.detail_scroll, 0));
    frame.render_widget(paragraph, padded);
}

fn purpose_detail(app: &App) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let mut lines = vec![
        Line::from(Span::styled("PURPOSE", theme.accent_bold())),
        Line::from(""),
    ];
    if let Some(purpose) = app.page.purpose.as_ref().or(app.page.mission.as_ref()) {
        lines.push(Line::from(Span::styled(
            purpose.statement.clone(),
            theme.bold(),
        )));
        if let Some(why) = &purpose.rationale {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled("WHY", theme.dim())));
            lines.push(Line::from(Span::styled(why.clone(), theme.fg())));
        }
    } else {
        lines.push(Line::from(Span::styled(
            "No purpose is set yet. Press e or n to draft one.",
            theme.dim(),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "TRICKLE-DOWN OVERVIEW",
        theme.dim(),
    )));
    lines.push(Line::from(Span::styled(
        format!(
            "Campaigns: {} · Categories: {} · Principles: {} · Rules: {}",
            app.page.campaigns.len(),
            app.page.categories.len(),
            app.page.principles.len(),
            app.page.header.counts.rules,
        ),
        theme.fg(),
    )));
    if !app.page.categories.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("CATEGORIES", theme.dim())));
        for category in &app.page.categories {
            let owner = category
                .owner
                .as_deref()
                .map(|o| format!(" · {o}"))
                .unwrap_or_default();
            lines.push(Line::from(vec![
                Span::styled(format!("  [{}]{owner}", category.id), theme.bold()),
                Span::styled(
                    format!("  ({} principle(s))", category.principles.len()),
                    theme.dim(),
                ),
            ]));
        }
    }
    if app.show_details {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("DETAILS (d to hide)", theme.dim())));
        lines.push(Line::from(Span::styled(
            "  wh explain purpose",
            theme.code(),
        )));
    }
    lines
}

fn campaign_detail(app: &App, campaign: &CampaignView) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let active_filter = app.filter.campaign.as_deref() == Some(campaign.id.as_str());
    let mut lines = vec![
        Line::from(vec![
            Span::styled("CAMPAIGN  ", theme.accent_bold()),
            Span::styled(campaign.status.to_uppercase(), theme.dim()),
            if active_filter {
                Span::styled("  · FILTERING TREE (Space to clear)", theme.accent())
            } else {
                Span::styled("  · press Space to filter tree", theme.dim())
            },
        ]),
        Line::from(""),
        Line::from(Span::styled(campaign.statement.clone(), theme.bold())),
        Line::from(""),
        Line::from(Span::styled("WHY", theme.dim())),
        Line::from(Span::styled(campaign.why.clone(), theme.fg())),
    ];
    if !campaign.measures.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("MEASURES", theme.dim())));
        for measure in &campaign.measures {
            let current = measure
                .count
                .map_or_else(|| "no count".into(), |c| c.to_string());
            let met = match measure.met {
                Some(true) => "  ✓ met",
                Some(false) => "  in progress",
                None => "",
            };
            lines.push(Line::from(vec![
                Span::styled(format!("  {}  ", measure.rule), theme.code()),
                Span::styled(format!("{current} → {}{met}", measure.target), theme.bold()),
            ]));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled("SERVED BY", theme.dim())));
    if campaign.idle {
        lines.push(Line::from(Span::styled(
            "  ! Nothing serves this campaign yet.",
            theme.fail(),
        )));
    } else {
        for principle_id in &campaign.principles {
            let label = find_principle(&app.page, principle_id)
                .map(|p| p.statement.as_str())
                .unwrap_or(principle_id.as_str());
            lines.push(Line::from(vec![
                Span::styled("  principle  ", theme.dim()),
                Span::styled(label.to_string(), theme.fg()),
            ]));
        }
        for rule_id in &campaign.rules {
            let label = find_rule(&app.page, rule_id)
                .map(|r| r.statement.as_str())
                .unwrap_or(rule_id.as_str());
            lines.push(Line::from(vec![
                Span::styled("  rule       ", theme.dim()),
                Span::styled(label.to_string(), theme.fg()),
            ]));
        }
    }
    if app.show_details {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("DETAILS (d to hide)", theme.dim())));
        lines.push(Line::from(Span::styled(
            format!("  id: {}", campaign.id),
            theme.dim(),
        )));
        for command in campaign.commands.values() {
            lines.push(Line::from(Span::styled(
                format!("  {command}"),
                theme.code(),
            )));
        }
    }
    lines
}

fn principle_detail(app: &App, principle: &PrincipleView) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let tally = principle_tally(&app.page, principle);
    let mut header = vec![Span::styled("PRINCIPLE", theme.accent_bold())];
    if let Some(category) = &principle.category {
        header.push(Span::styled(format!("  [{category}]"), theme.bold()));
    }
    if let Some(owner) = &principle.owner {
        header.push(Span::styled(format!(" · {owner}"), theme.dim()));
    }
    if let Some(campaign) = &principle.campaign {
        header.push(Span::styled(format!("  → {campaign}"), theme.dim()));
    }

    let mut lines = vec![
        Line::from(header),
        Line::from(""),
        Line::from(Span::styled(principle.statement.clone(), theme.bold())),
    ];
    if let Some(why) = &principle.rationale {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("WHY", theme.dim())));
        lines.push(Line::from(Span::styled(why.clone(), theme.fg())));
    }
    if !principle.yields_to.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("YIELDS TO", theme.dim())));
        for yielded in &principle.yields_to {
            lines.push(Line::from(vec![
                Span::styled(format!("  {}  ", yielded.principle), theme.bold()),
                Span::styled(yielded.reason.clone(), theme.fg()),
            ]));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("COVERAGE  ", theme.dim()),
        Span::styled(format_tally(&tally), theme.bold()),
    ]));
    if principle.served_by.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("  ! No rule serves this yet. {}", principle.hint),
            theme.fail(),
        )));
        if app.editable() {
            lines.push(Line::from(Span::styled(
                "  Press n to draft a hard rule or soft rubric serving this principle.",
                theme.dim(),
            )));
        }
    } else {
        for rule_id in &principle.served_by {
            if let Some(rule) = find_rule(&app.page, rule_id) {
                let (glyph, glyph_style) = proof_glyph(rule, theme);
                lines.push(Line::from(vec![
                    Span::styled("  ", theme.dim()),
                    Span::styled(format!("{glyph} "), glyph_style),
                    Span::styled(rule.statement.clone(), theme.fg()),
                    Span::styled(
                        format!("  ({} · {})", rule.strength, rule.validation),
                        theme.dim(),
                    ),
                ]));
            }
        }
    }
    if app.show_details {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("DETAILS (d to hide)", theme.dim())));
        lines.push(Line::from(Span::styled(
            format!("  id: {} · source: {}", principle.id, principle.source),
            theme.dim(),
        )));
        for command in principle.commands.values() {
            lines.push(Line::from(Span::styled(
                format!("  {command}"),
                theme.code(),
            )));
        }
    }
    lines
}

fn rule_detail(app: &App, rule: &RuleView) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let mut lines = Vec::new();

    // 1. Statement + Revision delta
    let mut title = vec![Span::styled(rule.statement.clone(), theme.bold())];
    if rule.lifecycle != "accepted" {
        title.push(Span::styled("  Δ drafted", theme.delta()));
    }
    lines.push(Line::from(title));
    lines.push(Line::from(""));

    // 2. Two-Axis Gate + Validation Line (never conflating strength & hard/soft)
    let gate_text = match rule.strength {
        "must" => "MUST (blocks gate)".to_string(),
        "tolerate" => format!(
            "TOLERATE ≤ {} (blocks rises above count)",
            rule.tolerated.unwrap_or(0)
        ),
        _ => "SHOULD (reports; never blocks)".to_string(),
    };
    let gate_style = if rule.strength == "must" {
        theme.accent_bold()
    } else {
        theme.bold()
    };
    lines.push(Line::from(vec![
        Span::styled("GATE        ", theme.dim()),
        Span::styled(gate_text, gate_style),
    ]));

    let (glyph, glyph_style) = proof_glyph(rule, theme);
    let proof_label = rule
        .proof
        .as_ref()
        .map_or("not run", |p| proof_state_label(p.state));
    if rule.validation == "soft" {
        let count = rule.rubric.as_ref().map_or(0, |r| r.criteria.len());
        lines.push(Line::from(vec![
            Span::styled("VALIDATION  ", theme.dim()),
            Span::styled(format!("SOFT RUBRIC ({count} criteria)  "), theme.bold()),
            Span::styled(format!("{glyph} {proof_label}"), glyph_style),
        ]));
    } else {
        let stages = rule
            .stages
            .iter()
            .filter(|s| s.runs)
            .map(|s| s.label)
            .collect::<Vec<_>>()
            .join(" · ");
        let stages = if stages.is_empty() {
            "manual".to_string()
        } else {
            stages
        };
        lines.push(Line::from(vec![
            Span::styled("VALIDATION  ", theme.dim()),
            Span::styled(format!("HARD · {}  ", rule.check.kind), theme.bold()),
            Span::styled(format!("[{stages}]  "), theme.dim()),
            Span::styled(format!("{glyph} {proof_label}"), glyph_style),
        ]));
    }

    // 3. Why
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled("WHY", theme.dim())));
    lines.push(Line::from(Span::styled(rule.rationale.clone(), theme.fg())));

    // 4. How it validates (Hard command/query OR Soft rubric criteria)
    lines.push(Line::from(""));
    if let Some(rubric) = &rule.rubric {
        lines.push(Line::from(vec![
            Span::styled("RUBRIC  ", theme.dim()),
            Span::styled(format!("judges {}", rubric.scope), theme.bold()),
        ]));
        for (index, criterion) in rubric.criteria.iter().enumerate() {
            lines.push(Line::from(""));
            lines.push(Line::from(vec![
                Span::styled(format!("  {}. ", index + 1), theme.accent_bold()),
                Span::styled(criterion.question.clone(), theme.bold()),
            ]));
            for example in &criterion.examples {
                let tag = if example.expected == "flag" {
                    Span::styled("     flag: ", theme.fail())
                } else {
                    Span::styled("     pass: ", theme.dim())
                };
                let snippet = example.input.lines().next().unwrap_or_default().trim();
                lines.push(Line::from(vec![
                    tag,
                    Span::styled(snippet.to_string(), theme.code()),
                    Span::styled(format!("  — {}", example.reason), theme.dim()),
                ]));
            }
            if let Some(unsure) = &criterion.unsure {
                lines.push(Line::from(vec![
                    Span::styled("     unsure: ", theme.dim()),
                    Span::styled(unsure.clone(), theme.dim()),
                ]));
            }
        }
    } else {
        let lang = rule
            .check
            .language
            .as_deref()
            .map(|l| format!(" ({l})"))
            .unwrap_or_default();
        lines.push(Line::from(Span::styled(
            format!("CHECKED BY  {}{lang}", rule.check.label),
            theme.dim(),
        )));
        lines.push(Line::from(Span::styled(
            format!("  {}", rule.check.command),
            theme.code(),
        )));

        // Proof & examples summary
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("PROOF & EXAMPLES  ", theme.dim()),
            Span::styled(
                rule.proof
                    .as_ref()
                    .map(|p| p.summary.clone())
                    .unwrap_or_else(|| "Run f to check fixtures.".into()),
                theme.fg(),
            ),
        ]));
        if let Some(proof) = &rule.proof {
            for example in &proof.examples {
                let expected = if example.expected == crate::domain::ExampleVerdict::Flag {
                    "must flag"
                } else {
                    "must pass"
                };
                let (mark, mark_style) = if example.holds {
                    ("✓", theme.proven())
                } else {
                    ("✗", theme.fail())
                };
                let loc = example
                    .path
                    .as_deref()
                    .or(example.fixture.as_deref())
                    .map(|p| format!(" [{p}]"))
                    .unwrap_or_default();
                lines.push(Line::from(vec![
                    Span::styled(format!("  {mark} "), mark_style),
                    Span::styled(format!("{expected}{loc}: "), theme.dim()),
                    Span::styled(example.reason.clone(), theme.fg()),
                ]));
                if !example.holds && !example.detail.is_empty() {
                    lines.push(Line::from(Span::styled(
                        format!("    {}", example.detail),
                        theme.fail(),
                    )));
                }
            }
        }
    }

    // 5. Progressive Disclosure: Mechanical Details folded behind `d`
    lines.push(Line::from(""));
    let scope_summary = if rule.paths.is_empty() {
        "whole repo".to_string()
    } else {
        rule.paths.join(", ")
    };
    if !app.show_details {
        lines.push(Line::from(vec![
            Span::styled("▸ Details (press d): ", theme.dim()),
            Span::styled(
                format!(
                    "{scope_summary} · {} · {} · P{} · {} commit(s)",
                    rule.mode,
                    rule.sweep.class,
                    rule.sweep.priority,
                    rule.history.len()
                ),
                theme.dim(),
            ),
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            "▾ DETAILS (press d to fold)",
            theme.dim(),
        )));
        lines.push(Line::from(format!("  Applies to: {scope_summary}")));
        if !rule.exclude.is_empty() {
            lines.push(Line::from(format!(
                "  Except:     {}",
                rule.exclude.join(", ")
            )));
        }
        lines.push(Line::from(format!(
            "  Mode:       {} · Batch: {}",
            rule.mode,
            rule.batch.unwrap_or("one per flag")
        )));
        lines.push(Line::from(format!(
            "  Sweep:      {} (P{})",
            rule.sweep.label, rule.sweep.priority
        )));
        if let Some(serves) = &rule.serves {
            lines.push(Line::from(format!(
                "  Serves:     {} — {}",
                serves.id, serves.statement
            )));
        }
        if let Some(campaign) = &rule.campaign {
            lines.push(Line::from(format!("  Campaign:   {campaign}")));
        }
        lines.push(Line::from(format!(
            "  Id:         {} ({})",
            rule.id,
            &rule.digest[..rule.digest.len().min(12)]
        )));
        if !rule.history.is_empty() {
            lines.push(Line::from(Span::styled("  History:", theme.dim())));
            for event in rule.history.iter().take(5) {
                lines.push(Line::from(Span::styled(
                    format!(
                        "    {}  {}  {}  {}",
                        short_day(&event.at),
                        event.action,
                        event.author,
                        event.subject
                    ),
                    theme.dim(),
                )));
            }
        }
        lines.push(Line::from(Span::styled(
            "  Terminal commands:",
            theme.dim(),
        )));
        for command in rule.commands.values() {
            lines.push(Line::from(Span::styled(
                format!("    {command}"),
                theme.code(),
            )));
        }
    }

    lines
}

fn retired_detail(app: &App, id: &str) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let Some(entry) = app.page.retired.iter().find(|r| r.id == id) else {
        return Vec::new();
    };
    let mut lines = vec![
        Line::from(Span::styled("RETIRED", theme.dim())),
        Line::from(""),
        Line::from(Span::styled(entry.id.clone(), theme.struck())),
        Line::from(""),
        Line::from(Span::styled("REASON", theme.dim())),
        Line::from(Span::styled(entry.reason.clone(), theme.fg())),
    ];
    if let Some(when) = &entry.retired_in {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!(
                "Retired on {} by {} ({})",
                short_day(&when.at),
                when.author,
                &when.commit[..when.commit.len().min(7)]
            ),
            theme.dim(),
        )));
    }
    lines
}

fn commit_detail(app: &App, commit: &str) -> Vec<Line<'static>> {
    let theme = &app.theme;
    let Some(entry) = app.page.history.iter().find(|h| h.commit == commit) else {
        return Vec::new();
    };
    let mut lines = vec![
        Line::from(vec![
            Span::styled("COMMIT  ", theme.accent_bold()),
            Span::styled(entry.short.clone(), theme.code()),
            Span::styled(
                format!("  {} · {}", short_day(&entry.at), entry.author),
                theme.dim(),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled(entry.subject.clone(), theme.bold())),
        Line::from(Span::styled(entry.summary.clone(), theme.dim())),
        Line::from(""),
    ];
    append_diff_lines(&mut lines, &entry.changes, theme);
    lines
}

fn append_diff_lines(
    lines: &mut Vec<Line<'static>>,
    changes: &[EntryChange],
    theme: &super::theme::Theme,
) {
    for change in changes {
        lines.push(Line::from(vec![
            Span::styled(
                format!("{} ", change.action.to_uppercase()),
                theme.accent_bold(),
            ),
            Span::styled(change.id.clone(), theme.bold()),
        ]));
        for field in &change.fields {
            if let Some(before) = &field.before {
                lines.push(Line::from(vec![
                    Span::styled(format!("  - {}: ", field.field), theme.dim()),
                    Span::styled(before.clone(), theme.struck()),
                ]));
            }
            if let Some(after) = &field.after {
                lines.push(Line::from(vec![
                    Span::styled(format!("  + {}: ", field.field), theme.accent()),
                    Span::styled(after.clone(), theme.fg()),
                ]));
            }
        }
        if let Some(reason) = &change.reason {
            lines.push(Line::from(Span::styled(
                format!("    reason: {reason}"),
                theme.dim(),
            )));
        }
        lines.push(Line::from(""));
    }
}

fn draw_setup(frame: &mut Frame, area: Rect, app: &App) {
    let Some(setup) = &app.page.setup else {
        return;
    };
    let theme = &app.theme;
    let mut lines = vec![
        Line::from(Span::styled("SETUP — FIRST RULEBOOK", theme.accent_bold())),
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
        y: area.y.saturating_add(1),
        width: area.width.saturating_sub(4),
        height: area.height.saturating_sub(1),
    };
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), padded);
}

fn draw_search_bar(frame: &mut Frame, header_area: Rect, app: &App) {
    let bar = Rect {
        x: header_area.x,
        y: header_area.y.saturating_add(1),
        width: header_area.width,
        height: 1,
    };
    frame.render_widget(Clear, bar);
    let line = Line::from(vec![
        Span::styled("/ ", app.theme.accent_bold()),
        Span::styled(app.filter.query.clone(), app.theme.bold()),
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
    if !pending.message.body.is_empty() {
        for body_line in pending.message.body.lines() {
            lines.push(Line::from(Span::styled(
                format!("  {body_line}"),
                theme.dim(),
            )));
        }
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
        "↑↓ move · Enter jump to record · Esc close",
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
    let rect = centered_rect(area, 74, 72);
    frame.render_widget(Clear, rect);
    let theme = &app.theme;
    let block = Block::default()
        .title(Span::styled(" Keymap ", theme.accent_bold()))
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(theme.hairline());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let rows = [
        ("↑↓ / j k", "Move selection (or scroll reading sheet)"),
        ("←→ / h l", "Collapse / expand principle or group"),
        ("Enter / Tab", "Focus reading sheet / switch pane"),
        ("Space", "Filter tree by selected Campaign, or toggle fold"),
        (
            "d",
            "Toggle mechanical details (paths, sweep, history, wh commands)",
        ),
        ("/  ·  c", "Live search filter · cycle Category filter"),
        (
            "p  ·  !",
            "Pending changes (Accept / Withdraw) · To fix diagnostics",
        ),
        ("f", "Run wh check --fixtures live on selected rule"),
        (
            "s  ·  v",
            "Change gate strength (must/tolerate/should) · link principle",
        ),
        (
            "e  ·  n  ·  r",
            "Edit in $EDITOR · draft new entry/rubric · retire",
        ),
        (
            "R  ·  Esc  ·  q",
            "Reload from disk · clear filter/overlay · quit",
        ),
    ];
    let mut lines = rows
        .iter()
        .map(|(keys, desc)| {
            Line::from(vec![
                Span::styled(format!("  {keys:<16}"), theme.key()),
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

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let hints: Vec<(&str, &str)> = if app.in_setup() {
        vec![
            ("↑↓", "move"),
            ("Enter", "act"),
            ("a", "accept"),
            ("Esc", "rulebook"),
            ("q", "quit"),
        ]
    } else if app.editable() {
        vec![
            ("↑↓", "move"),
            ("d", if app.show_details { "less" } else { "details" }),
            ("f", "fixtures"),
            ("s", "strength"),
            ("e", "edit"),
            ("n", "new"),
            ("p", "pending"),
            ("!", "to fix"),
            ("/", "filter"),
            ("?", "help"),
            ("q", "quit"),
        ]
    } else {
        vec![
            ("↑↓", "move"),
            ("Enter", "inspect"),
            ("d", if app.show_details { "less" } else { "details" }),
            ("f", "fixtures"),
            ("p", "pending"),
            ("!", "to fix"),
            ("/", "filter"),
            ("?", "help"),
            ("q", "quit"),
        ]
    };
    let mut spans = Vec::new();
    for (idx, (key, label)) in hints.into_iter().enumerate() {
        if idx > 0 {
            spans.push(Span::styled(" · ", theme.dim()));
        }
        spans.push(Span::styled(key, theme.key()));
        spans.push(Span::styled(format!(" {label}"), theme.dim()));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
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

fn format_tally(tally: &super::tree::PrincipleTally) -> String {
    let mut parts = Vec::new();
    if tally.mechanical_total > 0 {
        parts.push(format!(
            "{}/{} proven",
            tally.mechanical_proven, tally.mechanical_total
        ));
    }
    if tally.failing > 0 {
        parts.push(format!("{} failing", tally.failing));
    }
    if tally.rubrics > 0 {
        parts.push(format!(
            "{} {}",
            tally.rubrics,
            if tally.rubrics == 1 {
                "rubric"
            } else {
                "rubrics"
            }
        ));
    }
    if parts.is_empty() {
        "no rule".into()
    } else {
        parts.join(" · ")
    }
}

fn proof_glyph(
    rule: &RuleView,
    theme: &super::theme::Theme,
) -> (&'static str, ratatui::style::Style) {
    if rule.validation == "soft" {
        return ("◆", theme.dim());
    }
    match rule.proof.as_ref().map(|p| p.state) {
        Some(ProofState::Proven) => ("✓", theme.proven()),
        Some(ProofState::Failing) => ("✗", theme.fail()),
        Some(ProofState::Unknown) => ("?", theme.fail()),
        Some(ProofState::JudgedByHost) => ("◆", theme.dim()),
        Some(ProofState::NoEvidence | ProofState::NotRun) | None => ("○", theme.dim()),
    }
}

fn proof_state_label(state: ProofState) -> &'static str {
    match state {
        ProofState::Proven => "PROVEN",
        ProofState::Failing => "FAILING",
        ProofState::NoEvidence => "NO EVIDENCE",
        ProofState::Unknown => "UNKNOWN",
        ProofState::NotRun => "NOT RUN",
        ProofState::JudgedByHost => "JUDGED BY HOST",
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
