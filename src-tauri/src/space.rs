//! Room for matches: how big the next one will be, how many still fit, what to do when few do,
//! and the floor the app never knowingly takes a drive below. Every function takes the folder or
//! the free space it is about; nothing assumes there is only one drive.

use crate::library::{Library, Recording, Session, Snapshot};
use crate::platform;
use crate::settings::Settings;
use std::collections::{HashMap, HashSet};
use std::path::Path;

const GIB: u64 = 1 << 30;
pub const FLOOR: u64 = 2 * GIB;
/// A recording starts only with this much free.
const START_MIN: u64 = FLOOR + GIB;
/// The bitrates Settings offers.
const BITRATES: [u32; 11] = [1500, 2500, 3500, 5000, 6000, 8000, 10000, 12000, 16000, 20000, 30000];
const MATCH_SECS: f64 = 1800.0;
/// Recording kinds that are a match's own footage: the only ones ever deleted to make room.
const FOOTAGE: [&str; 3] = ["match", "session", "highlight"];

#[derive(Debug)]
pub struct DriveFull;

impl std::fmt::Display for DriveFull {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&not_recording_title())
    }
}

impl std::error::Error for DriveFull {}

/// Free bytes on the drive holding `folder`; `None` if unknown.
pub fn free(folder: &Path) -> Option<u64> {
    platform::disk_space(folder).map(|(free, _)| free)
}

/// Unknown free space stops nothing.
pub fn below(free: Option<u64>, limit: u64) -> bool {
    free.is_some_and(|f| f < limit)
}

/// The free space a start needs. `after_stop` is the size of a whole match, for the game whose
/// recording the drive cut short: it needs that much to go again, so it cannot restart for ever.
pub fn required(after_stop: Option<u64>) -> u64 {
    after_stop.map_or(START_MIN, |one_match| (FLOOR + one_match).max(START_MIN))
}

/// Whether a recording may start.
pub fn may_start(free: Option<u64>, after_stop: Option<u64>) -> bool {
    !below(free, required(after_stop))
}

/// A running recording: whether the drive is full (stop, and say so), and whether this game must
/// wait for room before it records again. A failed write does the second on its own.
pub fn stops(free: Option<u64>, write_failed: bool) -> (bool, bool) {
    let full = below(free, FLOOR);
    (full, full || write_failed)
}

/// What the next match will be recorded with.
#[derive(Clone, Debug)]
pub struct Want {
    pub mode: String,
    pub resolution: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
}

impl Want {
    pub fn of(s: &Settings) -> Want {
        Want { mode: s.games.lol.capture_mode.clone(), resolution: s.video.resolution, fps: s.video.fps, bitrate_kbps: s.video.bitrate_kbps }
    }

    /// What to measure for. `mode` is that of the game starting or just played (TFT and screen
    /// recordings: the full match). With none it is League's, unless that keeps only moments and
    /// TFT, which records whole matches, was played in the last 30 days.
    pub fn next(s: &Settings, sessions: &[Session], mode: Option<&str>) -> Want {
        let mut want = Want::of(s);
        let month_ago = chrono::Local::now() - chrono::Duration::days(30);
        match mode {
            Some(mode) => want.mode = mode.into(),
            None if want.moments() && s.games.tft.enabled && sessions.iter().any(|x| x.game == crate::game::TFT_GAME && x.started_at > month_ago) => want.mode = "match".into(),
            None => {}
        }
        want
    }

    /// Highlights and Manual keep only moments.
    fn moments(&self) -> bool {
        self.mode == "highlights" || self.mode == "manual"
    }
}

/// One earlier session like the next one.
#[derive(Clone, Copy, Debug)]
pub struct Past {
    size: u64,
    secs: f64,
}

/// Bytes of `secs` of video at `kbps` plus the 160 kbps audio.
fn bytes(video_kbps: f64, secs: f64) -> u64 {
    ((video_kbps + 160.0) * 125.0 * secs.max(0.0)) as u64
}

/// A full half-hour match at the current quality, without history.
fn typical_match(want: &Want) -> u64 {
    bytes(want.bitrate_kbps as f64 * 0.7, MATCH_SECS)
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    (v[(n - 1) / 2] + v[n / 2]) / 2.0
}

/// The 10 newest sessions recorded like `want`, out of `sessions` (newest first).
pub fn history(sessions: &[Session], recordings: &[Recording], want: &Want) -> Vec<Past> {
    let mut by_session: HashMap<&str, Vec<&Recording>> = HashMap::new();
    for r in recordings.iter().filter(|r| r.deleted_at.is_none()) {
        by_session.entry(&r.session_id).or_default().push(r);
    }
    sessions
        .iter()
        .filter(|s| s.capture_mode == want.mode)
        .filter_map(|s| {
            let all = by_session.get(s.id.as_str())?;
            let own: Vec<&&Recording> = all.iter().filter(|r| !matches!(r.kind.as_str(), "export" | "supercut" | "clip")).collect();
            let video: Vec<&&&Recording> = own.iter().filter(|r| r.kind != "screenshot").collect();
            let alike = !video.is_empty()
                && all.iter().all(|r| r.imported_from.is_none())
                && video.iter().all(|r| r.fps.round() as u32 == want.fps && (want.resolution == 0 || r.height == want.resolution));
            alike.then(|| Past {
                size: own.iter().map(|r| r.size).sum(),
                secs: s.ended_at.map_or_else(|| video.iter().map(|r| r.duration).sum(), |end| (end - s.started_at).num_milliseconds() as f64 / 1000.0),
            })
        })
        .take(10)
        .collect()
}

/// Expected size of the next match.
pub fn estimate(past: &[Past], want: &Want) -> u64 {
    let size = if past.len() >= 3 {
        let ceiling = bytes(want.bitrate_kbps as f64, median(past.iter().map(|p| p.secs).collect()));
        (median(past.iter().map(|p| p.size as f64).collect()) as u64).min(ceiling)
    } else if want.moments() {
        typical_match(want) * 15 / 100
    } else {
        typical_match(want)
    };
    size.max(1)
}

/// What one whole match takes at the current quality.
pub fn full_match(estimate: u64, want: &Want) -> u64 {
    if want.moments() { typical_match(want) } else { estimate }
}

/// Room kept back for finishing the file.
fn reserve(estimate: u64, want: &Want) -> u64 {
    if want.moments() { GIB } else { estimate }
}

pub fn matches_left(free: Option<u64>, estimate: u64, want: &Want) -> Option<u64> {
    free.map(|f| f.saturating_sub(FLOOR + reserve(estimate, want)) / estimate)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Ok,
    Low,
    Critical,
}

pub fn level(left: Option<u64>, threshold: u32) -> Level {
    match left {
        Some(n) if n <= 1 => Level::Critical,
        Some(n) if n <= threshold as u64 => Level::Low,
        _ => Level::Ok,
    }
}

/// True when `now` is worse than what the player was last told. Forgotten once it is ok again.
pub fn worsened(told: &mut Level, now: Level) -> bool {
    let worse = now > *told;
    if worse || now == Level::Ok {
        *told = now;
    }
    worse
}

/// 30 FPS (or less) and the largest offered bitrate at most 0.65 x the present one.
pub fn smaller(fps: u32, bitrate_kbps: u32) -> (u32, u32) {
    let max = bitrate_kbps as u64 * 65 / 100;
    let bitrate = BITRATES.iter().copied().filter(|b| *b as u64 <= max).max().unwrap_or(BITRATES[0]);
    (fps.min(30), bitrate.min(bitrate_kbps))
}

/// Bitrate and size of a match with smaller files, `present` being the estimate today. Without
/// 3 matches recorded that way, today's estimate is scaled by the bitrates.
pub fn smaller_estimate(sessions: &[Session], recordings: &[Recording], want: &Want, present: u64) -> (u32, u64) {
    let mut to = want.clone();
    (to.fps, to.bitrate_kbps) = smaller(want.fps, want.bitrate_kbps);
    let past = history(sessions, recordings, &to);
    let size = if past.len() >= 3 {
        estimate(&past, &to)
    } else {
        (present as f64 * (to.bitrate_kbps + 160) as f64 / (want.bitrate_kbps + 160) as f64) as u64
    };
    (to.bitrate_kbps, size)
}

/// Where one folder stands.
#[derive(Clone, Debug)]
pub struct Figures {
    pub free: Option<u64>,
    pub estimate: u64,
    pub left: Option<u64>,
    pub level: Level,
    pub(crate) reserve: u64,
    pub full_match: u64,
}

pub fn figures(sessions: &[Session], recordings: &[Recording], want: &Want, free: Option<u64>, threshold: u32) -> Figures {
    let estimate = estimate(&history(sessions, recordings, want), want);
    let left = matches_left(free, estimate, want);
    Figures { free, estimate, left, level: level(left, threshold), reserve: reserve(estimate, want), full_match: full_match(estimate, want) }
}

/// Where `folder` stands under the user's own settings, for `mode` (see `Want::next`).
pub fn look(library: &Library, folder: &Path, settings: &Settings, mode: Option<&str>) -> Figures {
    let all = library.snapshot();
    let want = Want::next(settings, &all.sessions, mode);
    figures(&all.sessions, &all.recordings, &want, free(folder), settings.storage.low_space_matches)
}

/// The settings the next recording runs with: smaller files or highlights only while space is
/// low. The saved settings stay as they are.
pub fn adjusted(mut settings: Settings, level: Level) -> Settings {
    if level == Level::Ok {
        return settings;
    }
    match settings.storage.when_low.as_str() {
        "smaller" => (settings.video.fps, settings.video.bitrate_kbps) = smaller(settings.video.fps, settings.video.bitrate_kbps),
        "highlights" if matches!(settings.games.lol.capture_mode.as_str(), "match" | "session") => settings.games.lol.capture_mode = "highlights".into(),
        _ => {}
    }
    settings
}

/// Whether removing the file would work and would free its space: nothing else holds it, and it
/// has no second hard link.
fn deletable(path: &Path) -> bool {
    let gone = |e: std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    #[cfg(windows)]
    {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
        const DELETE: u32 = 0x0001_0000;
        std::fs::OpenOptions::new().access_mode(DELETE).open(path).map_or_else(gone, |file| {
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            // SAFETY: the handle is open for as long as `file` lives.
            unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.is_ok() && info.nNumberOfLinks <= 1
        })
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).map_or_else(gone, |m| m.nlink() <= 1)
    }
}

/// Room beyond what a start needs that deleting aims for.
const SPARE: u64 = 256 << 20;

/// The free space deleting aims for, and the least that makes it worthwhile: room for a match or
/// two, and in any case enough for the next recording to start.
fn goals(now: &Figures, after_stop: bool) -> (u64, u64) {
    let start = required(after_stop.then_some(now.full_match)) + SPARE;
    let base = FLOOR + now.reserve;
    ((base + 2 * now.estimate).max(start), (base + now.estimate).max(start))
}

/// What automatic deletion may remove from `folder`, in the order it would.
fn candidates(all: &Snapshot, folder: &Path, protected: &[String], running: Option<&str>) -> Vec<Recording> {
    let footage = |r: &Recording| FOOTAGE.contains(&r.kind.as_str());
    let with_footage: HashSet<&str> = all.recordings.iter().filter(|r| r.deleted_at.is_none() && footage(r)).map(|r| r.session_id.as_str()).collect();
    let newest: HashSet<&str> = all.sessions.iter().map(|s| s.id.as_str()).filter(|id| with_footage.contains(id)).take(3).collect();
    let started: HashMap<&str, _> = all.sessions.iter().map(|s| (s.id.as_str(), s.started_at)).collect();
    let mut found: Vec<Recording> = all
        .recordings
        .iter()
        .filter(|r| {
            footage(r)
                && !r.favorite
                && !protected.contains(&r.id)
                && running != Some(r.session_id.as_str())
                && !newest.contains(r.session_id.as_str())
                && r.dir.starts_with(folder)
                && deletable(&r.path())
        })
        .cloned()
        .collect();
    // Recently deleted first (oldest deletion first), then the oldest played.
    found.sort_by_key(|r| (r.deleted_at.is_none(), r.deleted_at.unwrap_or_else(|| started.get(r.session_id.as_str()).copied().unwrap_or(r.created_at))));
    found
}

/// "Delete the oldest matches": what to remove from `folder`, in order, and how much free space
/// to reach. Nothing while it is already there; `None` if removing all of it would not be enough.
/// `after_stop`: for the game the drive stopped.
pub fn plan(all: &Snapshot, folder: &Path, now: &Figures, free: u64, protected: &[String], running: Option<&str>, after_stop: bool) -> Option<(Vec<Recording>, u64)> {
    let (target, worthwhile) = goals(now, after_stop);
    if free >= target {
        return Some((Vec::new(), target));
    }
    let found = candidates(all, folder, protected, running);
    let all_of_it: u64 = found.iter().map(|r| r.size).sum();
    (free.saturating_add(all_of_it) >= worthwhile).then_some((found, target))
}

/// Whether deleting would remove anything once `folder` runs short, for what may be announced.
pub fn would_delete(all: &Snapshot, folder: &Path, now: &Figures, protected: &[String]) -> bool {
    let short = goals(now, false).0.saturating_sub(1);
    plan(all, folder, now, now.free.map_or(short, |f| f.min(short)), protected, None, false).is_some_and(|(found, _)| !found.is_empty())
}

/// Carry out `plan`, measuring the free space again after each deletion. Returns how many matches
/// lost footage.
#[allow(clippy::too_many_arguments)] // the measurements and what must stay
pub fn make_room(library: &Library, folder: &Path, now: &Figures, free: u64, measure: impl Fn() -> Option<u64>, protected: &[String], running: Option<&str>, after_stop: bool) -> usize {
    let Some((candidates, target)) = plan(&library.snapshot(), folder, now, free, protected, running, after_stop) else {
        log::warn!("not deleting anything: deleting every old match would still not make room for a recording");
        return 0;
    };
    let mut have = free;
    let mut matches: HashSet<String> = HashSet::new();
    for r in candidates {
        if have >= target {
            break;
        }
        match library.purge(&r.id) {
            Ok(()) => {
                log::info!("deleted to make room: {} ({}, {} bytes)", r.path().display(), r.kind, r.size);
                matches.insert(r.session_id);
                let after = measure().unwrap_or(have);
                if after.saturating_sub(have) < r.size / 2 {
                    log::warn!("stopped deleting: free space went from {have} to {after} bytes after a file of {} bytes", r.size);
                    break;
                }
                have = after;
            }
            Err(err) => log::warn!("could not delete {} to make room: {err:#}", r.path().display()),
        }
    }
    matches.len()
}

fn gb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / GIB as f64)
}

/// Refuse a job that would take the drive holding `folder` below the floor.
pub fn need(folder: &Path, bytes: u64) -> anyhow::Result<()> {
    refuse(&platform::drive_name(folder), free(folder), bytes)
}

fn refuse(drive: &str, free: Option<u64>, bytes: u64) -> anyhow::Result<()> {
    let Some(free) = free.filter(|f| *f < bytes.saturating_add(FLOOR)) else { return Ok(()) };
    // What is needed counts the space that must stay free.
    let (x, y) = (gb(bytes.saturating_add(FLOOR)), gb(free));
    anyhow::bail!(tr!("{drive} does not have enough space: about {x} GB needed, {y} GB free.",
        zh: "{drive} 空间不足：大约需要 {x} GB，剩余 {y} GB。", tw: "{drive} 空間不足：大約需要 {x} GB，剩餘 {y} GB。",
        es: "{drive} no tiene espacio suficiente: se necesitan unos {x} GB y quedan {y} GB libres.", fr: "{drive} n'a pas assez d'espace : environ {x} Go nécessaires, {y} Go libres.",
        ja: "{drive} は空き容量が足りません。約 {x} GB 必要ですが、空きは {y} GB です。", ko: "{drive}에 공간이 부족합니다. 약 {x} GB가 필요하지만 {y} GB만 남았습니다.", ru: "На {drive} недостаточно места. Нужно около {x} ГБ, свободно {y} ГБ."))
}

// ---------- notification texts ----------

/// The low-space warning: title and text.
pub fn warning(n: u64, drive: Option<&str>, when_low: &str) -> (String, String) {
    let title = tr!("Disk space is running low",
        zh: "磁盘空间即将不足", tw: "磁碟空間即將不足",
        es: "Queda poco espacio en disco", fr: "Espace disque bientôt insuffisant",
        ja: "ディスクの空き容量が少なくなっています", ko: "디스크 공간이 부족해지고 있습니다", ru: "Заканчивается место на диске");
    let room = match drive {
        None => room_over_folders(n),
        Some(drive) => match n {
        0 => tr!("{drive} has no room for another match.",
            zh: "{drive} 已无法再录制一场对局。", tw: "{drive} 已無法再錄製一場對局。",
            es: "{drive} no tiene espacio para otra partida.", fr: "{drive} n'a plus de place pour une autre partie.",
            ja: "{drive} にはもう試合を録画する空きがありません。", ko: "{drive}에 게임을 더 녹화할 공간이 없습니다.", ru: "На диске {drive} нет места для ещё одного матча."),
        1 => tr!("{drive} has room for about 1 more match.",
            zh: "{drive} 大约还能录制 1 场对局。", tw: "{drive} 大約還能錄製 1 場對局。",
            es: "{drive} tiene espacio para aproximadamente 1 partida más.", fr: "{drive} a de la place pour environ 1 partie de plus.",
            ja: "{drive} にはあと約 1 試合を録画できます。", ko: "{drive}에 약 1게임을 더 녹화할 수 있습니다.", ru: "Диск {drive} вместит ещё примерно 1 матч."),
        _ => tr!("{drive} has room for about {n} more matches.",
            zh: "{drive} 大约还能录制 {n} 场对局。", tw: "{drive} 大約還能錄製 {n} 場對局。",
            es: "{drive} tiene espacio para unas {n} partidas más.", fr: "{drive} a de la place pour environ {n} parties de plus.",
            ja: "{drive} にはあと約 {n} 試合を録画できます。", ko: "{drive}에 약 {n}게임을 더 녹화할 수 있습니다.", ru: "Диск {drive} вместит ещё матчей: около {n}."),
        },
    };
    let next = match when_low {
        "deleteOldest" => tr!("The oldest matches will be deleted to make room.",
            zh: "将删除最早的对局以腾出空间。", tw: "將刪除最早的對局以騰出空間。",
            es: "Se eliminarán las partidas más antiguas para hacer sitio.", fr: "Les parties les plus anciennes seront supprimées pour faire de la place.",
            ja: "空きを作るために古い試合から削除されます。", ko: "공간을 만들기 위해 가장 오래된 게임이 삭제됩니다.", ru: "Самые старые матчи будут удалены, чтобы освободить место."),
        "smaller" => tr!("New matches are recorded as smaller files.",
            zh: "新对局将录制为更小的文件。", tw: "新對局將錄製為較小的檔案。",
            es: "Las partidas nuevas se graban en archivos más pequeños.", fr: "Les nouvelles parties sont enregistrées dans des fichiers plus petits.",
            ja: "新しい試合は小さいファイルで録画されます。", ko: "새 게임은 더 작은 파일로 녹화됩니다.", ru: "Новые матчи записываются в файлы меньшего размера."),
        "highlights" => tr!("New League matches are recorded as highlights only.",
            zh: "新的英雄联盟对局只录制高光。", tw: "新的英雄聯盟對局只錄製精華片段。",
            es: "De las partidas nuevas de League solo se graban los momentos destacados.", fr: "Des nouvelles parties de League, seuls les temps forts sont enregistrés.",
            ja: "新しい League の試合はハイライトのみ録画されます。", ko: "새 리그 게임은 하이라이트만 녹화됩니다.", ru: "В новых матчах League записываются только лучшие моменты."),
        _ => tr!("Open Matt Game Recorder to make room.",
            zh: "打开 Matt Game Recorder 释放空间。", tw: "開啟 Matt Game Recorder 釋放空間。",
            es: "Abre Matt Game Recorder para liberar espacio.", fr: "Ouvrez Matt Game Recorder pour libérer de l'espace.",
            ja: "Matt Game Recorder を開いて空き容量を増やしてください。", ko: "Matt Game Recorder를 열어 공간을 확보하세요.", ru: "Откройте Matt Game Recorder, чтобы освободить место."),
    };
    (title, format!("{room} {next}"))
}

/// The room over several folders, without naming a drive.
fn room_over_folders(n: u64) -> String {
    match n {
        0 => tr!("There is no room for another match.",
            zh: "已无法再录制一场对局。", tw: "已無法再錄製一場對局。",
            es: "No queda espacio para otra partida.", fr: "Plus de place pour une autre partie.",
            ja: "もう試合を録画する空きがありません。", ko: "게임을 더 녹화할 공간이 없습니다.", ru: "Места для ещё одного матча нет."),
        1 => tr!("Room for about 1 more match.",
            zh: "大约还能录制 1 场对局。", tw: "大約還能錄製 1 場對局。",
            es: "Queda espacio para aproximadamente 1 partida más.", fr: "Place pour environ 1 partie de plus.",
            ja: "あと約 1 試合を録画できます。", ko: "약 1게임을 더 녹화할 수 있습니다.", ru: "Хватит места примерно ещё на 1 матч."),
        _ => tr!("Room for about {n} more matches.",
            zh: "大约还能录制 {n} 场对局。", tw: "大約還能錄製 {n} 場對局。",
            es: "Queda espacio para unas {n} partidas más.", fr: "Place pour environ {n} parties de plus.",
            ja: "あと約 {n} 試合を録画できます。", ko: "약 {n}게임을 더 녹화할 수 있습니다.", ru: "Матчей, на которые ещё хватит места: около {n}."),
    }
}

/// Recording went to another folder because `drive` ran out of room.
pub fn moved_on(drive: &str, other: &str) -> (String, String) {
    (
        tr!("{drive} is almost full",
            zh: "{drive} 即将写满", tw: "{drive} 即將寫滿",
            es: "{drive} está casi lleno", fr: "{drive} est presque plein",
            ja: "{drive} の空きがほとんどありません", ko: "{drive}이(가) 거의 가득 찼습니다", ru: "Диск {drive} почти заполнен"),
        tr!("New matches are now saved on {other}.",
            zh: "新对局现在保存到 {other}。", tw: "新對局現在儲存到 {other}。",
            es: "Las partidas nuevas se guardan ahora en {other}.", fr: "Les nouvelles parties sont maintenant enregistrées sur {other}.",
            ja: "新しい試合は {other} に保存されます。", ko: "이제 새 게임은 {other}에 저장됩니다.", ru: "Новые матчи теперь сохраняются на диск {other}."),
    )
}

pub fn deleted(n: usize) -> String {
    if n == 1 {
        return tr!("Deleted 1 old match to make room.",
            zh: "已删除 1 场旧对局以腾出空间。", tw: "已刪除 1 場舊對局以騰出空間。",
            es: "Se eliminó 1 partida antigua para hacer sitio.", fr: "1 ancienne partie supprimée pour faire de la place.",
            ja: "空きを作るために古い試合を 1 件削除しました。", ko: "공간을 만들기 위해 오래된 게임 1개를 삭제했습니다.", ru: "Чтобы освободить место, удалён 1 старый матч.");
    }
    tr!("Deleted {n} old matches to make room.",
        zh: "已删除 {n} 场旧对局以腾出空间。", tw: "已刪除 {n} 場舊對局以騰出空間。",
        es: "Se eliminaron {n} partidas antiguas para hacer sitio.", fr: "{n} anciennes parties supprimées pour faire de la place.",
        ja: "空きを作るために古い試合を {n} 件削除しました。", ko: "공간을 만들기 위해 오래된 게임 {n}개를 삭제했습니다.", ru: "Чтобы освободить место, удалено старых матчей: {n}.")
}

pub fn not_recording_title() -> String {
    tr!("Not recording: the drive is almost full.",
        zh: "未录制：磁盘即将写满。", tw: "未錄製：磁碟即將寫滿。",
        es: "No se está grabando: el disco está casi lleno.", fr: "Pas d'enregistrement : le disque est presque plein.",
        ja: "録画していません: ドライブの空きがほとんどありません。", ko: "녹화하지 않음: 드라이브가 거의 가득 찼습니다.", ru: "Запись не идёт: диск почти заполнен.")
}

pub fn not_recording_text(drive: &str) -> String {
    tr!("Free up space on {drive}, then the next match is recorded.",
        zh: "请释放 {drive} 的空间，之后会录制下一场对局。", tw: "請釋放 {drive} 的空間，之後會錄製下一場對局。",
        es: "Libera espacio en {drive} y la siguiente partida se grabará.", fr: "Libérez de l'espace sur {drive} et la partie suivante sera enregistrée.",
        ja: "{drive} の空き容量を増やすと、次の試合から録画されます。", ko: "{drive}의 공간을 확보하면 다음 게임부터 녹화됩니다.", ru: "Освободите место на {drive}, и следующий матч будет записан.")
}

pub fn stopped() -> (String, String) {
    (
        tr!("Recording stopped: the drive is almost full.",
            zh: "录制已停止：磁盘即将写满。", tw: "錄製已停止：磁碟即將寫滿。",
            es: "Grabación detenida: el disco está casi lleno.", fr: "Enregistrement arrêté : le disque est presque plein.",
            ja: "録画を停止しました: ドライブの空きがほとんどありません。", ko: "녹화 중지됨: 드라이브가 거의 가득 찼습니다.", ru: "Запись остановлена: диск почти заполнен."),
        tr!("What was recorded so far has been saved.",
            zh: "已保存目前录到的内容。", tw: "已儲存目前錄到的內容。",
            es: "Lo grabado hasta ahora se ha guardado.", fr: "Ce qui a été enregistré jusqu'ici est conservé.",
            ja: "ここまでの録画は保存されています。", ko: "지금까지 녹화한 내용은 저장되었습니다.", ru: "Всё записанное до этого момента сохранено."),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use chrono::{Duration, Local};

    /// The size of every file in these libraries.
    const MIB: u64 = 1 << 20;
    /// What deleting aims for when the matches are this small: a start's need and the spare.
    const TARGET: u64 = START_MIN + SPARE;

    fn want(mode: &str) -> Want {
        Want { mode: mode.into(), resolution: 1080, fps: 60, bitrate_kbps: 8000 }
    }

    /// A library in its own temporary folder, removed when dropped.
    struct Temp(std::path::PathBuf, Library);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Temp {
        fn new() -> Temp {
            let root = std::env::temp_dir().join(format!("mgr-space-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&root).unwrap();
            let library = Library::new(root.clone());
            Temp(root, library)
        }

        /// A match `age` hours ago, 30 minutes long, with one recording of each `kinds`.
        fn add(&self, age: i64, mode: &str, kinds: &[&str]) -> Vec<Recording> {
            let mut s = self.1.create_session_at("League of Legends", "Match", mode, Local::now() - Duration::hours(age)).unwrap();
            s.ended_at = Some(s.started_at + Duration::minutes(30));
            self.1.save_session(&s).unwrap();
            kinds
                .iter()
                .map(|kind| {
                    let file = crate::paths::unique_file(&s.dir, kind, "mp4");
                    std::fs::write(&file, vec![0u8; MIB as usize]).unwrap();
                    let r = self.1.add_file(&s, kind, kind, &file, vec![], vec![], None).unwrap();
                    self.1.update(&r.id, |r| (r.fps, r.height) = (60.0, 1080)).unwrap()
                })
                .collect()
        }

        fn figures(&self, want: &Want, free: u64) -> Figures {
            let all = self.1.snapshot();
            figures(&all.sessions, &all.recordings, want, Some(free), 5)
        }

        /// Free space measured like a drive's: `free`, plus whatever has left this folder since.
        fn rising(&self, free: u64) -> impl Fn() -> Option<u64> {
            fn size(dir: &Path) -> u64 {
                std::fs::read_dir(dir).unwrap().flatten().map(|e| if e.path().is_dir() { size(&e.path()) } else { e.metadata().unwrap().len() }).sum()
            }
            let (root, before) = (self.0.clone(), size(&self.0));
            move || Some(free + before.saturating_sub(size(&root)))
        }

        fn has(&self, r: &Recording) -> bool {
            self.1.recording(&r.id).is_some()
        }
    }

    #[test]
    fn the_estimate_is_measured_or_falls_back() {
        let m = want("match");
        let typical = (8000.0 * 0.7 + 160.0) as u64 * 125 * 1800;
        assert_eq!(estimate(&[], &m), typical);
        assert_eq!(estimate(&[], &want("highlights")), typical * 15 / 100);
        assert_eq!(estimate(&[], &want("manual")), typical * 15 / 100);
        let past = |size| Past { size, secs: 1800.0 };
        assert_eq!(estimate(&[past(GIB), past(GIB)], &m), typical, "two sessions are not enough");
        assert_eq!(estimate(&[past(GIB), past(3 * GIB), past(GIB / 2)], &m), GIB, "the median");
        assert_eq!(estimate(&[past(9 * GIB); 3], &m), 8160 * 125 * 1800, "never above the ceiling");

        let lib = Temp::new();
        for age in 1..=4 {
            lib.add(age, "match", &["match", "clip", "export", "supercut"]);
        }
        assert_eq!(lib.figures(&m, 100 * GIB).estimate, MIB, "without clips, montages and exports");
        let other = Want { fps: 30, ..m.clone() };
        assert_eq!(lib.figures(&other, 100 * GIB).estimate, estimate(&[], &other), "another fps was never recorded");
        let any_height = Want { resolution: 0, ..m.clone() };
        assert_eq!(lib.figures(&any_height, 100 * GIB).estimate, MIB);
        assert_eq!(lib.figures(&want("session"), 100 * GIB).estimate, typical);
    }

    #[test]
    fn matches_left_and_states_at_their_borders() {
        let m = want("match");
        // Two matches fit beside the floor and the copy made when finishing.
        assert_eq!(matches_left(Some(FLOOR + 3 * GIB), GIB, &m), Some(2));
        assert_eq!(matches_left(Some(FLOOR + 3 * GIB - 1), GIB, &m), Some(1));
        assert_eq!(matches_left(Some(0), GIB, &m), Some(0));
        assert_eq!(matches_left(Some(FLOOR + 3 * GIB), GIB, &want("manual")), Some(2), "1 GiB kept back");
        assert_eq!(matches_left(None, GIB, &m), None);
        assert_eq!([level(Some(6), 5), level(Some(5), 5), level(Some(2), 5), level(Some(1), 5), level(None, 5)], [Level::Ok, Level::Low, Level::Low, Level::Critical, Level::Ok]);
        assert!(below(Some(FLOOR - 1), FLOOR) && !below(Some(FLOOR), FLOOR) && !below(None, FLOOR));
    }

    #[test]
    fn a_full_drive_refuses_stops_and_does_not_restart_in_a_loop() {
        assert!(!may_start(Some(FLOOR + GIB - 1), None) && may_start(Some(FLOOR + GIB), None) && may_start(None, None));
        assert_eq!(stops(Some(FLOOR), false), (false, false));
        assert_eq!(stops(Some(FLOOR - 1), false), (true, true));
        assert_eq!(stops(Some(100 * GIB), true), (false, true), "a failed write");
        // Stopped with a little over the floor left: not again until a whole match fits.
        assert!(!may_start(Some(FLOOR + 4 * GIB - 1), Some(4 * GIB)) && may_start(Some(FLOOR + 4 * GIB), Some(4 * GIB)));
        assert!(!may_start(Some(FLOOR + GIB - 1), Some(1)), "never below the usual minimum");
    }

    #[test]
    fn the_player_is_told_once_per_worsening() {
        let mut told = Level::Ok;
        let seen: Vec<bool> = [Level::Low, Level::Low, Level::Critical, Level::Low, Level::Critical, Level::Ok, Level::Low].into_iter().map(|l| worsened(&mut told, l)).collect();
        assert_eq!(seen, [true, false, true, false, false, false, true]);
    }

    #[test]
    fn smaller_and_highlights_change_only_the_next_recording() {
        assert_eq!(smaller(60, 8000), (30, 5000));
        assert_eq!(smaller(20, 1500), (20, 1500));
        let mut saved = Settings::default();
        saved.storage.when_low = "smaller".into();
        let used = adjusted(saved.clone(), Level::Low);
        assert_eq!((used.video.fps, used.video.bitrate_kbps, saved.video.fps, saved.video.bitrate_kbps), (30, 5000, 60, 8000));
        assert_eq!(adjusted(saved.clone(), Level::Ok).video.fps, 60);
        saved.storage.when_low = "highlights".into();
        assert_eq!(adjusted(saved.clone(), Level::Critical).games.lol.capture_mode, "highlights");
        assert_eq!(saved.games.lol.capture_mode, "match");
        saved.games.lol.capture_mode = "manual".into();
        assert_eq!(adjusted(saved, Level::Critical).games.lol.capture_mode, "manual");
    }

    #[test]
    fn the_oldest_footage_goes_first_and_protected_things_stay() {
        let lib = Temp::new();
        let favorite = lib.add(100, "match", &["match"]).remove(0);
        lib.1.update(&favorite.id, |r| r.favorite = true).unwrap();
        let used = lib.add(99, "match", &["match"]).remove(0);
        let own = lib.add(98, "match", &["manual", "clip", "supercut", "export", "screenshot", "screen"]);
        let running = lib.add(97, "match", &["match"]).remove(0);
        let trashed_new = lib.add(10, "match", &["match"]).remove(0);
        let trashed_old = lib.add(50, "match", &["highlight"]).remove(0);
        let old = lib.add(80, "session", &["session"]).remove(0);
        let less_old = lib.add(60, "match", &["match"]).remove(0);
        let newest: Vec<Recording> = (1..=3).flat_map(|age| lib.add(age, "match", &["match"])).collect();
        lib.1.soft_delete(&trashed_new.id).unwrap();
        lib.1.soft_delete(&trashed_old.id).unwrap();
        lib.1.update(&trashed_new.id, |r| r.deleted_at = Some(Local::now() - Duration::days(1))).unwrap();
        let protected = vec![used.id.clone()];
        let m = want("match");

        // One GiB short of two matches: only the longest-deleted item goes.
        let now = lib.figures(&m, 0);
        let free = TARGET - MIB;
        assert_eq!(make_room(&lib.1, &lib.0, &now, free, lib.rising(free), &protected, Some(&running.session_id), false), 1);
        assert!(!lib.has(&trashed_new), "deleted a day ago, before the one deleted just now");
        assert!(lib.has(&trashed_old) && lib.has(&old));

        // Room for one only after everything allowed goes.
        assert_eq!(make_room(&lib.1, &lib.0, &now, TARGET - 3 * MIB, lib.rising(TARGET - 3 * MIB), &protected, Some(&running.session_id), false), 3);
        assert!(!lib.has(&trashed_old) && !lib.has(&old) && !lib.has(&less_old));
        for r in [&favorite, &used, &running].into_iter().chain(&own).chain(&newest) {
            assert!(lib.has(r), "{} must stay", r.kind);
        }
    }

    #[test]
    fn nothing_is_deleted_when_it_would_not_help_and_a_locked_file_is_skipped() {
        let lib = Temp::new();
        let first = lib.add(90, "match", &["match"]).remove(0);
        let second = lib.add(80, "match", &["match"]).remove(0);
        for age in 1..=3 {
            lib.add(age, "match", &["match"]);
        }
        let now = lib.figures(&want("match"), 0);
        assert_eq!(make_room(&lib.1, &lib.0, &now, 0, lib.rising(0), &[], None, false), 0, "two GiB cannot make room for one match");
        assert!(lib.has(&first) && lib.has(&second));

        #[cfg(windows)]
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().read(true).share_mode(1).open(first.path()).unwrap()
        };
        let free = TARGET - MIB;
        assert_eq!(make_room(&lib.1, &lib.0, &now, free, lib.rising(free), &[], None, false), 1);
        #[cfg(windows)]
        {
            assert!(lib.has(&first) && first.path().exists() && first.sidecar().exists(), "the locked one stays whole");
            assert!(!lib.has(&second));
            drop(held);
        }
        assert_eq!(make_room(&lib.1, &std::env::temp_dir().join("elsewhere"), &now, free, lib.rising(free), &[], None, false), 0, "another folder's room");
    }

    #[test]
    fn deletion_stops_when_it_frees_nothing_and_leaves_hard_links() {
        let lib = Temp::new();
        let linked = lib.add(100, "match", &["match"]).remove(0);
        std::fs::hard_link(linked.path(), lib.0.join("backup.mp4")).unwrap();
        let old: Vec<Recording> = [90, 80].into_iter().map(|age| lib.add(age, "match", &["match"]).remove(0)).collect();
        for age in 1..=3 {
            lib.add(age, "match", &["match"]);
        }
        let now = lib.figures(&want("match"), 0);
        let free = TARGET - 2 * MIB;
        // The drive's free space does not move: one deletion, then no more.
        assert_eq!(make_room(&lib.1, &lib.0, &now, free, || Some(free), &[], None, false), 1);
        assert!(!lib.has(&old[0]) && lib.has(&old[1]));
        let free = TARGET - MIB;
        assert_eq!(make_room(&lib.1, &lib.0, &now, free, lib.rising(free), &[], None, false), 1);
        assert!(!lib.has(&old[1]));
        assert!(lib.has(&linked) && linked.path().exists(), "a second hard link keeps it");
    }

    #[test]
    fn smaller_files_are_scaled_by_bitrate_without_history() {
        let lib = Temp::new();
        let m = want("match");
        let all = lib.1.snapshot();
        assert_eq!(smaller_estimate(&all.sessions, &all.recordings, &m, 8160), (5000, 5160));
        let smallest = Want { fps: 30, bitrate_kbps: 1500, ..m };
        assert_eq!(smaller_estimate(&all.sessions, &all.recordings, &smallest, 1000), (1500, 1000), "not smaller");
    }

    /// A library on paper: `n` old matches of `size` bytes in each of `folders`, and 3 newer
    /// ones in the first.
    pub(crate) fn on_paper(folders: &[&Path], n: usize, size: u64, mode: &str) -> Snapshot {
        let now = Local::now();
        let mut all = Snapshot { sessions: Vec::new(), recordings: Vec::new() };
        let mut add = |folder: &Path, age: i64| {
            let id = format!("{}-{age}", folder.file_name().unwrap().to_string_lossy());
            let dir = folder.join(&id);
            let at = now - Duration::hours(age);
            all.sessions.push(serde_json::from_value(serde_json::json!({ "id": id, "game": "League of Legends", "title": "Match", "startedAt": at, "endedAt": at + Duration::minutes(30), "captureMode": mode })).unwrap());
            let mut r: Recording = serde_json::from_value(serde_json::json!({ "id": id, "sessionId": id, "kind": "match", "title": "Match", "file": "Match.mp4", "createdAt": at, "size": size, "fps": 60.0, "height": 1080 })).unwrap();
            r.dir = dir;
            all.recordings.push(r);
        };
        (1..=3).for_each(|age| add(folders[0], age));
        for (i, folder) in folders.iter().enumerate() {
            (0..n).for_each(|k| add(folder, 10 + (i + 2 * k) as i64));
        }
        all.sessions.sort_by_key(|s| std::cmp::Reverse(s.started_at));
        all
    }

    #[test]
    fn whatever_is_deleted_lets_the_recording_start() {
        let (a, b) = (std::env::temp_dir().join("mgr-paper-a"), std::env::temp_dir().join("mgr-paper-b"));
        let settings = |mode: &str| {
            let mut s = Settings::default();
            (s.video.fps, s.video.resolution) = (60, 1080);
            s.games.lol.capture_mode = mode.into();
            s.storage.when_low = "deleteOldest".into();
            s
        };
        let (mut deleted, mut refused) = (0, 0);
        for gib in [0.20, 0.32, 0.34, 0.49, 0.51, 1.5] {
            let size = (gib * GIB as f64) as u64;
            for mode in ["match", "highlights"] {
                for after_stop in [false, true] {
                    for folders in [vec![a.as_path()], vec![a.as_path(), b.as_path()]] {
                        for n in [0, 1, 3, 12] {
                            let all = on_paper(&folders, n, size, mode);
                            let paths: Vec<std::path::PathBuf> = folders.iter().map(|f| f.to_path_buf()).collect();
                            for step in 0..96 {
                                let free = FLOOR - GIB + step * 64 * MIB;
                                let i = crate::folders::pick(&all, &settings(mode), &paths, Some(&[]), None, Some(mode), after_stop, |_| Some(free));
                                let now = figures(&all.sessions, &all.recordings, &Want::next(&settings(mode), &all.sessions, Some(mode)), Some(free), 5);
                                assert_eq!(now.estimate, size);
                                let after = after_stop.then_some(now.full_match);
                                let found = plan(&all, folders[i], &now, free, &[], None, after_stop);
                                let everything: u64 = candidates(&all, folders[i], &[], None).iter().map(|r| r.size).sum();
                                let case = format!("{gib} GiB {mode} after stop {after_stop}, {} folders, {n} old, free {free}", folders.len());
                                match found {
                                    Some((list, target)) if !list.is_empty() => {
                                        let mut have = free;
                                        for r in list {
                                            if have >= target {
                                                break;
                                            }
                                            have += r.size;
                                        }
                                        assert!(may_start(Some(have), after), "{case}");
                                        deleted += 1;
                                    }
                                    // Nothing there to delete, but already enough to start.
                                    Some(_) => assert!(may_start(Some(free), after), "{case}"),
                                    None => {
                                        assert!(free + everything < goals(&now, after_stop).1, "{case}");
                                        // Nor would the other folder have done.
                                        for f in &folders {
                                            assert!(plan(&all, f, &now, free, &[], None, after_stop).is_none(), "{case}");
                                        }
                                        refused += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(deleted > 1000 && refused > 1000, "{deleted} {refused}");
    }

    #[test]
    fn matches_left_follow_the_games_that_are_played() {
        let tft = |days: i64| {
            let mut s: Session = serde_json::from_value(serde_json::json!({ "id": "t", "game": "Teamfight Tactics", "title": "Match", "startedAt": Local::now() - Duration::days(days) })).unwrap();
            s.capture_mode = "match".into();
            vec![s]
        };
        let mut s = Settings::default();
        s.games.tft.enabled = true;
        let mode = |s: &Settings, sessions: &[Session], starting| Want::next(s, sessions, starting).mode;
        for own in ["highlights", "manual"] {
            s.games.lol.capture_mode = own.into();
            assert_eq!(mode(&s, &[], None), own, "League only");
            assert_eq!(mode(&s, &tft(29), None), "match", "TFT played recently");
            assert_eq!(mode(&s, &tft(31), None), own, "long ago");
            assert_eq!(mode(&s, &tft(1), Some(own)), own, "a League match starts");
            assert_eq!(mode(&s, &[], Some("match")), "match", "a TFT match starts");
        }
        s.games.tft.enabled = false;
        assert_eq!(mode(&s, &tft(1), None), "manual", "TFT off");
        s.games.lol.capture_mode = "session".into();
        assert_eq!(mode(&s, &tft(1), None), "session");
    }

    #[test]
    fn a_job_is_refused_before_it_takes_the_drive_below_the_floor() {
        assert!(refuse("D:", Some(FLOOR + 10), 10).is_ok());
        assert!(refuse("D:", None, u64::MAX).is_ok());
        let err = refuse("D:", Some(FLOOR + 10), 11).unwrap_err().to_string();
        assert_eq!(err, "D: does not have enough space: about 2.0 GB needed, 2.0 GB free.");
    }
}
