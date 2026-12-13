//! Playlists backed by plain file paths, plus M3U import/export.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Playlist {
    pub name: String,
    pub paths: Vec<PathBuf>,
}

impl Playlist {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            paths: Vec::new(),
        }
    }
}

/// The set of playlists managed by the player.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PlaylistStore {
    pub playlists: Vec<Playlist>,
}

impl PlaylistStore {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?;
        Ok(serde_json::from_str(&text)
            .with_context(|| format!("parsing {}", path.display()))?)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&Playlist> {
        self.playlists.iter().find(|p| p.name == name)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Playlist> {
        self.playlists.iter_mut().find(|p| p.name == name)
    }

    /// Adds or replaces a playlist, keeping the list sorted by name.
    pub fn upsert(&mut self, playlist: Playlist) {
        match self.get_mut(&playlist.name) {
            Some(existing) => *existing = playlist,
            None => self.playlists.push(playlist),
        }
        self.playlists.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    }

    pub fn remove(&mut self, name: &str) {
        self.playlists.retain(|p| p.name != name);
    }
}

/// Parses an M3U/M3U8 file into a list of track paths.
///
/// Relative entries are resolved against the playlist's directory, which is
/// how most players (and `mpv --playlist`) interpret them.
pub fn load_m3u(path: &Path) -> Result<Vec<PathBuf>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?;
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    let mut tracks = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let entry = PathBuf::from(line);
        tracks.push(if entry.is_absolute() {
            entry
        } else {
            base.join(entry)
        });
    }
    Ok(tracks)
}

/// Writes an M3U8 playlist. UTF-8 paths and long titles are safe here.
pub fn save_m3u(path: &Path, playlist: &Playlist) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut out = String::from("#EXTM3U\n");
    for track in &playlist.paths {
        out.push_str(&format!("#EXTINF:-1,{}\n", track.display()));
        out.push_str(&format!("{}\n", track.display()));
    }
    std::fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_m3u_comments_and_relative_paths() {
        let dir = std::env::temp_dir().join("rusticmusic-m3u-test");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("list.m3u");
        std::fs::write(
            &file,
            "#EXTM3U\n#EXTINF:12,Artist - Title\nlocal/song.mp3\n/tmp/absolute.flac\n",
        )
        .unwrap();

        let tracks = load_m3u(&file).unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0], dir.join("local/song.mp3"));
        assert_eq!(tracks[1], PathBuf::from("/tmp/absolute.flac"));
    }

    #[test]
    fn store_upsert_replaces_by_name() {
        let mut store = PlaylistStore::default();
        store.upsert(Playlist::new("Mix"));
        store.upsert(Playlist::new("Ambient"));
        let mut mix = Playlist::new("Mix");
        mix.paths.push(PathBuf::from("/music/a.mp3"));
        store.upsert(mix);
        assert_eq!(store.playlists.len(), 2);
        assert_eq!(store.get("Mix").unwrap().paths.len(), 1);
        store.remove("Ambient");
        assert_eq!(store.playlists.len(), 1);
    }
}
