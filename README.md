# Tubu

A fast, good-looking YouTube downloader for Windows, Linux and macOS, built with Tauri 2 and React.

Paste a link and Tubu picks the best quality, keeps every audio track and subtitle, and merges it all into one file. Everything can be customised when you want more control.

## Screenshots

New download:

![Tubu new download screen](docs/screenshots/new-download.png)

A fetched video, with the recommended quality, audio tracks and subtitles:

![Tubu video details after fetching a link](docs/screenshots/video.png)

Download queue:

![Tubu downloads queue with a finished job](docs/screenshots/downloads.png)

Settings:

![Tubu settings](docs/screenshots/settings.png)

## Features

- **Everything by default**: best video, every audio language, all subtitles, chapters, metadata and cover art in a single MKV.
- **Full control when you want it**: pick the exact video stream, choose which audio tracks and subtitle languages to keep, switch to MP4/WebM, cap the resolution, prefer a codec or HDR, or extract audio (MP3, M4A, Opus, FLAC, WAV).
- **Playlists and channels**: select the videos you want (shift-click ranges, "new only"), save them into one numbered folder, and override options per video.
- **Download manager**: concurrent downloads with live speed, ETA and per-stream progress; pause, resume, retry and cancel; throttling detection.
- **Speed**: parallel fragment downloads, optional aria2c multi-connection downloads with automatic fallback to the built-in downloader.
- **Presets**: built-in presets (Everything MKV, compatible MP4, original audio, MP3) plus your own; choose a default.
- **History**: searchable history, and a download archive so playlists skip videos you already have.
- **Self-managing tools**: yt-dlp, FFmpeg, Deno and aria2c are downloaded on first run from their official releases, checksum-verified where checksums are published, and kept up to date. Tools already on your `PATH` are used automatically, and custom paths can be set in Settings.

## Portable mode

Tubu stores its data (settings, history, tools) in the OS app-data folder. To run it portably, put a file named `portable` or `portable.txt` (or a folder named `data`) next to the executable; everything is then kept in a `data` folder beside it. The Windows portable zip from the releases page already includes the marker.

## Development

Prerequisites: [Node.js](https://nodejs.org/) 22+, [Rust](https://rustup.rs/) (stable), and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS (on Windows, the MSVC build tools and WebView2).

```sh
npm install
npm run tauri dev      # run the app with hot reload
npm run tauri build    # build installers into src-tauri/target/release/bundle
```

Checks:

```sh
npm run lint
npm run typecheck
npm test                                  # frontend unit tests
cargo test --lib --manifest-path src-tauri/Cargo.toml   # backend unit tests
cargo test --test live --manifest-path src-tauri/Cargo.toml -- --ignored   # live tests (network, real tools)
```

## Releases

GitHub Actions (`.github/workflows/build.yml`) runs lint, type checks and tests on every push, and builds Windows (NSIS/MSI + portable zip), Linux (AppImage/deb/rpm) and macOS (universal dmg) bundles. Pushing a `v*` tag creates a draft release with all artifacts attached.

## Project layout

- `src/`: React UI (screens under `src/features`, typed IPC in `src/lib/ipc.ts`, state in `src/store`).
- `src-tauri/src/`: Rust backend.
  - `tools.rs`: tool download and updates.
  - `probe.rs`, `recommend.rs`: metadata parsing and stream selection.
  - `args.rs`: yt-dlp command builder.
  - `queue.rs`, `progress.rs`: download queue and progress parsing.
  - `retry.rs`: failure classification, automatic retries and rate-limit backoff.
  - `store.rs`: SQLite presets, history and settings.
