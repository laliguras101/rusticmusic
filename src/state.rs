//! Session state that survives a restart: queue, position and preferences.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RepeatMode::Off => "off",
            RepeatMode::All => "all",
            RepeatMode::One => "one",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionState {
    pub queue: Vec<PathBuf>,
    pub current: Option<PathBuf>,
    pub position_ms: u64,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: RepeatMode,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            queue: Vec::new(),
            current: None,
            position_ms: 0,
            volume: 0.8,
            shuffle: false,
            repeat: RepeatMode::Off,
        }
    }
}

impl SessionState {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut state: Self =
            serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        state.volume = state.volume.clamp(0.0, 2.0);
        Ok(state)
    }

    /// Writes through a temporary file and renames it, so a crash mid-save
    /// cannot leave a truncated state file behind.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, path).with_context(|| format!("renaming {}", tmp.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_cycles() {
        assert_eq!(RepeatMode::Off.next(), RepeatMode::All);
        assert_eq!(RepeatMode::All.next(), RepeatMode::One);
        assert_eq!(RepeatMode::One.next(), RepeatMode::Off);
    }

    #[test]
    fn saves_and_loads_session() {
        let dir = std::env::temp_dir().join("rusticmusic-state-test");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("state.json");

        let state = SessionState {
            queue: vec![PathBuf::from("/music/a.flac")],
            current: Some(PathBuf::from("/music/a.flac")),
            position_ms: 12_500,
            volume: 1.25,
            shuffle: true,
            repeat: RepeatMode::One,
        };
        state.save(&file).unwrap();

        let loaded = SessionState::load(&file).unwrap();
        assert_eq!(loaded.queue, state.queue);
        assert_eq!(loaded.position_ms, 12_500);
        assert_eq!(loaded.volume, 1.25);
        assert!(loaded.shuffle);
        assert_eq!(loaded.repeat, RepeatMode::One);
    }
}
