mod app;
mod audio;
mod cli;
mod config;
mod format;
mod library;
mod playlist;
mod state;
mod ui;

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::bail;
use clap::Parser;
use crossterm::event::{self, Event as CrosstermEvent, KeyEventKind};
use ratatui_image::picker::Picker;
use ratatui_image::picker::cap_parser::QueryStdioOptions;

use crate::audio::{Event, PlayState};
use crate::config::Paths;

const TICK: Duration = Duration::from_millis(33);

fn main() -> anyhow::Result<()> {
    let cli = cli::Cli::parse();

    if let Some(file) = &cli.check_audio {
        return check_audio(file, cli.seconds);
    }

    run_tui(&cli)
}

fn run_tui(cli: &cli::Cli) -> anyhow::Result<()> {
    let paths = Paths::discover();
    let config = config::Config::load(&paths)?;
    let music_dirs = if cli.music_dirs.is_empty() {
        config.music_dirs.clone()
    } else {
        cli.music_dirs()
    };

    let mut terminal = ratatui::init();
    // Restore the terminal even if a later step returns an error.
    let _guard = TerminalGuard;

    // Must happen before the event loop reads from stdin. Terminals that do
    // not answer the capability query make this wait for the timeout, so keep
    // it short: the half-block fallback still draws album art.
    let picker = Picker::from_query_stdio_with_options(QueryStdioOptions {
        timeout_ms: 600,
        ..Default::default()
    })
    .unwrap_or_else(|_| Picker::halfblocks());
    let mut app = app::App::new(paths, config, music_dirs, picker);

    loop {
        terminal.draw(|frame| ui::render(frame, &mut app))?;

        if event::poll(TICK)? {
            match event::read()? {
                CrosstermEvent::Key(key)
                    if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
                {
                    app.on_key(key);
                }
                _ => {}
            }
        }

        app.tick();

        if app.should_quit {
            break;
        }
    }

    app.save_session();
    Ok(())
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        ratatui::restore();
    }
}

/// Headless playback check: plays a file and reports position/duration.
fn check_audio(path: &Path, seconds: f32) -> anyhow::Result<()> {
    let (event_tx, event_rx) = mpsc::channel();
    let audio = audio::Audio::spawn(event_tx, 0.7);
    audio.play(path, Duration::ZERO);

    let deadline = Instant::now() + Duration::from_secs_f32(seconds);
    let mut error: Option<String> = None;

    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match event_rx.recv_timeout(remaining.min(Duration::from_millis(250))) {
            Ok(Event::Ready) => println!("audio device ready"),
            Ok(Event::Started { path, duration }) => {
                println!("started {} ({:?})", path.display(), duration);
            }
            Ok(Event::Finished) => {
                println!("finished");
                break;
            }
            Ok(Event::Error(message)) => {
                error = Some(message);
                break;
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if audio.status().state() == PlayState::Playing {
                    println!(
                        "position {:.2}s / {}",
                        audio.status().position().as_secs_f32(),
                        audio
                            .status()
                            .duration()
                            .map(|d| format!("{:.2}s", d.as_secs_f32()))
                            .unwrap_or_else(|| "?".into())
                    );
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let status = audio.status();
    println!(
        "final: state={:?} position={:.2}s duration={:?} volume={:.2}",
        status.state(),
        status.position().as_secs_f32(),
        status.duration(),
        status.volume()
    );

    if let Some(error) = error {
        bail!(error);
    }
    Ok(())
}
