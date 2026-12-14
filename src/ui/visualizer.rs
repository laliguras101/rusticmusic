//! The spectrum bar widget.

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;
use ratatui::widgets::Widget;

use crate::ui::theme::Theme;

pub struct Visualizer<'a> {
    pub bars: &'a [f32],
    pub theme: &'a Theme,
}

impl Widget for Visualizer<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.is_empty() || self.bars.is_empty() {
            return;
        }

        const LEVELS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
        let height = area.height as f32;
        let width = area.width as usize;

        for x in 0..width {
            // Map columns onto bars, so a narrow terminal still shows the
            // whole spectrum instead of only the left half.
            let start = x * self.bars.len() / width;
            let end = (((x + 1) * self.bars.len()) / width).max(start + 1);
            let value = self.bars[start..end.min(self.bars.len())]
                .iter()
                .copied()
                .fold(0.0f32, f32::max);

            let cells = value * height;
            if cells <= 0.05 {
                continue;
            }

            for row in 0..area.height {
                let from_bottom = row as f32;
                let level = ((cells - from_bottom).min(1.0) * 8.0).ceil() as usize;
                if level == 0 {
                    continue;
                }
                let y = area.y + area.height - 1 - row;
                let t = from_bottom / height.max(1.0);
                let color = self.theme.gradient(t);
                if let Some(cell) = buf.cell_mut(Position::new(area.x + x as u16, y)) {
                    cell.set_char(LEVELS[level]);
                    cell.set_style(Style::new().fg(color));
                }
            }
        }
    }
}
