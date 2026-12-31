//! Tauri commands: the UI's whole API.

use crate::space;
use crate::core::Core;
use crate::editor::{self, Project, ProjectClip};
use crate::ffmpeg::{self, Segment};
use crate::game::Cmd;
use crate::library::{RecEvent, Recording, Snapshot};
use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{Emitter, State};

type Core_<'a> = State<'a, Arc<Core>>;
type Res<T> = Result<T, String>;

fn e<E: std::fmt::Display>(err: E) -> String {
    format!("{err:#}")
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(e)?.map_err(e)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    settings: Settings,
    media_url: String,
    version: String,
    status: crate::core::Status,
    /// The system display language as a UI language code, for `general.language` = "system".
    system_language: &'static str,
    /// "windows" or "macos".
    platform: &'static str,
    update: crate::update::UpdateState,
    /// The version this install was just updated from (first start after an update only).
    updated_from: Option<String>,
}

#[tauri::command]
pub fn bootstrap(core: Core_) -> Bootstrap {
    Bootstrap {
        settings: core.settings(),
        media_url: core.media_url.read().clone(),
        version: env!("CARGO_PKG_VERSION").into(),
        status: core.status.read().clone(),
        system_language: crate::i18n::resolve("system"),
        platform: crate::platform::NAME,
        update: crate::update::state(),
        updated_from: crate::update::updated_from(),
    }
}

#[tauri::command]
pub fn save_settings(core: Core_, mut settings: Settings) -> Res<()> {
    // Only the folder commands change these.
    let now = core.settings().storage;
    (settings.storage.extra_folders, settings.storage.record_first) = (now.extra_folders, now.record_first);
    #[cfg(not(debug_assertions))]
    if core.settings().general.start_with_windows != settings.general.start_with_windows {
        use tauri_plugin_autostart::ManagerExt;
        let al = core.app.autolaunch();
        let result = if settings.general.start_with_windows { al.enable() } else { al.disable() };
        result.map_err(|err| tr!("Could not change the Windows startup entry: {err}",
            zh: "无法更改 Windows 开机启动项：{err}", tw: "無法變更 Windows 開機啟動項目：{err}",
            es: "No se pudo cambiar el inicio automático de Windows: {err}", fr: "Impossible de modifier le démarrage automatique de Windows : {err}",
            ja: "Windows のスタートアップ設定を変更できませんでした: {err}", ko: "Windows 시작 프로그램 항목을 바꿀 수 없습니다: {err}", ru: "Не удалось изменить автозапуск Windows: {err}"))?;
    }
    let storage_changed = serde_json::to_value(&core.settings().storage).ok() != serde_json::to_value(&settings.storage).ok();
    let language_changed = core.settings().general.language != settings.general.language;
    settings.save().map_err(e)?;
    // Every window gets the saved settings, so none keeps an older copy it could save back.
    let _ = core.app.emit("settings", &settings);
    if language_changed {
        crate::i18n::set(&settings.general.language);
        if let (Some(tray), Ok(menu)) = (core.app.tray_by_id("tray"), crate::tray_menu(&core.app)) {
            let _ = tray.set_menu(Some(menu));
        }
    }
    *core.settings.write() = settings;
    if storage_changed {
        let c = core.inner().clone();
        std::thread::spawn(move || c.housekeeping());
    }
    core.reregister_hotkeys();
    core.refresh_capture_affinity();
    core.send(Cmd::SettingsChanged);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Devices {
    audio: crate::capture::audio::AudioDevices,
    webcams: Vec<String>,
    monitors: Vec<crate::platform::Monitor>,
    encoders: Vec<ffmpeg::EncoderInfo>,
}

#[tauri::command]
pub async fn list_devices() -> Res<Devices> {
    blocking(|| {
        Ok(Devices {
            audio: crate::capture::audio::list_devices(),
            webcams: crate::capture::list_webcams(),
            monitors: crate::platform::monitors(),
            encoders: ffmpeg::encoders().to_vec(),
        })
    })
    .await
}

#[tauri::command]
pub fn get_library(core: Core_) -> Snapshot {
    core.library.view()
}

#[tauri::command]
pub fn get_status(core: Core_) -> crate::core::Status {
    core.status.read().clone()
}

#[tauri::command]
pub fn set_favorite(core: Core_, id: String, favorite: bool) -> Res<Recording> {
    let r = core.library.update(&id, |r| r.favorite = favorite).map_err(e)?;
    core.library_changed();
    Ok(r)
}

#[tauri::command]
pub fn rename_recording(core: Core_, id: String, title: String) -> Res<Recording> {
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err(tr!("Name cannot be empty",
            zh: "名称不能为空", tw: "名稱不能為空",
            es: "El nombre no puede estar vacío", fr: "Le nom ne peut pas être vide",
            ja: "名前を空にはできません", ko: "이름은 비워 둘 수 없습니다", ru: "Название не может быть пустым"));
    }
    let r = core.library.update(&id, |r| r.title = title).map_err(e)?;
    core.library_changed();
    Ok(r)
}

#[tauri::command]
pub fn rename_session(core: Core_, id: String, title: String) -> Res<()> {
    let mut s = core.library.session(&id).ok_or("session not found")?;
    s.title = title.trim().to_string();
    core.library.save_session(&s).map_err(e)?;
    core.library_changed();
    Ok(())
}

/// Move recordings to Recently deleted, none of them if any is used by an editor project.
fn soft_delete(core: &Core, ids: &[String]) -> Res<()> {
    let protected = editor::protected_ids(&core.library.root());
    for id in ids {
        core.library.ensure_not_protected(id, &protected).map_err(e)?;
    }
    let result = core.library.soft_delete_batch(ids);
    core.library_changed();
    result.map_err(e)
}

fn purge(core: &Core, ids: Vec<String>) -> Res<()> {
    let result = ids.iter().try_for_each(|id| core.library.purge(id));
    core.library_changed();
    result.map_err(e)
}

#[tauri::command]
pub fn delete_recordings(core: Core_, ids: Vec<String>) -> Res<()> {
    soft_delete(&core, &ids)
}

/// Move whole sessions (every recording in them) to Recently deleted.
#[tauri::command]
pub fn delete_sessions(core: Core_, ids: Vec<String>) -> Res<usize> {
    let recs: Vec<String> = ids.iter().flat_map(|id| core.library.recordings_of(id)).map(|r| r.id).collect();
    soft_delete(&core, &recs)?;
    Ok(recs.len())
}

#[tauri::command]
pub fn restore_recordings(core: Core_, ids: Vec<String>) -> Res<()> {
    let result = ids.iter().try_for_each(|id| core.library.restore(id));
    core.library_changed();
    result.map_err(e)
}

#[tauri::command]
pub fn purge_recordings(core: Core_, ids: Vec<String>) -> Res<()> {
    purge(&core, ids)
}

#[tauri::command]
pub fn empty_recently_deleted(core: Core_) -> Res<()> {
    let ids = core.library.snapshot().recordings.into_iter().filter(|r| r.deleted_at.is_some()).map(|r| r.id).collect();
    purge(&core, ids)
}

/// macOS privacy permissions the recorder depends on; `None` where there are none to grant.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    screen: bool,
    input: bool,
}

#[tauri::command]
pub fn permissions() -> Option<Permissions> {
    #[cfg(target_os = "macos")]
    return Some(Permissions { screen: crate::platform::screen_capture_allowed(), input: crate::platform::input_monitoring_allowed() });
    #[cfg(not(target_os = "macos"))]
    None
}

/// Ask for a permission (macOS shows its prompt the first time) and open its System Settings page.
#[tauri::command]
pub fn open_privacy_settings(pane: String) -> Res<()> {
    #[cfg(target_os = "macos")]
    {
        match pane.as_str() {
            "screen" => {
                crate::platform::request_screen_capture();
            }
            "input" => {
                crate::platform::request_input_monitoring();
            }
            _ => {}
        }
        crate::platform::open_privacy_settings(&pane).map_err(e)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pane;
        Ok(())
    }
}

#[tauri::command]
pub fn reveal_recording(core: Core_, id: String) -> Res<()> {
    let r = core.library.recording(&id).ok_or_else(crate::i18n::recording_not_found)?;
    crate::platform::reveal_in_file_manager(&r.path()).map_err(e)
}

#[tauri::command]
pub fn open_media_folder(core: Core_, path: Option<String>) -> Res<()> {
    let folders = core.library.folders();
    let root = path.map_or_else(|| folders[0].clone(), PathBuf::from);
    if !folders.contains(&root) {
        return Err(crate::i18n::recording_not_found());
    }
    if folders.len() == 1 {
        std::fs::create_dir_all(&root).map_err(e)?;
    }
    crate::platform::open_folder(&root).map_err(e)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskInfo {
    /// Null, here and below, when the drive cannot be measured.
    free: Option<u64>,
    total: Option<u64>,
    library: u64,
    /// ok | low | critical | unknown
    level: &'static str,
    /// Matches there is still room for; none when the free space is unknown.
    matches_left: Option<u64>,
    /// Expected size of one match now, and with "Record smaller files".
    estimate: u64,
    smaller: Smaller,
    drive: String,
    /// Free space over all connected folders, each drive once.
    free_all: Option<u64>,
    /// Recordings on the drive the next match goes to.
    library_here: u64,
    /// The recording folders in order of use.
    folders: Vec<FolderInfo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    path: String,
    drive: String,
    connected: bool,
    free: Option<u64>,
    matches_left: Option<u64>,
    recordings: usize,
    bytes: u64,
    main: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Smaller {
    bitrate_kbps: u32,
    estimate: u64,
}

#[tauri::command]
pub fn disk_info(core: Core_) -> DiskInfo {
    let settings = core.settings();
    let overall = core.overall(&settings);
    let space = crate::platform::disk_space(&overall.next);
    let all = core.library.snapshot();
    let want = space::Want::next(&settings, &all.sessions, None);
    let (bitrate_kbps, estimate) = space::smaller_estimate(&all.sessions, &all.recordings, &want, overall.now.estimate);
    let smaller = Smaller { bitrate_kbps, estimate };
    let main = core.library.root();
    let folders: Vec<FolderInfo> = crate::folders::in_order(&settings.storage)
        .into_iter()
        .map(|folder| {
            let connected = folder.is_dir();
            let free = connected.then(|| space::free(&folder)).flatten();
            let own: Vec<&Recording> = all.recordings.iter().filter(|r| r.deleted_at.is_none() && r.dir.starts_with(&folder)).collect();
            FolderInfo {
                path: folder.to_string_lossy().into_owned(),
                drive: crate::platform::drive_name(&folder),
                connected,
                free,
                matches_left: space::matches_left(free, overall.now.estimate, &want),
                recordings: own.len(),
                bytes: own.iter().map(|r| r.size).sum(),
                main: folder == main,
            }
        })
        .collect();
    // What cannot be measured is left out of the sum.
    let measured: Vec<(PathBuf, u64)> = folders.iter().filter_map(|f| f.free.map(|free| (PathBuf::from(&f.path), free))).collect();
    let here = crate::platform::drive_key(&overall.next);
    let library_here = all.recordings.iter().filter(|r| r.deleted_at.is_none() && crate::platform::drive_key(&core.library.folder_of(&r.dir)) == here).map(|r| r.size).sum();
    DiskInfo {
        free: space.map(|(free, _)| free),
        total: space.map(|(_, total)| total),
        library: core.library.total_size(),
        level: match (overall.left, overall.level) {
            (None, _) => "unknown",
            (_, space::Level::Ok) => "ok",
            (_, space::Level::Low) => "low",
            (_, space::Level::Critical) => "critical",
        },
        matches_left: overall.left,
        estimate: overall.now.estimate,
        smaller,
        drive: crate::platform::drive_name(&overall.next),
        free_all: (!measured.is_empty()).then(|| crate::folders::once_per_drive(&measured).into_iter().sum()),
        library_here,
        folders,
    }
}

/// The part of a recording's size that `secs` of it take.
fn share(r: &Recording, secs: f64) -> u64 {
    if r.duration > 0.0 {
        (r.size as f64 * (secs / r.duration).clamp(0.0, 1.0)) as u64
    } else {
        r.size
    }
}

/// Quick clip, made to be shared: H.264 + AAC. Stream-copied (ready in a second) when the
/// recording already is; AV1/HEVC recordings are re-encoded on the GPU.
#[tauri::command]
pub async fn quick_trim(core: Core_<'_>, id: String, start: f64, end: f64, title: String) -> Res<Recording> {
    let core = core.inner().clone();
    blocking(move || {
        let src = core.library.recording(&id).ok_or_else(|| anyhow::anyhow!("recording not found"))?;
        let session = core.library.session(&src.session_id).ok_or_else(|| anyhow::anyhow!("session not found"))?;
        let title = if title.trim().is_empty() { format!("{} clip", src.title) } else { title.trim().to_string() };
        let out = crate::paths::unique_file(&session.dir, &title, "mp4");
        let bitrate = core.settings().video.bitrate_kbps.max(8000);
        space::need(&session.dir, share(&src, end - start))?;
        if let Err(err) = ffmpeg::cut_shareable(&src.path(), start, end, &out, &render_codec(&core, "h264"), bitrate) {
            let _ = std::fs::remove_file(&out);
            return Err(err);
        }
        // Keyframe snapping can start the cut slightly early; probe to place events exactly.
        let dur = ffmpeg::probe(&out).map(|p| p.duration).unwrap_or(end - start);
        let real_start = (end - dur).max(0.0).min(start);
        let events: Vec<RecEvent> = src
            .events
            .iter()
            .filter(|ev| ev.t >= real_start && ev.t <= end)
            .map(|ev| RecEvent { t: ev.t - real_start, ..ev.clone() })
            .collect();
        let apm = src.apm.iter().skip(real_start as usize).take((end - real_start).ceil() as usize).copied().collect();
        let r = core.library.add_file(&session, "clip", &title, &out, events, apm, Some(src.id.clone()))?;
        core.library_changed();
        Ok(r)
    })
    .await
}

fn render_codec(core: &Core, codec: &str) -> String {
    let pick = match codec {
        "av1" => "av1_nvenc",
        "hevc" => "hevc_nvenc",
        _ => "h264_nvenc",
    };
    let fam = ffmpeg::family(&core.settings.read().video.encoder);
    let want = match fam {
        "amf" => pick.replace("nvenc", "amf"),
        "qsv" => pick.replace("nvenc", "qsv"),
        "videotoolbox" => pick.replace("nvenc", "videotoolbox"),
        _ => pick.to_string(),
    };
    ffmpeg::best_encoder(&want)
}

/// Instant supercut of one recording: the picked kinds of moment (kill tiers included, see
/// `supercut::key`), saved next to it.
#[tauri::command]
pub fn supercut(core: Core_, id: String, kinds: Vec<String>, before: f64, after: f64) -> Res<String> {
    let core = core.inner().clone();
    let src = core.library.recording(&id).ok_or_else(crate::i18n::recording_not_found)?;
    let wins = crate::supercut::windows(&src, &kinds, before, after);
    if wins.is_empty() {
        return Err(tr!("No events of the selected types in this recording.",
            zh: "这段录像里没有所选类型的事件。", tw: "這段錄影裡沒有所選類型的事件。",
            es: "Esta grabación no tiene eventos de los tipos elegidos.", fr: "Aucun événement des types choisis dans cet enregistrement.",
            ja: "この録画には選んだ種類のイベントがありません。", ko: "이 녹화에는 선택한 종류의 이벤트가 없습니다.", ru: "В этой записи нет событий выбранных типов."));
    }
    let session = core.library.session(&src.session_id).ok_or_else(crate::i18n::recording_not_found)?;
    let title = format!("{} supercut", src.title);
    let source = Some(src.id.clone());
    Ok(render_supercut(core, vec![(src, wins)], Some(session), title, source))
}

/// Supercut across every match from `from` to `to` (inclusive, "YYYY-MM-DD"): the picked kinds
/// of moment from each match in turn, oldest first, in one video under Video editor. `mode` keeps
/// one game mode ("aram", "rift") or "all".
#[tauri::command]
pub fn supercut_range(core: Core_, from: String, to: String, mode: String, kinds: Vec<String>, before: f64, after: f64) -> Res<String> {
    let core = core.inner().clone();
    let day = |d: &str| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(e);
    let (from, to) = (day(&from)?, day(&to)?);
    let parts: Vec<(Recording, Vec<crate::supercut::Window>)> = crate::supercut::sources(&core.library, from, to, &mode)
        .map_err(e)?
        .into_iter()
        .map(|r| {
            let w = crate::supercut::windows(&r, &kinds, before, after);
            (r, w)
        })
        .filter(|(_, w)| !w.is_empty())
        .collect();
    if parts.is_empty() {
        return Err(tr!("No moments of the selected kinds in these dates.",
            zh: "这段日期里没有所选类型的时刻。", tw: "這段日期裡沒有所選類型的時刻。",
            es: "No hay momentos de los tipos elegidos en estas fechas.", fr: "Aucun moment des types choisis à ces dates.",
            ja: "この期間には選んだ種類の瞬間がありません。", ko: "이 기간에는 선택한 종류의 순간이 없습니다.", ru: "За эти даты нет моментов выбранных типов."));
    }
    let (a, b) = (from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string());
    let title = if from == to { tr!("Montage {a}",
        zh: "集锦 {a}", tw: "集錦 {a}",
        es: "Resumen {a}", fr: "Compilation {a}",
        ja: "スーパーカット {a}", ko: "슈퍼컷 {a}", ru: "Нарезка {a}") } else { tr!("Montage {a} to {b}",
        zh: "集锦 {a} 至 {b}", tw: "集錦 {a} 至 {b}",
        es: "Resumen del {a} al {b}", fr: "Compilation du {a} au {b}",
        ja: "スーパーカット {a}〜{b}", ko: "슈퍼컷 {a}~{b}", ru: "Нарезка {a} – {b}") };
    let title = match mode.as_str() {
        "aram" => format!("{title} - {}", tr!("ARAM", zh: "极地大乱斗", tw: "隨機單中", es: "ARAM", fr: "ARAM", ja: "ARAM", ko: "칼바람 나락", ru: "ARAM")),
        "rift" => format!("{title} - {}", tr!("Summoner's Rift", zh: "召唤师峡谷", tw: "召喚峽谷", es: "Grieta del Invocador", fr: "Faille de l'invocateur", ja: "サモナーズリフト", ko: "소환사의 협곡", ru: "Ущелье призывателей")),
        _ => title,
    };
    Ok(render_supercut(core, parts, None, title, None))
}

/// Render supercut windows (from one or many recordings, in order) into `session` as a job. A
/// montage over several matches has none yet: it goes to a folder with room for it.
fn render_supercut(core: Arc<Core>, parts: Vec<(Recording, Vec<crate::supercut::Window>)>, session: Option<crate::library::Session>, title: String, source: Option<String>) -> String {
    let job_title = crate::i18n::title(&title);
    let app = core.app.clone();
    core.clone().jobs.spawn(&app, "supercut", &job_title, move |ctx| {
        // The parts and the joined file are both on disk for a while.
        let shares: u64 = parts.iter().flat_map(|(r, ws)| ws.iter().map(move |w| share(r, w.end - w.start))).sum();
        let session = match session {
            Some(s) => {
                space::need(&s.dir, 2 * shares)?;
                s
            }
            None => {
                let folder = core.folder_for(2 * shares)?;
                core.library.editor_session("Supercuts", &folder)?
            }
        };
        let out = crate::paths::unique_file(&session.dir, &title, "mp4");
        // The frame of the first source; others are fitted into it.
        let first = &parts[0].0;
        let segments: Vec<Segment> = parts
            .iter()
            .flat_map(|(r, ws)| ws.iter().map(move |w| Segment { file: r.path(), start: w.start, end: w.end, volume: 100.0, crop: "fit".into() }))
            .collect();
        let settings = core.settings();
        let spec = ffmpeg::RenderSpec {
            segments,
            width: first.width.max(2),
            height: first.height.max(2),
            fps: (first.fps.round() as u32).clamp(10, 120),
            encoder: ffmpeg::best_encoder(&settings.video.encoder),
            bitrate_kbps: settings.video.bitrate_kbps,
            master_volume: 100.0,
            watermark: settings.general.watermark,
            output: out.clone(),
        };
        ffmpeg::render_parts(&spec, &ctx.cancel, |p| ctx.progress(p))?;
        let mut events = Vec::new();
        let mut offset = 0.0;
        for w in parts.iter().flat_map(|(_, ws)| ws) {
            events.extend(w.events.iter().map(|ev| RecEvent { t: offset + (ev.t - w.start), ..ev.clone() }));
            offset += w.end - w.start;
        }
        let r = core.library.add_file(&session, "supercut", &title, &out, events, vec![], source)?;
        core.library_changed();
        Ok(Some(r.id))
    })
}

#[tauri::command]
pub fn cancel_job(core: Core_, id: String) {
    core.jobs.cancel(&id);
}

#[tauri::command]
pub async fn get_sprite(core: Core_<'_>, id: String) -> Res<Option<String>> {
    let core = core.inner().clone();
    blocking(move || {
        let Some(r) = core.library.recording(&id) else { return Ok(None) };
        if r.duration <= 0.0 || r.kind == "screenshot" {
            return Ok(None);
        }
        let rel = format!(".cache/sprites/{}.jpg", r.id);
        let folder = core.library.folder_of(&r.dir);
        let path = folder.join(&rel);
        if !path.exists() {
            std::fs::create_dir_all(path.parent().unwrap())?;
            let count = (r.duration / 4.0).clamp(8.0, 120.0) as u32;
            ffmpeg::sprite(&r.path(), r.duration, count, &path)?;
        }
        // The same mark as in `Library::view`, for the media server.
        let extra = core.library.folders().iter().skip(1).position(|f| *f == folder);
        Ok(Some(extra.map_or_else(|| rel.clone(), |i| format!("@{}/{rel}", i + 1))))
    })
    .await
}

#[tauri::command]
pub fn toggle_screen_recorder(core: Core_) {
    core.send(Cmd::ToggleScreenRecorder);
}

/// Champion names in a UI language, by Data Dragon key (empty when offline and uncached).
#[tauri::command]
pub async fn champion_names(locale: String) -> Res<std::collections::HashMap<String, String>> {
    blocking(move || Ok(crate::lol::art::names(&locale).unwrap_or_default())).await
}

#[tauri::command]
pub async fn ensure_art(key: String) -> Res<bool> {
    blocking(move || Ok(crate::lol::art::ensure(&key))).await
}

// ---------- editor ----------

#[tauri::command]
pub fn list_projects(core: Core_) -> Vec<Project> {
    editor::list(&core.library.root())
}

#[tauri::command]
pub fn get_project(core: Core_, id: String) -> Res<Project> {
    editor::get(&core.library.root(), &id).map_err(e)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewClip {
    recording_id: String,
    start: f64,
    end: f64,
}

#[tauri::command]
pub fn create_project(core: Core_, clips: Vec<NewClip>) -> Res<Project> {
    let mut media: Vec<String> = Vec::new();
    let clips: Vec<ProjectClip> = clips
        .into_iter()
        .map(|c| {
            if !media.contains(&c.recording_id) {
                media.push(c.recording_id.clone());
            }
            ProjectClip { id: uuid::Uuid::new_v4().simple().to_string(), recording_id: c.recording_id, start: c.start, end: c.end, crop: "fit".into(), volume: 100.0 }
        })
        .collect();
    editor::create(&core.library.root(), media, clips).map_err(e)
}

#[tauri::command]
pub fn save_project(core: Core_, project: Project) -> Res<Project> {
    let mut p = project;
    editor::save(&core.library.root(), &mut p).map_err(e)?;
    Ok(p)
}

#[tauri::command]
pub fn delete_project(core: Core_, id: String) -> Res<()> {
    editor::delete(&core.library.root(), &id).map_err(e)
}

#[tauri::command]
pub fn export_project(core: Core_, id: String, codec: String) -> Res<String> {
    let core = core.inner().clone();
    let root = core.library.root();
    let project = editor::get(&root, &id).map_err(e)?;
    if project.clips.is_empty() {
        return Err(tr!("Add at least one clip to the timeline first.",
            zh: "请先在时间轴上添加至少一个片段。", tw: "請先在時間軸上新增至少一個片段。",
            es: "Primero añade al menos un clip a la línea de tiempo.", fr: "Ajoutez d'abord au moins un clip à la chronologie.",
            ja: "先にタイムラインにクリップを1つ以上追加してください。", ko: "먼저 타임라인에 클립을 하나 이상 추가하세요.", ru: "Сначала добавьте на шкалу времени хотя бы один клип."));
    }
    let mut segments = Vec::new();
    let mut expected = 0;
    let mut first_size = None;
    for c in &project.clips {
        let r = core.library.recording(&c.recording_id).ok_or_else(|| tr!("A clip's source video cannot be found.",
            zh: "找不到片段的源视频。", tw: "找不到片段的來源影片。",
            es: "No se encuentra el vídeo de origen de un clip.", fr: "La vidéo source d'un clip est introuvable.",
            ja: "クリップの元のビデオが見つかりません。", ko: "클립의 원본 동영상을 찾을 수 없습니다.", ru: "Не удаётся найти исходное видео одного из клипов."))?;
        first_size.get_or_insert((r.width, r.height));
        expected += share(&r, c.end - c.start);
        segments.push(Segment { file: r.path(), start: c.start, end: c.end, volume: c.volume, crop: c.crop.clone() });
    }
    let (w, h) = editor::frame_size(&project.aspect, first_size);
    let encoder = render_codec(&core, &codec);
    let app = core.app.clone();
    let title = project.name.clone();
    let job = core.clone().jobs.spawn(&app, "export", &crate::i18n::title(&title), move |ctx| {
        let folder = core.folder_for(expected)?;
        let session = core.library.editor_session("Exports", &folder)?;
        let out = crate::paths::unique_file(&session.dir, &title, "mp4");
        let settings = core.settings();
        let spec = ffmpeg::RenderSpec {
            segments,
            width: w,
            height: h,
            fps: settings.video.fps.clamp(30, 60),
            encoder,
            bitrate_kbps: settings.video.bitrate_kbps.max(8000),
            master_volume: project.volume,
            watermark: project.watermark || settings.general.watermark,
            output: out.clone(),
        };
        ffmpeg::render(&spec, &ctx.cancel, |p| ctx.progress(p))?;
        let r = core.library.add_file(&session, "export", &title, &out, vec![], vec![], None)?;
        Ok(Some(r.id))
    });
    Ok(job)
}

// ---------- storage ----------

fn outside_media_folder() -> String {
    tr!("Pick a folder outside the current media folder.",
        zh: "请选择当前媒体文件夹之外的文件夹。", tw: "請選擇目前媒體資料夾以外的資料夾。",
        es: "Elige una carpeta fuera de la carpeta multimedia actual.", fr: "Choisissez un dossier en dehors du dossier multimédia actuel.",
        ja: "現在のメディアフォルダーの外にあるフォルダーを選んでください。", ko: "현재 미디어 폴더 밖의 폴더를 고르세요.", ru: "Выберите папку вне текущей папки с медиафайлами.")
}

fn media_files(root: &std::path::Path, dir: &std::path::Path, entries: &mut Vec<(PathBuf, Option<u64>)>) -> anyhow::Result<()> {
    for entry in std::fs::read_dir(root.join(dir))? {
        let entry = entry?;
        let path = dir.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() && entry.path().canonicalize()? == entry.path() {
            entries.push((path.clone(), None));
            media_files(root, &path, entries)?;
        } else if kind.is_file() {
            entries.push((path, Some(entry.metadata()?.len())));
        } else {
            anyhow::bail!("Cannot copy linked or special file: {}", entry.path().display());
        }
    }
    Ok(())
}

/// Stage the destination without replacing files or removing anything from the source.
fn copy_tree(
    from: &std::path::Path,
    to: &std::path::Path,
    moving: bool,
    // Off when the caller has checked the room for several copies at once.
    check_room: bool,
    mut progress: impl FnMut(u64, u64) -> anyhow::Result<()>,
    commit: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    use anyhow::Context;
    use std::fs;

    let from = from.canonicalize()?;
    let to = if to.try_exists()? {
        to.canonicalize()?
    } else {
        to.parent().context("Missing destination parent")?.canonicalize()?
            .join(to.file_name().context("Missing destination name")?)
    };
    if to.starts_with(&from) || (moving && from.starts_with(&to)) {
        anyhow::bail!(outside_media_folder());
    }
    let mut entries = vec![(PathBuf::new(), None)];
    media_files(&from, std::path::Path::new(""), &mut entries)?;
    let total = entries.iter().filter_map(|(_, size)| *size).sum::<u64>().max(1);
    // A move within a volume takes no new space.
    if check_room && !(moving && crate::platform::same_volume(&from, &to)) {
        space::need(&to, total)?;
    }
    let mut copy = crate::library::StagedFiles::default();
    let mut done = 0;
    for (path, size) in &entries {
        progress(done, total)?;
        let dest = to.join(path);
        if let Some(size) = size {
            copy.copy(&from.join(path), &dest, moving)?;
            done += size;
        } else {
            match copy.create_dir(&dest) {
                Ok(()) => {}
                Err(err) if moving && err.kind() == std::io::ErrorKind::AlreadyExists
                    && dest.is_dir() && dest.canonicalize()? == dest => {}
                Err(err) => return Err(err).with_context(|| format!("Creating {}", dest.display())),
            }
        }
    }
    progress(done, total)?;
    commit()?;
    copy.commit();
    if moving {
        for (path, size) in entries.into_iter().skip(1).rev() {
            let path = from.join(path);
            let result = if size.is_some() { fs::remove_file(&path) } else { fs::remove_dir(&path) };
            if let Err(err) = result {
                log::warn!("Could not remove {} after moving the media folder: {err}", path.display());
            }
        }
    }
    Ok(())
}

fn copy_progress(ctx: &crate::jobs::JobCtx, done: u64, total: u64) -> anyhow::Result<()> {
    if ctx.cancelled() {
        anyhow::bail!("cancelled");
    }
    ctx.progress(done as f64 / total as f64);
    Ok(())
}

#[cfg(test)]
mod storage_tests {
    use super::{backup_refused, backup_room, copy_tree};
    use std::fs;

    #[test]
    fn a_backup_stays_outside_the_recording_folders_and_is_measured_as_a_whole() {
        let root = std::env::temp_dir().join(format!("mgr-backup-{}", uuid::Uuid::new_v4().simple()));
        let folders = [root.join("main"), root.join("second"), root.join("unplugged")];
        fs::create_dir_all(folders[0].join("inner")).unwrap();
        fs::create_dir_all(&folders[1]).unwrap();
        fs::write(folders[0].join("inner/a.mp4"), [0; 10]).unwrap();
        fs::write(folders[1].join("b.mp4"), [0; 7]).unwrap();
        for dest in [folders[0].clone(), folders[0].join("inner"), folders[1].clone(), folders[2].join("x")] {
            assert_eq!(backup_refused(&folders, &dest).as_deref(), Some("Choose a folder outside your recording folders."), "{}", dest.display());
        }
        #[cfg(windows)]
        assert!(backup_refused(&folders, std::path::Path::new(&folders[0].to_string_lossy().to_uppercase())).is_some());
        // Holding the recording folders, or merely starting with the same letters, is fine.
        for dest in [root.clone(), root.join("main backups")] {
            assert_eq!(backup_refused(&folders, &dest), None, "{}", dest.display());
        }
        let mut asked = Vec::new();
        backup_room(&folders, &root, |_, bytes| {
            asked.push(bytes);
            Ok(())
        })
        .unwrap();
        assert_eq!(asked, [17], "once, for both connected folders");
        assert!(backup_room(&folders, &root, |_, _| anyhow::bail!("full")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn preserves_both_folders_when_storage_copy_fails() {
        let root = std::env::temp_dir().join(format!("mgr-copy-{}", uuid::Uuid::new_v4().simple()));
        let source = root.join("source");
        let target = root.join("target");
        fs::create_dir_all(source.join("session")).unwrap();
        fs::create_dir_all(target.join("session")).unwrap();
        fs::write(source.join("session/match.mp4"), b"source video").unwrap();
        fs::write(source.join("session/clip.mp4"), b"source clip").unwrap();
        fs::write(target.join("session/match.mp4"), b"other video").unwrap();

        let noop = |_, _| Ok(());
        let move_tree = || copy_tree(&source, &target, true, true, noop, || Ok(()));
        assert!(move_tree().is_err());
        assert_eq!(fs::read(target.join("session/match.mp4")).unwrap(), b"other video");
        assert!(!target.join("session/clip.mp4").exists());
        fs::remove_file(target.join("session/match.mp4")).unwrap();

        let cancelled = |done, _| if done == 0 { Ok(()) } else { anyhow::bail!("cancelled") };
        assert!(copy_tree(&source, &target, true, true, cancelled, || Ok(())).is_err());
        assert!(copy_tree(&source, &target, true, true, noop, || anyhow::bail!("settings not saved")).is_err());
        assert_eq!(fs::read_dir(target.join("session")).unwrap().count(), 0);
        assert_eq!(fs::read_dir(source.join("session")).unwrap().count(), 2);

        let nested = source.join("backup");
        assert!(copy_tree(&source, &nested, false, true, noop, || Ok(())).is_err());
        assert!(!nested.exists());
        let backup = root.join("backup");
        copy_tree(&source, &backup, false, true, noop, || Ok(())).unwrap();
        assert_eq!(fs::read(backup.join("session/clip.mp4")).unwrap(), b"source clip");
        assert_eq!(fs::read_dir(source.join("session")).unwrap().count(), 2);

        move_tree().unwrap();
        assert_eq!(fs::read(target.join("session/match.mp4")).unwrap(), b"source video");
        assert_eq!(fs::read(target.join("session/clip.mp4")).unwrap(), b"source clip");
        assert_eq!(fs::read_dir(&source).unwrap().count(), 0);
        fs::remove_dir_all(root).unwrap();
    }
}

fn wait_for_recording() -> String {
    tr!("Wait until the current recording finishes.",
        zh: "请等当前录制结束。", tw: "請等目前的錄製結束。",
        es: "Espera a que termine la grabación actual.", fr: "Attendez la fin de l'enregistrement en cours.",
        ja: "現在の録画が終わるまでお待ちください。", ko: "현재 녹화가 끝날 때까지 기다리세요.", ru: "Дождитесь окончания текущей записи.")
}

/// Point the library at a new folder. With `move_media` the existing media moves there in a job
/// whose id is returned; otherwise the library switches at once and the old folder is left as it is.
#[tauri::command]
pub fn change_media_folder(core: Core_, path: String, move_media: bool) -> Res<Option<String>> {
    let status = core.status.read().clone();
    if matches!(status.state.as_str(), "recording" | "saving") || status.screen_recording {
        return Err(wait_for_recording());
    }
    let core = core.inner().clone();
    if core.jobs.list().iter().any(|job| job.kind == "move") {
        return Err(tr!("A media folder move is already running.",
            zh: "正在移动媒体文件夹，请稍候。", tw: "正在移動媒體資料夾，請稍候。",
            es: "Ya se está moviendo la carpeta multimedia.", fr: "Le déplacement du dossier multimédia est déjà en cours.",
            ja: "メディアフォルダーを移動中です。", ko: "이미 미디어 폴더를 옮기고 있습니다.", ru: "Перенос папки с медиафайлами уже выполняется."));
    }
    let new_root = PathBuf::from(&path);
    let old_root = core.library.root();
    let same = |a: &std::path::Path, b: &std::path::Path| a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b);
    if !same(&old_root, &new_root) && core.library.folders().iter().skip(1).any(|f| crate::folders::overlaps(f, &new_root)) {
        return Err(folder_in_use());
    }
    if !move_media || !old_root.exists() || same(&old_root, &new_root) {
        set_media_folder(&core, &new_root).map_err(e)?;
        return Ok(None);
    }
    // Copying a folder into itself would never end.
    let inside = new_root.starts_with(&old_root)
        || matches!((new_root.parent().and_then(|p| p.canonicalize().ok()), old_root.canonicalize()), (Some(n), Ok(o)) if n.starts_with(&o));
    if inside {
        return Err(outside_media_folder());
    }
    let app = core.app.clone();
    Ok(Some(core.clone().jobs.spawn(&app.clone(), "move", &tr!("Moving media folder",
        zh: "正在移动媒体文件夹", tw: "正在移動媒體資料夾",
        es: "Moviendo la carpeta multimedia", fr: "Déplacement du dossier multimédia",
        ja: "メディアフォルダーを移動中", ko: "미디어 폴더 옮기는 중", ru: "Перенос папки с медиафайлами"), move |ctx| {
        let generation = core.library.generation();
        copy_tree(&old_root, &new_root, true, true, |done, total| copy_progress(ctx, done, total), || {
            let status = core.status.read().clone();
            if matches!(status.state.as_str(), "recording" | "saving") || status.screen_recording
                || core.library.generation() != generation || core.library.root() != old_root
            {
                anyhow::bail!(tr!("The library changed during the move. Try again when the app is idle.",
                    zh: "移动过程中媒体库有变动。请等应用空闲后重试。", tw: "移動過程中媒體庫有變動。請等應用程式閒置後再試。",
                    es: "La biblioteca cambió durante el traslado. Inténtalo de nuevo cuando la aplicación esté inactiva.", fr: "La bibliothèque a changé pendant le déplacement. Réessayez quand l’application sera inactive.",
                    ja: "移動中にライブラリが変更されました。処理が終わってからもう一度お試しください。", ko: "이동 중에 라이브러리가 변경되었습니다. 작업이 끝나면 다시 시도하세요.", ru: "Библиотека изменилась во время переноса. Повторите попытку после завершения других задач."));
            }
            set_media_folder(&core, &new_root)
        })?;
        Ok(None)
    })))
}

/// Save `root` as the media folder and switch the library to it, telling every window.
fn set_media_folder(core: &Arc<Core>, root: &std::path::Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(root)?;
    let mut s = core.settings();
    s.storage.media_folder = root.to_string_lossy().into_owned();
    s.save()?;
    // Every window gets the new path, so none keeps the old one or saves it back.
    let _ = core.app.emit("settings", &s);
    *core.settings.write() = s;
    core.library.set_root(root.to_path_buf());
    core.library_changed();
    let c = core.clone();
    std::thread::spawn(move || c.housekeeping());
    Ok(())
}

fn folder_in_use() -> String {
    tr!("This folder is already in use.",
        zh: "这个文件夹已在使用中。", tw: "這個資料夾已在使用中。",
        es: "Esta carpeta ya está en uso.", fr: "Ce dossier est déjà utilisé.",
        ja: "このフォルダーはすでに使われています。", ko: "이미 사용 중인 폴더입니다.", ru: "Эта папка уже используется.")
}

/// Why `path` cannot become another recording folder.
fn folder_refused(folders: &[PathBuf], path: &std::path::Path) -> Option<String> {
    if folders.iter().any(|f| crate::folders::overlaps(f, path)) {
        return Some(folder_in_use());
    }
    (!crate::folders::writable(path)).then(|| tr!("The app cannot save files in this folder.",
        zh: "应用无法在这个文件夹中保存文件。", tw: "應用程式無法在這個資料夾中儲存檔案。",
        es: "La aplicación no puede guardar archivos en esta carpeta.", fr: "L'application ne peut pas enregistrer de fichiers dans ce dossier.",
        ja: "このフォルダーにはファイルを保存できません。", ko: "이 폴더에는 파일을 저장할 수 없습니다.", ru: "Приложение не может сохранять файлы в этой папке."))
}

/// Save a change to the recording folders, tell every window and read the library again.
fn set_folders(core: &Core, change: impl FnOnce(&mut crate::settings::Storage)) -> Res<()> {
    let mut s = core.settings();
    change(&mut s.storage);
    s.save().map_err(e)?;
    let _ = core.app.emit("settings", &s);
    *core.settings.write() = s.clone();
    core.library.set_extra(crate::folders::all(&s.storage).split_off(1));
    core.library_changed();
    core.send(Cmd::SettingsChanged);
    Ok(())
}

/// Add a folder to record into. Returns how many recordings it already held.
#[tauri::command]
pub fn add_folder(core: Core_, path: String) -> Res<usize> {
    let folder = PathBuf::from(&path);
    if let Some(why) = folder_refused(&core.library.folders(), &folder) {
        return Err(why);
    }
    set_folders(&core, |s| s.extra_folders.push(path.clone()))?;
    core.library.recover_partials_in(std::slice::from_ref(&folder));
    core.library_changed();
    Ok(core.library.snapshot().recordings.iter().filter(|r| r.deleted_at.is_none() && r.dir.starts_with(&folder)).count())
}

/// Stop using a folder. Nothing on the disk changes.
#[tauri::command]
pub fn remove_folder(core: Core_, path: String) -> Res<()> {
    let status = core.status.read().clone();
    if matches!(status.state.as_str(), "recording" | "saving") || status.screen_recording {
        return Err(wait_for_recording());
    }
    set_folders(&core, |s| {
        s.extra_folders.retain(|f| *f != path);
        if s.record_first == path {
            s.record_first.clear();
        }
    })
}

#[tauri::command]
pub fn record_first(core: Core_, path: String) -> Res<()> {
    set_folders(&core, |s| s.record_first = if path == s.media_folder { String::new() } else { path })
}

/// Why a backup cannot go to `dest`: it would end up among the recordings themselves.
fn backup_refused(folders: &[PathBuf], dest: &std::path::Path) -> Option<String> {
    folders.iter().any(|f| crate::folders::inside(dest, f)).then(|| tr!("Choose a folder outside your recording folders.",
        zh: "请选择录像文件夹以外的文件夹。", tw: "請選擇錄影資料夾以外的資料夾。",
        es: "Elige una carpeta fuera de tus carpetas de grabación.", fr: "Choisissez un dossier en dehors de vos dossiers d'enregistrement.",
        ja: "録画フォルダーの外にあるフォルダーを選んでください。", ko: "녹화 폴더 밖의 폴더를 선택하세요.", ru: "Выберите папку вне папок с записями."))
}

/// Ask `need` once for the room all connected folders take together.
fn backup_room(folders: &[PathBuf], dest: &std::path::Path, need: impl FnOnce(&std::path::Path, u64) -> anyhow::Result<()>) -> anyhow::Result<()> {
    let mut entries = Vec::new();
    for folder in folders.iter().filter(|f| f.is_dir()) {
        media_files(&folder.canonicalize()?, std::path::Path::new(""), &mut entries)?;
    }
    need(dest, entries.iter().filter_map(|(_, size)| *size).sum())
}

#[tauri::command]
pub fn create_backup(core: Core_, dest: String) -> Res<String> {
    let core = core.inner().clone();
    if let Some(why) = backup_refused(&core.library.folders(), std::path::Path::new(&dest)) {
        return Err(why);
    }
    let app = core.app.clone();
    Ok(core.clone().jobs.spawn(&app.clone(), "backup", &tr!("Backing up media",
        zh: "正在备份媒体", tw: "正在備份媒體",
        es: "Haciendo copia de seguridad", fr: "Sauvegarde des fichiers",
        ja: "メディアをバックアップ中", ko: "미디어 백업 중", ru: "Резервное копирование"), move |ctx| {
        let root = core.library.root();
        let dest = PathBuf::from(dest);
        backup_room(&core.library.folders(), &dest, space::need)?;
        let name = format!("Matt Game Recorder backup {}", chrono::Local::now().format("%Y-%m-%d %H-%M"));
        let mut target = dest.join(&name);
        for n in 2.. {
            if !target.try_exists()? {
                break;
            }
            target = dest.join(format!("{name} ({n})"));
        }
        copy_tree(&root, &target, false, false, |done, total| copy_progress(ctx, done, total), || Ok(()))?;
        let mut missing = Vec::new();
        for folder in core.library.folders().into_iter().skip(1) {
            if !folder.is_dir() {
                let path = folder.display();
                missing.push(tr!("{path} was not connected and is not in the backup.",
                    zh: "{path} 未连接，不在备份中。", tw: "{path} 未連接，不在備份中。",
                    es: "{path} no estaba conectada y no está en la copia de seguridad.", fr: "{path} n'était pas connecté et n'est pas dans la sauvegarde.",
                    ja: "{path} は接続されていなかったため、バックアップに含まれていません。", ko: "{path}은(는) 연결되어 있지 않아 백업에 포함되지 않았습니다.", ru: "Папка {path} не была подключена и не попала в копию."));
                continue;
            }
            let name = folder.file_name().map_or_else(|| "Folder".into(), |n| n.to_string_lossy().into_owned());
            let mut to = target.join(&name);
            for n in 2.. {
                if !to.try_exists()? {
                    break;
                }
                to = target.join(format!("{name} ({n})"));
            }
            copy_tree(&folder, &to, false, false, |done, total| copy_progress(ctx, done, total), || Ok(()))?;
        }
        if !missing.is_empty() {
            ctx.update(1.0, &missing.join(" "));
        }
        Ok(None)
    }))
}

/// Look for a newer version now (Settings button).
#[tauri::command]
pub async fn check_update(core: Core_<'_>) -> Res<crate::update::UpdateState> {
    Ok(crate::update::check(&core).await)
}

/// Download and install the update found by the last check; the app restarts.
#[tauri::command]
pub async fn install_update(core: Core_<'_>) -> Res<()> {
    crate::update::install(&core).await.map_err(e)
}

#[tauri::command]
pub fn quit_app(core: Core_) {
    core.quit();
}

// ---------------------------------------------------------------------------------------------
// imports

#[tauri::command]
pub async fn scan_outplayed(core: Core_<'_>, folder: Option<String>) -> Res<crate::import::OutplayedScan> {
    let core = core.inner().clone();
    blocking(move || Ok(crate::import::scan_outplayed(&core, folder.as_deref()))).await
}

#[tauri::command]
pub fn import_outplayed(core: Core_, folder: String, include_deleted: Option<bool>, delete_sources: Option<bool>) -> Res<String> {
    let opts = crate::import::Options { include_deleted: include_deleted.unwrap_or(false), delete_sources: delete_sources.unwrap_or(false) };
    Ok(crate::import::start(core.inner(), "outplayed", PathBuf::from(folder), false, opts))
}

#[tauri::command]
pub fn import_library(core: Core_, folder: String) -> Res<String> {
    Ok(crate::import::start(core.inner(), "library", PathBuf::from(folder), false, Default::default()))
}

#[tauri::command]
pub fn list_jobs(core: Core_) -> Vec<crate::jobs::JobUpdate> {
    core.jobs.list()
}

/// Font families installed on this PC, for the Appearance page.
#[tauri::command]
pub async fn system_fonts() -> Vec<String> {
    static FONTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    tauri::async_runtime::spawn_blocking(|| FONTS.get_or_init(crate::platform::font_families).clone()).await.unwrap_or_default()
}

const THEME_FILE_MAX: u64 = 256 * 1024;

fn theme_file_path(path: &str) -> Res<PathBuf> {
    let p = PathBuf::from(path);
    if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")) {
        return Err(tr!("Theme files are .json files.",
            zh: "主题文件是 .json 文件。", tw: "主題檔案是 .json 檔案。",
            es: "Los archivos de tema son archivos .json.", fr: "Les fichiers de thème sont des fichiers .json.",
            ja: "テーマファイルは .json ファイルです。", ko: "테마 파일은 .json 파일입니다.", ru: "Файлы тем имеют формат .json."));
    }
    Ok(p)
}

/// Read a theme file the user picked (.json, small).
#[tauri::command]
pub fn read_theme_file(path: String) -> Res<String> {
    let p = theme_file_path(&path)?;
    if std::fs::metadata(&p).map_err(e)?.len() > THEME_FILE_MAX {
        return Err(tr!("That file is too large to be a theme.",
            zh: "这个文件太大，不是主题文件。", tw: "這個檔案太大，不是主題檔案。",
            es: "Ese archivo es demasiado grande para ser un tema.", fr: "Ce fichier est trop gros pour être un thème.",
            ja: "このファイルはテーマにしては大きすぎます。", ko: "이 파일은 테마라기엔 너무 큽니다.", ru: "Этот файл слишком большой для темы."));
    }
    std::fs::read_to_string(&p).map_err(e)
}

/// Save a theme to the file the user picked.
#[tauri::command]
pub fn write_theme_file(path: String, contents: String) -> Res<()> {
    let p = theme_file_path(&path)?;
    if contents.len() as u64 > THEME_FILE_MAX {
        return Err(tr!("Theme is too large.",
            zh: "主题太大。", tw: "主題太大。",
            es: "El tema es demasiado grande.", fr: "Le thème est trop gros.",
            ja: "テーマが大きすぎます。", ko: "테마가 너무 큽니다.", ru: "Тема слишком большая."));
    }
    std::fs::write(p, contents).map_err(e)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuAssist {
    on: bool,
    available: bool,
    /// Measured on this PC: how many times faster an import runs with CPU help.
    speedup: Option<f64>,
    measuring: bool,
}

fn cpu_assist_state(core: &Arc<Core>) -> CpuAssist {
    CpuAssist {
        on: crate::import::cpu_assist(),
        available: crate::import::cpu_assist_available(core),
        speedup: crate::import::cpu_speedup(core),
        measuring: crate::import::measuring_speed(),
    }
}

pub(crate) fn emit_cpu_assist(core: &Arc<Core>) -> CpuAssist {
    let state = cpu_assist_state(core);
    let _ = tauri::Emitter::emit(&core.app, "import-cpu-assist", &state);
    state
}

/// Current state; starts measuring this PC's encoder speeds the first time they are needed.
#[tauri::command]
pub fn import_cpu_assist(core: Core_) -> CpuAssist {
    let core = core.inner();
    let state = cpu_assist_state(core);
    if state.available && state.speedup.is_none() && !state.measuring {
        let c = core.clone();
        crate::import::measure_speed(core, move || {
            emit_cpu_assist(&c);
        });
        return cpu_assist_state(core);
    }
    state
}

/// Turn "Use the CPU as a second encoder" on or off; takes effect within a second, mid-import.
#[tauri::command]
pub fn set_import_cpu_assist(core: Core_, on: bool) -> CpuAssist {
    crate::import::set_cpu_assist(on);
    emit_cpu_assist(core.inner())
}

#[tauri::command]
pub fn pause_job(core: Core_, id: String, paused: bool) -> Res<()> {
    match core.jobs.set_paused(&core.app, &id, paused) {
        Some(kind) => {
            if kind == "import" {
                crate::import::set_pending_paused(paused);
            }
            Ok(())
        }
        None => Err(tr!("This job cannot be paused.",
            zh: "此任务无法暂停。", tw: "此工作無法暫停。",
            es: "Esta tarea no se puede pausar.", fr: "Cette tâche ne peut pas être mise en pause.",
            ja: "この処理は一時停止できません。", ko: "이 작업은 일시 중지할 수 없습니다.", ru: "Эту задачу нельзя приостановить.")),
    }
}

#[cfg(test)]
mod folder_tests {
    use super::folder_refused;
    use std::fs;

    #[test]
    fn a_nested_repeated_or_read_only_folder_is_refused() {
        let root = std::env::temp_dir().join(format!("mgr-add-{}", uuid::Uuid::new_v4().simple()));
        let (main, other, locked) = (root.join("main"), root.join("other"), root.join("locked"));
        for d in [main.join("inner"), other.clone(), locked.clone()] {
            fs::create_dir_all(d).unwrap();
        }
        let registered = [main.clone()];
        for nested in [main.clone(), main.join("inner"), root.clone()] {
            assert_eq!(folder_refused(&registered, &nested).as_deref(), Some("This folder is already in use."), "{}", nested.display());
        }
        #[cfg(windows)]
        assert!(folder_refused(&registered, &std::path::PathBuf::from(main.to_string_lossy().to_uppercase())).is_some());
        assert_eq!(folder_refused(&registered, &other), None);
        assert_eq!(fs::read_dir(&other).unwrap().count(), 0, "the write check leaves nothing");
        // Everyone is denied creating files there.
        let lock = |on: bool| {
            #[cfg(windows)]
            assert!(std::process::Command::new("icacls").arg(&locked).args(if on { ["/deny", "*S-1-1-0:(WD)"] } else { ["/remove:d", "*S-1-1-0"] }).output().unwrap().status.success());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&locked, fs::Permissions::from_mode(if on { 0o500 } else { 0o700 })).unwrap();
            }
        };
        lock(true);
        let why = folder_refused(&registered, &locked);
        // A write that fails leads to the other folder.
        let left = crate::folders::usable(vec![locked.clone(), other.clone()], main.clone());
        lock(false);
        assert_eq!(why.as_deref(), Some("The app cannot save files in this folder."));
        assert_eq!(left, [other]);
        fs::remove_dir_all(root).unwrap();
    }
}
