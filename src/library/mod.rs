//! Music library: scanning, tags, caching and cover art.

mod cover;

pub use cover::{CoverEvent, spawn_cover_load};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use lofty::prelude::*;
use lofty::tag::ItemKey;
use serde::{Deserialize, Serialize};

const CACHE_VERSION: u32 = 1;
const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "m4a", "m4b", "mp4", "aac", "wav", "wave",
];

/// One playable track, with everything the UI needs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    /// Stable id derived from the path; used for cover caching.
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub year: Option<u16>,
    pub genre: Option<String>,
    pub duration: Duration,
    pub mtime: u64,
    pub size: u64,
}

impl Track {
    pub fn from_path(path: &Path) -> Result<Self> {
        let metadata = std::fs::metadata(path)
            .with_context(|| format!("reading metadata for {}", path.display()))?;
        let mtime = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let size = metadata.len();

        let mut track = Self {
            id: hash_path(path),
            path: path.to_path_buf(),
            title: path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Unknown".into()),
            artist: "Unknown Artist".into(),
            album: "Unknown Album".into(),
            album_artist: None,
            track_no: None,
            disc_no: None,
            year: None,
            genre: None,
            duration: Duration::ZERO,
            mtime,
            size,
        };

        // Tags are a nice-to-have: an unreadable tag must still yield a
        // playable track, so parse errors fall back to the filename.
        let Ok(tagged) = lofty::read_from_path(path) else {
            return Ok(track);
        };

        track.duration = tagged.properties().duration();

        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(title) = non_empty(tag.title().as_deref()) {
                track.title = title.to_string();
            }
            if let Some(artist) = non_empty(tag.artist().as_deref()) {
                track.artist = artist.to_string();
            }
            if let Some(album) = non_empty(tag.album().as_deref()) {
                track.album = album.to_string();
            }
            track.album_artist = tag
                .get_string(ItemKey::AlbumArtist)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            track.track_no = tag.track();
            track.disc_no = tag.disk();
            track.year = tag.date().map(|date| date.year).filter(|y| *y > 0);
            track.genre = non_empty(tag.genre().as_deref()).map(str::to_string);
        }

        Ok(track)
    }

    /// The artist used for grouping, which prefers the album artist tag.
    pub fn grouping_artist(&self) -> &str {
        self.album_artist.as_deref().unwrap_or(&self.artist)
    }

    pub fn display_artist(&self) -> &str {
        &self.artist
    }

    pub fn sort_key(&self) -> (String, String, u32, u32, String) {
        (
            self.grouping_artist().to_lowercase(),
            self.album.to_lowercase(),
            self.disc_no.unwrap_or(0),
            self.track_no.unwrap_or(0),
            self.title.to_lowercase(),
        )
    }

    pub fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        self.title.to_lowercase().contains(&query)
            || self.artist.to_lowercase().contains(&query)
            || self.album.to_lowercase().contains(&query)
            || self
                .genre
                .as_deref()
                .is_some_and(|g| g.to_lowercase().contains(&query))
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

/// A stable 64-bit FNV-1a hash of the path. `DefaultHasher` is explicitly not
/// stable across Rust versions, and cover cache keys must survive upgrades.
pub fn hash_path(path: &Path) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.as_os_str().as_encoded_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[derive(Debug, Default)]
pub struct Library {
    tracks: Vec<Track>,
}

impl Library {
    pub fn new(tracks: Vec<Track>) -> Self {
        let mut library = Self { tracks };
        library.sort();
        library
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn find(&self, path: &Path) -> Option<&Track> {
        self.tracks.iter().find(|t| t.path == path)
    }

    pub fn sort(&mut self) {
        self.tracks.sort_by_key(Track::sort_key);
    }

    /// Indices of tracks matching `query`, in library order.
    pub fn filtered(&self, query: &str) -> Vec<usize> {
        let query = query.trim();
        if query.is_empty() {
            return (0..self.tracks.len()).collect();
        }
        self.tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| track.matches(query))
            .map(|(index, _)| index)
            .collect()
    }

    pub fn add_scan(&mut self, tracks: Vec<Track>) {
        self.tracks = tracks;
        self.sort();
    }

    /// Loads the JSON cache; a corrupt cache is treated as empty rather than
    /// preventing the player from starting.
    pub fn load_cache(path: &Path) -> Vec<Track> {
        #[derive(Deserialize)]
        struct Cache {
            version: u32,
            tracks: Vec<Track>,
        }

        let Ok(text) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        match serde_json::from_str::<Cache>(&text) {
            Ok(cache) if cache.version == CACHE_VERSION => cache.tracks,
            _ => Vec::new(),
        }
    }

    pub fn save_cache(&self, path: &Path) -> Result<()> {
        #[derive(Serialize)]
        struct Cache<'a> {
            version: u32,
            tracks: &'a [Track],
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let cache = Cache {
            version: CACHE_VERSION,
            tracks: &self.tracks,
        };
        let text = serde_json::to_string(&cache)?;
        std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }
}

#[derive(Debug)]
pub enum ScanEvent {
    Progress { seen: usize, found: usize },
    Done { tracks: Vec<Track>, errors: usize },
    Failed(String),
}

/// Scans music directories on a background thread.
///
/// Cached tracks whose size and mtime still match are reused without opening
/// the file, which makes a rescan of an unchanged library cheap.
pub fn spawn_scan(dirs: Vec<PathBuf>, cached: Vec<Track>, tx: Sender<ScanEvent>) {
    std::thread::Builder::new()
        .name("scanner".into())
        .spawn(move || {
            let cache: HashMap<PathBuf, Track> =
                cached.into_iter().map(|t| (t.path.clone(), t)).collect();
            let mut tracks = Vec::new();
            let mut errors = 0usize;
            let mut seen = 0usize;

            for dir in dirs {
                if !dir.exists() {
                    errors += 1;
                    let _ = tx.send(ScanEvent::Failed(format!(
                        "music folder does not exist: {}",
                        dir.display()
                    )));
                    continue;
                }
                for entry in walkdir::WalkDir::new(&dir)
                    .follow_links(false)
                    .into_iter()
                    .filter_entry(|e| !is_hidden(e.path()))
                {
                    let Ok(entry) = entry else {
                        errors += 1;
                        continue;
                    };
                    if !entry.file_type().is_file() || !has_audio_extension(entry.path()) {
                        continue;
                    }
                    seen += 1;
                    if seen.is_multiple_of(32) {
                        let _ = tx.send(ScanEvent::Progress {
                            seen,
                            found: tracks.len(),
                        });
                    }

                    let path = entry.path();
                    match std::fs::metadata(path) {
                        Ok(meta) => {
                            let mtime = meta
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                                .map_or(0, |d| d.as_secs());
                            let size = meta.len();
                            if let Some(hit) = cache.get(path)
                                && hit.mtime == mtime
                                && hit.size == size
                            {
                                tracks.push(hit.clone());
                                continue;
                            }
                        }
                        Err(_) => errors += 1,
                    }

                    match Track::from_path(path) {
                        Ok(track) => tracks.push(track),
                        Err(_) => errors += 1,
                    }
                }
            }

            let _ = tx.send(ScanEvent::Done { tracks, errors });
        })
        .expect("spawning scanner thread");
}

fn has_audio_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .is_some_and(|ext| AUDIO_EXTENSIONS.contains(&ext.as_str()))
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// Writes a minimal 16-bit mono PCM WAV so tests need no fixtures.
    fn write_wav(path: &Path, seconds: f32) {
        let rate = 44_100u32;
        let frames = (rate as f32 * seconds) as u32;
        let mut data = Vec::new();
        for i in 0..frames {
            let sample = (std::f32::consts::TAU * 440.0 * i as f32 / rate as f32).sin();
            data.extend_from_slice(&((sample * 8000.0) as i16).to_le_bytes());
        }
        let mut file = std::fs::File::create(path).unwrap();
        file.write_all(b"RIFF").unwrap();
        file.write_all(&(36 + data.len() as u32).to_le_bytes())
            .unwrap();
        file.write_all(b"WAVEfmt ").unwrap();
        file.write_all(&16u32.to_le_bytes()).unwrap();
        file.write_all(&1u16.to_le_bytes()).unwrap();
        file.write_all(&1u16.to_le_bytes()).unwrap();
        file.write_all(&rate.to_le_bytes()).unwrap();
        file.write_all(&(rate * 2).to_le_bytes()).unwrap();
        file.write_all(&2u16.to_le_bytes()).unwrap();
        file.write_all(&16u16.to_le_bytes()).unwrap();
        file.write_all(b"data").unwrap();
        file.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
        file.write_all(&data).unwrap();
    }

    #[test]
    fn reads_duration_and_falls_back_to_filename() {
        let dir = std::env::temp_dir().join("rusticmusic-library-test");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("My Song.wav");
        write_wav(&file, 0.5);

        let track = Track::from_path(&file).unwrap();
        assert_eq!(track.title, "My Song");
        assert_eq!(track.artist, "Unknown Artist");
        assert!(track.duration.as_millis() >= 450);
    }

    #[test]
    fn scans_only_audio_files() {
        let dir = std::env::temp_dir().join("rusticmusic-scan-test");
        std::fs::create_dir_all(&dir).unwrap();
        write_wav(&dir.join("a.wav"), 0.1);
        std::fs::write(dir.join("notes.txt"), "not audio").unwrap();

        let (tx, rx) = std::sync::mpsc::channel();
        spawn_scan(vec![dir], Vec::new(), tx);
        let ScanEvent::Done { tracks, .. } = rx.recv().unwrap() else {
            panic!("expected a completed scan");
        };
        assert_eq!(tracks.len(), 1);
    }

    #[test]
    fn hash_is_stable_and_distinct() {
        assert_eq!(
            hash_path(Path::new("/a/b.mp3")),
            hash_path(Path::new("/a/b.mp3"))
        );
        assert_ne!(
            hash_path(Path::new("/a/b.mp3")),
            hash_path(Path::new("/a/c.mp3"))
        );
    }
}
