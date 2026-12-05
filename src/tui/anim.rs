//! SOTA terminal motion engine for the Whetstone Notebook TUI:
//! - Isometric Whetstone half-block logo with calm honing-edge light glint
//! - `outExpo` page-turn slide & hairline-plotting transitions
//! - Signature `commit -> push -> CI` gate-pass stage sweep on hard rule pages
//! - Deterministic `settled()` state for `TestBackend` snapshots & `NO_COLOR`

use std::time::{Duration, Instant};

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use super::theme::Theme;

/// Page-turn transition direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnDir {
    Forward,
    Back,
}

/// Self-contained animation clock for the TUI.
#[derive(Debug, Clone)]
pub struct Animator {
    started: Instant,
    turn_started: Instant,
    turn_dir: TurnDir,
    turn_duration: Duration,
    /// Fixed deterministic progress for tests (disables wall-clock drift).
    frozen: Option<f32>,
}

impl Animator {
    pub fn live() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            turn_started: now,
            turn_dir: TurnDir::Forward,
            turn_duration: Duration::from_millis(260),
            frozen: None,
        }
    }

    /// Fully settled, zero-jitter animator for deterministic `TestBackend` tests.
    pub fn settled() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            turn_started: now,
            turn_dir: TurnDir::Forward,
            turn_duration: Duration::from_millis(260),
            frozen: Some(1.0),
        }
    }

    /// Trigger a directional page turn animation.
    pub fn trigger_turn(&mut self, dir: TurnDir) {
        if self.frozen.is_some() {
            return;
        }
        self.turn_started = Instant::now();
        self.turn_dir = dir;
    }

    pub fn turn_dir(&self) -> TurnDir {
        self.turn_dir
    }

    /// Normalized linear progress `0.0..=1.0` of the current page turn.
    pub fn turn_raw(&self) -> f32 {
        if let Some(p) = self.frozen {
            return p;
        }
        let secs = self.turn_started.elapsed().as_secs_f32();
        let dur = self.turn_duration.as_secs_f32().max(0.001);
        (secs / dur).clamp(0.0, 1.0)
    }

    /// Smooth `outExpo` eased progress (`0.0..=1.0`) for plotting & slides.
    pub fn turn_eased(&self) -> f32 {
        ease_out_expo(self.turn_raw())
    }

    /// Longer 460ms progress for the `commit -> push -> CI` gate-pass sweep.
    pub fn gate_pass_progress(&self) -> f32 {
        if let Some(p) = self.frozen {
            return p;
        }
        let secs = self.turn_started.elapsed().as_secs_f32();
        (secs / 0.46).clamp(0.0, 1.0)
    }

    /// Continuous elapsed seconds for the calm logo glint wave.
    pub fn elapsed_secs(&self) -> f32 {
        if self.frozen.is_some() {
            return 1.25;
        }
        self.started.elapsed().as_secs_f32()
    }

    /// Whether a fast 30fps tick is needed right now (active turn/sweep or
    /// active honing glint window); lets the event loop stay low-CPU at rest.
    pub fn needs_fast_tick(&self) -> bool {
        if self.frozen.is_some() {
            return false;
        }
        if self.gate_pass_progress() < 1.0 {
            return true;
        }
        // Glint sweeps across the stone for 0.9s out of every 3.6s cycle.
        let phase = self.elapsed_secs() % 3.6;
        phase < 1.05
    }

    /// Suggested poll interval for the terminal event loop.
    pub fn poll_interval(&self) -> Duration {
        if self.needs_fast_tick() {
            Duration::from_millis(33)
        } else {
            Duration::from_millis(120)
        }
    }

    /// Horizontal lead padding in columns during a page turn (glides to 0).
    pub fn turn_offset_cols(&self) -> usize {
        let remain = 1.0 - self.turn_eased();
        let cols = (remain * 4.0).round() as usize;
        match self.turn_dir {
            TurnDir::Forward => cols,
            TurnDir::Back => 0,
        }
    }

    /// How many columns of a horizontal hairline of `full_width` have plotted.
    pub fn plotted_rule_width(&self, full_width: usize) -> usize {
        let p = self.turn_eased();
        ((full_width as f32) * p)
            .round()
            .clamp(0.0, full_width as f32) as usize
    }

    /// Staggered row reveal count so lines cascade crisply over ~200ms.
    pub fn row_visible(&self, row_index: usize) -> bool {
        if self.frozen.is_some() {
            return true;
        }
        let t = self.turn_raw();
        if t >= 0.85 {
            return true;
        }
        let threshold = (row_index as f32) * 0.035;
        t >= threshold
    }
}

pub fn ease_out_expo(t: f32) -> f32 {
    if t >= 1.0 {
        1.0
    } else if t <= 0.0 {
        0.0
    } else {
        1.0 - 2.0_f32.powf(-10.0 * t)
    }
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let t = t.clamp(0.0, 1.0);
    (a as f32 + (b as f32 - a as f32) * t).round() as u8
}

fn lerp_rgb(from: (u8, u8, u8), to: (u8, u8, u8), t: f32) -> Color {
    Color::Rgb(
        lerp_u8(from.0, to.0, t),
        lerp_u8(from.1, to.1, t),
        lerp_u8(from.2, to.2, t),
    )
}

/// Isometric Whetstone mark rendered in crisp Unicode half-blocks (`▄`, `▀`, `█`)
/// with a gentle specular honing glint sweeping across its orange top bevel.
///
/// 5 rows tall × 14 cols wide:
/// - Top facet: bright Whetstone orange `#e66c3a` with travelling glint `#ffc499`
/// - Left bevel: deeper struck orange `#c2410c`
/// - Right bevel: warm mid orange `#d95f2d`
/// - Base plinth: crisp ink (`Color::Reset` / charcoal `#38342e`)
pub fn render_stone_logo(anim: &Animator, theme: &Theme) -> Vec<Line<'static>> {
    // 5 rows × 14 columns pixel/facet map:
    // '.' = empty, 'T' = top facet, 'L' = left facet, 'R' = right facet, 'B' = dark base
    const GRID: [&str; 5] = [
        "....▄▄██▄▄....",
        "..▄████████▄..",
        ".▐LLLLLLRRRR▌.",
        "..▀BBBBBBBB▀..",
        "....▀▀▀▀▀▀....",
    ];
    // Facet identity per cell for rich 3-tone isometric shading.
    const FACETS: [&str; 5] = [
        "....TTTTTT....",
        "..TTTTTTTTTT..",
        ".LLLLLLLRRRRR.",
        "..BBBBBBBBBB..",
        "....BBBBBB....",
    ];

    // Startup gentle reveal (0..0.35s) + periodic honing glint sweep (every 3.6s).
    let elapsed = anim.elapsed_secs();
    let cycle = elapsed % 3.6;
    // Glint center moves from x = -2 to x = 16 during the first 0.95s of each cycle.
    let glint_x = if cycle < 0.95 {
        Some(-2.0 + (cycle / 0.95) * 18.0)
    } else {
        None
    };

    let top_base = (230, 108, 58); // #e66c3a
    let top_glint = (255, 206, 168); // warm specular edge
    let left_base = (194, 65, 12); // #c2410c
    let right_base = (217, 95, 45); // #d95f2d
    let base_plinth = (96, 90, 82); // neutral stone base (works light & dark)

    let mut lines = Vec::with_capacity(GRID.len());
    for (row_idx, (glyphs, facets)) in GRID.iter().zip(FACETS.iter()).enumerate() {
        let mut spans = Vec::new();
        for (col_idx, (ch, facet)) in glyphs.chars().zip(facets.chars()).enumerate() {
            if ch == '.' {
                spans.push(Span::raw(" "));
                continue;
            }
            let glyph = match ch {
                'L' | 'R' | 'B' => '█',
                other => other,
            };
            let style = if !theme.color {
                match facet {
                    'T' => Style::default()
                        .fg(Color::Reset)
                        .add_modifier(Modifier::BOLD),
                    'L' | 'R' => Style::default().fg(Color::Reset),
                    _ => Style::default()
                        .fg(Color::Reset)
                        .add_modifier(Modifier::DIM),
                }
            } else {
                // Compute diagonal glint intensity across the top & right facets.
                let shimmer = glint_x
                    .map(|gx| {
                        let diag = col_idx as f32 + (row_idx as f32 * 1.4);
                        let dist = (diag - gx).abs();
                        if dist < 2.4 {
                            let u = 1.0 - (dist / 2.4);
                            u * u
                        } else {
                            0.0
                        }
                    })
                    .unwrap_or(0.0);
                let color = match facet {
                    'T' => lerp_rgb(top_base, top_glint, shimmer * 0.85),
                    'L' => lerp_rgb(left_base, top_base, shimmer * 0.45),
                    'R' => lerp_rgb(right_base, top_glint, shimmer * 0.55),
                    _ => Color::Rgb(base_plinth.0, base_plinth.1, base_plinth.2),
                };
                Style::default().fg(color)
            };
            spans.push(Span::styled(glyph.to_string(), style));
        }
        lines.push(Line::from(spans));
    }
    lines
}

/// Render the signature `commit · push · CI` stage sweep line for hard rules.
/// As `progress` moves from `0.0 -> 1.0`, each stage lights up in sequence
/// with a plotting orange underline beneath it.
pub fn render_gate_pass_stages(
    stages: &[(bool, &str)],
    anim: &Animator,
    theme: &Theme,
) -> (Line<'static>, Line<'static>) {
    let p = ease_out_expo(anim.gate_pass_progress());
    let mut stage_spans = Vec::new();
    let thresholds = [0.22_f32, 0.52_f32, 0.82_f32];
    let mut total_width = 0usize;

    for (idx, (runs, label)) in stages.iter().enumerate() {
        if idx > 0 {
            stage_spans.push(Span::styled("   ", theme.dim()));
            total_width += 3;
        }
        let lit = *runs && p >= *thresholds.get(idx).unwrap_or(&0.0);
        let box_glyph = if lit { "■ " } else { "□ " };
        let box_style = if lit {
            theme.accent_bold()
        } else {
            theme.dim()
        };
        let text_style = if lit { theme.bold() } else { theme.dim() };
        stage_spans.push(Span::styled(box_glyph, box_style));
        stage_spans.push(Span::styled(label.to_uppercase(), text_style));
        total_width += 2 + label.chars().count();
    }

    // Subtle orange sweep underline that draws across during the sweep and
    // settles to a quiet dim hairline once complete.
    let sweep_line = if p < 0.99 {
        let lit_cols = ((total_width as f32) * p).round() as usize;
        let rem_cols = total_width.saturating_sub(lit_cols);
        Line::from(vec![
            Span::styled("─".repeat(lit_cols), theme.accent()),
            Span::styled("─".repeat(rem_cols), theme.hairline()),
        ])
    } else {
        Line::from(Span::styled("─".repeat(total_width), theme.hairline()))
    };

    (Line::from(stage_spans), sweep_line)
}
