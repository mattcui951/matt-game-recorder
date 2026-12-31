# Status

Updated: 2026-12-31
Version: 1.3.1

## In progress

- Windows TFT auto-recording is an opt-in preview. Defer the major version bump until
  real matches confirm recording works reliably.
- 1.1.0 is the first release with macOS: universal DMG and updater bundle, Developer ID signed,
  notarized (Apple: Accepted) and stapled by the release workflow; `latest.json` lists
  windows-x86_64, darwin-aarch64 and darwin-x86_64. The old `macos-v1.0.1` release from Mac
  testing can be deleted.
- 1.1.1 carries the media folder and macOS update restart fixes (see Recently done). Mac users
  on 1.1.0 install it with the old updater code: it installs but sits at "Installing" until they
  quit and reopen once (said in the release notes). From 1.1.1 on, Mac updates restart by
  themselves.

## Unverified

- Room for matches (branch `mattcui951/disk-space`, not released): unit, browser-preview and test
  copy checks only; no real match has run on a nearly full drive, and nothing on macOS. Report:
  `D:/MattGameRecorder-appearance/storage-a/REPORT.md`.
- Several recording folders (same branch): Rust tests with temporary folders, browser preview and a
  test copy with a `subst` drive letter; not with a real second disk, a real match or on macOS.
  Report: `D:/MattGameRecorder-appearance/storage-b/REPORT.md`.
- Appearance settings: checked in a separate copy of the app on Windows (3440x1440 at 125%, copied
  matches), not on macOS, during a real match or with a screen reader. Still to check by hand: no
  flash at first start, moving between monitors with different scaling, going back to 1.2.8, the
  Windows colour picker, the new
  notification texts, a new F8 clip's title and file name, a new Outplayed import's label and the
  heading of a full-session match. The new translations other than Chinese have not been read by
  native speakers (list: `D:/MattGameRecorder-appearance/review-2/translations.md`).

- Highlights only repair (1.2.8): unit tests, the
  capture fixture (including starting and dropping a full-match file mid-capture) and a browser
  preview passed. The mock match (plan test 8, 2026-12-30, debug test copy) also passed: clip
  lengths, sound, event positions, the 180 s fallback and the notification texts. Still unproven:
  a real match and the new turret names (`_TOrder_`, `_TChaos_`; `app.log` names an
  unrecognized structure). Then the owner plays one match in Highlights only. New translations
  have not been read by native speakers.

- The real TFT ranked match supplied log signals only. Check video, game-only audio and
  window changes in a real match. Double Up and special modes need their own observations.
  In the second short simulated match the audio track ended 0.25 s before video.
- Windows 10 clean install and upgrade, including main and live dashboard icons in the real
  Alt+Tab switcher. The affected gameplay PC still needs a solo recording, a phone photo
  during capture and a saved MP4 comparison. Its exact OS build and recorder version are unknown.
- A synthetic game closed without the Live Client API had a 3.05 s silent audio tail. With
  the simulated GameEnd event, tracks ended within 45 ms. Preserve both tracks on stalls.

- macOS: a live League match in fullscreen and windowed modes, the real client's lockfile,
  game-only audio, dedicated mic and webcam tests, APM events and the ultimate hotkey, Dock reopen,
  screenshots, Discord, the updater from a real signed GitHub release (tested only with a local
  test key and server), and running the universal package on Intel. The final
  ad-hoc package needs its own screen permission grant for a full recording smoke test.

- Aatrox key fix: unit-tested only; check his icon on the next Aatrox match. 3 older matches (11-05 Match 04, 11-07 Match 04 and 07) keep kill events naming "Name", champion unknown
- December 14 fixes still need a live League match, mic and webcam, Discord, a standalone
  screen-recording bookmark, a real Outplayed library, a cross-volume move and a signed update.

- The Supercut game mode filter: a real Outplayed import with the new mode rule, and the new
  translations, which native speakers have not read.

- The startup freeze fix (see Recently done): checked in the real window on Windows only, and not
  while a match was being recorded or the live dashboard was opening (covered by a unit test).
  A real double click bringing the window to the front was not checked either.

## Next

- The WebView2 loader (Microsoft) is linked into the Windows app and its licence text is not in
  `licenses/THIRD-PARTY.txt`: decide whether to add it.
- Review and release the low-space work and the recording folders (pull request 2).
- Night Owl's row lines are nearly invisible (contrast 1.05).
- At 200% zoom the chosen entry of the Settings section strip should scroll into view.
- Enable Teamfight Tactics in Settings > Teamfight Tactics in the official Windows app. Verify that
  a real standard match saves with game-only audio.
  Check early elimination, spectating and reconnects before broadening mode support.
- One 556 kB JS chunk (all eight locales); Vite warns over 500 kB. Harmless for a local app;
  lazy-loading locales would clear it.
- Highlights mode saves disk but not CPU or GPU,
  because the game is still encoded into a memory buffer to have the seconds before each event.

## Known issues

- Black stretches inside a real match (seen 11-15 Match 01, about 19%) happen while the champion
  stands in the fountain, so most likely the player was tabbed out of fullscreen League. A
  minimized mock game does not reproduce it (Windows keeps the last frame).
- A silent `/S` reinstall drops the Public Desktop shortcut; it has to be recreated.
- Windows may display a yellow capture indicator on builds before 20348, when consent is
  missing, or when a second capture requires it. See the [solo recording check](README.md#yellow-recording-border-on-windows).
  The FFmpeg option alone cannot identify which application required the indicator.

## Recently done

- (1.3.1, 2026-12-31, not released) Licences and legal notices: the app's code is MIT (`LICENSE`), and
  the installer carries `licenses/` (MIT, GPL-3.0, FFmpeg notes, third-party texts generated by
  `npm run licenses`, checked in CI and before a release). New Settings > Licenses page with the Riot
  notice. Checked in the browser preview and an unpacked, not installed, Windows installer:
  `D:/mgr-licences-work/REPORT.md`. Not seen in the real window or on macOS.
- (2026-12-31, unreleased) Recordings can be spread over folders on several disks ("Recording
  folders" in Settings > Storage): one library, new matches move on when a folder is full, a folder
  that is not connected is left untouched. Automatic deletion only runs when a recording can start
  afterwards, unreadable free space shows as unknown, and debug builds only log notifications.
- (2026-12-31, unreleased) The app no longer fills the disk: room for matches with a warning, a
  "Make room" dialog, "When space runs low" (warn, delete oldest, smaller files, highlights), a
  2 GB floor for recording and the jobs that write much, and a disk replay buffer in 64 MB pieces.
- (1.3.0, 2026-12-31) New look and regrouped Settings: readable colours, a text colour choice, text
  size, spacing, bundled fonts, an Appearance page with "Use the old look", a Zoom row instead of
  "Interface size", and seven Settings entries instead of ten with every setting kept. Also: library
  tags stay left of the receipt's divider, and the toolbar moves under the tabs when both do not fit.
  Checked in the browser preview and in a test copy on Windows:
  `D:/MattGameRecorder-appearance/review-3/REPORT.md`, `review-4/REPORT.md`, `review-5/REPORT.md`.
- (1.2.8, 2026-12-30) Highlights only and window zoom combined: in the narrow layout a moment now scrolls the video
  into view, and wrapped filter chips no longer slide under the video. Checked in the browser
  preview at 1440x900, 960x600 and 720x450, not in the app window.
- (1.2.8, 2026-12-30) Highlights only repaired: long fights keep their start, nearby events share a clip, an earlier
  multikill clip survives a new one, turrets and inhibitors are detected again (also in Full
  match), crashes keep champion and mode and lose the disk buffer file, failed clips and matches
  without highlights are reported, and matches without event data record in full (new setting:
  or save nothing). Clips show their time in the match; Moments lists all of a match's clips.

- (1.2.7, 2026-12-30) A second launch while a window was being created froze the app for good, and a
  recording in progress was never finished (seen 2026-12-29). The single-instance callback now
  only starts a thread, and only one creation of the main window runs at a time. The unit test
  runs both against a stand-in WebView2 and needs `rustc` on the PATH.
  Real window, separate test builds, a second launch 0 to 1500 ms after the first, and two launches
  with the window closed to the tray: 1.2.6 froze in 19 of 34 runs, the fix in none.
- (1.2.8, 2026-12-30) Browser-style zoom of the main window: Ctrl+wheel, Ctrl +/- and Ctrl+0 (Cmd on
  macOS), steps of 10, remembered as `ui.zoom`. It multiplies with Appearance > Size and the result
  stays within 50-200% (`zoom.ts`); the live dashboard is not zoomed. In the narrow layout the
  picture and its controls fit one screen, and clicking a moment scrolls to them. The match timeline keeps its
  own Ctrl+wheel. Below a 900 px page width the library toolbar takes two rows, table rows drop
  tags, length, size and delete, and the match page is one scrolling column. Checked in an isolated
  Windows debug build; not on macOS, with a trackpad or with a physical keyboard or mouse.
- (1.2.6, 2026-12-26) The Supercut game mode filter counts imported CLASSIC matches as Summoner's Rift
  when the library has an imported ARAM match. The import never saves ARAM, so that match shows
  the modes were corrected by hand. Other libraries keep the 1.2.5 rule below.
  Checked in the real app window (development build, Chinese UI) on a copy of the library,
  2026-09-25 to 2026-12-26: 89 quadras and 31 pentas for All, 86 and 26 for ARAM, 3 and 5 for
  Summoner's Rift. A penta-only Rift supercut of 2026-10-23 held both imported pentas and played.
- (1.2.5) Checked the game mode filter in the real app window (development build, Chinese UI) on the
  real library: 113, 48 and 4 quadras and pentas for All, ARAM and Summoner's Rift, with the
  imported-matches note. An ARAM penta supercut made there had the mode in its title and played.
- (1.2.5) Supercut across matches filters by game mode (All, ARAM, Summoner's Rift). Outplayed
  stored "lol" for both maps and the import saved it as CLASSIC, so an imported match counts
  as Summoner's Rift only with a dragon, herald or baron event; the rest are only in All, and the
  panel says how many. New Outplayed imports store no mode except Arena.
- (1.2.5) Supercuts of imported multikills now run from the first kill to the last. Outplayed's
  events sit mid-streak; `supercut::timed` corrects them when cutting, the library is unchanged.
  Checked against 62 hand-made cuts, at most 0.05 s apart.
- (1.2.4) Added an opt-in Windows preview for standard Teamfight Tactics matches.
  Update checks run 30 seconds after startup and every 30 minutes thereafter.
  The updater checks for active recordings again after downloading. Outplayed import
  cleanup now leaves live recordings alone.
- December 14, isolated Windows TFT Preview 1.2.4-tft.1. Replayed the loading and results
  markers from a second real game against a synthetic window. One 15.17 s recording
  opened in the player and decoded with game audio.
- Windows TFT development build. A live ranked game on December 14 yielded a single
  35:01 interval from server welcome to the results screen. Replaying the log skipped the
  tutorial, matchmaking and ready check. Two synthetic games in one client produced two
  playable MP4s with sound. Verified bookmarks, a screenshot, a supercut, the League
  regression fixture and settings in eight locales. Passed 42 Rust tests, Clippy and Svelte checks.
- (1.2.3) Published Windows and notarized universal macOS builds. Verified all three
  updater targets and release signatures.
- (1.2.3) Folder moves stage files before switching, backups reject nested destinations,
  and imports preserve colliding files. A locked file now fails the delete and rolls back the
  selection. Restore and purge report failures. Added three Rust regression tests.
- (1.2.3) Fixed editor autosave on quick navigation, playback and trim state, keyboard
  controls, preview sizing, live session navigation, hotkeys and compact layouts. Screen capture
  blocks updates. Short clips now work for encoder benchmarks. Opening the live dashboard skips them.
- Windows 11 build 26300, isolated QA. The mock game recorded video and audio again (2,205
  frames in 73.52 s). All four capture modes saved media using synthetic sources. Checked
  fullscreen controls hiding while paused, crash recovery, backup, restore, supercuts and vertical
  export. Passed 32 Rust tests, Clippy, Svelte checks, build and the Windows capture fixture.
- (1.2.2) The 1.2.1 Windows build stopped before publication because the runner lacked
  `unzip`. Both Windows workflows now extract the verified FFmpeg archive with PowerShell `Expand-Archive`.
- (1.2.2) Main and live dashboard now set the large window icon from the
  executable before first show. Setup and uninstall use the same ICO. The 1.2.0 main window
  returned only the small icon on Windows 11. A side-by-side NSIS upgrade and a fresh install
  passed native icon checks on build 26300, including reopening the main window. Settings and
  the editor share that window.
- Windows capture logs the OS build, selected FFmpeg path and version, target, capture mode,
  border option support and request. Older Windows builds keep the indicator. Both Windows
  settings pages explain when it may appear. The synthetic window test passed recording,
  replay clips, Quick trim and vertical export. Fixed leading audio on trims between keyframes
  when transcoding video. Codecs already compatible with sharing still use the fast copy path.

- QA pass (browser preview on a read-only copy of the real library, 1100-1920 px, dark and light, en/zh/ja/ko/fr/es/ru/zh-TW; svelte-check, 25 cargo tests and clippy clean). Fixed: a clicked moment now seeks and plays; the Update page no longer says "GitHub releases" twice (lead dropped in all 8 locales); Settings hotkey fields are as wide as the selects (320px); popovers (Supercut, Import, Filter...) scroll when taller than the window, they ran off the bottom at the 1100x680 minimum so Create supercut was unreachable; Editor: clicking a clip now moves the playhead (it only selected, so Slice had no way to pick a spot); Quick trim shade and handles stop above the ruler so tick labels at the range edges stay readable (not seen at 20x on a real range edge). The browser preview now keeps editor projects in memory. Not seen in the real WebView2 window; the preview has no sprite thumbnails or writes, so hover frames, Quick trim/supercut output and delete flows were not exercised.

- (1.2.0) Clips play on iPhone and send as videos in WeChat: Quick trim makes
  H.264 + AAC (`ffmpeg::cut_shareable`), stream-copied when the recording already is, otherwise
  re-encoded on the GPU (about 4 s for a 15 s 2580x1080 AV1 clip on NVENC). All audio (recording,
  exports, supercuts, imports) is now AAC 160k instead of Opus, which iPhone cannot play in MP4.
  `render_codec` now maps to VideoToolbox on macOS. Unit test `clips_are_shareable`; checked the
  exact NVENC command on a real match. Not yet seen through the app's Quick trim button, and long
  quick trims now take a few seconds per 15 s with only the busy button as feedback.
- Media folder change: "Start fresh" now switches at once with no "Moving media folder" job;
  the path box and library update in every window (the backend never sent the new settings or
  `library-changed`, so the old path stayed on screen and a later settings save could write it
  back). Moving into a subfolder of the current media folder is refused (the copy never ended).
  Checked in a release build on macOS: Movies to SSD and back, nothing moved, settings saved.
- macOS updater restarts into the new version: the plugin replaces the bundle but only Windows'
  installer relaunches, so the app sat at "Installing" (1.0.1 to 1.1.0 on 2026-11-28). It now
  writes the updated-from marker and calls `request_restart`. Checked end to end: a 1.1.0 test
  build updated to a 9.9.9 bundle from a local `latest.json` and was back up in about 1 s.

- README is user-facing only (features, install, updates, importing, licenses). How it works,
  develop, test, build and release moved to `DEVELOPMENT.md`.
- README: a feature tour with real screenshots of the installed 1.1.0 app (English UI) in
  `docs/screenshots/*.webp`: match viewer, library, instant supercut, quick trim, League settings,
  themes, Chinese library. No editor shot yet: its first frame is the loading screen with player
  names; take one seeked into gameplay at 9:16.
- Champion names in the UI now come from `championKey` (`sessionChampion` in `format.svelte.ts`).
  `champion` is the League client's own display name, so matches played on a Chinese client
  showed "炽炎雏龙" in the English UI and fell out of the champion filter. Svelte check passes;
  not yet seen in the real window (needs the next build).

- macOS on Apple silicon: a mock League match exercised game-window capture, VideoToolbox,
  saving, event bookmarks and in-app playback. Also checked interrupted recording recovery,
  display capture, ring-buffer clips, trim, supercut and vertical export. Fixed dropped
  ScreenCaptureKit audio buffers and verified an audible test tone and a native CoreMedia
  regression test. Automatic permission checks now stay silent and failed starts back off.
  Svelte checks, 24 Rust tests and Clippy for all targets passed.

- Full UI test pass (Playwright on the browser preview, 1100-1600 px, zh/ru/es, light theme), fixes:
  library toolbar fits the 1100 px minimum window in every language (tabs never wrap; Supercut,
  Import and the view switch drop to icons, then Select); timeline group chips no longer overlap
  (the collision test now uses a group's drawn width), multikill chips fit long names
  ("Четверное"); moments list no longer breaks on two events in the same second (40 of 359
  recordings had them); "Delete forever" and "Delete all forever" ask first; Recently deleted rows
  show the match date; "2 selected · 1.1 GB" spacing; a Svelte dev warning in `setUiPref`; the
  browser preview shows the real version and library size. Not seen in the real WebView2 window.

- Registered this folder as the standalone Matt Game Recorder project in T3 Code.
  Added shared agent context and a project-local Claude preview configuration.
  Existing Claude app memories remain in their dedicated project directory.
- (1.0.0) Russian (Русский) as the eighth UI language, in the frontend catalog and every backend `tr!`;
  Russian plurals in the UI, "label: N" wording for counts in backend messages. Checked library,
  match and every Settings page in the dev app; translations not read by a native speaker.
- (0.4.5) Seven UI languages: English, 简体中文, 繁體中文 (Taiwan wording and Taiwan
  League client terms), Español, Français, 日本語, 한국어. "Match Windows" maps the Windows
  display language (zh-TW/HK/MO give Traditional). Backend text (notifications, tray, job progress,
  errors) uses `tr!` with every language required at compile time; champion names come from Data
  Dragon in each language. Checked library, match, editor and every Settings page in the dev app;
  translations are mine and have not been read by native speakers.
- (0.4.4) New look "Internet Café / 网吧" (default theme, plus a light pair; old themes stay):
  graphite and neon green, Rajdhani numerals, 4/6/10px corners; today's play clock in the title bar;
  receipt tail on library rows; the match video box takes the recording's aspect ratio (no
  letterbox on ultrawide); match subtitle shows the date instead of repeating the title. Existing
  installs keep their chosen theme until switched in Appearance.
- (0.4.4) Pointer feedback (taste skill, app-suited rules only): buttons rise 1px and
  press in, grid cards lift 2px, thumbnails zoom 3% in their frame, link underlines draw in; one
  global .link; reduced motion stills it all.
- Less duplicated code (0.4.3). FFmpeg render, supercut render and import conversion
  share one runner (`ffmpeg::run_progress`), covered by new tests on generated videos; one
  confirm dialog component; job results offered through `offerResult` (no polling); shared
  settings-page styles in `app.css`; supercut/clip names translated in notifications and job
  titles too. Settings pages compared pixel for pixel before and after.
- (0.4.3) The back arrow on a match always returns to the match list (it used to step
  back through every match that had opened itself after a game); date bar day chips read
  "Nov 5 Thu 7 matches" / "11月5日 周四 7局"; thumbnails skip black frames
- Champion key from raw names with a suffix (Aatrox showed "A" and no art); fixed the 11-13 match by hand (0.4.2)
- Player controls sit under the video, so they no longer cover the game's HUD (0.4.1)
- APM off by default; with it off only the keyboard is watched (0.4.0)
- Lighter on the PC: Raw Input for APM, idle results check, leaner encoder option
- Supercuts: kill tiers (double to penta), across every match in a date range
- Imports: instant move on the same drive, delete Outplayed originals as you go; settings that stick
- Match timeline: rows by importance, grouped marks, filter chips, champions instead of names
- Installable from GitHub releases, updates itself (0.2.0)
