//! The game loop: detects supported games, starts/stops capture, turns live League events into
//! timeline marks and highlight clips, samples APM, and runs the manual screen recorder.
//! Runs on one thread, woken every second or by a command (hotkeys etc).

use crate::capture::audio::{AudioConfig, SystemSource};
use crate::capture::{self, CaptureOptions, Recorder, RingOptions, Target};
use crate::core::{Core, Hotkey};
use crate::highlights::{self, Ending, FailedClips, Marks, Safety};
use crate::input::InputMonitor;
use crate::library::{RecEvent, Session};
use crate::lol::{GameEvent, LiveClient, MatchTracker};
use crate::settings::{GameSettings, Settings};
use crate::platform;
use crate::space;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::Emitter;

pub const LOL_GAME: &str = "League of Legends";
pub const TFT_GAME: &str = "Teamfight Tactics";
/// The game process (in a match) and the client process (lobby, champion select).
#[cfg(windows)]
pub const GAME_EXE: &str = "League of Legends.exe";
#[cfg(windows)]
const CLIENT_EXE: &str = "LeagueClientUx.exe";
#[cfg(target_os = "macos")]
pub const GAME_EXE: &str = "LeagueofLegends";
#[cfg(target_os = "macos")]
const CLIENT_EXE: &str = "LeagueClientUx";
const SCREEN_GAME: &str = "Screen recorder";

pub enum Cmd {
    Hotkey(Hotkey),
    ToggleScreenRecorder,
    SettingsChanged,
    Shutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Game {
    League,
    Tft,
}

impl Game {
    fn name(self) -> &'static str {
        match self {
            Self::League => LOL_GAME,
            Self::Tft => TFT_GAME,
        }
    }
}

#[derive(Clone, Copy)]
struct GameTarget {
    game: Game,
    pid: u32,
    gameplay_pid: Option<u32>,
}

struct MatchSession {
    target: GameTarget,
    session: Session,
    /// match | highlights | manual | session
    mode: String,
    rec: Recorder,
    hwnd: isize,
    gs: GameSettings,
    tracker: MatchTracker,
    tracker_pid: Option<u32>,
    offset: Option<f64>,
    marks: Marks,
    /// Keeps the footage of every clip still waiting to be cut.
    hold: Option<u64>,
    safety: Safety,
    /// Keeps the whole buffer while the full match may still have to be saved.
    keep_all: Option<u64>,
    clips_saved: u32,
    failed: FailedClips,
    apm: Vec<u16>,
    input: Option<InputMonitor>,
    last_ult: f64,
    bookmark: Option<(f64, u64)>,
    game_end_at: Option<Instant>,
    ticks: u64,
    events_ok: bool,
    webcam_visible: bool,
    discord: Option<crate::discord::Presence>,
}

struct ScreenSession {
    session: Session,
    rec: Recorder,
    events: Vec<RecEvent>,
}

#[derive(Default)]
struct DetectionState {
    /// League stays open after a match ends. Remember the saved PID until it exits.
    finished_league_pid: Option<u32>,
    retry_start: Option<(u32, Instant)>,
    /// The game whose recording the drive stopped: it needs room for a whole match to go again.
    drive_stopped: Option<u32>,
    /// The game run already told that it is not being recorded.
    told_not_recording: Option<u32>,
    /// The game run that already had its one pass of automatic deletion before recording.
    made_room: Option<u32>,
    ticks: u64,
    #[cfg(windows)]
    tft: crate::tft::Detector,
}

/// Read the library again if a folder was connected or disconnected, finishing what a crash left
/// in one that came back. With one folder there is nothing to watch.
fn refresh_folders(core: &Core) -> bool {
    if core.library.folders().len() < 2 {
        return false;
    }
    let Some(returned) = core.library.reconnected() else { return false };
    core.library.reload();
    core.library.recover_partials_in(&returned);
    core.library_changed();
    true
}

pub fn spawn(core: Arc<Core>) {
    #[cfg(windows)]
    capture::prepare_windows_capture();
    let (tx, rx) = channel::<Cmd>();
    *core.cmd.lock() = Some(tx);
    std::thread::Builder::new()
        .name("game-loop".into())
        .spawn(move || {
            let live = LiveClient::new();
            let mut active: Option<MatchSession> = None;
            let mut screen: Option<ScreenSession> = None;
            let mut last_tick = Instant::now() - Duration::from_secs(5);
            let mut housekeeping_at = Instant::now();
            let mut detection = DetectionState::default();
            // The low-space warning: when the drive was last looked at, and what was said.
            let mut space_checked: Option<Instant> = None;
            let mut folders_checked = Instant::now();
            let mut told = space::Level::Ok;
            loop {
                let wait = Duration::from_millis(1000).saturating_sub(last_tick.elapsed());
                match rx.recv_timeout(wait) {
                    Ok(Cmd::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                        if let Some(m) = active.take() {
                            finish_match(&core, m, false);
                        }
                        if let Some(s) = screen.take() {
                            finish_screen(&core, s);
                        }
                        core.app.exit(0);
                        return;
                    }
                    Ok(Cmd::Hotkey(h)) => handle_hotkey(&core, h, &mut active, &mut screen),
                    Ok(Cmd::ToggleScreenRecorder) => toggle_screen(&core, &mut screen, running(&active)),
                    Ok(Cmd::SettingsChanged) => {
                        detection.retry_start = None;
                        space_checked = None;
                        if let Some(m) = active.as_mut() {
                            // Both games use the same hotkeys and APM preference.
                            m.gs = core.settings().games.lol;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                }
                if last_tick.elapsed() < Duration::from_millis(950) {
                    continue;
                }
                last_tick = Instant::now();
                tick(&core, &live, &mut active, &mut screen, &mut detection);
                // While nothing is recorded: has a recording folder come or gone?
                if active.is_none() && screen.is_none() && folders_checked.elapsed() >= Duration::from_secs(10) {
                    folders_checked = Instant::now();
                    if refresh_folders(&core) {
                        space_checked = None;
                    }
                }
                // At start, after each recording, after a settings change and once a minute.
                if active.is_some() || screen.is_some() {
                    space_checked = None;
                } else if space_checked.is_none_or(|at| at.elapsed() >= Duration::from_secs(60)) {
                    space_checked = Some(Instant::now());
                    core.check_space(&mut told);
                }
                if housekeeping_at.elapsed() > Duration::from_secs(1800) {
                    housekeeping_at = Instant::now();
                    core.housekeeping();
                }
            }
        })
        .expect("game loop thread");
}

fn running(active: &Option<MatchSession>) -> Option<&str> {
    active.as_ref().map(|m| m.session.id.as_str())
}

/// The title bar's "not recording" while the drive is almost full.
fn set_drive_full(core: &Core, game: &str) {
    set_status(core, |s| {
        s.game = Some(game.into());
        s.state = "full".into();
        s.events_status = "idle".into();
        s.message = Some(space::not_recording_title());
    });
}

fn set_status(core: &Core, f: impl FnOnce(&mut crate::core::Status)) {
    f(&mut core.status.write());
    core.emit_status();
}

fn select_target(gs: &GameSettings, league_game: Option<u32>, league_client: Option<u32>, tft_open: bool, tft_match: Option<u32>) -> Option<GameTarget> {
    let session = gs.capture_mode == "session";
    if gs.enabled && league_game.is_some() {
        let pid = if session { league_client.or(league_game) } else { league_game };
        return pid.map(|pid| GameTarget { game: Game::League, pid, gameplay_pid: league_game });
    }
    if let Some(pid) = tft_match {
        return Some(GameTarget { game: Game::Tft, pid, gameplay_pid: Some(pid) });
    }
    if gs.enabled && session && !tft_open {
        return league_client.map(|pid| GameTarget { game: Game::League, pid, gameplay_pid: None });
    }
    None
}

fn tick(core: &Arc<Core>, live: &LiveClient, active: &mut Option<MatchSession>, screen: &mut Option<ScreenSession>, detection: &mut DetectionState) {
    detection.ticks += 1;
    let mut settings = core.settings();
    let procs = platform::processes();
    let game_pid = platform::find_process(&procs, GAME_EXE);
    let client_pid = platform::find_process(&procs, CLIENT_EXE);
    // While space is low, a new recording may run with smaller files or as highlights.
    if active.is_none() && (game_pid.is_some() || client_pid.is_some()) && matches!(settings.storage.when_low.as_str(), "smaller" | "highlights") {
        // For the game that would start: TFT records whole matches.
        #[cfg(windows)]
        let tft = settings.games.tft.enabled && platform::find_process(&procs, crate::tft::GAME_EXE).is_some();
        #[cfg(not(windows))]
        let tft = false;
        let mode = if tft { "match".to_string() } else { settings.games.lol.capture_mode.clone() };
        let folder = core.recording_folder(None, Some(&mode), false);
        let level = space::look(&core.library, &folder, &settings, Some(&mode)).level;
        settings = space::adjusted(settings, level);
    }
    let gs = &settings.games.lol;
    if detection.finished_league_pid != game_pid {
        detection.finished_league_pid = None;
    }

    #[cfg(windows)]
    let (tft_open, tft_match) = {
        let tft_pid = settings.games.tft.enabled.then(|| {
            let active_pid = active.as_ref().filter(|m| m.target.game == Game::Tft).map(|m| m.target.pid);
            // Prefer the recording's own process if two instances briefly overlap.
            active_pid.filter(|pid| {
                procs.iter().any(|p| p.pid == *pid && p.name.eq_ignore_ascii_case(crate::tft::GAME_EXE))
            }).or_else(|| platform::find_process(&procs, crate::tft::GAME_EXE))
        }).flatten();
        (tft_pid.is_some(), detection.tft.poll(tft_pid))
    };
    #[cfg(not(windows))]
    let (tft_open, tft_match) = (false, None);

    if let Some(s) = screen.as_mut() {
        if let Some(err) = s.rec.failure() {
            log::error!("screen recorder failed: {err}");
            let s = screen.take().unwrap();
            finish_screen(core, s);
        } else if detection.ticks.is_multiple_of(5) && space::below(space::free(&s.session.dir), space::FLOOR) {
            log::warn!("screen recording stopped: the drive is almost full");
            let (title, body) = space::stopped();
            core.notify(&title, &body);
            let s = screen.take().unwrap();
            finish_screen(core, s);
        } else {
            core.status.write().screen_elapsed = s.rec.now();
        }
    }

    match active.as_mut() {
        None => {
            let league_game = game_pid.filter(|pid| {
                gs.capture_mode == "session" || detection.finished_league_pid != Some(*pid)
            });
            if let Some(target) = select_target(gs, league_game, client_pid, tft_open, tft_match) {
                if detection.retry_start.is_some_and(|(failed_pid, at)| failed_pid == target.pid && at.elapsed() < Duration::from_secs(10)) {
                    return;
                }
                let events_status = if target.game == Game::League && game_pid.is_some() { "partial" } else { "idle" };
                let after_stop = detection.drive_stopped == Some(target.pid);
                match start_match(core, &settings, target, &mut detection.made_room, after_stop) {
                    Ok(Some(m)) => {
                        detection.drive_stopped = None;
                        detection.retry_start = None;
                        *active = Some(m);
                    }
                    Ok(None) => set_status(core, |s| {
                        s.game = Some(target.game.name().into());
                        s.state = "waiting".into();
                        s.events_status = events_status.into();
                        s.message = None;
                    }),
                    Err(e) if e.is::<space::DriveFull>() => {
                        // Looked at again in 10 seconds, without another notification.
                        detection.retry_start = Some((target.pid, Instant::now()));
                        // The game whose recording the drive stopped has been told already.
                        if !after_stop && detection.told_not_recording != Some(target.pid) {
                            detection.told_not_recording = Some(target.pid);
                            log::warn!("not recording {}: the drive is almost full", target.game.name());
                            core.notify(&space::not_recording_title(), &space::not_recording_text(&platform::drive_name(&core.recording_folder(None, None, false))));
                        }
                        set_drive_full(core, target.game.name());
                    }
                    Err(e) => {
                        detection.retry_start = Some((target.pid, Instant::now()));
                        log::error!("could not start recording {}: {e:#}", target.game.name());
                        set_status(core, |s| {
                            s.game = Some(target.game.name().into());
                            s.state = "error".into();
                            s.events_status = events_status.into();
                            s.message = Some(tr!("Could not start recording: {e:#}",
                                zh: "无法开始录制：{e:#}", tw: "無法開始錄製：{e:#}",
                                es: "No se pudo iniciar la grabación: {e:#}", fr: "Impossible de démarrer l'enregistrement : {e:#}",
                                ja: "録画を開始できませんでした: {e:#}", ko: "녹화를 시작할 수 없습니다: {e:#}", ru: "Не удалось начать запись: {e:#}"));
                        });
                    }
                }
                return;
            }
            let mut st = core.status.write();
            st.state = "idle".into();
            st.events_status = if game_pid.is_some() { "partial".into() } else { "idle".into() };
            st.game = None;
            st.mode = None;
            st.screen_recording = screen.is_some();
            st.message = None;
            drop(st);
            core.emit_status();
        }
        Some(m) => {
            m.ticks += 1;
            let failure = m.rec.failure();
            // The drive is looked at every 5 seconds, and at once when a write fails.
            let write_failed = failure.as_deref().is_some_and(|e| e.starts_with(capture::WRITE_FAILED));
            let free = (m.ticks.is_multiple_of(5) || write_failed).then(|| space::free(&m.session.dir)).flatten();
            let (full, wait_for_room) = space::stops(free, write_failed);
            if wait_for_room {
                detection.drive_stopped = Some(m.target.pid);
            }
            if full {
                log::warn!("recording stopped: the drive is almost full ({})", failure.as_deref().unwrap_or("below the floor"));
                let (title, body) = space::stopped();
                core.notify(&title, &body);
                let m = active.take().unwrap();
                let stopped = detection.drive_stopped == Some(m.target.pid);
                finish_match(core, m, stopped);
                return;
            }
            if let Some(err) = failure {
                log::error!("recording failed: {err}");
                core.notify(&tr!("Recording stopped",
                    zh: "录制已停止", tw: "錄製已停止",
                    es: "Grabación detenida", fr: "Enregistrement arrêté",
                    ja: "録画が停止しました", ko: "녹화 중지됨", ru: "Запись остановлена"), &tr!("The capture stopped unexpectedly. What was recorded so far has been saved.",
                    zh: "录制意外中断，已保存目前录到的内容。", tw: "錄製意外中斷，已儲存目前錄到的內容。",
                    es: "La captura se detuvo de forma inesperada. Lo grabado hasta ahora se ha guardado.", fr: "La capture s'est arrêtée de manière inattendue. Ce qui a été enregistré jusqu'ici est conservé.",
                    ja: "キャプチャが予期せず停止しました。ここまでの録画は保存されています。", ko: "캡처가 예기치 않게 중지되었습니다. 지금까지 녹화한 내용은 저장되었습니다.", ru: "Запись неожиданно прервалась. Всё записанное до этого момента сохранено."));
                let m = active.take().unwrap();
                let stopped = detection.drive_stopped == Some(m.target.pid);
                finish_match(core, m, stopped);
                return;
            }
            let now = m.rec.now();
            let league = m.target.game == Game::League;

            // Live Client data only exists while the game process runs.
            if let Some(pid) = game_pid.filter(|_| league) {
                if m.tracker_pid != Some(pid) {
                    // New game inside a full session: fresh tracker and clock offset.
                    m.tracker = MatchTracker::default();
                    m.tracker_pid = Some(pid);
                    m.offset = None;
                    if let Some(h) = platform::main_window_of(pid, Some("RiotWindowClass")) {
                        if let Some(inp) = &m.input {
                            inp.set_game_window(h);
                        }
                    }
                }
                if m.ticks % 5 == 1 || m.tracker.my_team.is_none() {
                    if let Some(ap) = live.active_player() {
                        m.tracker.update_active_player(&ap);
                    }
                    if let Some(pl) = live.player_list() {
                        m.tracker.update_players(&pl);
                    }
                }
                match live.game_stats() {
                    Some(stats) => {
                        m.events_ok = true;
                        m.tracker.game_mode = stats.get("gameMode").and_then(|v| v.as_str()).map(str::to_string);
                        let gt = stats.get("gameTime").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        if gt > 0.5 && m.rec.is_producing() {
                            let off = now - gt;
                            m.offset = Some(match m.offset {
                                Some(o) if (o - off).abs() < 3.0 => o * 0.9 + off * 0.1,
                                _ => off,
                            });
                        }
                        // Highlights waits until it knows who the player is: an event
                        // read before that is never matched again.
                        if m.offset.is_some() && (m.mode != "highlights" || m.tracker.my_team.is_some()) {
                            if let Some(evs) = live.events() {
                                let new = m.tracker.ingest(&evs);
                                if m.mode == "highlights" && !m.safety.answered {
                                    first_answer(m, &new);
                                }
                                for ge in new {
                                    add_game_event(core, m, ge);
                                }
                            }
                        }
                    }
                    None => m.events_ok = m.ticks < 90 && m.events_ok,
                }
                save_identity(core, m);
            }
            if m.safety.start_due(m.rec.started.elapsed().as_secs_f64()) {
                start_full_match(core, m, true);
            }

            // APM and the ultimate heuristic.
            if let Some(inp) = &m.input {
                let actions = inp.take_actions();
                let sec = now.max(0.0) as usize;
                if m.apm.len() <= sec {
                    m.apm.resize(sec + 1, 0);
                }
                if m.gs.collect_apm {
                    m.apm[sec] = m.apm[sec].saturating_add(actions as u16);
                }
                if league && inp.take_ult_presses() > 0 && m.tracker.ult_level > 0 && m.gs.event_enabled("ultimate") && now - m.last_ult > 15.0 && game_pid.is_some() {
                    m.last_ult = now;
                    let tm = m.gs.timing_for("ultimate");
                    push_event(core, m, RecEvent { t: (now - 0.5).max(0.0), kind: "ultimate".into(), label: "Ultimate".into(), multi: None, before: tm.before, after: tm.after, ..Default::default() });
                }
            }

            process_pending(core, m, false);

            let ended = if !league {
                tft_match != Some(m.target.pid)
            } else if m.mode == "session" {
                // Full-session monitor capture must give up the launcher when TFT opens.
                game_pid.is_none() && (client_pid.is_none() || tft_open)
            } else if game_pid.is_none() {
                true
            } else if m.tracker.result.is_some() {
                let at = *m.game_end_at.get_or_insert_with(Instant::now);
                at.elapsed() > Duration::from_secs(4)
            } else {
                false
            };

            {
                let recent: Vec<u16> = m.apm.iter().rev().take(10).copied().collect();
                let apm = recent.iter().map(|&a| a as u32).sum::<u32>() * 60 / recent.len().max(1) as u32;
                let mut st = core.status.write();
                st.state = "recording".into();
                st.game = Some(m.target.game.name().into());
                st.mode = Some(m.mode.clone());
                st.session_id = Some(m.session.id.clone());
                st.title = Some(m.session.title.clone());
                st.elapsed = now;
                st.champion = m.tracker.champion.clone();
                st.champion_key = m.tracker.champion_key.clone();
                st.kda = league.then(|| m.tracker.kda.clone());
                st.events_status = if !league { "idle" } else if m.events_ok { "good" } else { "down" }.into();
                st.events = m.marks.events.clone();
                st.clips_saved = m.clips_saved;
                st.bookmarking = m.bookmark.is_some();
                st.screen_recording = screen.is_some();
                st.apm = apm;
                st.message = None;
            }
            core.emit_status();

            if ended {
                if league && m.mode != "session" {
                    detection.finished_league_pid = game_pid;
                }
                let m = active.take().unwrap();
                let stopped = detection.drive_stopped == Some(m.target.pid);
                finish_match(core, m, stopped);
            }
        }
    }
}

/// Output size for a source of `w` x `h` under the video settings.
fn output_size(settings: &Settings, w: u32, h: u32, encoder: &str) -> ((u32, u32), bool) {
    let v = &settings.video;
    // Never upscale past the source.
    let target_h = if v.resolution == 0 { h } else { v.resolution.min(h) };
    let (mut ow, mut oh) = if v.force_16_9 {
        (target_h * 16 / 9, target_h)
    } else {
        let tw = (w as u64 * target_h as u64 / h.max(1) as u64) as u32;
        (tw, target_h)
    };
    // H.264 hardware encoders top out at 4096 px wide.
    if encoder.starts_with("h264") && ow > 4096 {
        oh = oh * 4096 / ow;
        ow = 4096;
    }
    ((ow / 2 * 2, oh / 2 * 2), v.force_16_9 && v.crop_mode == "stretch")
}

fn audio_config(settings: &Settings, game_pid: Option<u32>) -> AudioConfig {
    let a = &settings.audio;
    let system = a.system_enabled.then(|| match (a.game_only, game_pid) {
        (true, Some(pid)) => SystemSource::Process(pid),
        _ => SystemSource::Device(a.system_device.clone()),
    });
    AudioConfig {
        system,
        system_gain: a.system_volume as f32 / 100.0,
        mic: a.mic_enabled.then(|| a.mic_device.clone()),
        mic_gain: a.mic_volume as f32 / 100.0,
        mic_mono: a.mic_mono,
    }
}

/// Say once that recording has moved on: the folder of the last recording is still there but has
/// no room for 2 more matches.
fn tell_folder_change(core: &Core, settings: &Settings, folder: &std::path::Path) {
    if !settings.notifications.low_space || core.library.folders().len() < 2 {
        return;
    }
    let last = core.library.sessions_where(|s, _| s.game != "Video editor").into_iter().max_by_key(|s| s.started_at);
    let Some(last) = last.map(|s| core.library.folder_of(&s.dir)) else { return };
    if last != folder && last.is_dir() && space::look(&core.library, &last, settings, None).left.is_some_and(|n| n < 2) {
        let (title, body) = space::moved_on(&platform::drive_name(&last), &platform::drive_name(folder));
        core.notify(&title, &body);
    }
}

/// The check before a recording starts, logged with what it was judged on.
fn start_allowed(core: &Core, settings: &Settings, folder: &std::path::Path, mode: &str, after_stop: bool) -> bool {
    let now = space::look(&core.library, folder, settings, Some(mode));
    let after = after_stop.then_some(now.full_match);
    let allowed = space::may_start(now.free, after);
    log::info!("start check in {}: {:?} bytes free, {} required, {}", folder.display(), now.free, space::required(after), if allowed { "allowed" } else { "refused" });
    allowed
}

/// True the first time it is asked about a game process.
fn first_pass(done: &mut Option<u32>, pid: u32) -> bool {
    done.replace(pid) != Some(pid)
}

fn start_match(core: &Arc<Core>, settings: &Settings, target: GameTarget, made_room: &mut Option<u32>, after_stop: bool) -> anyhow::Result<Option<MatchSession>> {
    let gs = settings.games.lol.clone();
    let league = target.game == Game::League;
    let session_mode = league && gs.capture_mode == "session";
    let class = (league && (!session_mode || target.gameplay_pid == Some(target.pid))).then_some("RiotWindowClass");
    let hwnd = platform::main_window_of(target.pid, class)
        .or_else(|| class.and_then(|_| platform::main_window_of(target.pid, None)));
    let Some(hwnd) = hwnd else { return Ok(None) };
    if platform::is_minimized(hwnd) {
        return Ok(None);
    }
    let Some((ww, wh)) = platform::window_size(hwnd) else { return Ok(None) };
    // Wait for the gameplay window to reach a usable size.
    if !session_mode && (ww < 640 || wh < 360) {
        return Ok(None);
    }
    let encoder = crate::ffmpeg::best_encoder(&settings.video.encoder);

    let mode = if league { gs.capture_mode.clone() } else { "match".into() };
    let game = target.game.name();
    // Room is made first, then the start is judged.
    let made = first_pass(made_room, target.pid).then(|| core.make_room(None, &mode, after_stop)).flatten();
    let folder = made.unwrap_or_else(|| core.recording_folder(None, Some(&mode), after_stop));
    if !start_allowed(core, settings, &folder, &mode, after_stop) {
        return Err(space::DriveFull.into());
    }
    let n = core.library.next_match_number(game);
    let title = if session_mode { format!("Session {n:02}") } else { format!("Match {n:02}") };
    tell_folder_change(core, settings, &folder);
    let session = core.library.create_session_in(&folder, game, &title, &mode, chrono::Local::now())?;

    let (capture_target, (size, stretch)) = if session_mode {
        let mon = platform::monitor_of_window(hwnd);
        let m = platform::monitors().into_iter().find(|m| m.handle == mon);
        let (mw, mh) = m.map(|m| (m.width, m.height)).unwrap_or((ww, wh));
        (Target::Monitor(mon), output_size(settings, mw, mh, &encoder))
    } else {
        (Target::Window(hwnd), output_size(settings, ww, wh, &encoder))
    };

    let full = mode == "match" || mode == "session";
    let keep = ["victory", "kill", "death", "assist", "ultimate", "baron", "dragon", "herald", "turret", "inhibitor"]
        .iter()
        .map(|k| gs.timing_for(k).before)
        .chain([gs.hotkeys.place_before, gs.hotkeys.bookmark_toggle_before])
        .fold(0.0, f64::max)
        + 15.0;
    let rec = Recorder::start_for_mode(&mode, CaptureOptions {
        target: capture_target,
        fps: settings.video.fps,
        size: Some(size),
        stretch,
        cursor: gs.capture_cursor,
        border: false,
        exclude_self: !settings.general.capture_own_windows,
        encoder,
        encoder_preset: settings.video.encoder_preset.clone(),
        bitrate_kbps: settings.video.bitrate_kbps,
        audio: audio_config(settings, target.gameplay_pid),
        webcam: settings.webcam.enabled.then(|| settings.webcam.device.clone()).filter(|d| !d.is_empty()),
        file: full.then(|| session.dir.join(format!("{}.mp4", crate::paths::sanitize(&title)))),
        ring: (!full).then(|| RingOptions { in_ram: settings.video.buffer != "disk", temp_dir: session.dir.join(".buffer"), keep_secs: keep }),
    })?;

    let needs_input = gs.collect_apm || (league && gs.event_enabled("ultimate"));
    let input = needs_input.then(|| InputMonitor::start(hwnd, &gs.hotkeys.ultimate_key, gs.collect_apm));
    let want_full = league && mode == "highlights" && gs.no_events != "nothing";
    let keep_all = want_full.then(|| rec.pin(0.0));
    set_status(core, |s| {
        s.state = "recording".into();
        s.game = Some(game.into());
        s.mode = Some(mode.clone());
        s.session_id = Some(session.id.clone());
        s.title = Some(title.clone());
        s.events_status = if league { "down" } else { "idle" }.into();
        s.message = None;
    });
    core.register_hotkeys(true);
    if gs.dashboard_on_secondary && platform::monitors().len() > 1 {
        core.open_dashboard(hwnd);
    }
    let n = &settings.notifications;
    let what = match mode.as_str() {
        "match" => tr!("Recording the full match",
            zh: "正在录制整场对局", tw: "正在錄製整場對局",
            es: "Grabando la partida completa", fr: "Enregistrement de la partie complète",
            ja: "試合全体を録画中", ko: "게임 전체 녹화 중", ru: "Запись всего матча"),
        "session" => tr!("Recording the full session",
            zh: "正在录制，直到客户端关闭", tw: "正在錄製，直到客戶端關閉",
            es: "Grabando la sesión completa", fr: "Enregistrement de la session complète",
            ja: "セッション全体を録画中", ko: "세션 전체 녹화 중", ru: "Запись всей сессии"),
        "highlights" => tr!("Capturing highlights",
            zh: "正在捕捉高光", tw: "正在擷取精華",
            es: "Capturando momentos destacados", fr: "Capture des temps forts",
            ja: "ハイライトをキャプチャ中", ko: "하이라이트 캡처 중", ru: "Запись лучших моментов"),
        _ => tr!("Ready. Use a hotkey to save a moment",
            zh: "准备就绪，用快捷键保存精彩时刻", tw: "準備就緒，用快速鍵儲存精彩時刻",
            es: "Listo. Usa un atajo para guardar un momento", fr: "Prêt. Utilisez un raccourci pour enregistrer un moment",
            ja: "準備完了。ホットキーで瞬間を保存できます", ko: "준비 완료. 단축키로 순간을 저장하세요", ru: "Готово. Сохраняйте моменты горячей клавишей"),
    };
    if (session_mode && n.session_start) || (!session_mode && n.match_start) {
        let shown = crate::i18n::title(&title);
        core.notify(&tr!("{shown} started",
            zh: "{shown} 已开始", tw: "{shown} 已開始",
            es: "{shown} ha empezado", fr: "{shown} a commencé",
            ja: "{shown} を開始しました", ko: "{shown} 시작됨", ru: "{shown}: начало"), &what);
    }
    let discord = (settings.general.discord_presence && !settings.general.discord_app_id.is_empty())
        .then(|| crate::discord::Presence::start(&settings.general.discord_app_id, game, &what))
        .flatten();
    log::info!("recording {game} {title} ({mode}) at {}x{}", size.0, size.1);
    core.library_changed();
    Ok(Some(MatchSession {
        target,
        session,
        webcam_visible: settings.webcam.mode == "always",
        mode,
        rec,
        hwnd,
        gs,
        tracker: MatchTracker::default(),
        tracker_pid: None,
        offset: None,
        marks: Marks::default(),
        hold: None,
        safety: Safety::new(want_full),
        keep_all,
        clips_saved: 0,
        failed: FailedClips::default(),
        apm: Vec::new(),
        input,
        last_ult: -100.0,
        bookmark: None,
        game_end_at: None,
        ticks: 0,
        events_ok: false,
        discord,
    }))
}

/// The player's mark for a game event, queued as a clip in Highlights.
fn add_game_event(core: &Core, m: &mut MatchSession, ge: GameEvent) {
    let Some(offset) = m.offset else { return };
    let clip = m.mode == "highlights" && m.safety.clips();
    let Some(ev) = m.marks.add(&m.gs, offset, ge, clip) else { return };
    hold_waiting(m);
    let _ = core.app.emit("live-event", ev);
}

/// A mark that did not come from the event service: ultimate and bookmarks. Bookmarks become
/// clips even while the full match records, because that file may still be dropped.
fn push_event(core: &Core, m: &mut MatchSession, ev: RecEvent) {
    let clip = match m.mode.as_str() {
        "highlights" => ev.kind == "bookmark" || m.safety.clips(),
        "manual" => ev.kind == "bookmark",
        _ => false,
    };
    m.marks.push(ev.clone(), clip);
    hold_waiting(m);
    let _ = core.app.emit("live-event", ev);
}

/// Move the buffer's protection to the oldest second a waiting clip needs.
fn hold_waiting(m: &mut MatchSession) {
    let new = m.marks.hold_from().map(|t| m.rec.pin(t));
    if let Some(old) = std::mem::replace(&mut m.hold, new) {
        m.rec.unpin(old);
    }
}

/// The event service answered for the first time: drop the full match if the buffer still covers
/// every event so far.
fn first_answer(m: &mut MatchSession, events: &[GameEvent]) {
    let offset = m.offset.unwrap_or(0.0);
    let starts = events
        .iter()
        .filter(|g| m.gs.event_enabled(&g.kind) && g.game_time + offset >= 0.0)
        .map(|g| (g.game_time + offset - m.gs.timing_for(&g.kind).before).max(0.0));
    if m.safety.answer(starts, m.rec.buffered_from()) {
        m.rec.drop_file();
        log::info!("game events arrived, dropping the full-match file");
    }
    if let Some(pin) = m.keep_all.take() {
        m.rec.unpin(pin);
    }
}

/// Turn the buffer into a full-match file. `announce` tells the player recording carries on.
fn start_full_match(core: &Core, m: &mut MatchSession, announce: bool) {
    let file = m.session.dir.join(format!("{}.mp4", crate::paths::sanitize(&m.session.title)));
    match m.rec.start_file(file) {
        Ok(()) => {
            log::info!("no game events, recording the full match");
            if announce {
                core.notify("Matt Game Recorder", &tr!("Game events are not available. Recording the full match instead.",
                    zh: "游戏事件不可用，改为录制整场对局。", tw: "遊戲事件無法使用，改為錄製整場對局。",
                    es: "Los eventos de partida no están disponibles. Se grabará la partida completa.", fr: "Les événements de jeu ne sont pas disponibles. La partie complète est enregistrée à la place.",
                    ja: "ゲームイベントを取得できません。代わりに試合全体を録画します。", ko: "게임 이벤트를 사용할 수 없습니다. 대신 게임 전체를 녹화합니다.", ru: "Игровые события недоступны. Записывается весь матч."));
            }
        }
        Err(e) => {
            log::error!("could not start the full-match file: {e:#}");
            m.safety.give_up();
            clip_failed(core, m);
        }
    }
    if let Some(pin) = m.keep_all.take() {
        m.rec.unpin(pin);
    }
}

/// Once per match.
fn clip_failed(core: &Core, m: &mut MatchSession) {
    if !m.failed.first() {
        return;
    }
    core.notify("Matt Game Recorder", &tr!("A highlight could not be saved. Check the free space on your recording drive.",
        zh: "有高光片段未能保存，请检查录制磁盘的剩余空间。", tw: "有精華片段未能儲存，請檢查錄製磁碟的剩餘空間。",
        es: "No se pudo guardar un momento destacado. Comprueba el espacio libre en la unidad de grabación.", fr: "Un temps fort n'a pas pu être enregistré. Vérifiez l'espace libre sur le disque d'enregistrement.",
        ja: "ハイライトを保存できませんでした。録画先ドライブの空き容量を確認してください。", ko: "하이라이트를 저장하지 못했습니다. 녹화 드라이브의 여유 공간을 확인하세요.", ru: "Не удалось сохранить лучший момент. Проверьте свободное место на диске для записей."));
}

/// Save champion and mode as soon as they are known, so a crash does not lose them.
fn save_identity(core: &Core, m: &mut MatchSession) {
    let t = &m.tracker;
    // A full session spans several games; it is described when it ends.
    if m.mode == "session" || t.champion_key.is_none() || (m.session.champion_key == t.champion_key && m.session.game_mode == t.game_mode) {
        return;
    }
    m.session.champion = t.champion.clone();
    m.session.champion_key = t.champion_key.clone();
    m.session.game_mode = t.game_mode.clone();
    if let Err(e) = core.library.save_session(&m.session) {
        log::warn!("could not save session metadata: {e:#}");
    }
}

/// Event importance, used to title a clip after its best moment.
fn rank(e: &RecEvent) -> u32 {
    match e.kind.as_str() {
        "multikill" => 100 + e.multi.unwrap_or(2) as u32,
        "kill" => 90,
        "baron" => 80,
        "dragon" => 75,
        "herald" => 70,
        "inhibitor" => 65,
        "turret" => 60,
        "assist" => 50,
        "victory" => 45,
        "ultimate" => 40,
        "death" => 30,
        _ => 10,
    }
}

fn kind_title(e: &RecEvent) -> String {
    match e.kind.as_str() {
        // "Bookmark" (F8) or "Manual capture" (start and stop).
        "multikill" | "bookmark" => e.label.clone(),
        k => {
            let mut c = k.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

/// Cut highlight clips that nothing can join any more (or everything, when `force`).
fn process_pending(core: &Core, m: &mut MatchSession, force: bool) {
    if m.marks.pending.is_empty() {
        return;
    }
    // Manual mode has no events to wait for.
    let wait = if m.mode == "highlights" { highlights::wait_secs(&m.gs) } else { 3.0 };
    for clip in m.marks.take_due(&m.gs, m.rec.now(), wait, force) {
        save_clip(core, m, clip);
    }
    hold_waiting(m);
}

fn save_clip(core: &Core, m: &mut MatchSession, clip: highlights::Clip) {
    let highlights::Clip { start: a, end: b, events } = clip;
    let best = events.iter().max_by_key(|e| rank(e)).cloned().unwrap();
    let title = kind_title(&best);
    // Stop short of filling the drive; capturing carries on.
    if space::below(space::free(&m.session.dir), space::FLOOR) {
        log::warn!("clip {title} skipped: the recording drive is almost full");
        return clip_failed(core, m);
    }
    let file = crate::paths::unique_file(&m.session.dir, &title, "mp4");
    let start = match m.rec.extract(a, b.max(a + 1.0), &file) {
        Ok((start, _end)) => start,
        Err(e) => {
            log::warn!("clip {title} skipped: {e:#}");
            let _ = std::fs::remove_file(file.with_extension("cut.mp4"));
            let _ = std::fs::remove_file(&file);
            return clip_failed(core, m);
        }
    };
    let events: Vec<RecEvent> = events.into_iter().map(|e| RecEvent { t: (e.t - start).max(0.0), ..e }).collect();
    let apm: Vec<u16> = m.apm.iter().skip(start.max(0.0) as usize).take((b - start).ceil() as usize + 1).copied().collect();
    let kind = if best.kind == "bookmark" { "manual" } else { "highlight" };
    let saved = core.library.add_file(&m.session, kind, &title, &file, events, apm, None).and_then(|r| {
        m.clips_saved += 1;
        core.library.update(&r.id, |r| r.match_start = Some(start))
    });
    if let Err(e) = saved {
        log::error!("could not register clip: {e:#}");
        return clip_failed(core, m);
    }
    let n = &core.settings.read().notifications;
    if if kind == "manual" { n.manual_capture } else { n.game_event_capture } {
        let shown = crate::i18n::title(&title);
        core.notify(&tr!("{shown} saved",
            zh: "{shown} 已保存", tw: "{shown} 已儲存",
            es: "{shown} guardado", fr: "{shown} enregistré",
            ja: "{shown} を保存しました", ko: "{shown} 저장됨", ru: "{shown}: сохранено"), &crate::i18n::title(&m.session.title));
    }
    core.library_changed();
}

fn finish_match(core: &Arc<Core>, mut m: MatchSession, after_stop: bool) {
    set_status(core, |s| {
        s.state = "saving".into();
        let shown = crate::i18n::title(&m.session.title);
        s.message = Some(tr!("Saving {shown}...",
            zh: "正在保存 {shown}...", tw: "正在儲存 {shown}...",
            es: "Guardando {shown}...", fr: "Enregistrement de {shown}...",
            ja: "{shown} を保存中...", ko: "{shown} 저장 중...", ru: "Сохранение: {shown}..."));
    });
    if let Some((start, pin)) = m.bookmark.take() {
        end_manual_capture(&mut m, start, pin);
    }
    process_pending(core, &mut m, true);
    let ending = (m.target.game == Game::League && m.mode == "highlights").then(|| m.safety.ending());
    // Over before the deadline with no answer: the buffer still holds the whole match.
    if ending == Some(Ending::SaveBuffer) {
        start_full_match(core, &mut m, false);
    }
    m.input = None;
    core.register_hotkeys(false);
    core.close_dashboard();
    drop(m.discord.take());

    let MatchSession { target, mut session, rec, tracker, marks, apm, mode, clips_saved, failed, .. } = m;
    let events = marks.events;
    let finished = rec.stop();
    session.ended_at = Some(chrono::Local::now());
    if target.game == Game::League {
        session.kda = tracker.champion.is_some().then_some(tracker.kda);
        session.champion = tracker.champion;
        session.champion_key = tracker.champion_key;
        session.result = tracker.result;
        session.game_mode = tracker.game_mode;
    }
    if let Err(e) = core.library.save_session(&session) {
        log::error!("could not save session metadata: {e:#}");
    }

    let mut saved_any = clips_saved > 0;
    match finished {
        Ok(f) => {
            if let Some(file) = f.file {
                if file.is_file() {
                    match core.library.add_file(&session, if mode == "session" { "session" } else { "match" }, &session.title, &file, events, apm, None) {
                        Ok(_) => saved_any = true,
                        Err(e) => log::error!("could not register recording: {e:#}"),
                    }
                } else {
                    log::error!("finalized recording is missing: {}", file.display());
                }
            }
        }
        Err(e) => log::error!("stopping capture failed: {e:#}"),
    }
    let nothing_saved = !saved_any && core.library.discard_empty_session(&session);
    if let Some(key) = session.champion_key.clone() {
        std::thread::spawn(move || {
            crate::lol::art::ensure(&key);
        });
    }

    let settings = core.settings();
    if ending == Some(Ending::NoEvents) {
        core.notify("Matt Game Recorder", &tr!("Game events were not available. No automatic clips were saved.",
            zh: "游戏事件不可用，未保存自动片段。", tw: "遊戲事件無法使用，未儲存自動片段。",
            es: "Los eventos de partida no estaban disponibles. No se guardaron clips automáticos.", fr: "Les événements de jeu n'étaient pas disponibles. Aucun clip automatique n'a été enregistré.",
            ja: "ゲームイベントを取得できませんでした。自動クリップは保存されていません。", ko: "게임 이벤트를 사용할 수 없었습니다. 자동 클립이 저장되지 않았습니다.", ru: "Игровые события были недоступны. Автоматические клипы не сохранены."));
    } else if ending == Some(Ending::Answered) && nothing_saved && !failed.any() && settings.notifications.match_end {
        let shown = crate::i18n::title(&session.title);
        core.notify("Matt Game Recorder", &tr!("No highlights in {shown}. Nothing was saved.",
            zh: "{shown} 没有高光，未保存任何内容。", tw: "{shown} 沒有精華，未儲存任何內容。",
            es: "No hubo momentos destacados en {shown}. No se guardó nada.", fr: "Aucun temps fort dans {shown}. Rien n'a été enregistré.",
            ja: "{shown} にハイライトはありませんでした。何も保存されていません。", ko: "{shown}에 하이라이트가 없습니다. 저장된 항목이 없습니다.", ru: "В {shown} нет лучших моментов. Ничего не сохранено."));
    }
    if saved_any && settings.notifications.match_end {
        let kda = session.kda.as_ref().map(|k| format!("KDA {}/{}/{}", k.kills, k.deaths, k.assists)).unwrap_or_default();
        let res = match session.result.as_deref() {
            Some("win") => tr!("Victory. ", zh: "胜利。", tw: "勝利。", es: "Victoria. ", fr: "Victoire. ", ja: "勝利。", ko: "승리. ", ru: "Победа. "),
            Some("loss") => tr!("Defeat. ", zh: "失败。", tw: "失敗。", es: "Derrota. ", fr: "Défaite. ", ja: "敗北。", ko: "패배. ", ru: "Поражение. "),
            _ => String::new(),
        };
        let shown = crate::i18n::title(&session.title);
        core.notify(&tr!("{shown} saved",
            zh: "{shown} 已保存", tw: "{shown} 已儲存",
            es: "{shown} guardado", fr: "{shown} enregistré",
            ja: "{shown} を保存しました", ko: "{shown} 저장됨", ru: "{shown}: сохранено"), &format!("{res}{kda}"));
    }
    set_status(core, |s| {
        *s = crate::core::Status {
            state: "idle".into(),
            events_status: "idle".into(),
            screen_recording: s.screen_recording,
            screen_elapsed: s.screen_elapsed,
            ..Default::default()
        };
    });
    core.housekeeping();
    // For the mode of the game just played.
    core.make_room(None, &mode, after_stop);
    core.library_changed();
    let open_app_on_end = match target.game {
        Game::League => settings.games.lol.open_app_on_end,
        Game::Tft => settings.games.tft.open_app_on_end,
    };
    if saved_any && open_app_on_end {
        core.show_main();
        let _ = core.app.emit("open-session", session.id.clone());
    }
}

fn handle_hotkey(core: &Arc<Core>, h: Hotkey, active: &mut Option<MatchSession>, screen: &mut Option<ScreenSession>) {
    match h {
        Hotkey::ScreenToggle => toggle_screen(core, screen, running(active)),
        Hotkey::ScreenBookmark => {
            if let Some(s) = screen.as_mut() {
                let sr = core.settings().screen_recorder;
                let t = s.rec.now();
                s.events.push(RecEvent { t, kind: "bookmark".into(), label: "Bookmark".into(), multi: None, before: sr.bookmark_before, after: sr.bookmark_after, ..Default::default() });
            }
        }
        Hotkey::ToggleApp => core.toggle_main_on_top(),
        _ => {}
    }
    let Some(m) = active.as_mut() else { return };
    match h {
        Hotkey::PlaceBookmark => {
            let hk = &m.gs.hotkeys;
            let ev = RecEvent { t: m.rec.now(), kind: "bookmark".into(), label: "Bookmark".into(), multi: None, before: hk.place_before, after: hk.place_after, ..Default::default() };
            push_event(core, m, ev);
        }
        Hotkey::BookmarkToggle => match m.bookmark.take() {
            None => {
                let now = m.rec.now();
                let pin = m.rec.pin(now - m.gs.hotkeys.bookmark_toggle_before);
                m.bookmark = Some((now, pin));
                if core.settings.read().notifications.manual_capture {
                    core.notify(&tr!("Manual capture started",
                        zh: "手动捕捉已开始", tw: "手動擷取已開始",
                        es: "Captura manual iniciada", fr: "Capture manuelle lancée",
                        ja: "手動キャプチャを開始しました", ko: "수동 캡처 시작됨", ru: "Ручная запись начата"), &tr!("Press the hotkey again to stop.",
                        zh: "再按一次快捷键停止。", tw: "再按一次快速鍵停止。",
                        es: "Pulsa el atajo otra vez para detenerla.", fr: "Appuyez de nouveau sur le raccourci pour l'arrêter.",
                        ja: "もう一度ホットキーを押すと停止します。", ko: "단축키를 한 번 더 누르면 중지됩니다.", ru: "Нажмите горячую клавишу ещё раз, чтобы остановить."));
                }
            }
            Some((start, pin)) => end_manual_capture(m, start, pin),
        },
        Hotkey::Screenshot => {
            let file = crate::paths::unique_file(&m.session.dir, "Screenshot", "png");
            match capture::screenshot(&Target::Window(m.hwnd), &file) {
                Ok(()) => {
                    let _ = core.library.add_file(&m.session, "screenshot", "Screenshot", &file, vec![], vec![], None);
                    core.library_changed();
                }
                Err(e) => log::warn!("screenshot failed: {e:#}"),
            }
        }
        Hotkey::ToggleWebcam => {
            m.webcam_visible = !m.webcam_visible;
            m.rec.set_webcam_visible(m.webcam_visible);
        }
        Hotkey::ToggleDashboard => core.toggle_dashboard(m.hwnd),
        Hotkey::DashboardLayout => {
            let _ = core.app.emit("dashboard-layout", ());
        }
        _ => {}
    }
}

/// A manual capture (started by the hotkey at `start`) ends now: it is marked on the timeline, and
/// outside full recordings its clip is queued, holding the buffer from `pin` until it is cut.
fn end_manual_capture(m: &mut MatchSession, start: f64, pin: u64) {
    let after = (m.rec.now() - start).max(1.0);
    let ev = RecEvent { t: start, kind: "bookmark".into(), label: "Manual capture".into(), before: m.gs.hotkeys.bookmark_toggle_before, after, ..Default::default() };
    let clip = m.mode != "match" && m.mode != "session";
    m.marks.push(ev, clip);
    // The waiting clip takes over the protection before the capture's own pin goes.
    hold_waiting(m);
    m.rec.unpin(pin);
}

fn toggle_screen(core: &Arc<Core>, screen: &mut Option<ScreenSession>, running: Option<&str>) {
    if let Some(s) = screen.take() {
        finish_screen(core, s);
        return;
    }
    let made = core.make_room(running, "match", false);
    let root = made.unwrap_or_else(|| core.recording_folder(running, Some("match"), false));
    let mut settings = core.settings();
    if !start_allowed(core, &settings, &root, "match", false) {
        core.notify(&space::not_recording_title(), &space::not_recording_text(&platform::drive_name(&root)));
        return;
    }
    if settings.storage.when_low == "smaller" {
        let level = space::look(&core.library, &root, &settings, Some("match")).level;
        settings = space::adjusted(settings, level);
    }
    let sr = &settings.screen_recorder;
    let monitors = platform::monitors();
    let Some(mon) = monitors.get(sr.display as usize).or_else(|| monitors.first()).cloned() else { return };
    let encoder = crate::ffmpeg::best_encoder(&settings.video.encoder);
    let (size, stretch) = output_size(&settings, mon.width, mon.height, &encoder);
    let n = core.library.next_match_number(SCREEN_GAME);
    let title = format!("Screen recording {n:02}");
    tell_folder_change(core, &settings, &root);
    let result = core.library.create_session_in(&root, SCREEN_GAME, &title, "screen", chrono::Local::now()).and_then(|session| {
        let rec = Recorder::start_for_mode("screen", CaptureOptions {
            target: Target::Monitor(mon.handle),
            fps: settings.video.fps,
            size: Some(size),
            stretch,
            cursor: sr.capture_cursor,
            border: sr.show_border,
            exclude_self: false,
            encoder,
            encoder_preset: settings.video.encoder_preset.clone(),
            bitrate_kbps: settings.video.bitrate_kbps,
            audio: audio_config(&settings, None),
            webcam: None,
            file: Some(session.dir.join(format!("{title}.mp4"))),
            ring: None,
        })?;
        Ok(ScreenSession { session, rec, events: vec![] })
    });
    match result {
        Ok(s) => {
            *screen = Some(s);
            set_status(core, |st| {
                st.screen_recording = true;
                st.screen_elapsed = 0.0;
            });
            if settings.notifications.manual_capture {
                let key = &sr.hotkey_toggle;
                core.notify(&tr!("Screen recording started",
                    zh: "屏幕录制已开始", tw: "螢幕錄製已開始",
                    es: "Grabación de pantalla iniciada", fr: "Enregistrement d'écran lancé",
                    ja: "画面録画を開始しました", ko: "화면 녹화 시작됨", ru: "Запись экрана начата"), &tr!("Press {key} to stop.",
                    zh: "按 {key} 停止。", tw: "按 {key} 停止。",
                    es: "Pulsa {key} para detenerla.", fr: "Appuyez sur {key} pour l'arrêter.",
                    ja: "{key} を押すと停止します。", ko: "{key}를 누르면 중지됩니다.", ru: "Нажмите {key}, чтобы остановить."));
            }
        }
        Err(e) => {
            log::error!("screen recorder failed to start: {e:#}");
            core.notify(&tr!("Screen recorder",
                zh: "屏幕录制", tw: "螢幕錄製",
                es: "Grabadora de pantalla", fr: "Enregistreur d'écran",
                ja: "画面録画", ko: "화면 녹화", ru: "Запись экрана"), &tr!("Could not start: {e:#}",
                zh: "无法开始：{e:#}", tw: "無法開始：{e:#}",
                es: "No se pudo iniciar: {e:#}", fr: "Impossible de démarrer : {e:#}",
                ja: "開始できませんでした: {e:#}", ko: "시작할 수 없습니다: {e:#}", ru: "Не удалось запустить: {e:#}"));
        }
    }
}

fn finish_screen(core: &Arc<Core>, s: ScreenSession) {
    let ScreenSession { mut session, rec, events } = s;
    set_status(core, |st| st.screen_recording = false);
    match rec.stop() {
        Ok(f) => {
            session.ended_at = Some(chrono::Local::now());
            let _ = core.library.save_session(&session);
            if let Some(file) = f.file {
                let _ = core.library.add_file(&session, "screen", &session.title, &file, events, vec![], None);
                if core.settings.read().notifications.manual_capture {
                    core.notify(&tr!("Screen recording saved",
                        zh: "屏幕录制已保存", tw: "螢幕錄製已儲存",
                        es: "Grabación de pantalla guardada", fr: "Enregistrement d'écran enregistré",
                        ja: "画面録画を保存しました", ko: "화면 녹화 저장됨", ru: "Запись экрана сохранена"), &crate::i18n::title(&session.title));
                }
            }
        }
        Err(e) => log::error!("screen recording failed: {e:#}"),
    }
    core.library_changed();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tft_takes_priority_over_the_league_launcher_only() {
        let gs = GameSettings { capture_mode: "session".into(), ..Default::default() };
        let launcher = Some(10);
        let league_pid = Some(20);
        let tft_pid = Some(30);

        let league = select_target(&gs, league_pid, launcher, true, tft_pid).unwrap();
        assert_eq!(league.game, Game::League);
        assert_eq!(league.pid, 10);
        assert_eq!(league.gameplay_pid, league_pid);

        let tft = select_target(&gs, None, launcher, true, tft_pid).unwrap();
        assert_eq!(tft.game, Game::Tft);
        assert_eq!(tft.pid, 30);
        assert_eq!(tft.gameplay_pid, tft_pid);

        assert!(select_target(&gs, None, launcher, true, None).is_none());
        assert_eq!(select_target(&gs, None, launcher, false, None).unwrap().game, Game::League);

        let league_disabled = GameSettings { enabled: false, ..gs };
        assert_eq!(select_target(&league_disabled, league_pid, launcher, true, tft_pid).unwrap().game, Game::Tft);
    }
}

#[cfg(test)]
mod first_pass_tests {
    #[test]
    fn one_deletion_pass_per_game_process() {
        let mut done = None;
        assert!(super::first_pass(&mut done, 1));
        assert!(!super::first_pass(&mut done, 1), "not again on a retry");
        assert!(super::first_pass(&mut done, 2));
    }
}
