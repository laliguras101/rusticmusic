//! Application state and input handling.
//!
//! Only the UI thread mutates `App`. Background threads (audio, scanner,
//! cover extraction) communicate through channels that `App::tick` drains.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rand::Rng;
use ratatui_image::picker::Picker;
use ratatui_image::protocol::StatefulProtocol;
use ringbuf::HeapCons;
use ringbuf::traits::Consumer;

use crate::audio::{self, Audio, PlayState, Spectrum};
use crate::config::{Config, Paths};
use crate::format;
use crate::library::{self, CoverEvent, Library, ScanEvent, Track, spawn_cover_load};
use crate::playlist::{self, Playlist, PlaylistStore};
use crate::state::{RepeatMode, SessionState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Library,
    Queue,
    Playlists,
}

impl Tab {
    fn next(self) -> Self {
        match self {
            Tab::Library => Tab::Queue,
            Tab::Queue => Tab::Playlists,
            Tab::Playlists => Tab::Library,
        }
    }

    fn previous(self) -> Self {
        match self {
            Tab::Library => Tab::Playlists,
            Tab::Queue => Tab::Library,
            Tab::Playlists => Tab::Queue,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Main,
    NowPlaying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    Search,
    NewPlaylist,
    Import,
}

#[derive(Debug, Clone)]
pub struct Input {
    pub kind: InputKind,
    pub text: String,
}

pub struct App {
    // Persistence.
    pub paths: Paths,
    pub config: Config,
    pub music_dirs: Vec<PathBuf>,

    // Screens.
    pub should_quit: bool,
    pub tab: Tab,
    pub screen: Screen,
    pub help_open: bool,
    pub input: Option<Input>,
    pub entry_frame: u64,

    // Library and views.
    pub library: Library,
    pub library_view: Vec<usize>,
    pub filter: String,
    pub selected_library: usize,
    pub scanning: bool,
    pub scan_progress: Option<(usize, usize)>,

    // Queue and playback.
    pub queue: Vec<Track>,
    pub queue_index: Option<usize>,
    pub selected_queue: usize,
    pub current: Option<Track>,
    pub pending_start: Option<Duration>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub selected_playlist: usize,
    pub playlist_open: Option<String>,
    pub playlist_tracks: Vec<(usize, Track)>,
    pub selected_playlist_track: usize,

    pub playlists: PlaylistStore,

    // Audio and visualization.
    pub audio: Audio,
    pub status: Arc<audio::Status>,
    pub spectrum: Spectrum,
    tap: Option<HeapCons<f32>>,
    tap_rate: u32,
    tap_channels: usize,
    samples: std::collections::VecDeque<f32>,
    pub cover: Option<StatefulProtocol>,
    pub cover_track: Option<u64>,
    pub picker: Picker,

    // Messages.
    pub message: Option<(String, Instant)>,
    last_save: Instant,

    // Event channels.
    audio_events: Receiver<audio::Event>,
    scan_events: Receiver<ScanEvent>,
    cover_events: Receiver<CoverEvent>,
    cover_tx: Sender<CoverEvent>,
}

impl App {
    pub fn new(paths: Paths, config: Config, music_dirs: Vec<PathBuf>, picker: Picker) -> Self {
        let cached = Library::load_cache(&paths.library_file());
        let library = Library::new(cached.clone());
        let session = SessionState::load(&paths.state_file()).unwrap_or_default();
        let playlists = PlaylistStore::load(&paths.playlists_file()).unwrap_or_default();

        let (audio_tx, audio_events) = mpsc::channel();
        let audio = Audio::spawn(audio_tx, session.volume);
        let status = audio.status().clone();

        let (scan_tx, scan_events) = mpsc::channel();
        let scanning = !music_dirs.is_empty();
        if scanning {
            library::spawn_scan(music_dirs.clone(), cached, scan_tx);
        }

        let (cover_tx, cover_events) = mpsc::channel();

        let mut app = Self {
            paths,
            config: config.clone(),
            music_dirs,
            should_quit: false,
            tab: Tab::Library,
            screen: Screen::Main,
            help_open: false,
            input: None,
            entry_frame: 0,
            library_view: (0..library.len()).collect(),
            library,
            filter: String::new(),
            selected_library: 0,
            scanning,
            scan_progress: None,
            queue: Vec::new(),
            queue_index: None,
            selected_queue: 0,
            current: None,
            pending_start: None,
            shuffle: session.shuffle,
            repeat: session.repeat,
            selected_playlist: 0,
            playlist_open: None,
            playlist_tracks: Vec::new(),
            selected_playlist_track: 0,
            playlists,
            audio,
            status,
            spectrum: Spectrum::new(config.visualizer_bars.clamp(8, 160)),
            tap: None,
            tap_rate: 44_100,
            tap_channels: 2,
            samples: std::collections::VecDeque::new(),
            cover: None,
            cover_track: None,
            picker,
            message: None,
            last_save: Instant::now(),
            audio_events,
            scan_events,
            cover_events,
            cover_tx,
        };

        app.restore_session(session);
        app.refresh_view();
        app
    }

    fn restore_session(&mut self, session: SessionState) {
        if !self.config.resume {
            return;
        }
        self.queue = session
            .queue
            .iter()
            .filter_map(|path| self.library.find(path).cloned())
            .collect();

        if let Some(path) = &session.current {
            self.current = self.library.find(path).cloned();
            if self.current.is_some() {
                self.pending_start = Some(Duration::from_millis(session.position_ms));
            }
        }

        self.queue_index = self.current.as_ref().and_then(|current| {
            self.queue
                .iter()
                .position(|track| track.path == current.path)
        });
        self.selected_queue = self.queue_index.unwrap_or(0);
    }

    fn restore_queue_after_scan(&mut self) {
        // First launch has no cached library, so the session queue may only
        // become resolvable now. Never overwrite a queue the user started
        // building while the scan was running.
        if self.queue.is_empty() && self.queue_index.is_none() && self.current.is_none() {
            let session = SessionState::load(&self.paths.state_file()).unwrap_or_default();
            self.restore_session(session);
        }
    }

    pub fn refresh_view(&mut self) {
        self.library_view = self.library.filtered(&self.filter);
        if self.selected_library >= self.library_view.len() {
            self.selected_library = self.library_view.len().saturating_sub(1);
        }
        if let Some(name) = self.playlist_open.clone() {
            self.playlist_tracks = self.resolve_playlist(&name);
            if self.selected_playlist_track >= self.playlist_tracks.len() {
                self.selected_playlist_track = self.playlist_tracks.len().saturating_sub(1);
            }
        }
    }

    fn resolve_playlist(&self, name: &str) -> Vec<(usize, Track)> {
        let Some(playlist) = self.playlists.get(name) else {
            return Vec::new();
        };
        playlist
            .paths
            .iter()
            .enumerate()
            .filter_map(|(index, path)| self.library.find(path).map(|track| (index, track.clone())))
            .collect()
    }

    // ---------------------------------------------------------------- tick

    pub fn tick(&mut self) {
        self.drain_audio();
        self.drain_scans();
        self.drain_covers();

        // Pull whatever the audio thread tapped since the last frame.
        if let Some(tap) = self.tap.as_mut() {
            let mut chunk = [0.0f32; 4096];
            loop {
                let read = tap.pop_slice(&mut chunk);
                if read == 0 {
                    break;
                }
                self.samples.extend(chunk[..read].iter().copied());
            }
            while self.samples.len() > 32_768 {
                self.samples.pop_front();
            }
        }

        if self.status.state() == PlayState::Playing && !self.samples.is_empty() {
            let samples = self.samples.make_contiguous();
            self.spectrum
                .update(samples, self.tap_rate, self.tap_channels);
        } else {
            self.spectrum.decay();
        }

        if self
            .message
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(4))
        {
            self.message = None;
        }

        self.entry_frame = self.entry_frame.wrapping_add(1);

        if self.last_save.elapsed() > Duration::from_secs(5) {
            self.save_session();
            self.last_save = Instant::now();
        }
    }

    fn drain_audio(&mut self) {
        while let Ok(event) = self.audio_events.try_recv() {
            match event {
                audio::Event::Ready => {}
                audio::Event::Started { .. } => {}
                audio::Event::Tap {
                    samples,
                    sample_rate,
                    channels,
                } => {
                    self.tap = Some(samples);
                    self.tap_rate = sample_rate;
                    self.tap_channels = channels.max(1) as usize;
                    self.samples.clear();
                }
                audio::Event::Finished => self.on_finished(),
                audio::Event::Error(error) => self.set_message(error),
            }
        }
    }

    fn drain_scans(&mut self) {
        while let Ok(event) = self.scan_events.try_recv() {
            match event {
                ScanEvent::Progress { seen, found } => {
                    self.scan_progress = Some((seen, found));
                }
                ScanEvent::Done { tracks, errors } => {
                    let count = tracks.len();
                    self.library.add_scan(tracks);
                    self.scanning = false;
                    self.scan_progress = None;
                    self.restore_queue_after_scan();
                    self.refresh_view();
                    if let Err(error) = self.library.save_cache(&self.paths.library_file()) {
                        self.set_message(format!("saving library: {error}"));
                    } else if errors > 0 {
                        self.set_message(format!(
                            "library: {count} tracks ({errors} files skipped)"
                        ));
                    } else {
                        self.set_message(format!("library: {count} tracks"));
                    }
                }
                ScanEvent::Failed(error) => {
                    self.scanning = false;
                    self.set_message(error);
                }
            }
        }
    }

    fn drain_covers(&mut self) {
        while let Ok(CoverEvent::Ready { track_id, image }) = self.cover_events.try_recv() {
            if self.current.as_ref().is_some_and(|t| t.id == track_id) {
                self.cover = Some(self.picker.new_resize_protocol(image));
                self.cover_track = Some(track_id);
            }
        }
    }

    fn on_finished(&mut self) {
        if self.repeat == RepeatMode::One {
            if let Some(track) = self.current.clone() {
                self.start_track(track, Duration::ZERO);
            }
            return;
        }
        self.next_track();
    }

    // ------------------------------------------------------------ playback

    pub fn toggle_play(&mut self) {
        match self.status.state() {
            PlayState::Playing => self.audio.pause(),
            PlayState::Paused => self.audio.resume(),
            PlayState::Stopped => {
                if let Some(track) = self.current.clone() {
                    let start = self.pending_start.unwrap_or(Duration::ZERO);
                    self.start_track(track, start);
                } else if !self.queue.is_empty() {
                    let index = self.queue_index.unwrap_or(0).min(self.queue.len() - 1);
                    self.play_queue_index(index);
                } else {
                    self.play_selected_library();
                }
            }
        }
    }

    pub fn start_track(&mut self, track: Track, start: Duration) {
        self.audio.play(track.path.clone(), start);
        self.pending_start = None;
        self.current = Some(track.clone());

        if self.cover_track != Some(track.id) {
            self.cover = None;
            self.cover_track = Some(track.id);
            spawn_cover_load(
                track.id,
                track.path.clone(),
                self.paths.covers_dir(),
                self.cover_tx.clone(),
            );
        }
    }

    fn play_selected_library(&mut self) {
        let Some(&library_index) = self.library_view.get(self.selected_library) else {
            return;
        };
        let queue: Vec<Track> = self
            .library_view
            .iter()
            .map(|&index| self.library.tracks()[index].clone())
            .collect();
        let track = queue[self.selected_library].clone();
        self.queue = queue;
        self.queue_index = Some(self.selected_library);
        self.selected_queue = self.selected_library;
        let _ = library_index;
        self.start_track(track, Duration::ZERO);
    }

    fn play_queue_index(&mut self, index: usize) {
        let Some(track) = self.queue.get(index).cloned() else {
            return;
        };
        self.queue_index = Some(index);
        self.selected_queue = index;
        self.start_track(track, Duration::ZERO);
    }

    fn play_selected_playlist_track(&mut self) {
        if self.playlist_tracks.is_empty() {
            return;
        }
        let queue: Vec<Track> = self
            .playlist_tracks
            .iter()
            .map(|(_, track)| track.clone())
            .collect();
        let index = self.selected_playlist_track.min(queue.len() - 1);
        let track = queue[index].clone();
        self.queue = queue;
        self.queue_index = Some(index);
        self.selected_queue = index;
        self.start_track(track, Duration::ZERO);
    }

    pub fn next_track(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let current = self.queue_index.unwrap_or(0);
        let next = if self.shuffle {
            if self.queue.len() == 1 {
                0
            } else {
                let mut pick = rand::rng().random_range(0..self.queue.len());
                if pick == current {
                    pick = (pick + 1) % self.queue.len();
                }
                pick
            }
        } else if current + 1 < self.queue.len() {
            current + 1
        } else if self.repeat == RepeatMode::All {
            0
        } else {
            return;
        };
        self.play_queue_index(next);
    }

    pub fn previous_track(&mut self) {
        if self.status.position() > Duration::from_secs(3) {
            self.audio.seek(Duration::ZERO);
            return;
        }
        let Some(current) = self.queue_index else {
            self.audio.seek(Duration::ZERO);
            return;
        };
        let previous = if current > 0 {
            current - 1
        } else if self.repeat == RepeatMode::All && !self.queue.is_empty() {
            self.queue.len() - 1
        } else {
            self.audio.seek(Duration::ZERO);
            return;
        };
        self.play_queue_index(previous);
    }

    pub fn seek_by(&mut self, delta: f64) {
        let position = self.status.position();
        let duration = self
            .status
            .duration()
            .or_else(|| self.current.as_ref().map(|t| t.duration));
        let target = position.as_secs_f64() + delta;
        let target = target.max(0.0);
        let target = duration
            .map(|d| target.min((d.as_secs_f64() - 0.5).max(0.0)))
            .unwrap_or(target);
        self.audio.seek(Duration::from_secs_f64(target));
    }

    pub fn volume_by(&mut self, delta: f32) {
        let volume = (self.status.volume() + delta).clamp(0.0, 1.5);
        self.audio.set_volume(volume);
        self.set_message(format!("volume {}%", (volume * 100.0).round() as i32));
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = self.repeat.next();
        self.set_message(format!("repeat: {}", self.repeat.label()));
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        self.set_message(format!(
            "shuffle: {}",
            if self.shuffle { "on" } else { "off" }
        ));
    }

    // ------------------------------------------------------------- actions

    fn list_len(&self) -> usize {
        match self.tab {
            Tab::Library => self.library_view.len(),
            Tab::Queue => self.queue.len(),
            Tab::Playlists => {
                if self.playlist_open.is_some() {
                    self.playlist_tracks.len()
                } else {
                    self.playlists.playlists.len()
                }
            }
        }
    }

    pub fn selected(&self) -> usize {
        match self.tab {
            Tab::Library => self.selected_library,
            Tab::Queue => self.selected_queue,
            Tab::Playlists => {
                if self.playlist_open.is_some() {
                    self.selected_playlist_track
                } else {
                    self.selected_playlist
                }
            }
        }
    }

    fn set_selected(&mut self, value: usize) {
        let max = self.list_len().saturating_sub(1);
        let value = value.min(max);
        match self.tab {
            Tab::Library => self.selected_library = value,
            Tab::Queue => self.selected_queue = value,
            Tab::Playlists => {
                if self.playlist_open.is_some() {
                    self.selected_playlist_track = value;
                } else {
                    self.selected_playlist = value;
                }
            }
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let len = self.list_len();
        if len == 0 {
            return;
        }
        let current = self.selected() as isize;
        let next = (current + delta).clamp(0, len as isize - 1);
        self.set_selected(next as usize);
    }

    fn select_edge(&mut self, end: bool) {
        let len = self.list_len();
        if len == 0 {
            return;
        }
        self.set_selected(if end { len - 1 } else { 0 });
    }

    fn activate(&mut self) {
        match self.tab {
            Tab::Library => self.play_selected_library(),
            Tab::Queue => {
                if !self.queue.is_empty() {
                    self.play_queue_index(self.selected_queue.min(self.queue.len() - 1));
                }
            }
            Tab::Playlists => {
                if self.playlist_open.is_some() {
                    self.play_selected_playlist_track();
                } else {
                    self.open_selected_playlist();
                }
            }
        }
    }

    fn open_selected_playlist(&mut self) {
        let Some(playlist) = self.playlists.playlists.get(self.selected_playlist) else {
            return;
        };
        let name = playlist.name.clone();
        self.playlist_tracks = self.resolve_playlist(&name);
        self.playlist_open = Some(name);
        self.selected_playlist_track = 0;
    }

    fn close_playlist(&mut self) {
        self.playlist_open = None;
        self.playlist_tracks.clear();
    }

    fn enqueue_selected(&mut self) {
        let Some(track) = self.selected_track_for_actions() else {
            self.set_message("nothing selected");
            return;
        };
        let title = track.title.clone();
        self.queue.push(track);
        self.set_message(format!("queued {title}"));
    }

    fn enqueue_all_visible(&mut self) {
        let tracks: Vec<Track> = match self.tab {
            Tab::Library => self
                .library_view
                .iter()
                .map(|&index| self.library.tracks()[index].clone())
                .collect(),
            Tab::Queue => return,
            Tab::Playlists => {
                if self.playlist_open.is_some() {
                    self.playlist_tracks
                        .iter()
                        .map(|(_, track)| track.clone())
                        .collect()
                } else {
                    self.set_message("open a playlist first");
                    return;
                }
            }
        };
        let count = tracks.len();
        self.queue.extend(tracks);
        self.set_message(format!("queued {count} tracks"));
    }

    fn selected_track_for_actions(&self) -> Option<Track> {
        match self.tab {
            Tab::Library => self
                .library_view
                .get(self.selected_library)
                .map(|&index| self.library.tracks()[index].clone()),
            Tab::Queue => self.queue.get(self.selected_queue).cloned(),
            Tab::Playlists => {
                if self.playlist_open.is_some() {
                    self.playlist_tracks
                        .get(self.selected_playlist_track)
                        .map(|(_, track)| track.clone())
                } else {
                    None
                }
            }
        }
    }

    fn delete_selected(&mut self) {
        match self.tab {
            Tab::Library => {
                self.set_message("the library is read-only · press / to filter it");
            }
            Tab::Queue => {
                if self.selected_queue >= self.queue.len() {
                    return;
                }
                let removed = self.queue.remove(self.selected_queue);
                if let Some(current) = self.queue_index {
                    if self.selected_queue < current && current > 0 {
                        self.queue_index = Some(current - 1);
                    } else if self.selected_queue == current {
                        self.queue_index = Some(current).filter(|i| *i < self.queue.len());
                    }
                }
                if self.selected_queue >= self.queue.len() {
                    self.selected_queue = self.queue.len().saturating_sub(1);
                }
                self.set_message(format!("removed {} from queue", removed.title));
            }
            Tab::Playlists => {
                if self.playlist_open.is_some() {
                    self.remove_playlist_track();
                } else {
                    self.delete_playlist();
                }
            }
        }
    }

    fn remove_playlist_track(&mut self) {
        let Some((path_index, track)) = self
            .playlist_tracks
            .get(self.selected_playlist_track)
            .cloned()
        else {
            return;
        };
        let Some(name) = self.playlist_open.clone() else {
            return;
        };
        if let Some(playlist) = self.playlists.get_mut(&name)
            && path_index < playlist.paths.len()
        {
            playlist.paths.remove(path_index);
        }
        self.save_playlists();
        self.refresh_view();
        self.set_message(format!("removed {} from {name}", track.title));
    }

    fn delete_playlist(&mut self) {
        let Some(playlist) = self.playlists.playlists.get(self.selected_playlist) else {
            return;
        };
        let name = playlist.name.clone();
        self.playlists.remove(&name);
        self.save_playlists();
        if self.selected_playlist >= self.playlists.playlists.len() {
            self.selected_playlist = self.playlists.playlists.len().saturating_sub(1);
        }
        self.set_message(format!("deleted playlist {name}"));
    }

    fn add_to_playlist(&mut self) {
        let Some(track) = self.selected_track_for_actions() else {
            self.set_message("nothing selected · open a playlist or pick a track");
            return;
        };
        let target = self.playlist_open.clone().or_else(|| {
            self.playlists
                .playlists
                .get(self.selected_playlist)
                .map(|p| p.name.clone())
        });
        let Some(name) = target else {
            self.set_message("no playlist selected (press N to create one)");
            return;
        };
        if let Some(playlist) = self.playlists.get_mut(&name) {
            playlist.paths.push(track.path.clone());
        }
        self.save_playlists();
        self.refresh_view();
        self.set_message(format!("added {} to {name}", track.title));
    }

    fn create_playlist_from_queue(&mut self, name: String) {
        let name = name.trim();
        let name = if name.is_empty() {
            format!("Playlist {}", self.playlists.playlists.len() + 1)
        } else {
            name.to_string()
        };
        let mut playlist = Playlist::new(name.clone());
        playlist.paths = self.queue.iter().map(|track| track.path.clone()).collect();
        self.playlists.upsert(playlist);
        self.save_playlists();
        self.selected_playlist = self
            .playlists
            .playlists
            .iter()
            .position(|playlist| playlist.name == name)
            .unwrap_or(0);
        self.tab = Tab::Playlists;
        let count = self.queue.len();
        self.set_message(format!("created {name} with {count} tracks"));
    }

    fn import_playlist(&mut self, raw_path: String) {
        let path = crate::config::expand_path(raw_path.trim());
        match playlist::load_m3u(&path) {
            Ok(paths) if paths.is_empty() => {
                self.set_message(format!("{} has no tracks", path.display()));
            }
            Ok(paths) => {
                let name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Imported".into());
                let count = paths.len();
                self.playlists.upsert(Playlist {
                    name: name.clone(),
                    paths,
                });
                self.save_playlists();
                self.selected_playlist = self
                    .playlists
                    .playlists
                    .iter()
                    .position(|playlist| playlist.name == name)
                    .unwrap_or(0);
                self.tab = Tab::Playlists;
                self.set_message(format!("imported {name} ({count} tracks)"));
            }
            Err(error) => self.set_message(format!("import failed: {error}")),
        }
    }

    fn export_playlist(&mut self) {
        let name = self.playlist_open.clone().or_else(|| {
            self.playlists
                .playlists
                .get(self.selected_playlist)
                .map(|p| p.name.clone())
        });
        let Some(name) = name else {
            self.set_message("no playlist selected");
            return;
        };
        let Some(playlist) = self.playlists.get(&name) else {
            return;
        };
        let slug: String = name
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        let path = self.paths.playlist_dir().join(format!("{slug}.m3u8"));
        match playlist::save_m3u(&path, playlist) {
            Ok(()) => self.set_message(format!("exported to {}", path.display())),
            Err(error) => self.set_message(format!("export failed: {error}")),
        }
    }

    fn save_playlists(&self) {
        let _ = self.playlists.save(&self.paths.playlists_file());
    }

    // --------------------------------------------------------------- input

    pub fn on_key(&mut self, key: KeyEvent) {
        if self.help_open {
            if matches!(
                key.code,
                KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q')
            ) {
                self.help_open = false;
            }
            return;
        }

        if self.input.is_some() {
            self.on_prompt_key(key);
            return;
        }

        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.should_quit = true;
            return;
        }

        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Esc => {
                if self.screen == Screen::NowPlaying {
                    self.screen = Screen::Main;
                } else if self.playlist_open.is_some() {
                    self.close_playlist();
                } else if !self.filter.is_empty() {
                    self.filter.clear();
                    self.refresh_view();
                }
            }
            KeyCode::Tab => self.tab = self.tab.next(),
            KeyCode::BackTab => self.tab = self.tab.previous(),
            KeyCode::Char(' ') => self.toggle_play(),
            KeyCode::Char('v') => {
                self.screen = if self.screen == Screen::Main {
                    Screen::NowPlaying
                } else {
                    Screen::Main
                };
            }
            KeyCode::Char('?') => self.help_open = true,
            KeyCode::Char('s') => self.toggle_shuffle(),
            KeyCode::Char('r') => self.cycle_repeat(),
            KeyCode::Char('+') | KeyCode::Char('=') => self.volume_by(self.config.volume_step),
            KeyCode::Char('-') | KeyCode::Char('_') => self.volume_by(-self.config.volume_step),
            KeyCode::Char('n') => self.next_track(),
            KeyCode::Char('p') => self.previous_track(),
            KeyCode::Left => self.seek_by(-5.0),
            KeyCode::Right => self.seek_by(5.0),
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::PageDown => self.move_selection(10),
            KeyCode::PageUp => self.move_selection(-10),
            KeyCode::Home | KeyCode::Char('g') => self.select_edge(false),
            KeyCode::End | KeyCode::Char('G') => self.select_edge(true),
            KeyCode::Enter => self.activate(),
            KeyCode::Char('/') => self.open_prompt(InputKind::Search, self.filter.clone()),
            KeyCode::Char('a') => self.enqueue_selected(),
            KeyCode::Char('A') => self.enqueue_all_visible(),
            KeyCode::Char('d') => self.delete_selected(),
            KeyCode::Char('N') => self.open_prompt(InputKind::NewPlaylist, String::new()),
            KeyCode::Char('P') => self.add_to_playlist(),
            KeyCode::Char('i') => self.open_prompt(InputKind::Import, String::new()),
            KeyCode::Char('e') => self.export_playlist(),
            _ => {}
        }
    }

    fn open_prompt(&mut self, kind: InputKind, text: String) {
        self.input = Some(Input { kind, text });
    }

    fn on_prompt_key(&mut self, key: KeyEvent) {
        let Some(kind) = self.input.as_ref().map(|input| input.kind) else {
            return;
        };
        match key.code {
            KeyCode::Esc => {
                self.input = None;
                if kind == InputKind::Search {
                    self.filter.clear();
                    self.refresh_view();
                }
            }
            KeyCode::Enter => {
                let text = self
                    .input
                    .take()
                    .map(|input| input.text)
                    .unwrap_or_default();
                match kind {
                    InputKind::NewPlaylist => self.create_playlist_from_queue(text),
                    InputKind::Import => self.import_playlist(text),
                    InputKind::Search => {}
                }
            }
            KeyCode::Backspace => {
                let mut text = self
                    .input
                    .take()
                    .map(|input| input.text)
                    .unwrap_or_default();
                text.pop();
                self.set_prompt(kind, text);
            }
            KeyCode::Char(c) if !c.is_control() => {
                let mut text = self
                    .input
                    .take()
                    .map(|input| input.text)
                    .unwrap_or_default();
                text.push(c);
                self.set_prompt(kind, text);
            }
            _ => {}
        }
    }

    fn set_prompt(&mut self, kind: InputKind, text: String) {
        if kind == InputKind::Search {
            self.filter = text.clone();
            self.refresh_view();
        }
        self.input = Some(Input { kind, text });
    }

    // ------------------------------------------------------------ lifecycle

    pub fn set_message(&mut self, message: impl Into<String>) {
        let message: String = message.into();
        self.message = Some((message, Instant::now()));
    }

    pub fn save_session(&self) {
        let state = SessionState {
            queue: self.queue.iter().map(|track| track.path.clone()).collect(),
            current: self.current.as_ref().map(|track| track.path.clone()),
            position_ms: if self.status.state() == PlayState::Stopped {
                self.pending_start
                    .unwrap_or_else(|| self.status.position())
                    .as_millis() as u64
            } else {
                self.status.position().as_millis() as u64
            },
            volume: self.status.volume(),
            shuffle: self.shuffle,
            repeat: self.repeat,
        };
        let _ = state.save(&self.paths.state_file());
    }

    pub fn current_duration(&self) -> Duration {
        self.status
            .duration()
            .or_else(|| self.current.as_ref().map(|track| track.duration))
            .unwrap_or(Duration::ZERO)
    }

    pub fn current_position(&self) -> Duration {
        // Before a restored session starts playing, show the saved position
        // rather than zero.
        if self.status.state() == PlayState::Stopped {
            self.pending_start.unwrap_or_else(|| self.status.position())
        } else {
            self.status.position()
        }
    }

    pub fn position_label(&self) -> String {
        format!(
            "{} / {}",
            format::duration(self.current_position()),
            if self.current_duration().is_zero() {
                "--:--".into()
            } else {
                format::duration(self.current_duration())
            }
        )
    }
}
