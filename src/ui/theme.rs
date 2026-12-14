//! Colour palettes and small colour helpers.

use ratatui::style::{Color, Modifier, Style};

use crate::config::ThemeName;

#[derive(Debug, Clone)]
pub struct Theme {
    pub bg: Color,
    pub fg: Color,
    pub dim: Color,
    pub border: Color,
    pub accent: Color,
    pub accent_alt: Color,
    pub good: Color,
    pub warn: Color,
    pub error: Color,
    pub selection_fg: Color,
    pub selection_bg: Color,
    gradient_low: Color,
    gradient_mid: Color,
    gradient_high: Color,
}

impl Theme {
    pub fn midnight() -> Self {
        Self {
            bg: Color::Rgb(12, 14, 22),
            fg: Color::Rgb(192, 202, 245),
            dim: Color::Rgb(86, 95, 137),
            border: Color::Rgb(52, 59, 88),
            accent: Color::Rgb(122, 162, 247),
            accent_alt: Color::Rgb(187, 154, 247),
            good: Color::Rgb(158, 206, 106),
            warn: Color::Rgb(224, 175, 104),
            error: Color::Rgb(247, 118, 142),
            selection_fg: Color::Rgb(232, 238, 255),
            selection_bg: Color::Rgb(40, 48, 73),
            gradient_low: Color::Rgb(122, 162, 247),
            gradient_mid: Color::Rgb(187, 154, 247),
            gradient_high: Color::Rgb(247, 118, 142),
        }
    }

    pub fn ember() -> Self {
        Self {
            bg: Color::Rgb(26, 16, 12),
            fg: Color::Rgb(240, 223, 200),
            dim: Color::Rgb(120, 100, 90),
            border: Color::Rgb(80, 56, 44),
            accent: Color::Rgb(255, 158, 100),
            accent_alt: Color::Rgb(224, 175, 104),
            good: Color::Rgb(158, 206, 106),
            warn: Color::Rgb(255, 203, 107),
            error: Color::Rgb(247, 118, 142),
            selection_fg: Color::Rgb(255, 240, 220),
            selection_bg: Color::Rgb(70, 44, 32),
            gradient_low: Color::Rgb(255, 158, 100),
            gradient_mid: Color::Rgb(255, 203, 107),
            gradient_high: Color::Rgb(247, 118, 142),
        }
    }

    pub fn for_name(name: ThemeName) -> Self {
        match name {
            ThemeName::Midnight => Self::midnight(),
            ThemeName::Ember => Self::ember(),
        }
    }

    pub fn text(&self) -> Style {
        Style::new().fg(self.fg)
    }

    pub fn dimmed(&self) -> Style {
        Style::new().fg(self.dim)
    }

    pub fn accent(&self) -> Style {
        Style::new().fg(self.accent)
    }

    pub fn bold_accent(&self) -> Style {
        Style::new().fg(self.accent).add_modifier(Modifier::BOLD)
    }

    /// Low -> mid -> high gradient.
    pub fn gradient(&self, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        if t < 0.5 {
            lerp(self.gradient_low, self.gradient_mid, t * 2.0)
        } else {
            lerp(self.gradient_mid, self.gradient_high, (t - 0.5) * 2.0)
        }
    }

    pub fn selection(&self) -> Style {
        Style::new().fg(self.selection_fg).bg(self.selection_bg)
    }

    pub fn block(&self, title: &str) -> ratatui::widgets::Block<'_> {
        ratatui::widgets::Block::bordered()
            .border_type(ratatui::widgets::BorderType::Rounded)
            .border_style(Style::new().fg(self.border))
            .title(ratatui::text::Line::from(ratatui::text::Span::styled(
                format!(" {title} "),
                Style::new().fg(self.accent_alt),
            )))
    }
}

fn lerp(a: Color, b: Color, t: f32) -> Color {
    match (a, b) {
        (Color::Rgb(ar, ag, ab), Color::Rgb(br, bg, bb)) => {
            let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
            Color::Rgb(mix(ar, br), mix(ag, bg), mix(ab, bb))
        }
        _ => a,
    }
}
