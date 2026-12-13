//! User configuration stored in the platform config directory.
//!
//! Everything has a default, so the file is created on first run and a user
//! only needs to edit the settings they care about.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// The theme used by the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeName {
    /// Deep blue/grey palette, easy on the eyes.
    #[default]
    Midnight,
    /// Warm, high-contrast palette.
    Ember,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Folders scanned for music files.
    pub music_dirs: Vec<PathBuf>,
    /// Visual theme.
    pub theme: ThemeName,
    /// Restore the previous queue and position on startup.
    pub resume: bool,
    /// Number of bars in the spectrum visualizer.
    pub visualizer_bars: usize,
    /// Volume step for the `+`/`-` keys, as a fraction of full volume.
    pub volume_step: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            music_dirs: default_music_dirs(),
            theme: ThemeName::Midnight,
            resume: true,
            visualizer_bars: 56,
            volume_step: 0.05,
        }
    }
}

fn default_music_dirs() -> Vec<PathBuf> {
    dirs::audio_dir().into_iter().collect()
}

/// Where the config, library cache, playlists and session state live.
#[derive(Debug, Clone)]
pub struct Paths {
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl Paths {
    pub fn discover() -> Self {
        let config_dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("rusticmusic");
        let data_dir = dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("rusticmusic");
        let cache_dir = dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("rusticmusic");
        Self {
            config_file: config_dir.join("config.toml"),
            data_dir,
            cache_dir,
        }
    }

    pub fn library_file(&self) -> PathBuf {
        self.data_dir.join("library.json")
    }

    pub fn state_file(&self) -> PathBuf {
        self.data_dir.join("state.json")
    }

    pub fn playlists_file(&self) -> PathBuf {
        self.data_dir.join("playlists.json")
    }

    pub fn covers_dir(&self) -> PathBuf {
        self.cache_dir.join("covers")
    }

    pub fn playlist_dir(&self) -> PathBuf {
        self.data_dir.join("playlists")
    }
}

impl Config {
    /// Loads the config, creating it with defaults when it does not exist.
    pub fn load(paths: &Paths) -> Result<Self> {
        if !paths.config_file.exists() {
            let config = Config::default();
            config.save(paths)?;
            return Ok(config);
        }
        let text = std::fs::read_to_string(&paths.config_file)
            .with_context(|| format!("reading {}", paths.config_file.display()))?;
        let config: Config = toml::from_str(&text)
            .with_context(|| format!("parsing {}", paths.config_file.display()))?;
        Ok(config)
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        if let Some(parent) = paths.config_file.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let text = toml::to_string_pretty(self)?;
        std::fs::write(&paths.config_file, text)
            .with_context(|| format!("writing {}", paths.config_file.display()))?;
        Ok(())
    }
}

/// Expands `~` and environment-variable-free paths for CLI arguments.
pub fn expand_path(raw: &str) -> PathBuf {
    if raw == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from(raw));
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    Path::new(raw).to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_toml() {
        let config = Config {
            music_dirs: vec![PathBuf::from("/tmp/music")],
            theme: ThemeName::Ember,
            resume: false,
            visualizer_bars: 32,
            volume_step: 0.1,
        };
        let text = toml::to_string_pretty(&config).unwrap();
        let parsed: Config = toml::from_str(&text).unwrap();
        assert_eq!(parsed.music_dirs, config.music_dirs);
        assert_eq!(parsed.theme, ThemeName::Ember);
        assert!(!parsed.resume);
        assert_eq!(parsed.visualizer_bars, 32);
    }

    #[test]
    fn expands_tilde() {
        let expanded = expand_path("~/music");
        assert!(!expanded.to_string_lossy().starts_with('~'));
        assert!(expanded.ends_with("music"));
    }
}
