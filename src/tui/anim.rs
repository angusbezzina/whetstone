//! Terminal motion engine for `wh dash`:
//! - 5-row × 11-column isometric Whetstone mark rasterized directly from the
//!   exact polygon geometry and 3.2s synchronized keyframes of `assets/logo.svg`
//!   (3-tone orange stone with top-face-only `#ffd2ae` glint levitating smoothly
//!   at 1/8th-cell resolution above a stationary ink V-chevron floor)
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
/// vertical levitation (`0px -> -2px -> 0px`) and top-face honing glint (`18%..54%`).
const LOGO_CYCLE_SECS: f32 = 3.2;
const LOGO_ROWS: usize = 5;
const LOGO_COLS: usize = 11;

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

/// Vertical levitation `dy` in SVG units (`0.0..=2.0`), matching `assets/logo.svg`:
/// `0%, 100% { translateY(0px) }`, `50% { translateY(-2px) }` with `ease-in-out`.
fn svg_levitation_dy(phase: f32) -> f32 {
    2.0 * (0.5 - 0.5 * (phase * std::f32::consts::TAU).cos())
}

/// Top-face-only honing glint `(beam_tx, opacity)` in SVG units, matching `assets/logo.svg`:
/// - `0%..18%`: `tx = -2`, `opacity = 0`
/// - `18%..54%`: `tx` sweeps `-2 -> 26` (`ease-in-out`), `opacity` ramps `0 -> 1` on `18%..24%`,
///   holds `1.0` on `24%..46%`, and ramps `1 -> 0` on `46%..54%`
/// - `54%..100%`: `opacity = 0`
fn svg_glint(phase: f32) -> Option<(f32, f32)> {
    if !(0.18..=0.54).contains(&phase) {
        return None;
    }
    let u = ((phase - 0.18) / (0.54 - 0.18)).clamp(0.0, 1.0);
    // Smooth ease-in-out sweep across the top honing plane.
    let eased = 0.5 - 0.5 * (u * std::f32::consts::PI).cos();
    let tx = -2.0 + eased * 28.0;
    let opacity = if phase < 0.24 {
        (phase - 0.18) / (0.24 - 0.18)
    } else if phase <= 0.46 {
        1.0
    } else {
        (0.54 - phase) / (0.54 - 0.46)
    };
    Some((tx, opacity.clamp(0.0, 1.0)))
}

/// Exact SVG polygon vertical intervals `(y_top, y_eq, y_bot)` for the stone at SVG `x`:
/// - Top face (`#e66c3a`): `M5 10 L13 6 L20 10 L12 14 Z`
/// - Left bevel (`#c2410c`): `M5 10 L12 14 L12 17 L5 13 Z`
/// - Right bevel (`#d95f2d`): `M12 14 L20 10 L20 13 L12 17 Z`
fn svg_stone_span(x: f32, dy: f32) -> Option<(f32, f32, f32)> {
    if !(5.0..=20.0).contains(&x) {
        return None;
    }
    let y_top = if x <= 13.0 {
        10.0 - 0.5 * (x - 5.0)
    } else {
        6.0 + (4.0 / 7.0) * (x - 13.0)
    };
    let y_eq = if x <= 12.0 {
        10.0 + (4.0 / 7.0) * (x - 5.0)
    } else {
        14.0 - 0.5 * (x - 12.0)
    };
    Some((y_top - dy, y_eq - dy, y_eq + 3.0 - dy))
}

/// Exact stationary V-chevron floor interval `(y_top, y_bot)` matching
/// `M2 14 L12 19 L22 14 V17 L12 22 L2 17 Z` (shifted +1.0 SVG unit to keep a
/// crisp collision-free separation from the stone across all 5 terminal rows).
fn svg_floor_span(x: f32) -> Option<(f32, f32)> {
    if !(2.0..=22.0).contains(&x) {
        return None;
    }
    let yf = if x <= 12.0 {
        15.0 + 0.5 * (x - 2.0)
    } else {
        20.0 - 0.5 * (x - 12.0)
    };
    Some((yf, yf + 3.0))
}

/// Lower block glyph for `h` filled eighths (`0..=8`) anchored to the bottom of a cell.
fn lower_block(h: usize) -> &'static str {
    const GLYPHS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
    GLYPHS[h.min(8)]
}

/// Upper block glyph for `h` filled eighths (`0..=8`) anchored to the top of a cell
/// without setting a background color.
fn upper_block(h: usize) -> &'static str {
    if h >= 7 {
        "█"
    } else if h >= 3 {
        "▀"
    } else if h >= 1 {
        "▔"
    } else {
        " "
    }
}

/// 5-row × 11-column isometric Whetstone mark rasterized directly from the exact
/// geometry and 3.2s synchronized levitation + top-face glint of `assets/logo.svg`:
/// - Top face `#e66c3a` with clipped `#ffd2ae` (0.55 peak) honing glint
/// - Left bevel `#c2410c` (no glint)
/// - Right bevel `#d95f2d` (no glint)
/// - Stationary V-chevron floor in `Color::Reset` (auto-adapts to dark & light terminals)
pub fn render_stone_logo(anim: &Animator, theme: &Theme) -> Vec<Line<'static>> {
    render_stone_logo_at(anim.elapsed_secs(), anim.frozen.is_none(), theme)
}

fn render_stone_logo_at(elapsed: f32, animated: bool, theme: &Theme) -> Vec<Line<'static>> {
    const Y_ORIGIN: f32 = 3.0;
    const EIGHTHS_PER_UNIT: f32 = 2.0;
    const TOP_RGB: (u8, u8, u8) = (230, 108, 58); // #e66c3a
    const LEFT_RGB: (u8, u8, u8) = (194, 65, 12); // #c2410c
    const RIGHT_RGB: (u8, u8, u8) = (217, 95, 45); // #d95f2d
    const GLINT_RGB: (u8, u8, u8) = (255, 210, 174); // #ffd2ae

    let phase = logo_phase(elapsed, animated);
    let dy = svg_levitation_dy(phase);
    let glint = svg_glint(phase);

    // Glint is clipped strictly to the top face (`#e66c3a`), matching `assets/logo.svg`.
    let top_color_at = |x: f32, y_svg: f32| -> Color {
        if !theme.color {
            return Color::Reset;
        }
        let shimmer = glint
            .map(|(tx, opacity)| {
                // Matches `<polygon points="0,5 5,5 1,15 -4,15"/>` translated by `tx`.
                let beam_center_x = tx + 2.5 - 0.4 * (y_svg - 5.0);
                let dist = (x - beam_center_x).abs();
                if dist < 2.8 {
                    let u = 1.0 - (dist / 2.8);
                    // Peak opacity 0.55 matches `stop-opacity="0.55"` in `assets/logo.svg`.
                    0.55 * opacity * (0.5 - 0.5 * (u * std::f32::consts::PI).cos())
                } else {
                    0.0
                }
            })
            .unwrap_or(0.0);
        lerp_rgb(TOP_RGB, GLINT_RGB, shimmer)
    };

    let bevel_color = |x: f32| -> Color {
        if !theme.color {
            return Color::Reset;
        }
        let rgb = if x < 12.0 { LEFT_RGB } else { RIGHT_RGB };
        Color::Rgb(rgb.0, rgb.1, rgb.2)
    };

    let mut lines = Vec::with_capacity(LOGO_ROWS);

    for row in 0..LOGO_ROWS {
        let c0 = (row * 8) as f32;
        let c1 = c0 + 8.0;
        let mut spans = Vec::with_capacity(LOGO_COLS);

        for col in 0..LOGO_COLS {
            // Exact SVG x samples: 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22.
            let x = 2.0 + (col as f32) * 2.0;

            // Stationary V-chevron floor (zero cell overlap with the stone across all dy).
            if let Some((fy0, fy1)) = svg_floor_span(x) {
                let ft = (fy0 - Y_ORIGIN) * EIGHTHS_PER_UNIT;
                let fb = (fy1 - Y_ORIGIN) * EIGHTHS_PER_UNIT;
                if fb > c0 && ft < c1 {
                    let ot = ft.max(c0);
                    let ob = fb.min(c1);
                    let glyph = if ot > c0 && ob >= c1 - 0.25 {
                        let h = (c1 - ot).round().clamp(1.0, 8.0) as usize;
                        lower_block(h)
                    } else if ot <= c0 + 0.25 && ob >= c1 - 0.25 {
                        "█"
                    } else if ot <= c0 + 0.25 {
                        let h = (ob - c0).round().clamp(0.0, 8.0) as usize;
                        upper_block(h)
                    } else {
                        "▄"
                    };
                    spans.push(Span::styled(glyph, Style::default().fg(Color::Reset)));
                    continue;
                }
            }

            let Some((sy_top, sy_eq, sy_bot)) = svg_stone_span(x, dy) else {
                spans.push(Span::raw(" "));
                continue;
            };
            let st = (sy_top - Y_ORIGIN) * EIGHTHS_PER_UNIT;
            let se = (sy_eq - Y_ORIGIN) * EIGHTHS_PER_UNIT;
            let sb = (sy_bot - Y_ORIGIN) * EIGHTHS_PER_UNIT;
            if sb <= c0 || st >= c1 {
                spans.push(Span::raw(" "));
                continue;
            }

            let mid_svg_y = (((st.max(c0) + sb.min(c1)) * 0.5) / EIGHTHS_PER_UNIT) + Y_ORIGIN + dy;
            let t_col = top_color_at(x, mid_svg_y);
            let b_col = bevel_color(x);

            let span = if st > c0 && sb >= c1 {
                // Top edge entering cell from below: exact 1/8th lower block.
                let h = (c1 - st).round().clamp(1.0, 8.0) as usize;
                let fg = if se >= c1 || (se - st) >= (c1 - se) {
                    t_col
                } else {
                    b_col
                };
                Span::styled(lower_block(h), Style::default().fg(fg))
            } else if st <= c0 && sb >= c1 {
                // Full interior cell: exact 1/8th split along the V-shaped bevel equator.
                if c1 <= se {
                    Span::styled("█", Style::default().fg(t_col))
                } else if c0 >= se {
                    Span::styled("█", Style::default().fg(b_col))
                } else if !theme.color {
                    Span::styled("█", Style::default().fg(Color::Reset))
                } else {
                    let h_bot = (c1 - se).round().clamp(1.0, 7.0) as usize;
                    Span::styled(lower_block(h_bot), Style::default().fg(b_col).bg(t_col))
                }
            } else {
                // Bottom edge leaving cell upward.
                let h = (sb - c0).round().clamp(0.0, 8.0) as usize;
                let fg = if sb <= se { t_col } else { b_col };
                let glyph = upper_block(h);
                if glyph == " " {
                    Span::raw(" ")
                } else {
                    Span::styled(glyph, Style::default().fg(fg))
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
        // Synchronized 3.2s SVG cycle: dy peaks at 2.0 at 50%, glint active strictly on 18%..54%.
        assert!((svg_levitation_dy(0.0) - 0.0).abs() < 1e-5);
        assert!((svg_levitation_dy(0.5) - 2.0).abs() < 1e-5);
        assert!((svg_levitation_dy(1.0) - 0.0).abs() < 1e-5);
        assert!(svg_glint(0.10).is_none());
        assert!(svg_glint(0.35).is_some());
        assert!(svg_glint(0.60).is_none());

        let color_theme = Theme { color: true };
        let mut distinct_frames = std::collections::BTreeSet::new();
        let rest = render_stone_logo_at(0.0, true, &color_theme);
        assert_eq!(rest.len(), LOGO_ROWS);

        // Sample across the full 3.2s cycle at 30fps: stationary V-chevron floor,
        // zero bg(Color::Reset), and >=20 smooth eighth-block silhouette frames.
        for step in 0..=96 {
            let t = step as f32 * (LOGO_CYCLE_SECS / 96.0);
            let frame = render_stone_logo_at(t, true, &color_theme);
            distinct_frames.insert(line_glyphs(&frame));
            assert_eq!(
                frame[4], rest[4],
                "Bottom V-chevron row must stay stationary at t={t:.2}"
            );
            for wing_col in [0, 1, 2, 3, 7, 8, 9, 10] {
                assert_eq!(
                    frame[3].spans[wing_col], rest[3].spans[wing_col],
                    "Row 3 V-chevron wing col={wing_col} must stay stationary at t={t:.2}"
                );
            }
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
        assert!(
            distinct_frames.len() >= 20,
            "Expected >= 20 smooth eighth-block SVG frames over 3.2s cycle, got {}",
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
