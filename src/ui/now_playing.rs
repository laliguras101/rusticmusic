//! The full-screen now-playing view: artwork, metadata and spectrum.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use ratatui_image::protocol::StatefulProtocol;
use ratatui_image::{Resize, StatefulImage};

use crate::app::App;
use crate::ui::theme::Theme;
use crate::ui::visualizer::Visualizer;

pub fn render(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    // Keep the artwork useful on short terminals: the spectrum only takes
    // about a third of the screen, within sensible bounds.
    let spectrum_height = (area.height / 3).clamp(5, 11);
    let rows =
        Layout::vertical([Constraint::Min(5), Constraint::Length(spectrum_height)]).split(area);
    let top =
        Layout::horizontal([Constraint::Percentage(38), Constraint::Percentage(62)]).split(rows[0]);

    render_art(frame, top[0], app, theme);
    render_info(frame, top[1], app, theme);

    let block = theme.block("spectrum");
    let inner = block.inner(rows[1]);
    frame.render_widget(block, rows[1]);
    frame.render_widget(
        Visualizer {
            bars: app.spectrum.bars(),
            theme,
        },
        inner,
    );
}

fn render_art(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let block = theme.block("album art");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if let Some(protocol) = app.cover.as_mut() {
        frame.render_stateful_widget(
            StatefulImage::<StatefulProtocol>::new().resize(Resize::Fit(None)),
            inner,
            protocol,
        );
    } else {
        let lines = vec![
            Line::styled("♪", Style::new().fg(theme.accent)),
            Line::styled("no artwork", theme.dimmed()),
        ];
        frame.render_widget(Paragraph::new(lines).alignment(Alignment::Center), inner);
    }
}

fn render_info(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let block = theme.block("now playing");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut lines: Vec<Line> = Vec::new();
    match &app.current {
        Some(track) => {
            lines.push(Line::styled(track.title.clone(), theme.bold_accent()));
            lines.push(Line::styled(
                track.display_artist().to_string(),
                theme.text(),
            ));
            lines.push(Line::styled(track.album.clone(), theme.dimmed()));

            let mut meta = Vec::new();
            if let Some(year) = track.year {
                meta.push(year.to_string());
            }
            if let Some(genre) = &track.genre {
                meta.push(genre.clone());
            }
            if !meta.is_empty() {
                lines.push(Line::styled(meta.join(" · "), theme.dimmed()));
            }
            lines.push(Line::raw(""));
            lines.push(Line::from(vec![
                Span::styled(" ", theme.dimmed()),
                Span::styled(app.position_label(), Style::new().fg(theme.accent)),
            ]));

            if let Some(next) = app.queue_index.and_then(|index| app.queue.get(index + 1)) {
                lines.push(Line::styled(
                    format!(" next · {}", next.title),
                    theme.dimmed(),
                ));
            }

            lines.push(Line::raw(""));
            lines.push(Line::styled(
                track.path.display().to_string(),
                theme.dimmed(),
            ));
        }
        None => {
            lines.push(Line::styled("nothing playing", theme.dimmed()));
            lines.push(Line::styled(
                "pick a track from the library and press enter",
                theme.dimmed(),
            ));
        }
    }

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}
