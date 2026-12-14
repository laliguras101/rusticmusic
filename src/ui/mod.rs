//! Rendering. Everything here is drawn from `App` state each frame.

pub mod now_playing;
mod theme;
mod visualizer;

use crate::app::{App, InputKind, Screen};
use crate::audio::PlayState;
use crate::format;
use crate::ui::theme::Theme;
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Cell, Clear, Paragraph, Row, Table, TableState};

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
    match app.screen {
        Screen::Main => render_main(frame, chunks[1], app, &theme),
        Screen::NowPlaying => now_playing::render(frame, chunks[1], app, &theme),
    }
    render_footer(frame, chunks[2], app, &theme);

    if app.help_open {
        render_help(frame, area, app, &theme);
    }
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

    let title = match (app.tab, &app.playlist_open) {
        (crate::app::Tab::Library, _) => "library".to_string(),
        (crate::app::Tab::Queue, _) => "queue".to_string(),
        (crate::app::Tab::Playlists, Some(name)) => format!("playlist · {name}"),
        (crate::app::Tab::Playlists, None) => "playlists".to_string(),
    };
    let block = theme.block(&title);
    let inner = block.inner(rows[1]);
    frame.render_widget(block, rows[1]);

    match app.tab {
        crate::app::Tab::Library => render_library(frame, inner, app, theme),
        crate::app::Tab::Queue => render_queue(frame, inner, app, theme),
        crate::app::Tab::Playlists => render_playlists(frame, inner, app, theme),
    }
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

fn render_library(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if app.library_view.is_empty() {
        if app.scanning {
            empty_state(
                frame,
                area,
                "scanning your library…",
                "the player is reading tags in the background",
                theme,
            );
        } else if !app.filter.is_empty() {
            empty_state(
                frame,
                area,
                "no matches",
                "press esc to clear the filter",
                theme,
            );
        } else {
            empty_state(
                frame,
                area,
                "no tracks found",
                "add folders to music_dirs in config.toml",
                theme,
            );
        }
        return;
    }

    let wide = area.width >= 92;
    let mut widths = vec![
        Constraint::Length(2),
        Constraint::Length(4),
        Constraint::Fill(3),
        Constraint::Fill(2),
    ];
    if wide {
        widths.insert(4, Constraint::Fill(2));
    }
    widths.push(Constraint::Length(6));

    let mut rows = Vec::with_capacity(app.library_view.len());
    for (row_index, &library_index) in app.library_view.iter().enumerate() {
        let track = &app.library.tracks()[library_index];
        let playing = app
            .current
            .as_ref()
            .is_some_and(|current| current.id == track.id);
        let mut cells = vec![
            marker_cell(playing, theme),
            Cell::from(Line::styled(
                format!("{:>2}", row_index + 1),
                theme.dimmed(),
            )),
            Cell::from(Line::styled(track.title.clone(), theme.text())),
            Cell::from(Line::styled(track.artist.clone(), theme.dimmed())),
        ];
        if wide {
            cells.push(Cell::from(Line::styled(
                track.album.clone(),
                theme.dimmed(),
            )));
        }
        cells.push(Cell::from(
            Line::from(Span::styled(
                format::duration(track.duration),
                theme.dimmed(),
            ))
            .alignment(Alignment::Right),
        ));
        rows.push(Row::new(cells));
    }

    let mut header = vec![
        Cell::from(""),
        Cell::from("#"),
        Cell::from("Title"),
        Cell::from("Artist"),
    ];
    if wide {
        header.push(Cell::from("Album"));
    }
    header.push(Cell::from(Line::from("Time").alignment(Alignment::Right)));

    let selected = app.selected_library.min(app.library_view.len() - 1);
    render_table(frame, area, rows, header, widths, selected, theme);
}

fn render_queue(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if app.queue.is_empty() {
        empty_state(
            frame,
            area,
            "the queue is empty",
            "select a track and press a to queue it",
            theme,
        );
        return;
    }

    let widths = vec![
        Constraint::Length(2),
        Constraint::Fill(3),
        Constraint::Fill(2),
        Constraint::Length(2),
        Constraint::Length(6),
    ];

    let rows: Vec<Row> = app
        .queue
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let playing = app.queue_index == Some(index);
            Row::new(vec![
                marker_cell(playing, theme),
                Cell::from(Line::styled(track.title.clone(), theme.text())),
                Cell::from(Line::styled(track.artist.clone(), theme.dimmed())),
                Cell::from(Line::styled(
                    track.track_no.map(|no| no.to_string()).unwrap_or_default(),
                    theme.dimmed(),
                )),
                Cell::from(Line::from(Span::styled(
                    format::duration(track.duration),
                    theme.dimmed(),
                ))),
            ])
        })
        .collect();

    let header = vec![
        Cell::from(""),
        Cell::from("Track"),
        Cell::from("Artist"),
        Cell::from("#"),
        Cell::from("Time"),
    ];
    let selected = app.selected_queue.min(app.queue.len() - 1);
    render_table(frame, area, rows, header, widths, selected, theme);
}

fn render_playlists(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if app.playlist_open.is_some() {
        render_playlist_tracks(frame, area, app, theme);
        return;
    }

    if app.playlists.playlists.is_empty() {
        empty_state(
            frame,
            area,
            "no playlists yet",
            "press N to create one from the current queue",
            theme,
        );
        return;
    }

    let widths = vec![
        Constraint::Length(2),
        Constraint::Fill(4),
        Constraint::Length(8),
        Constraint::Length(8),
    ];
    let mut rows = Vec::new();
    for playlist in &app.playlists.playlists {
        let total: u64 = playlist
            .paths
            .iter()
            .filter_map(|path| app.library.find(path))
            .map(|track| track.duration.as_secs())
            .sum();
        rows.push(Row::new(vec![
            Cell::from(""),
            Cell::from(Line::styled(playlist.name.clone(), theme.text())),
            Cell::from(Line::from(Span::styled(
                playlist.paths.len().to_string(),
                theme.dimmed(),
            ))),
            Cell::from(Line::from(Span::styled(
                format::duration(std::time::Duration::from_secs(total)),
                theme.dimmed(),
            ))),
        ]));
    }
    let header = vec![
        Cell::from(""),
        Cell::from("Playlist"),
        Cell::from("Tracks"),
        Cell::from("Time"),
    ];
    let selected = app.selected_playlist.min(app.playlists.playlists.len() - 1);
    render_table(frame, area, rows, header, widths, selected, theme);
}

fn render_playlist_tracks(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if app.playlist_tracks.is_empty() {
        empty_state(
            frame,
            area,
            "this playlist has no playable tracks",
            "missing files are skipped · press esc to go back",
            theme,
        );
        return;
    }

    let widths = vec![
        Constraint::Length(2),
        Constraint::Length(3),
        Constraint::Fill(3),
        Constraint::Fill(2),
        Constraint::Length(6),
    ];
    let rows: Vec<Row> = app
        .playlist_tracks
        .iter()
        .enumerate()
        .map(|(index, (_, track))| {
            let playing = app
                .current
                .as_ref()
                .is_some_and(|current| current.path == track.path);
            Row::new(vec![
                marker_cell(playing, theme),
                Cell::from(Line::styled(
                    track
                        .track_no
                        .map(|no| no.to_string())
                        .unwrap_or_else(|| format!("{}", index + 1)),
                    theme.dimmed(),
                )),
                Cell::from(Line::styled(track.title.clone(), theme.text())),
                Cell::from(Line::styled(track.artist.clone(), theme.dimmed())),
                Cell::from(Line::from(Span::styled(
                    format::duration(track.duration),
                    theme.dimmed(),
                ))),
            ])
        })
        .collect();
    let header = vec![
        Cell::from(""),
        Cell::from("#"),
        Cell::from("Title"),
        Cell::from("Artist"),
        Cell::from("Time"),
    ];
    let selected = app
        .selected_playlist_track
        .min(app.playlist_tracks.len() - 1);
    render_table(frame, area, rows, header, widths, selected, theme);
}

fn marker_cell(playing: bool, theme: &Theme) -> Cell<'static> {
    if playing {
        Cell::from(Line::styled("▶", theme.accent()))
    } else {
        Cell::from("")
    }
}

fn render_table(
    frame: &mut Frame,
    area: Rect,
    rows: Vec<Row<'static>>,
    header: Vec<Cell<'static>>,
    widths: Vec<Constraint>,
    selected: usize,
    theme: &Theme,
) {
    let header = Row::new(header)
        .style(
            Style::new()
                .fg(theme.accent_alt)
                .add_modifier(Modifier::BOLD),
        )
        .bottom_margin(0);
    let table = Table::new(rows, widths)
        .header(header)
        .row_highlight_style(theme.selection())
        .highlight_symbol(Line::from(Span::styled("▌", theme.accent())))
        .column_spacing(1);
    let mut state = TableState::default().with_selected(Some(selected));
    frame.render_stateful_widget(table, area, &mut state);
}

fn empty_state(frame: &mut Frame, area: Rect, headline: &str, hint: &str, theme: &Theme) {
    let rows = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(2),
        Constraint::Fill(1),
    ])
    .split(area);
    let lines = vec![
        Line::styled(headline.to_string(), theme.accent()),
        Line::styled(hint.to_string(), theme.dimmed()),
    ];
    frame.render_widget(Paragraph::new(lines).alignment(Alignment::Center), rows[1]);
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

// ------------------------------------------------------------------ help

fn render_help(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let width = area.width.saturating_sub(4).clamp(20, 68);
    let height = 22.min(area.height.saturating_sub(2));
    let popup = centered(area, width, height);
    frame.render_widget(Clear, popup);

    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme.accent))
        .title(Line::from(Span::styled(" keys ", theme.bold_accent())))
        .style(Style::new().bg(theme.bg).fg(theme.fg));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let binds = [
        ("space", "play / pause"),
        ("enter", "play selected / open"),
        ("j k ↑ ↓", "move selection"),
        ("g G", "jump to top / bottom"),
        ("← →", "seek -5s / +5s"),
        ("+ -", "volume up / down"),
        ("n p", "next / previous track"),
        ("s r", "shuffle / repeat"),
        ("a A", "queue selection / everything"),
        ("d", "remove from queue or playlist"),
        ("/", "search the library"),
        ("tab", "switch library / queue / playlists"),
        ("v", "now playing + visualizer"),
        ("N", "new playlist from queue"),
        ("P", "add selection to playlist"),
        ("i e", "import m3u / export playlist"),
        ("?", "close this help"),
        ("q", "quit"),
    ];
    let mut lines: Vec<Line> = binds
        .iter()
        .map(|(key, description)| {
            Line::from(vec![
                Span::styled(format!(" {key:<10}"), theme.accent()),
                Span::styled((*description).to_string(), theme.text()),
            ])
        })
        .collect();
    lines.push(Line::raw(""));
    lines.push(Line::styled(
        format!(
            " music: {}",
            if app.music_dirs.is_empty() {
                "(set music_dirs in config.toml)".to_string()
            } else {
                app.music_dirs
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        ),
        theme.dimmed(),
    ));
    frame.render_widget(Paragraph::new(lines), inner);
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}
