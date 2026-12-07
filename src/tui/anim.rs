//! Terminal motion engine for `wh dash`:
//! - 5-row × 7-column isometric diamond Whetstone logo in true-color
//!   half-blocks (`▀`, `▄`, `█`) with gentle vertical levitation above a
//!   stationary ink V-chevron floor and a calm specular honing glint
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

const GLINT_CYCLE_SECS: f32 = 3.4;
const GLINT_SWEEP_SECS: f32 = 0.9;
const LEVITATION_CYCLE_SECS: f32 = 3.0;
const LOGO_ROWS: usize = 5;
const LOGO_SUB_ROWS: usize = LOGO_ROWS * 2;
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

    /// Whether a fast 30fps tick is needed right now (active turn/sweep,
    /// active honing glint window, or approaching a levitation step); stays
    /// low-CPU at rest.
    pub fn needs_fast_tick(&self) -> bool {
        if self.frozen.is_some() {
            return false;
        }
        if self.gate_pass_progress() < 1.0 {
            return true;
        }
        let elapsed = self.elapsed_secs();
        // Glint sweeps across the diamond for 0.9s out of every 3.4s cycle.
        if (elapsed % GLINT_CYCLE_SECS) < (GLINT_SWEEP_SECS + 0.1) {
            return true;
        }
        // Wake briefly to 30fps around each levitation step transition so the
        // diamond rises and settles on beat without burning idle CPU.
        let lev_t = elapsed % LEVITATION_CYCLE_SECS;
        const BEATS: [f32; 4] = [
            LEVITATION_CYCLE_SECS / 6.0,
            LEVITATION_CYCLE_SECS / 3.0,
            LEVITATION_CYCLE_SECS * 2.0 / 3.0,
            LEVITATION_CYCLE_SECS * 5.0 / 6.0,
        ];
        BEATS.iter().any(|&beat| (lev_t - beat).abs() < 0.14)
    }

    /// Suggested poll interval for the terminal event loop.
    pub fn poll_interval(&self, has_ticker: bool) -> Duration {
        if self.needs_fast_tick() {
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

/// Vertical sub-pixel offset (`0..=2`) of the levitating orange diamond inside
/// the 10-subpixel (5-row) canvas. `2` is the resting pose closest to the
/// stationary V-chevron floor (and the deterministic `settled()` pose); `1` is
/// mid-float; `0` is peak levitation.
fn diamond_levitation_offset(elapsed: f32, animated: bool) -> usize {
    if !animated {
        return 2;
    }
    let phase = elapsed.rem_euclid(LEVITATION_CYCLE_SECS) / LEVITATION_CYCLE_SECS;
    let lift = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
    let step = (lift * 2.0).round().clamp(0.0, 2.0) as usize;
    2 - step
}

/// Compose the 10-subpixel × 7-column logo canvas for a diamond vertical
/// offset (`0..=2`). The V-chevron floor (`B`) stays fixed at sub-pixel rows
/// `7..=9`, while the 6-subpixel diamond (`T`/`L`/`R`) floats cleanly across
/// rows `0..=5`, `1..=6`, and `2..=7` with zero `B`/orange cell-pair overlap.
fn compose_stone_grid(offset: usize) -> [[u8; LOGO_COLS]; LOGO_SUB_ROWS] {
    const DIAMOND: [&[u8; LOGO_COLS]; 6] = [
        b"...T...", b"..TTT..", b".TTTTT.", b".LLRRR.", b"..LRR..", b"...R...",
    ];
    const FLOOR: [&[u8; LOGO_COLS]; 3] = [b"B.....B", b".BB.BB.", b"..BBB.."];

    let mut grid = [[b'.'; LOGO_COLS]; LOGO_SUB_ROWS];
    for (idx, row) in FLOOR.iter().enumerate() {
        grid[7 + idx] = **row;
    }
    let clamped = offset.min(2);
    for (idx, row) in DIAMOND.iter().enumerate() {
        for (col, &px) in row.iter().enumerate() {
            if px != b'.' {
                grid[clamped + idx][col] = px;
            }
        }
    }
    grid
}

/// 5-row × 7-column isometric diamond Whetstone mark rendered in paired
/// true-color half-blocks (`▀`, `▄`, `█`), faithful to the original 3-tone
/// orange diamond floating gently above a stationary ink V-chevron floor:
/// - `T`: top face `#e66c3a` with travelling honing glint `#ffd2ae`
/// - `L`: left bevel `#c2410c`
/// - `R`: right bevel `#d95f2d`
/// - `B`: stationary V-chevron base in `Color::Reset` (auto-adapts to dark & light terminals)
pub fn render_stone_logo(anim: &Animator, theme: &Theme) -> Vec<Line<'static>> {
    render_stone_logo_at(anim.elapsed_secs(), anim.frozen.is_none(), theme)
}

fn render_stone_logo_at(elapsed: f32, animated: bool, theme: &Theme) -> Vec<Line<'static>> {
    let offset = diamond_levitation_offset(elapsed, animated);
    let pixels = compose_stone_grid(offset);

    let glint_x = if !animated {
        None
    } else {
        let cycle = elapsed.rem_euclid(GLINT_CYCLE_SECS);
        if cycle < GLINT_SWEEP_SECS {
            Some(-1.5 + (cycle / GLINT_SWEEP_SECS) * 12.0)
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
        let local_row = row.saturating_sub(offset);
        let shimmer = glint_x
            .map(|gx| {
                let diag = col as f32 + (local_row as f32 * 0.7);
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

    let mut lines = Vec::with_capacity(LOGO_ROWS);
    for pair in 0..LOGO_ROWS {
        let top_row = pair * 2;
        let bot_row = top_row + 1;
        let mut spans = Vec::with_capacity(LOGO_COLS);
        for (col, (&top_ch, &bot_ch)) in pixels[top_row]
            .iter()
            .zip(pixels[bot_row].iter())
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
        let floor_positions = |grid: &[[u8; LOGO_COLS]; LOGO_SUB_ROWS]| -> Vec<(usize, usize)> {
            let mut out = Vec::new();
            for (r, row) in grid.iter().enumerate() {
                for (c, &px) in row.iter().enumerate() {
                    if px == b'B' {
                        out.push((r, c));
                    }
                }
            }
            out
        };

        let baseline_floor = floor_positions(&compose_stone_grid(2));
        assert!(!baseline_floor.is_empty());

        for offset in 0..=2 {
            let grid = compose_stone_grid(offset);
            assert_eq!(
                floor_positions(&grid),
                baseline_floor,
                "V-chevron floor moved at offset {offset}"
            );
            for pair in 0..LOGO_ROWS {
                let top_row = pair * 2;
                let bot_row = top_row + 1;
                for (col, (&top, &bot)) in
                    grid[top_row].iter().zip(grid[bot_row].iter()).enumerate()
                {
                    let is_orange = |ch: u8| matches!(ch, b'T' | b'L' | b'R');
                    assert!(
                        !((top == b'B' && is_orange(bot)) || (bot == b'B' && is_orange(top))),
                        "Floor `B` collided with orange diamond in cell (pair={pair}, col={col}) at offset={offset}: ({top:?}, {bot:?})"
                    );
                }
            }
        }

        // Verify the smooth 3-step levitation cycle (rest -> mid -> peak -> mid -> rest).
        assert_eq!(diamond_levitation_offset(0.0, true), 2);
        assert_eq!(diamond_levitation_offset(0.75, true), 1);
        assert_eq!(diamond_levitation_offset(1.5, true), 0);
        assert_eq!(diamond_levitation_offset(2.25, true), 1);
        assert_eq!(diamond_levitation_offset(3.0, true), 2);

        let color_theme = Theme { color: true };
        let rest = render_stone_logo_at(0.0, true, &color_theme);
        let mid = render_stone_logo_at(0.75, true, &color_theme);
        let peak = render_stone_logo_at(1.5, true, &color_theme);
        assert_eq!(rest.len(), LOGO_ROWS);
        assert_eq!(mid.len(), LOGO_ROWS);
        assert_eq!(peak.len(), LOGO_ROWS);

        let rest_g = line_glyphs(&rest);
        let mid_g = line_glyphs(&mid);
        let peak_g = line_glyphs(&peak);
        assert_ne!(
            rest_g, mid_g,
            "Diamond must lift between rest and mid-float"
        );
        assert_ne!(
            mid_g, peak_g,
            "Diamond must lift between mid-float and peak"
        );
        assert_ne!(rest_g, peak_g, "Diamond must lift between rest and peak");

        // Floor spans stay identical across every sampled phase and never put Color::Reset in bg.
        for step in 0..=30 {
            let t = step as f32 * 0.1;
            let frame = render_stone_logo_at(t, true, &color_theme);
            assert_eq!(
                frame[4], rest[4],
                "Bottom V-chevron row must stay stationary at t={t:.1}"
            );
            assert_eq!(
                frame[3].spans[0], rest[3].spans[0],
                "Left V-chevron wing must stay stationary at t={t:.1}"
            );
            assert_eq!(
                frame[3].spans[6], rest[3].spans[6],
                "Right V-chevron wing must stay stationary at t={t:.1}"
            );
            for (row_idx, line) in frame.iter().enumerate() {
                for (col_idx, span) in line.spans.iter().enumerate() {
                    assert_ne!(
                        span.style.bg,
                        Some(Color::Reset),
                        "bg(Color::Reset) breaks terminal transparency at t={t:.1} ({row_idx}, {col_idx})"
                    );
                }
            }
        }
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
