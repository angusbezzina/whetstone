//! Terminal motion engine for `wh dash`:
//! - 5-row × 7-column classic isometric diamond Whetstone mark rendered with
//!   eighth-block (`▁▂▃▄▅▆▇█`, `▀`, `▔`) sub-cell levitation and the exact
//!   synchronized `3.2s` ease-in-out levitation + top-face-only `#ffd2ae`
//!   honing glint from `assets/logo.svg` above a stationary ink V-chevron floor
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

/// Matches `assets/logo.svg`: synchronized `3.2s ease-in-out` cycle for both
/// vertical levitation and top-face honing glint (`18%..54%`).
const LOGO_CYCLE_SECS: f32 = 3.2;
const LOGO_ROWS: usize = 5;
const LOGO_COLS: usize = 7;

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
    /// active glint window); stays low-CPU on sub-pages without the logo.
    pub fn needs_fast_tick(&self) -> bool {
        if self.frozen.is_some() {
            return false;
        }
        if self.gate_pass_progress() < 1.0 {
            return true;
        }
        let phase = self.elapsed_secs().rem_euclid(LOGO_CYCLE_SECS) / LOGO_CYCLE_SECS;
        (0.16..=0.56).contains(&phase)
    }

    /// Suggested poll interval for the terminal event loop.
    /// Runs at a steady 30fps when the levitating Home/Setup logo is visible so
    /// eighth-block sub-cell transitions glide without cadence jitter.
    pub fn poll_interval(&self, has_ticker: bool, has_logo: bool) -> Duration {
        if self.frozen.is_none() && (has_logo || self.needs_fast_tick()) {
            Duration::from_millis(33)
        } else if has_ticker {
            Duration::from_millis(120)
        } else {
            Duration::from_millis(130)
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

/// Normalized cycle phase `0.0..1.0` matching `assets/logo.svg`'s 3.2s loop.
fn logo_phase(elapsed: f32, animated: bool) -> f32 {
    if !animated {
        return 0.0;
    }
    elapsed.rem_euclid(LOGO_CYCLE_SECS) / LOGO_CYCLE_SECS
}

/// Vertical levitation lift in eighth-cell units (`0..=4`, i.e., `0` to `1/2` cell),
/// matching `assets/logo.svg`'s `3.2s ease-in-out` curve (`0% -> 50% peak -> 100% rest`).
fn diamond_lift_eighths(phase: f32) -> usize {
    let lift = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
    (lift * 4.0).round().clamp(0.0, 4.0) as usize
}

/// Top-face-only honing glint `(beam_x, opacity)` over the 7-column diamond,
/// matching `assets/logo.svg`'s exact `18%..54%` synchronized keyframe window:
/// - `0%..18%`: silent (`None`)
/// - `18%..54%`: smooth `ease-in-out` left-to-right sweep (`-1.5 -> 8.5`),
///   opacity ramps `0 -> 1` on `18%..24%`, holds `1.0` on `24%..46%`,
///   and ramps `1 -> 0` on `46%..54%`
/// - `54%..100%`: silent (`None`)
fn svg_glint(phase: f32) -> Option<(f32, f32)> {
    if !(0.18..=0.54).contains(&phase) {
        return None;
    }
    let u = ((phase - 0.18) / (0.54 - 0.18)).clamp(0.0, 1.0);
    let eased = 0.5 - 0.5 * (u * std::f32::consts::PI).cos();
    let beam_x = -1.5 + eased * 10.0;
    let opacity = if phase < 0.24 {
        (phase - 0.18) / (0.24 - 0.18)
    } else if phase <= 0.46 {
        1.0
    } else {
        (0.54 - phase) / (0.54 - 0.46)
    };
    Some((beam_x, opacity.clamp(0.0, 1.0)))
}

/// Lower block glyph for `h` filled eighths (`0..=8`) anchored to the bottom of a cell.
fn lower_block(h: usize) -> &'static str {
    const GLYPHS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
    GLYPHS[h.min(8)]
}

/// 5-row × 7-column classic isometric diamond Whetstone mark rendered with
/// eighth-block (`▁▂▃▄▅▆▇█`, `▀`, `▔`) sub-cell levitation and the exact
/// synchronized `3.2s` levitation + top-face-only `#ffd2ae` glint from
/// `assets/logo.svg` above a stationary ink V-chevron floor:
/// - Top face `#e66c3a` with clipped `#ffd2ae` (0.55 peak) honing glint
/// - Left bevel `#c2410c` (no glint)
/// - Right bevel `#d95f2d` (no glint)
/// - Stationary V-chevron floor in `Color::Reset` (auto-adapts to dark & light terminals)
pub fn render_stone_logo(anim: &Animator, theme: &Theme) -> Vec<Line<'static>> {
    render_stone_logo_at(anim.elapsed_secs(), anim.frozen.is_none(), theme)
}

fn render_stone_logo_at(elapsed: f32, animated: bool, theme: &Theme) -> Vec<Line<'static>> {
    const TOP_RGB: (u8, u8, u8) = (230, 108, 58); // #e66c3a
    const LEFT_RGB: (u8, u8, u8) = (194, 65, 12); // #c2410c
    const RIGHT_RGB: (u8, u8, u8) = (217, 95, 45); // #d95f2d
    const GLINT_RGB: (u8, u8, u8) = (255, 210, 174); // #ffd2ae

    let phase = logo_phase(elapsed, animated);
    let lift = diamond_lift_eighths(phase);
    let glint = svg_glint(phase);

    // Glint is clipped strictly to the top face (`#e66c3a`), matching `assets/logo.svg`.
    let top_color_at = |col: usize, local_row: f32| -> Color {
        if !theme.color {
            return Color::Reset;
        }
        let shimmer = glint
            .map(|(gx, opacity)| {
                let diag = col as f32 + local_row * 0.55;
                let dist = (diag - gx).abs();
                if dist < 1.9 {
                    let u = 1.0 - (dist / 1.9);
                    // Peak opacity 0.55 matches `stop-opacity="0.55"` in `assets/logo.svg`.
                    0.55 * opacity * (0.5 - 0.5 * (u * std::f32::consts::PI).cos())
                } else {
                    0.0
                }
            })
            .unwrap_or(0.0);
        lerp_rgb(TOP_RGB, GLINT_RGB, shimmer)
    };

    let bevel_color = |bevel_ch: u8| -> Color {
        if !theme.color {
            return Color::Reset;
        }
        let rgb = if bevel_ch == b'L' {
            LEFT_RGB
        } else {
            RIGHT_RGB
        };
        Color::Rgb(rgb.0, rgb.1, rgb.2)
    };

    // Classic stationary 7-column V-chevron floor (`Color::Reset`, zero diamond overlap):
    // Row 3: cols 0 & 6 = `▄` (wings); Row 4: ` ▀█▄█▀ ` (base).
    let floor_cell = |row: usize, col: usize| -> Option<&'static str> {
        match (row, col) {
            (3, 0) | (3, 6) => Some("▄"),
            (4, 1) | (4, 5) => Some("▀"),
            (4, 2) | (4, 4) => Some("█"),
            (4, 3) => Some("▄"),
            _ => None,
        }
    };

    // Classic 7-column diamond vertical extent at rest (`lift = 0`) in 1/8th-cell units (`0..40`).
    // Equator between top face (`T`) and bevel (`L` / `R`) sits cleanly at `eq_y = 20 - lift`
    // across all 5 diamond columns so the bevel line stays razor-straight on every frame.
    let diamond_col = |col: usize| -> Option<(usize, usize, u8)> {
        match col {
            1 => Some((16, 24, b'L')),
            2 => Some((12, 28, b'L')),
            3 => Some((8, 32, b'R')),
            4 => Some((12, 28, b'R')),
            5 => Some((16, 24, b'R')),
            _ => None,
        }
    };

    let eq_y = 20 - lift;
    let mut lines = Vec::with_capacity(LOGO_ROWS);

    for row in 0..LOGO_ROWS {
        let cell_top = row * 8;
        let cell_bot = cell_top + 8;
        let mut spans = Vec::with_capacity(LOGO_COLS);

        for col in 0..LOGO_COLS {
            if let Some(glyph) = floor_cell(row, col) {
                spans.push(Span::styled(glyph, Style::default().fg(Color::Reset)));
                continue;
            }
            let Some((rest_top, rest_bot, bevel_ch)) = diamond_col(col) else {
                spans.push(Span::raw(" "));
                continue;
            };
            let top_y = rest_top - lift;
            let bot_y = rest_bot - lift;
            if bot_y <= cell_top || top_y >= cell_bot {
                spans.push(Span::raw(" "));
                continue;
            }

            let local_row = ((cell_top.max(top_y) + lift).saturating_sub(8)) as f32 / 4.0;
            let t_col = top_color_at(col, local_row);
            let b_col = bevel_color(bevel_ch);

            let span = if top_y > cell_top && bot_y >= cell_bot {
                // Top crown rising smoothly into empty cell from below: exact 1/8th block.
                let h = cell_bot - top_y;
                Span::styled(lower_block(h), Style::default().fg(t_col))
            } else if top_y <= cell_top && bot_y >= cell_bot {
                // Full interior cell: split cleanly at exact 1/8th-cell equator.
                if cell_bot <= eq_y {
                    Span::styled("█", Style::default().fg(t_col))
                } else if cell_top >= eq_y {
                    Span::styled("█", Style::default().fg(b_col))
                } else if !theme.color {
                    Span::styled("█", Style::default().fg(Color::Reset))
                } else {
                    let h_bot = cell_bot - eq_y;
                    Span::styled(lower_block(h_bot), Style::default().fg(b_col).bg(t_col))
                }
            } else {
                // Bottom edge lifting out of cell (`top_y <= cell_top && bot_y < cell_bot`).
                let h = bot_y - cell_top;
                if cell_top < eq_y && bot_y > eq_y && h >= 6 && theme.color {
                    // Keep side wings' (cols 1 & 5) equator flush with cols 2..=4 (`cell_bot - eq_y`).
                    let h_bot = (cell_bot - eq_y).min(7);
                    Span::styled(lower_block(h_bot), Style::default().fg(b_col).bg(t_col))
                } else if h >= 7 {
                    Span::styled("█", Style::default().fg(b_col))
                } else if h >= 3 {
                    Span::styled("▀", Style::default().fg(b_col))
                } else {
                    Span::styled("▔", Style::default().fg(b_col))
                }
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

/// Render the inline `Commit · Push · CI` stage indicators for hard rules.
pub fn render_gate_pass_stages(
    stages: &[(bool, &str)],
    anim: &Animator,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let p = ease_out_expo(anim.gate_pass_progress());
    let mut stage_spans = Vec::new();
    let thresholds = [0.22_f32, 0.52_f32, 0.82_f32];

    for (idx, (runs, label)) in stages.iter().enumerate() {
        if idx > 0 {
            stage_spans.push(Span::styled(" · ", theme.dim()));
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
        stage_spans.push(Span::styled(box_glyph, box_style));
        stage_spans.push(Span::styled(cap, text_style));
    }

    stage_spans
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

#[cfg(test)]
mod tests {
    use super::*;

    fn line_glyphs(lines: &[Line<'_>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn levitation_floor_stays_stationary_and_never_collides_with_diamond() {
        // Synchronized 3.2s SVG cycle: lift peaks at 4 eighths at 50%, glint active strictly on 18%..54%.
        assert_eq!(diamond_lift_eighths(0.0), 0);
        assert_eq!(diamond_lift_eighths(0.25), 2);
        assert_eq!(diamond_lift_eighths(0.5), 4);
        assert_eq!(diamond_lift_eighths(0.75), 2);
        assert_eq!(diamond_lift_eighths(1.0), 0);
        assert!(svg_glint(0.10).is_none());
        assert!(svg_glint(0.35).is_some());
        assert!(svg_glint(0.60).is_none());

        let color_theme = Theme { color: true };
        let mut distinct_frames = std::collections::BTreeSet::new();
        let rest = render_stone_logo_at(0.0, true, &color_theme);
        assert_eq!(rest.len(), LOGO_ROWS);

        // Sample across the full 3.2s cycle: stationary V-chevron floor,
        // zero bg(Color::Reset), flush bevel equator, and 5 smooth eighth-block poses.
        for step in 0..=64 {
            let t = step as f32 * (LOGO_CYCLE_SECS / 64.0);
            let frame = render_stone_logo_at(t, true, &color_theme);
            distinct_frames.insert(line_glyphs(&frame));
            assert_eq!(
                frame[4], rest[4],
                "Bottom V-chevron row must stay stationary at t={t:.2}"
            );
            assert_eq!(
                frame[3].spans[0], rest[3].spans[0],
                "Left V-chevron wing must stay stationary at t={t:.2}"
            );
            assert_eq!(
                frame[3].spans[6], rest[3].spans[6],
                "Right V-chevron wing must stay stationary at t={t:.2}"
            );
            // Left and right bevels stay fixed RGB (never washed out by top-face glint).
            assert_eq!(frame[2].spans[1].style.fg, Some(Color::Rgb(194, 65, 12)));
            assert_eq!(frame[2].spans[5].style.fg, Some(Color::Rgb(217, 95, 45)));
            for (row_idx, line) in frame.iter().enumerate() {
                for (col_idx, span) in line.spans.iter().enumerate() {
                    assert_ne!(
                        span.style.bg,
                        Some(Color::Reset),
                        "bg(Color::Reset) breaks terminal transparency at t={t:.2} ({row_idx}, {col_idx})"
                    );
                }
            }
        }
        assert_eq!(
            distinct_frames.len(),
            5,
            "Expected 5 smooth eighth-block levitation poses (0..=4 eighths), got {}",
            distinct_frames.len()
        );
    }

    #[test]
    fn settled_logo_is_deterministic_and_respects_no_color() {
        let settled = Animator::settled();
        assert!(!settled.needs_fast_tick());
        let color = Theme { color: true };
        assert_eq!(
            render_stone_logo(&settled, &color),
            render_stone_logo(&settled, &color)
        );
        assert_eq!(
            render_stone_logo(&settled, &color),
            render_stone_logo_at(0.0, false, &color)
        );

        let mono = Theme::monochrome();
        for t in [0.0_f32, 0.75, 1.5] {
            let frame = render_stone_logo_at(t, true, &mono);
            for line in &frame {
                for span in &line.spans {
                    assert!(
                        matches!(span.style.fg, None | Some(Color::Reset)),
                        "NO_COLOR logo must not emit RGB foreground: {:?}",
                        span.style
                    );
                    assert_eq!(
                        span.style.bg, None,
                        "NO_COLOR logo must not emit background color: {:?}",
                        span.style
                    );
                }
            }
        }
    }
}
