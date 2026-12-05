//! Terminal motion engine for `wh dash`:
//! - 4-row × 7-column (`1.05:1` square) isometric diamond Whetstone logo in
//!   true-color half-blocks (`▀`, `▄`, `█`) with a calm specular honing glint
//! - Continuous full-circle revolving campaign ticker
//! - `outExpo` hairline plotting and `Commit -> Push -> CI` gate-pass sweep
//! - Deterministic `settled()` state for `TestBackend` snapshots & `NO_COLOR`

use std::time::{Duration, Instant};

use ratatui::style::{Color, Style};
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
            turn_duration: Duration::from_millis(240),
            frozen: None,
        }
    }

    /// Fully settled, zero-jitter animator for deterministic `TestBackend` tests.
    pub fn settled() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            turn_started: now,
            turn_duration: Duration::from_millis(240),
            frozen: Some(1.0),
        }
    }

    /// Trigger a directional page transition (plots dividers & runs gate sweep).
    pub fn trigger_turn(&mut self, _dir: TurnDir) {
        if self.frozen.is_some() {
            return;
        }
        self.turn_started = Instant::now();
    }

    /// Normalized linear progress `0.0..=1.0` of the current page transition.
    pub fn turn_raw(&self) -> f32 {
        if let Some(p) = self.frozen {
            return p;
        }
        let secs = self.turn_started.elapsed().as_secs_f32();
        let dur = self.turn_duration.as_secs_f32().max(0.001);
        (secs / dur).clamp(0.0, 1.0)
    }

    /// Smooth `outExpo` eased progress (`0.0..=1.0`) for plotting dividers.
    pub fn turn_eased(&self) -> f32 {
        ease_out_expo(self.turn_raw())
    }

    /// Longer 460ms progress for the `Commit -> Push -> CI` gate-pass sweep.
    pub fn gate_pass_progress(&self) -> f32 {
        if let Some(p) = self.frozen {
            return p;
        }
        let secs = self.turn_started.elapsed().as_secs_f32();
        (secs / 0.46).clamp(0.0, 1.0)
    }

    /// Continuous elapsed seconds for the logo glint and revolving campaign ticker.
    pub fn elapsed_secs(&self) -> f32 {
        if self.frozen.is_some() {
            return 0.0;
        }
        self.started.elapsed().as_secs_f32()
    }

    /// Whether a fast 30fps tick is needed right now (active turn/sweep or
    /// active honing glint window); stays low-CPU at rest.
    pub fn needs_fast_tick(&self) -> bool {
        if self.frozen.is_some() {
            return false;
        }
        if self.gate_pass_progress() < 1.0 {
            return true;
        }
        // Glint sweeps across the diamond for 0.9s out of every 3.4s cycle.
        let phase = self.elapsed_secs() % 3.4;
        phase < 1.0
    }

    /// Suggested poll interval for the terminal event loop.
    pub fn poll_interval(&self, has_ticker: bool) -> Duration {
        if self.needs_fast_tick() {
            Duration::from_millis(33)
        } else if has_ticker {
            Duration::from_millis(130)
        } else {
            Duration::from_millis(160)
        }
    }

    /// How many columns of a horizontal hairline of `full_width` have plotted.
    pub fn plotted_rule_width(&self, full_width: usize) -> usize {
        let p = self.turn_eased();
        ((full_width as f32) * p)
            .round()
            .clamp(0.0, full_width as f32) as usize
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

/// 4-row × 7-column (`1.05:1` square) isometric diamond Whetstone mark
/// rendered in paired true-color half-blocks (`▀`, `▄`, `█`), faithful to
/// the original `favicon.svg` 3-tone orange diamond over an ink V-chevron:
/// - `T`: top face `#e66c3a` with travelling honing glint `#ffd2ae`
/// - `L`: left bevel `#c2410c`
/// - `R`: right bevel `#d95f2d`
/// - `B`: V-chevron base in `Color::Reset` (auto-adapts to dark & light terminals)
pub fn render_stone_logo(anim: &Animator, theme: &Theme) -> Vec<Line<'static>> {
    // 7 cols × 8 sub-pixels (paired into 4 terminal rows).
    // Notice `B` never shares a vertical cell pair with `T`/`L`/`R`, so every
    // chevron cell uses `fg(Color::Reset)` and adapts cleanly to any terminal bg.
    const PIXELS: [&[u8; 7]; 8] = [
        b"...T...", b"..TTT..", b".TTTTT.", b".LLRRR.", b"..LRR..", b"B..R..B", b".BB.BB.",
        b"..BBB..",
    ];

    let elapsed = anim.elapsed_secs();
    let glint_x = if anim.frozen.is_some() {
        None
    } else {
        let cycle = elapsed % 3.4;
        if cycle < 0.9 {
            Some(-1.5 + (cycle / 0.9) * 12.0)
        } else {
            None
        }
    };

    let pixel_color = |ch: u8, col: usize, row: usize| -> Option<Color> {
        if ch == b'.' {
            return None;
        }
        if !theme.color {
            return Some(Color::Reset);
        }
        if ch == b'B' {
            return Some(Color::Reset);
        }
        let base = match ch {
            b'T' => (230, 108, 58), // #e66c3a
            b'L' => (194, 65, 12),  // #c2410c
            _ => (217, 95, 45),     // #d95f2d
        };
        let glint = (255, 210, 174);
        let shimmer = glint_x
            .map(|gx| {
                let diag = col as f32 + (row as f32 * 0.7);
                let dist = (diag - gx).abs();
                if dist < 2.1 {
                    let u = 1.0 - (dist / 2.1);
                    u * u * if ch == b'T' { 0.85 } else { 0.45 }
                } else {
                    0.0
                }
            })
            .unwrap_or(0.0);
        Some(lerp_rgb(base, glint, shimmer))
    };

    let mut lines = Vec::with_capacity(4);
    for pair in 0..4 {
        let top_row = pair * 2;
        let bot_row = top_row + 1;
        let mut spans = Vec::with_capacity(7);
        for (col, (&top_ch, &bot_ch)) in PIXELS[top_row]
            .iter()
            .zip(PIXELS[bot_row].iter())
            .enumerate()
        {
            let top = pixel_color(top_ch, col, top_row);
            let bot = pixel_color(bot_ch, col, bot_row);
            let span = match (top, bot) {
                (None, None) => Span::raw(" "),
                (Some(t), None) => Span::styled("▀", Style::default().fg(t)),
                (None, Some(b)) => Span::styled("▄", Style::default().fg(b)),
                (Some(t), Some(b)) if t == b => Span::styled("█", Style::default().fg(t)),
                (Some(t), Some(b)) => Span::styled("▀", Style::default().fg(t).bg(b)),
            };
            spans.push(span);
        }
        lines.push(Line::from(spans));
    }
    lines
}

/// Produce a continuous circular window of `width` characters over `text`,
/// scrolling smoothly at ~7 chars/second when live and anchored at 0 in tests.
pub fn ticker_slice(text: &str, anim: &Animator, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let len = chars.len();
    let offset = if anim.frozen.is_some() {
        0
    } else {
        ((anim.elapsed_secs() * 7.0).floor() as usize) % len
    };
    let mut out = String::with_capacity(width);
    for idx in 0..width {
        out.push(chars[(offset + idx) % len]);
    }
    out
}

/// Render the `Commit · Push · CI` stage sweep line for hard rules.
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
        let cap = capitalize_stage(label);
        total_width += 2 + cap.chars().count();
        stage_spans.push(Span::styled(box_glyph, box_style));
        stage_spans.push(Span::styled(cap, text_style));
    }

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

fn capitalize_stage(label: &str) -> String {
    if label.eq_ignore_ascii_case("ci") {
        return "CI".into();
    }
    let mut chars = label.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
    }
}
