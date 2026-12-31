# Developing Matt Game Recorder

How the app works and how to develop, test, build and release it. For what the app does and
how to install it, see [README.md](README.md).

## How it works

On Windows:

- **Capture**: one `ffmpeg` process grabs the game window with Windows Graphics Capture
  (`gfxcapture`) and encodes it on the GPU (NVENC AV1 by default). Frames never leave the GPU,
  so recording costs well under 1% CPU. The recorder's own windows are never in the video.
- **Audio**: WASAPI loopback of the chosen output device (or only the game process) plus the
  chosen microphone, mixed in Rust and fed to ffmpeg through a named pipe.
- **Files**: ffmpeg writes fragmented MP4 to a pipe. Full match: fragments go to a file that is
  finalized at the end. Highlights/manual: fragments sit in a RAM (or disk) ring buffer and clips
  are cut by copying fragments, no re-encode. Keyframes every 2 s.
- **Highlights**: `src-tauri/src/highlights.rs` holds the rules, without I/O. Events whose windows
  are at most 1 s apart share a clip, cut once nothing can still join it (longest "before" + 3 s;
  24 s after a quadra), at most 300 s long. The buffer is pinned from the oldest waiting event.
  If the Live Client API is silent 180 s into a match, the whole buffer (kept from second 0 until
  then) becomes the start of a full-match file, which is dropped again if the service answers
  while every event so far is still buffered. A match that ends before 180 s without an answer
  saves the buffer the same way (Full match has no minimum length either).
- **Teamfight Tactics** uses the window and audio process of `TFTClient-Win64-Shipping.exe`.
  The same process hosts both the lobby and the game. When enabled, the detector reads
  `%LOCALAPPDATA%\TFT\Saved\Logs\TFT.log` and recognizes the standard match map in the
  server welcome. The tutorial also enters `InGame`. Only the standard map should start
  a recording. The end-of-game screen, a return to the frontend or a process exit ends it.
  `TFTEoGStats.json` changes during play and cannot reliably signal the end.
  These are observed client messages and can change after a patch. Keep raw logs private.
- **League events**: Riot's Live Client Data API (`https://127.0.0.1:2999`) is polled once a second.
  Kills, deaths, assists, multikills, enemy turrets/inhibitors, ally dragon/herald/baron and
  victory are mapped to the active player. Ultimate is detected from the ultimate key while
  the game has focus (the API does not report casts). APM comes from low-level input hooks,
  only while a match is recorded and only when the game window is focused.
- **Library**: plain files in the media folder (`Videos\Matt Game Recorder` by default); every
  recording has a `.mgr.json` sidecar with events and APM. Copying the folder is a full backup.
  Further folders (`storage.extraFolders`) form one library with it: `folders.rs` picks the folder
  for a new match, and a folder that is not connected is never written to.

On macOS, events, files and the library work the same; capture, audio and input differ:

- **Capture**: ScreenCaptureKit captures the game window (or a display) and scales it on the GPU.
  NV12 frames go to ffmpeg through a FIFO, clocked by wall time like the audio (the latest frame
  repeats while the screen is still), and VideoToolbox encodes them (HEVC by default). The
  content filter leaves the recorder's own windows out of display recordings
  (`src-tauri/src/capture/sck.rs`).
- **Audio**: the system sound comes from a second ScreenCaptureKit stream (only the game when
  "captures only the game" is on, otherwise every app but this one), the microphone through Core
  Audio (cpal). The same Rust mixer feeds ffmpeg through a FIFO.
- **Input**: a listen-only Quartz event tap (Input Monitoring permission) for APM and the
  ultimate key. League's processes there are `LeagueofLegends` and `LeagueClientUx`.


## Import internals

- **From Outplayed**: the media folder is found from Outplayed's database; champion, KDA, result
  and timeline events are read from Outplayed's IndexedDB
  (`%LOCALAPPDATA%\Overwolf\CefBrowserCache\Default\IndexedDB\overwolf-extension_cghph..._0.indexeddb.leveldb`).
  Videos are re-encoded on the GPU to AV1 + AAC. The optional CPU encoder is SVT-AV1. The
  speed-up shown is measured on each PC: a 5-second test encode per encoder, then updated from
  real conversions (`encoder-speed.json`, pixels/second).
- **Command line** (forwarded to the running app): `matt-game-recorder.exe --import-outplayed <folder>`
  or `--import-library <folder>`.

## Updater

Updates are verified: `latest.json` and the installer's signature are checked against the
public key in `src-tauri/tauri.conf.json` before anything runs.

## Develop

```bash
npm install
npm run tauri dev
```

Requires Rust (MSVC), Node 20+, and `ffmpeg.exe` / `ffprobe.exe` (FFmpeg 8.x with `gfxcapture`)
in `src-tauri/binaries/` (`ffplay.exe` too for the mock below). On macOS: the Xcode command line
tools and `ffmpeg` / `ffprobe` in `src-tauri/binaries/` (the static builds release.yml pins).

Platform code sits behind small modules with one file per OS: `platform/` (processes, windows,
displays, disks, fonts, Finder/Explorer), `input/`, `capture/audio/`, plus `capture/sck.rs` and
`capture/fifo.rs` on macOS. To type-check the macOS side on Windows:
`rustup target add aarch64-apple-darwin`, placeholder files `binaries/ffmpeg` and
`binaries/ffprobe` (careful: in Git Bash, `rm binaries/ffmpeg` also matches `ffmpeg.exe`), then
`cargo check --target aarch64-apple-darwin` with `CC_aarch64_apple_darwin` and
`AR_aarch64_apple_darwin` set to stand-in tools that write empty outputs (one build script
compiles C; checking never links).

When a dependency changes (npm or cargo), run `npm run licenses` and commit
`licenses/THIRD-PARTY.txt`; the release and macOS CI check it. FFmpeg's notes in
`licenses/FFmpeg.txt` are written by hand: update them with a new FFmpeg build.

## Test without playing

```bash
py -I tools/mock_lol.py --length 90
```

Starts a stand-in "League of Legends.exe" window with moving video and a tone, and a fake
Live Client API that plays a scripted match. The running app records it like a real game, so
never run it next to the installed app: it would save into the real library. `--long-fight` plays
a two-minute fight and a late penta (about 5 minutes); `--no-events --length 260` serves no API,
for the Highlights fallback.

On macOS, put the matching `ffplay` executable next to `ffmpeg` in `src-tauri/binaries/`,
then run `python3 tools/mock_lol.py --length 90`. The stand-in process is named
`LeagueofLegends`; OpenSSL is found on PATH. Allow the recorder's Screen & System Audio
Recording permission in Settings > Recording before starting. Automatic retries check access
silently; the permission button is what opens the system prompt.

A full drive without filling one (debug builds): `MGR_FAKE_FREE_GB=2` says 2 GB are free;
`MGR_FAKE_FREE_GB="D:\A=2;E:\B=8"` gives each listed folder its own drive. Debug builds write
notifications to `app.log` and never show them. Do not run a release build from `target` with
notifications on: Windows shows them as PowerShell's.

Native checks on either platform:

```bash
npm run check
npm test
npm run test:layout
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo run --manifest-path src-tauri/Cargo.toml --example capture_test -- /tmp/mgr-capture 15
cargo run --manifest-path src-tauri/Cargo.toml --example editing_test -- recording.mp4 /tmp/mgr-editing
```

`npm test` covers the zoom, the appearance values and colours, and the style guard (no hand-written
text size, font or text colour in `src`). `npm run test:layout` loads the UI with made-up matches in
Playwright's headless shell (`npx playwright install chromium-headless-shell` once) and fails on
controls off screen, clipped, covered or overlapping, across window sizes, text sizes, spacings and
the eight languages. It takes about half an hour and is not part of `npm test`; run it before a
release. `LAYOUT_SIZES=550x340,1100x680` narrows it while working on a fault, and
`--test-name-pattern` picks one test.

The capture example records the primary display and tests ring-buffer extraction; the editing
example needs a recording longer than 64 seconds. Both choose an available platform encoder.
On macOS, a development build signed ad hoc changes identity on rebuild and may invalidate its
privacy grants. For repeated local testing, set `APPLE_SIGNING_IDENTITY` to an installed
Apple Development or Developer ID Application identity when bundling. Public downloads need
Developer ID Application signing and notarization.

### Windows capture and icon checks

With the packaged FFmpeg tools and `ffplay.exe` in `src-tauri/binaries`, run the following
from the project root on a PC with AV1 or HEVC hardware encoding and an H.264 encoder.
Use a new output directory for every run.

~~~powershell
cargo run --manifest-path src-tauri/Cargo.toml --example capture_test -- "$env:TEMP\mgr-smoke-01" 10 --fixture
~~~

The fixture records only its test window, with silent audio. It checks the final MP4, replay
buffer, Quick trim between keyframes and vertical export. The blue perimeter should stay blue
in the full recording. The test cannot see the Windows indicator outside the recorded image.

Check the installed app after both a clean install and an upgrade on Windows 10, then on
Windows 11. Open the main window and run the icon probe from the project root.

~~~powershell
$app = Get-Process matt-game-recorder
py -I tools/check_windows_icons.py --pid $app.Id --exe $app.Path --require-window "Matt Game Recorder"
~~~

With a second display and the live dashboard enabled during a match, add
`--require-window "Matt Game Recorder - Live"`. Also pass `--exe` with the setup file path
to check the installer. Exit code 0 means the requested windows supplied both icon sizes
and the requested files had extractable icons. Compare the actual logo in Explorer, the
taskbar and Alt+Tab. Settings and the editor share the main window. Tray and background
helpers should stay out of Alt+Tab. Close and reopen the main window to check recreation.

Follow the [Windows border check](README.md#yellow-recording-border-on-windows) with only
the recorder active, then repeat with a second capture. Compare the phone photo and saved
MP4 before changing capture geometry. The log reports the FFmpeg option and the requested
border separately. It cannot establish consent or what Windows displayed. The NSIS build
runs capture in a separate FFmpeg process. The recorder does not change privacy settings.

## Preview the UI in a browser

With `npm run tauri dev` running, open
`http://localhost:1430/?media=<contents of %APPDATA%\Matt Game Recorder\dev-media-url.txt>`.
Reads come from the running app (debug builds only); edits are no-ops. Add `&platform=macos`
to see the macOS variant (title bar, permissions, Mac-only rows hidden).

## Build

```bash
npm run tauri build
```

Produces an NSIS installer in `src-tauri/target/release/bundle/nsis/`; on macOS an app and a
`.dmg` under `bundle/` (releases build `--target universal-apple-darwin`). Per-platform bundle
settings live in `tauri.windows.conf.json` and `tauri.macos.conf.json`. Signing the updater
artifacts needs `TAURI_SIGNING_PRIVATE_KEY` (the key file's contents) and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` set; without them the installer still builds.

## macOS CI from Windows

Push to `mac-support` or `main`, or open/update a pull request targeting either branch.
The **macOS CI** workflow runs frontend checks, Rust tests, and Clippy on Apple Silicon and
Intel. The Apple Silicon job builds and verifies a universal DMG. Download
`macos-universal-test-dmg` under **Artifacts** on the workflow run page. It is an ad-hoc signed
QA build and does not use release secrets or publish an update. The CI jobs do not exercise
macOS permission prompts, real League gameplay, or live capture.

## Release

```bash
git tag -a v0.3.0 -m "What changed"
git push origin v0.3.0
```

First bump `version` in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`.
The tag starts `.github/workflows/release.yml`: it drafts the release, then on Windows and macOS
in parallel runs the tests and builds and signs the installer / universal app, checks that
`latest.json` (what installed apps read) lists every platform, and only then publishes.
The tag message becomes the release notes. The signing key lives outside the repository
(`%USERPROFILE%\.tauri\matt-game-recorder.key`, with its password next to it) and as the
`TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` repository secrets. Losing it
means installed copies can no longer update themselves.

FFmpeg is not in git (165 MB per file). The workflow downloads the pinned build from the
`deps-ffmpeg` release of this repository and checks its SHA-256 (see `FFMPEG_SHA256` in the
workflow). To change FFmpeg, upload a new zip of `ffmpeg.exe` and `ffprobe.exe` there and update
the asset name and hash. The macOS builds come from ffmpeg.martin-riedl.de (pinned in
`.github/scripts/prepare-macos-ffmpeg.sh`, with one folder and two hashes per architecture).

Local builds can use ad-hoc signing. GitHub releases require the `APPLE_*` secrets listed at
the top of release.yml. The workflow verifies the app's Developer ID signature and stapled
notarization ticket before publishing.
