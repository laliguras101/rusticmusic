//! Rendering. The real views land in the following commits.

use ratatui::Frame;
use ratatui::layout::Alignment;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Block, Paragraph};

use crate::app::App;

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let block = Block::bordered().title(" rusticmusic ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new(Line::from(format!("{} tracks", app.library.len())))
            .alignment(Alignment::Center)
            .style(Style::new().dim()),
        inner,
    );
}
