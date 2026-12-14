//! Rendering. Everything here is drawn from `App` state each frame.

mod theme;

use crate::app::{App, InputKind};
use crate::audio::PlayState;
use crate::format;
use crate::ui::theme::Theme;
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

pub fn render(frame: &mut Frame, app: &mut App) {
    let theme = Theme::for_name(app.config.theme);
    let area = frame.area();
    let chunks = Layout::vertical([
        Constraint::Length(5),
        Constraint::Min(6),
        Constraint::Length(2),
    ])
    .split(area);

    render_header(frame, chunks[0], app, &theme);
    render_main(frame, chunks[1], app, &theme);
    render_footer(frame, chunks[2], app, &theme);
}

// ---------------------------------------------------------------- header

fn render_header(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let block = theme.block("now playing");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 {
        return;
    }

    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(inner);

    let (title, artist) = match &app.current {
        Some(track) => (track.title.clone(), track.artist.clone()),
        None => (
            if app.scanning {
                "scanning your library…".to_string()
            } else {
                "rusticmusic".to_string()
            },
            String::new(),
        ),
    };

    let title_line = Line::from(vec![
        Span::styled(" ♪ ", theme.bold_accent()),
        Span::styled(title, theme.bold_accent()),
    ]);
    let title_cols =
        Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)]).split(rows[0]);
    frame.render_widget(Paragraph::new(title_line), title_cols[0]);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(artist, theme.dimmed())))
            .alignment(Alignment::Right),
        title_cols[1],
    );

    let position = app.current_position();
    let duration = app.current_duration();
    let progress = progress_line(rows[1].width as usize, position, duration, theme);
    frame.render_widget(Paragraph::new(progress), rows[1]);

    let (glyph, state_text, state_style) = match app.status.state() {
        PlayState::Playing => ("▶", "playing", Style::new().fg(theme.good)),
        PlayState::Paused => ("⏸", "paused", Style::new().fg(theme.warn)),
        PlayState::Stopped => ("■", "stopped", Style::new().fg(theme.error)),
    };
    let album = app
        .current
        .as_ref()
        .map(|track| track.album.clone())
        .unwrap_or_default();
    let left = Line::from(vec![
        Span::styled(format!(" {glyph} "), state_style),
        Span::styled(state_text.to_string(), Style::new().fg(theme.dim)),
        Span::styled(
            if album.is_empty() {
                String::new()
            } else {
                format!("  ·  {album}")
            },
            theme.dimmed(),
        ),
    ]);
    let right = Line::from(Span::styled(
        format!(
            "vol {:>3}%  ·  shuffle {}  ·  repeat {} ",
            (app.status.volume() * 100.0).round() as i32,
            if app.shuffle { "on" } else { "off" },
            app.repeat.label()
        ),
        theme.dimmed(),
    ))
    .alignment(Alignment::Right);
    let bottom =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).split(rows[2]);
    frame.render_widget(Paragraph::new(left), bottom[0]);
    frame.render_widget(Paragraph::new(right), bottom[1]);
}

fn progress_line(
    width: usize,
    position: std::time::Duration,
    duration: std::time::Duration,
    theme: &Theme,
) -> Line<'static> {
    if width == 0 {
        return Line::default();
    }
    let elapsed = format::duration(position);
    let total = if duration.is_zero() {
        "--:--".to_string()
    } else {
        format::duration(duration)
    };
    let labels = elapsed.chars().count() + total.chars().count() + 2;
    let bar_width = width.saturating_sub(labels);
    let ratio = if duration.is_zero() {
        0.0
    } else {
        (position.as_secs_f64() / duration.as_secs_f64()).clamp(0.0, 1.0)
    };
    let filled = (ratio * bar_width as f64).round() as usize;

    let mut spans = Vec::with_capacity(bar_width + 4);
    spans.push(Span::styled(elapsed, theme.dimmed()));
    spans.push(Span::raw(" "));
    for i in 0..bar_width {
        let t = if bar_width > 1 {
            i as f32 / (bar_width - 1) as f32
        } else {
            0.0
        };
        if i < filled {
            spans.push(Span::styled("━", Style::new().fg(theme.gradient(t))));
        } else {
            spans.push(Span::styled("─", Style::new().fg(theme.border)));
        }
    }
    spans.push(Span::raw(" "));
    spans.push(Span::styled(total, theme.dimmed()));
    Line::from(spans)
}

// ------------------------------------------------------------------ main

fn render_main(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let rows = Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).split(area);
    render_tabs(frame, rows[0], app, theme);

    let block = theme.block("library");
    let inner = block.inner(rows[1]);
    frame.render_widget(block, rows[1]);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!("{} tracks loaded", app.library.len()),
            theme.dimmed(),
        )))
        .alignment(Alignment::Center),
        inner,
    );
}

fn render_tabs(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let right_text = if app.scanning {
        if let Some((seen, found)) = app.scan_progress {
            format!("scanning · {seen} files · {found} tracks ")
        } else {
            "scanning… ".to_string()
        }
    } else if !app.filter.is_empty() {
        format!("filter: {} ", format::ellipsize(&app.filter, 30))
    } else {
        format!("{} tracks ", app.library.len())
    };

    let tabs = [
        ("library", app.library.len()),
        ("queue", app.queue.len()),
        ("playlists", app.playlists.playlists.len()),
    ];
    let active = match app.tab {
        crate::app::Tab::Library => 0,
        crate::app::Tab::Queue => 1,
        crate::app::Tab::Playlists => 2,
    };
    let mut spans = Vec::new();
    for (index, (name, count)) in tabs.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled(" · ", theme.dimmed()));
        }
        let label = format!(" {name} {count} ");
        let style = if index == active {
            Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)
        } else {
            theme.dimmed()
        };
        spans.push(Span::styled(label, style));
    }

    let right_width = right_text.chars().count() as u16;
    if right_width > 0 && area.width > right_width + 20 {
        let cols =
            Layout::horizontal([Constraint::Min(0), Constraint::Length(right_width)]).split(area);
        frame.render_widget(Paragraph::new(Line::from(spans)), cols[0]);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(right_text, theme.dimmed())))
                .alignment(Alignment::Right),
            cols[1],
        );
    } else {
        frame.render_widget(Paragraph::new(Line::from(spans)), area);
    }
}

// ---------------------------------------------------------------- footer

fn render_footer(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let rows = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).split(area);

    let keys = if area.width >= 110 {
        " space play/pause  enter play  / search  a queue  N playlist  n/p next/prev  ←/→ seek  v visualizer  tab panes  ? help  q quit "
    } else {
        " space play  enter play  / search  a queue  tab panes  v visualizer  ? help  q quit "
    };
    frame.render_widget(
        Paragraph::new(Line::styled(keys, Style::new().fg(theme.border))),
        rows[0],
    );

    let (left, left_style) = if let Some(input) = &app.input {
        match input.kind {
            InputKind::Search => (
                format!(" / {}▏  {} matches", input.text, app.library_view.len()),
                theme.accent(),
            ),
            InputKind::NewPlaylist => (
                format!(" new playlist name: {}▏", input.text),
                theme.accent(),
            ),
            InputKind::Import => (format!(" import m3u path: {}▏", input.text), theme.accent()),
        }
    } else if let Some((message, _)) = &app.message {
        (format!(" {message}"), Style::new().fg(theme.accent_alt))
    } else if !app.filter.is_empty() {
        (
            format!(" filter: {}", app.filter),
            Style::new().fg(theme.accent_alt),
        )
    } else if app.scanning {
        (" reading tags…".to_string(), theme.dimmed())
    } else if let Some(at) = app.pending_start {
        (
            format!(" paused at {} · space resumes", format::duration(at)),
            Style::new().fg(theme.accent_alt),
        )
    } else {
        (" ready".to_string(), theme.dimmed())
    };

    let right = if app.scanning {
        if let Some((seen, _)) = app.scan_progress {
            format!(" {seen} files scanned ")
        } else {
            " scanning ".to_string()
        }
    } else {
        format!(" {} tracks · queue {} ", app.library.len(), app.queue.len())
    };

    let left_width = left.chars().count();
    let right_width = right.chars().count();
    let available = area.width as usize;
    let pad = available.saturating_sub(left_width + right_width + 1);
    let line = if pad > 0 {
        Line::from(vec![
            Span::styled(left, left_style),
            Span::raw(" ".repeat(pad)),
            Span::styled(right, theme.dimmed()),
        ])
    } else {
        Line::from(Span::styled(
            format::ellipsize(&left, available.saturating_sub(1)),
            left_style,
        ))
    };
    frame.render_widget(Paragraph::new(line), rows[1]);
}
