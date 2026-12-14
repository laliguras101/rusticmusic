# rusticmusic

A music player for the terminal, written in Rust. Full-screen TUI, in-process
audio playback, live spectrum visualizer, album art, playlists and resume.

```
cargo run --release
```

## Features

- Scans your music folders and reads tags (title, artist, album, track/disc
  number, year, genre, duration) with [lofty](https://crates.io/crates/lofty).
- Plays MP3, FLAC, Ogg Vorbis, AAC/M4A and WAV in-process with
  [rodio](https://crates.io/crates/rodio).
- A [ratatui](https://crates.io/crates/ratatui) interface with a gradient
  progress bar, searchable library, queue and playlists.
- A live FFT spectrum visualizer fed by a tap on the decoded audio samples.
- Album art rendered natively on terminals that support kitty/iTerm/sixel
  graphics, with a unicode half-block fallback everywhere else.
- M3U import/export and a resumable session (queue, track, position, volume).

## Key bindings

| Key | Action |
| --- | --- |
| `space` | play / pause (resumes a restored session) |
| `enter` | play selected track / open playlist |
| `j` / `k`, `↑` / `↓` | move selection |
| `g` / `G` | jump to top / bottom |
| `←` / `→` | seek -5s / +5s |
| `+` / `-` | volume up / down |
| `n` / `p` | next / previous track |
| `s` | toggle shuffle |
| `r` | cycle repeat off / all / one |
| `a` | enqueue selected track |
| `A` | enqueue every track in view |
| `d` | remove from queue or playlist |
| `/` | search the library |
| `tab` / `shift+tab` | next / previous pane |
| `v` | now-playing / visualizer screen |
| `N` | new playlist from the queue |
| `P` | add selection to the selected playlist |
| `i` / `e` | import M3U / export selected playlist |
| `esc` | close playlist, clear search, leave now-playing |
| `?` | help |
| `q` | quit |

## Configuration

On first run the config is written to the platform config directory
(`~/.config/rusticmusic/config.toml` on Linux):

```toml
music_dirs = ["/home/you/Music"]
theme = "midnight"   # or "ember"
resume = true
visualizer_bars = 56
volume_step = 0.05
```

The parsed library, playlists and session state live under the data directory
(`~/.local/share/rusticmusic`), and extracted cover art is cached under the
cache directory. Both caches can be deleted safely; they are rebuilt on the
next launch.

## Why these choices

- **rodio instead of shelling out to mpv/ffplay.** Playback happens inside the
  process, so the player owns the decoded sample stream. That is what makes a
  real spectrum visualizer possible: we wrap the decoder in a custom `Source`
  that copies samples into a lock-free ring buffer for the UI. It also keeps
  the app one `cargo build` away, with no external binary to install.
- **A dedicated audio thread instead of an async runtime.** cpal streams are
  not `Send` on every platform, and the audio callback must never block. One
  thread owns the output stream and receives commands over a channel; the UI
  only sends small messages. This is simpler and more predictable than tokio
  for a GUI-style workload.
- **ratatui.** It is immediate-mode and composable: every frame is drawn from
  the current state, which keeps the player's state machine (queue, selection,
  search) in one place instead of spread across widgets.
- **A JSON library cache first.** It keeps the storage layer out of the way
  while the interesting parts (audio, UI) are built, and is easy to inspect
  and debug. For very large libraries the `library` module can be swapped to
  SQLite without touching the audio or UI code.
- **Aggressive use of channels, not shared mutable state.** Scanner, cover-art
  extraction and audio each run on their own thread and report results as
  messages. The UI thread is the only writer of application state, so there
  are no locks in the rendering path.

## Layout

```
src/
  main.rs           CLI, terminal lifecycle, main loop
  app/              application state and input handling
  audio/            audio thread, sample tap, FFT
  library/          scanning, tags, cache, cover art
  ui/               screens, widgets, theme
  config.rs         TOML config
  state.rs          resumable session state
  playlist.rs       playlists and M3U
  format.rs         small formatting helpers
```
