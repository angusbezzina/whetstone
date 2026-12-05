//! Minimalist terminal theme for `wh dash`: adapts natively to light and dark
//! terminals via `Color::Reset`, reserves Whetstone orange for the active
//! cursor, brand accents and blocking rules, keeps draft labels crisp ink/white
//! (never orange), and honors `NO_COLOR`.

use ratatui::style::{Color, Modifier, Style};

/// Whetstone brand orange (`#e66c3a`), used sparingly per DESIGN.md.
const ORANGE: Color = Color::Rgb(230, 108, 58);
/// Calm green for covered/verified indicators.
const GREEN: Color = Color::Rgb(105, 184, 133);
/// Warm amber for non-blocking warnings and unserved principles.
const AMBER: Color = Color::Rgb(226, 164, 59);

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub color: bool,
}

impl Theme {
    pub fn detect() -> Self {
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
        Self { color: !no_color }
    }

    pub const fn monochrome() -> Self {
        Self { color: false }
    }

    pub fn fg(&self) -> Style {
        Style::default().fg(Color::Reset)
    }

    pub fn bold(&self) -> Style {
        Style::default()
            .fg(Color::Reset)
            .add_modifier(Modifier::BOLD)
    }

    pub fn dim(&self) -> Style {
        Style::default()
            .fg(Color::Reset)
            .add_modifier(Modifier::DIM)
    }

    pub fn hairline(&self) -> Style {
        Style::default()
            .fg(Color::Reset)
            .add_modifier(Modifier::DIM)
    }

    pub fn accent(&self) -> Style {
        if self.color {
            Style::default().fg(ORANGE)
        } else {
            Style::default()
                .fg(Color::Reset)
                .add_modifier(Modifier::BOLD)
        }
    }

    pub fn accent_bold(&self) -> Style {
        self.accent().add_modifier(Modifier::BOLD)
    }

    pub fn ok(&self) -> Style {
        if self.color {
            Style::default().fg(GREEN)
        } else {
            Style::default().fg(Color::Reset)
        }
    }

    pub fn warn(&self) -> Style {
        if self.color {
            Style::default().fg(AMBER).add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(Color::Reset)
                .add_modifier(Modifier::BOLD)
        }
    }

    pub fn selected(&self) -> Style {
        Style::default()
            .fg(Color::Reset)
            .add_modifier(Modifier::BOLD)
    }

    pub fn selected_cursor(&self) -> Style {
        self.accent_bold()
    }

    /// Uncommitted drafts stay crisp white/ink (never orange).
    pub fn draft(&self) -> Style {
        Style::default().fg(Color::Reset)
    }

    /// Uncommitted drafts emphasis (white/ink bold, never orange).
    pub fn draft_bold(&self) -> Style {
        self.bold()
    }

    pub fn fail(&self) -> Style {
        self.accent_bold()
    }

    pub fn proven(&self) -> Style {
        if self.color {
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD)
        } else {
            self.bold()
        }
    }

    pub fn struck(&self) -> Style {
        Style::default()
            .fg(Color::Reset)
            .add_modifier(Modifier::DIM | Modifier::CROSSED_OUT)
    }

    pub fn code(&self) -> Style {
        Style::default().fg(Color::Reset)
    }

    pub fn key(&self) -> Style {
        self.bold()
    }
}
