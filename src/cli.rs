//! Command line arguments.

use std::path::PathBuf;

use clap::Parser;

use crate::config::expand_path;

#[derive(Debug, Parser)]
#[command(
    name = "rusticmusic",
    version,
    about = "A terminal music player with a live spectrum visualizer"
)]
pub struct Cli {
    /// Music folders to scan, overriding the config file. Can be repeated.
    #[arg(long = "music-dir", value_name = "DIR")]
    pub music_dirs: Vec<PathBuf>,

    /// Play a file and print progress instead of opening the UI (diagnostics).
    #[arg(long = "check-audio", value_name = "FILE", hide = true)]
    pub check_audio: Option<PathBuf>,

    #[arg(long, default_value_t = 3.0, hide = true)]
    pub seconds: f32,
}

impl Cli {
    pub fn music_dirs(&self) -> Vec<PathBuf> {
        self.music_dirs
            .iter()
            .map(|p| expand_path(&p.to_string_lossy()))
            .collect()
    }
}
