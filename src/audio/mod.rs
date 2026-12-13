//! In-process audio playback.
//!
//! The audio device lives on its own thread. cpal output streams are not
//! Send on every platform, and the UI must never block on audio; all
//! communication is therefore one-way messages:
//!
//!     UI thread --Command--> audio thread --Event--> UI thread
//!          ^                      |
//!          +------ Status (atomics) ------+
//!
//! Status is a small set of atomics the UI polls every frame, so playback
//! position never has to cross a channel.

mod tap;
mod visual;
mod worker;

pub use tap::TapSource;
pub use visual::Spectrum;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use ringbuf::HeapCons;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    Stopped,
    Playing,
    Paused,
}

impl PlayState {
    fn to_u8(self) -> u8 {
        match self {
            PlayState::Stopped => 0,
            PlayState::Playing => 1,
            PlayState::Paused => 2,
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            1 => PlayState::Playing,
            2 => PlayState::Paused,
            _ => PlayState::Stopped,
        }
    }
}

/// Live playback state, readable from the UI without locks.
#[derive(Debug)]
pub struct Status {
    position_ms: AtomicU64,
    duration_ms: AtomicU64,
    state: AtomicU8,
    volume_bits: AtomicU32,
    ready: AtomicBool,
}

impl Status {
    fn new(volume: f32) -> Self {
        Self {
            position_ms: AtomicU64::new(0),
            duration_ms: AtomicU64::new(u64::MAX),
            state: AtomicU8::new(PlayState::Stopped.to_u8()),
            volume_bits: AtomicU32::new(volume.to_bits()),
            ready: AtomicBool::new(false),
        }
    }

    pub fn position(&self) -> Duration {
        Duration::from_millis(self.position_ms.load(Ordering::Relaxed))
    }

    pub fn duration(&self) -> Option<Duration> {
        match self.duration_ms.load(Ordering::Relaxed) {
            u64::MAX => None,
            ms => Some(Duration::from_millis(ms)),
        }
    }

    pub fn state(&self) -> PlayState {
        PlayState::from_u8(self.state.load(Ordering::Relaxed))
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Relaxed)
    }

    fn set_position(&self, position: Duration) {
        self.position_ms
            .store(position.as_millis() as u64, Ordering::Relaxed);
    }

    fn set_duration(&self, duration: Option<Duration>) {
        self.duration_ms.store(
            duration.map_or(u64::MAX, |d| d.as_millis() as u64),
            Ordering::Relaxed,
        );
    }

    fn set_state(&self, state: PlayState) {
        self.state.store(state.to_u8(), Ordering::Relaxed);
    }

    fn set_volume(&self, volume: f32) {
        self.volume_bits.store(volume.to_bits(), Ordering::Relaxed);
    }
}

/// Messages sent from the UI to the audio thread.
#[derive(Debug)]
pub enum Command {
    Play { path: PathBuf, start: Duration },
    Pause,
    Resume,
    Stop,
    Seek(Duration),
    SetVolume(f32),
    Shutdown,
}

/// Messages sent from the audio thread back to the UI.
pub enum Event {
    /// The output device opened successfully.
    Ready,
    /// A new track started decoding.
    Started {
        path: PathBuf,
        duration: Option<Duration>,
    },
    StateChanged(PlayState),
    /// The current track reached its natural end.
    Finished,
    /// A fresh ring of decoded samples, for the visualizer.
    Tap {
        samples: HeapCons<f32>,
        sample_rate: u32,
    },
    Error(String),
}

/// Handle to the audio thread. Dropping it shuts the thread down.
pub struct Audio {
    tx: Sender<Command>,
    status: Arc<Status>,
    join: Option<JoinHandle<()>>,
}

impl Audio {
    /// Starts the audio thread. Device errors arrive as Event::Error.
    pub fn spawn(event_tx: Sender<Event>, volume: f32) -> Self {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Status::new(volume));
        let thread_status = status.clone();
        let join = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || worker::run(rx, event_tx, thread_status, volume))
            .expect("spawning audio thread");
        Self {
            tx,
            status,
            join: Some(join),
        }
    }

    pub fn status(&self) -> &Arc<Status> {
        &self.status
    }

    pub fn send(&self, command: Command) -> bool {
        self.tx.send(command).is_ok()
    }

    pub fn play(&self, path: impl Into<PathBuf>, start: Duration) {
        self.send(Command::Play {
            path: path.into(),
            start,
        });
    }

    pub fn pause(&self) {
        self.send(Command::Pause);
    }

    pub fn resume(&self) {
        self.send(Command::Resume);
    }

    pub fn stop(&self) {
        self.send(Command::Stop);
    }

    pub fn seek(&self, position: Duration) {
        self.send(Command::Seek(position));
    }

    pub fn set_volume(&self, volume: f32) {
        self.send(Command::SetVolume(volume.clamp(0.0, 2.0)));
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}
