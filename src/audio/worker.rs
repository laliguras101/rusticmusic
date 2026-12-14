//! The audio thread: owns the output device and the rodio player.

use std::fs::File;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use ringbuf::traits::Split;
use ringbuf::{HeapCons, HeapRb};
use rodio::{Decoder, DeviceSinkBuilder, Player, Source};

use super::{Command, Event, PlayState, Status, TapSource};

const TAP_CAPACITY: usize = 16_384;

struct Tap {
    consumer: HeapCons<f32>,
    sample_rate: u32,
    channels: u16,
}

struct Loaded {
    duration: Option<Duration>,
}

pub fn run(
    commands: Receiver<Command>,
    events: Sender<Event>,
    status: Arc<Status>,
    initial_volume: f32,
) {
    let mut device = match DeviceSinkBuilder::open_default_sink() {
        Ok(device) => device,
        Err(error) => {
            let _ = events.send(Event::Error(format!("opening audio device: {error}")));
            return;
        }
    };
    // We keep the sink alive for the whole session and stop it cleanly, so
    // the drop warning would only ever scribble over the TUI.
    device.log_on_drop(false);
    let player = Player::connect_new(device.mixer());
    player.set_volume(initial_volume);
    status.set_volume(initial_volume);
    let _ = events.send(Event::Ready);

    let mut loaded: Option<Loaded> = None;
    let mut finished = true;

    loop {
        match commands.recv_timeout(Duration::from_millis(40)) {
            Ok(Command::Shutdown) => break,
            Ok(Command::Play { path, start }) => {
                finished = true;
                player.stop();
                status.set_state(PlayState::Stopped);
                status.set_position(Duration::ZERO);
                status.set_duration(None);

                match load(&path, start, &player, &events) {
                    Ok((duration, tap)) => {
                        let _ = events.send(Event::Started { path, duration });
                        let _ = events.send(Event::Tap {
                            samples: tap.consumer,
                            sample_rate: tap.sample_rate,
                            channels: tap.channels,
                        });
                        status.set_duration(duration);
                        status.set_state(PlayState::Playing);
                        status.set_position(match duration {
                            Some(d) => start.min(d),
                            None => start,
                        });
                        loaded = Some(Loaded { duration });
                        finished = false;
                    }
                    Err(error) => {
                        loaded = None;
                        status.set_state(PlayState::Stopped);
                        let _ = events.send(Event::Error(error));
                    }
                }
            }
            Ok(Command::Pause) => {
                if loaded.is_some() {
                    player.pause();
                    status.set_state(PlayState::Paused);
                }
            }
            Ok(Command::Resume) => {
                if loaded.is_some() {
                    player.play();
                    status.set_state(PlayState::Playing);
                }
            }
            Ok(Command::Seek(position)) => {
                if let Some(current) = &loaded {
                    let target = current.duration.map_or(position, |d| position.min(d));
                    match player.try_seek(target) {
                        Ok(()) => status.set_position(target),
                        Err(error) => {
                            let _ = events.send(Event::Error(format!("seeking: {error}")));
                        }
                    }
                }
            }
            Ok(Command::SetVolume(volume)) => {
                let volume = volume.clamp(0.0, 2.0);
                player.set_volume(volume);
                status.set_volume(volume);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        if let Some(current) = &loaded {
            let position = player.get_pos();
            status.set_position(position);

            if !finished && player.empty() {
                finished = true;
                status.set_state(PlayState::Stopped);
                if let Some(duration) = current.duration {
                    status.set_position(duration);
                }
                let _ = events.send(Event::Finished);
            }
        }
    }

    player.stop();
    status.set_state(PlayState::Stopped);
}

/// Decodes path and starts it, returning duration and the tap consumer.
fn load(
    path: &std::path::Path,
    start: Duration,
    player: &Player,
    events: &Sender<Event>,
) -> Result<(Option<Duration>, Tap), String> {
    let file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let decoder =
        Decoder::try_from(file).map_err(|error| format!("{}: {error}", path.display()))?;
    let duration = decoder.total_duration();
    let sample_rate = decoder.sample_rate().get();
    let channels = decoder.channels().get();

    let (producer, consumer) = HeapRb::<f32>::new(TAP_CAPACITY).split();
    let source = TapSource::new(decoder, producer);
    player.append(source);
    player.play();

    if start > Duration::ZERO
        && let Err(error) = player.try_seek(start)
    {
        let _ = events.send(Event::Error(format!("seeking: {error}")));
    }

    Ok((
        duration,
        Tap {
            consumer,
            sample_rate,
            channels,
        },
    ))
}
