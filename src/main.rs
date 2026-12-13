mod audio;
mod cli;
mod config;
mod format;
mod library;
mod playlist;
mod state;

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::bail;
use clap::Parser;

use crate::audio::{Event, PlayState};
use crate::config::Paths;

fn main() -> anyhow::Result<()> {
    let cli = cli::Cli::parse();

    if let Some(file) = &cli.check_audio {
        return check_audio(file, cli.seconds);
    }

    let paths = Paths::discover();
    let config = config::Config::load(&paths)?;
    let dirs = if cli.music_dirs.is_empty() {
        config.music_dirs.clone()
    } else {
        cli.music_dirs()
    };

    println!("rusticmusic {}", env!("CARGO_PKG_VERSION"));
    println!("music folders: {:?}", dirs);
    println!("config:        {}", paths.config_file.display());
    println!("the player UI is wired up in the next step");
    Ok(())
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
