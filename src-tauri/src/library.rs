//! The media library. Everything lives in the media folder as plain files:
//!
//!   <media>/<game>/<session stamp>/session.mgr.json      one per match / recording session
//!   <media>/<game>/<session stamp>/<name>.mp4             a recording
//!   <media>/<game>/<session stamp>/<name>.mgr.json        its metadata (events, APM, ...)
//!   <media>/<game>/<session stamp>/<name>.thumb.jpg       its thumbnail
//!   <media>/Recently Deleted/<id>/...                     soft-deleted recordings
//!   <media>/.cache/                                       regenerable sprites
//!
//! The folder is the source of truth (copy it and you have a backup); the in-memory index is
//! rebuilt from the sidecars at startup.

use crate::lol::Kda;
use crate::paths;
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Local};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const DELETED_DIR: &str = "Recently Deleted";
pub const SESSION_FILE: &str = "session.mgr.json";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecEvent {
    /// Seconds into the recording.
    pub t: f64,
    pub kind: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi: Option<u8>,
    /// Capture window around `t`.
    pub before: f64,
    pub after: f64,
    /// The other champion (Data Dragon key): who was killed, or who killed you.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub champion: Option<String>,
    /// Multikills: seconds from the streak's first kill (`t`) to its last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<f64>,
}

/// One event per multikill streak. The game reports a kill per kill and then "Double Kill" etc.;
/// a multikill takes in the earlier kills of its streak (and a smaller multikill of the same
/// streak) so it starts at the first kill and `span` reaches the last. Events must be sorted by
/// `t`. Safe to run again: a multikill with `span` is done. Returns whether anything changed.
pub fn merge_multikills(events: &mut Vec<RecEvent>) -> bool {
    // Longest gap between two kills of one streak (10 s, 30 s before a penta), with slack.
    const STREAK_GAP: f64 = 31.0;
    let mut changed = false;
    let mut i = 0;
    while i < events.len() {
        if events[i].kind != "multikill" || events[i].span.is_some() {
            i += 1;
            continue;
        }
        let end = events[i].t;
        // This event is the streak's last kill; find the kills before it.
        let mut need = events[i].multi.unwrap_or(2).saturating_sub(1) as u32;
        let mut take = Vec::new();
        let mut last = end;
        for j in (0..i).rev() {
            // A merged streak is measured from its last kill, so a late penta still takes its quadra.
            if need == 0 || last - events[j].t - events[j].span.unwrap_or(0.0) > STREAK_GAP {
                break;
            }
            let count = match events[j].kind.as_str() {
                "kill" => 1,
                "multikill" => events[j].multi.unwrap_or(2) as u32,
                _ => continue,
            };
            if count > need {
                break;
            }
            need -= count;
            last = events[j].t;
            take.push(j);
        }
        let start = take.iter().map(|&j| events[j].t).fold(end, f64::min);
        let before = take.iter().map(|&j| events[j].before).fold(events[i].before, f64::max);
        let e = &mut events[i];
        e.span = Some(end - start);
        e.after += end - start;
        e.before = before;
        e.t = start;
        e.champion = None;
        for &j in &take {
            events.remove(j);
        }
        i -= take.len();
        changed = true;
        i += 1;
    }
    if changed {
        events.sort_by(|a, b| a.t.total_cmp(&b.t));
    }
    changed
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub game: String,
    pub title: String,
    pub started_at: DateTime<Local>,
    #[serde(default)]
    pub ended_at: Option<DateTime<Local>>,
    #[serde(default)]
    pub champion: Option<String>,
    #[serde(default)]
    pub champion_key: Option<String>,
    #[serde(default)]
    pub kda: Option<Kda>,
    #[serde(default)]
    pub result: Option<String>,
    /// "client" when `result` came from the League client's match history (see `results`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_source: Option<String>,
    #[serde(default)]
    pub game_mode: Option<String>,
    #[serde(default)]
    pub capture_mode: String,
    /// Folder relative to the media root, forward slashes. Recomputed on load.
    #[serde(default)]
    pub rel_dir: String,
    #[serde(skip)]
    pub dir: PathBuf,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    pub id: String,
    pub session_id: String,
    /// match | session | highlight | manual | clip | screen | export | supercut | screenshot
    pub kind: String,
    pub title: String,
    pub file: String,
    #[serde(default)]
    pub thumb: Option<String>,
    pub created_at: DateTime<Local>,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub fps: f64,
    #[serde(default)]
    pub codec: String,
    /// Highlight and manual clips: where the clip starts in the match's recording, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_start: Option<f64>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub events: Vec<RecEvent>,
    /// Actions per second of video, index = second.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apm: Vec<u16>,
    #[serde(default)]
    pub source_id: Option<String>,
    /// Original file this recording was imported from (Outplayed or another library).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_from: Option<String>,
    /// Content fingerprint of the imported source (see `ledger`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_fingerprint: Option<String>,
    #[serde(default)]
    pub deleted_at: Option<DateTime<Local>>,
    /// Where a deleted recording came from, relative to the media root.
    #[serde(default)]
    pub original_dir: Option<String>,
    #[serde(default)]
    pub rel_dir: String,
    #[serde(skip)]
    pub dir: PathBuf,
}

impl Recording {
    pub fn path(&self) -> PathBuf {
        self.dir.join(&self.file)
    }

    pub fn sidecar(&self) -> PathBuf {
        sidecar_for(&self.dir, &self.file)
    }

    pub fn thumb_path(&self) -> Option<PathBuf> {
        self.thumb.as_ref().map(|t| self.dir.join(t))
    }
}

pub fn sidecar_for(dir: &Path, file: &str) -> PathBuf {
    let stem = Path::new(file).file_stem().and_then(|s| s.to_str()).unwrap_or(file);
    dir.join(format!("{stem}.mgr.json"))
}

/// ("Match ", "03", " supercut") for the names the app numbers: "Match 03 supercut", "Session 01",
/// "Screen recording 12".
fn numbered(name: &str) -> Option<(&'static str, &str, &str)> {
    ["Match ", "Session ", "Screen recording "].into_iter().find_map(|kind| {
        let after = name.strip_prefix(kind)?;
        let digits = after.chars().take_while(char::is_ascii_digit).count();
        let (n, rest) = after.split_at(digits);
        (digits >= 2 && (rest.is_empty() || rest.starts_with(' '))).then_some((kind, n, rest))
    })
}

/// "Match 03 (2)" -> "Match 03": the suffix `unique_file` adds to avoid a clash.
fn strip_copy_suffix(stem: &str) -> &str {
    match stem.rfind(" (") {
        Some(i) if stem.ends_with(')') && stem[i + 2..stem.len() - 1].chars().all(|c| c.is_ascii_digit()) && stem.len() > i + 3 => &stem[..i],
        _ => stem,
    }
}

pub fn thumb_name(file: &str) -> String {
    let stem = Path::new(file).file_stem().and_then(|s| s.to_str()).unwrap_or(file);
    format!("{stem}.thumb.jpg")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub sessions: Vec<Session>,
    pub recordings: Vec<Recording>,
}

#[derive(Default)]
struct Inner {
    sessions: HashMap<String, Session>,
    recordings: HashMap<String, Recording>,
}

pub struct Library {
    /// The main folder; `extra` are the other recording folders.
    root: RwLock<PathBuf>,
    extra: RwLock<Vec<PathBuf>>,
    /// The folders that were connected when the index was last built.
    loaded: RwLock<Vec<PathBuf>>,
    inner: RwLock<Inner>,
    /// Bumped by every change, so background checks can skip a library they have already seen.
    generation: AtomicU64,
}

fn rel(root: &Path, dir: &Path) -> String {
    dir.strip_prefix(root).unwrap_or(dir).to_string_lossy().replace('\\', "/")
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[derive(Default)]
pub(crate) struct StagedFiles {
    created: Vec<(PathBuf, bool)>,
    committed: bool,
}

impl StagedFiles {
    pub fn create_dir(&mut self, path: &Path) -> std::io::Result<()> {
        std::fs::create_dir(path)?;
        self.created.push((path.to_path_buf(), true));
        Ok(())
    }

    pub fn copy(&mut self, source: &Path, dest: &Path, link: bool) -> Result<()> {
        use std::fs;
        if link && fs::hard_link(source, dest).is_ok() {
            self.created.push((dest.to_path_buf(), false));
        } else {
            let mut output = fs::OpenOptions::new().write(true).create_new(true).open(dest)
                .with_context(|| format!("Creating {}", dest.display()))?;
            self.created.push((dest.to_path_buf(), false));
            std::io::copy(&mut fs::File::open(source)?, &mut output)?;
            output.sync_all()?;
        }
        Ok(())
    }

    pub fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for StagedFiles {
    fn drop(&mut self) {
        if !self.committed {
            for (path, is_dir) in self.created.iter().rev() {
                let result = if *is_dir { std::fs::remove_dir(path) } else { std::fs::remove_file(path) };
                if let Err(err) = result {
                    log::warn!("Could not clean up {}: {err}", path.display());
                }
            }
        }
    }
}

impl Library {
    pub fn new(root: PathBuf) -> Library {
        Library::with_folders(root, Vec::new())
    }

    pub fn with_folders(root: PathBuf, extra: Vec<PathBuf>) -> Library {
        let lib = Library { root: RwLock::new(root), extra: RwLock::new(extra), loaded: RwLock::default(), inner: RwLock::default(), generation: AtomicU64::new(0) };
        lib.reload();
        lib
    }

    /// The main folder and then the extra ones, connected or not.
    pub fn folders(&self) -> Vec<PathBuf> {
        std::iter::once(self.root()).chain(self.extra.read().iter().cloned()).collect()
    }

    pub fn connected(&self) -> Vec<PathBuf> {
        self.folders().into_iter().filter(|f| f.is_dir()).collect()
    }

    /// Folders that were not there when the index was built and are now; `None` when nothing
    /// was connected or disconnected since.
    pub fn reconnected(&self) -> Option<Vec<PathBuf>> {
        let now = self.connected();
        let loaded = self.loaded.read();
        (now != *loaded).then(|| now.into_iter().filter(|f| !loaded.contains(f)).collect())
    }

    /// The recording folder `path` lies in.
    pub fn folder_of(&self, path: &Path) -> PathBuf {
        self.folders().into_iter().find(|f| path.starts_with(f)).unwrap_or_else(|| self.root())
    }

    pub fn set_extra(&self, extra: Vec<PathBuf>) {
        *self.extra.write() = extra;
        self.reload();
    }

    pub fn root(&self) -> PathBuf {
        self.root.read().clone()
    }

    pub fn set_root(&self, root: PathBuf) {
        *self.root.write() = root;
        self.reload();
    }

    /// Rebuild the index from the sidecars on disk. A recording found in two folders (a backup)
    /// is taken from the earlier one; the other copy is left alone.
    pub fn reload(&self) {
        let root = self.root();
        // With other folders, a main folder that is gone stays gone: its drive is not there.
        if self.extra.read().is_empty() {
            let _ = std::fs::create_dir_all(&root);
        }
        let connected = self.connected();
        let mut inner = Inner::default();
        for folder in &connected {
            let found = Self::scan(folder);
            for (id, s) in found.sessions {
                inner.sessions.entry(id).or_insert(s);
            }
            for (id, r) in found.recordings {
                match inner.recordings.entry(id) {
                    std::collections::hash_map::Entry::Vacant(free) => {
                        free.insert(r);
                    }
                    std::collections::hash_map::Entry::Occupied(first) => {
                        log::warn!("{} is also at {}; only the first is used", r.path().display(), first.get().path().display());
                    }
                }
            }
        }
        *self.write() = inner;
        *self.loaded.write() = connected;
    }

    fn scan(root: &Path) -> Inner {
        let mut inner = Inner::default();
        let mut stack = vec![(root.to_path_buf(), 0u32)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if path.is_dir() {
                    if depth < 3 && name != ".cache" && name != "Projects" {
                        stack.push((path, depth + 1));
                    }
                } else if name == SESSION_FILE {
                    if let Some(mut s) = read_json::<Session>(&path) {
                        s.dir = dir.clone();
                        s.rel_dir = rel(root, &dir);
                        inner.sessions.insert(s.id.clone(), s);
                    }
                } else if name.ends_with(".mgr.json") {
                    if let Some(mut r) = read_json::<Recording>(&path) {
                        r.dir = dir.clone();
                        r.rel_dir = rel(root, &dir);
                        if r.path().exists() {
                            inner.recordings.insert(r.id.clone(), r);
                        }
                    }
                }
            }
        }
        inner
    }

    fn write(&self) -> parking_lot::RwLockWriteGuard<'_, Inner> {
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.inner.write()
    }

    /// Changes so far; equal values mean nothing changed in between.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    /// The sessions `keep` accepts, given each one's recordings. Only those are copied, unlike
    /// `snapshot`, so a periodic check costs little.
    pub fn sessions_where(&self, keep: impl Fn(&Session, &mut dyn Iterator<Item = &Recording>) -> bool) -> Vec<Session> {
        let inner = self.inner.read();
        inner.sessions.values().filter(|s| keep(s, &mut inner.recordings.values().filter(|r| r.session_id == s.id))).cloned().collect()
    }

    pub fn snapshot(&self) -> Snapshot {
        let inner = self.inner.read();
        let mut sessions: Vec<Session> = inner.sessions.values().cloned().collect();
        sessions.sort_by_key(|s| std::cmp::Reverse(s.started_at));
        let mut recordings: Vec<Recording> = inner.recordings.values().cloned().collect();
        recordings.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        Snapshot { sessions, recordings }
    }

    /// `snapshot` for the UI: a path in an extra folder starts with "@n/", which the media
    /// server reads.
    pub fn view(&self) -> Snapshot {
        let folders = self.folders();
        let mut v = self.snapshot();
        let mark = |dir: &Path, rel: &mut String| {
            if let Some(i) = folders.iter().skip(1).position(|f| dir.starts_with(f)) {
                *rel = format!("@{}/{rel}", i + 1);
            }
        };
        v.sessions.iter_mut().for_each(|s| mark(&s.dir, &mut s.rel_dir));
        v.recordings.iter_mut().for_each(|r| mark(&r.dir, &mut r.rel_dir));
        v
    }

    pub fn recording(&self, id: &str) -> Option<Recording> {
        self.inner.read().recordings.get(id).cloned()
    }

    pub fn session(&self, id: &str) -> Option<Session> {
        self.inner.read().sessions.get(id).cloned()
    }

    pub fn recordings_of(&self, session_id: &str) -> Vec<Recording> {
        let mut v: Vec<Recording> =
            self.inner.read().recordings.values().filter(|r| r.session_id == session_id && r.deleted_at.is_none()).cloned().collect();
        v.sort_by_key(|r| r.created_at);
        v
    }

    /// Next "Match NN" number for today.
    pub fn next_match_number(&self, game: &str) -> u32 {
        self.next_match_number_on(game, Local::now().date_naive())
    }

    pub fn next_match_number_on(&self, game: &str, day: chrono::NaiveDate) -> u32 {
        let n = self.inner.read().sessions.values().filter(|s| s.game == game && s.started_at.date_naive() == day).count();
        n as u32 + 1
    }

    /// Number a day's "Match NN" sessions 01, 02, ... in start order (imports can arrive out of order).
    /// Their recordings follow (see `sync_names`). Returns how many recordings were renamed.
    pub fn renumber_matches(&self, game: &str, day: chrono::NaiveDate) -> usize {
        // With a folder away, its matches are not counted: no number changes because of that.
        if self.connected().len() < self.folders().len() {
            return 0;
        }
        let is_auto = |t: &str| t.strip_prefix("Match ").is_some_and(|n| n.len() >= 2 && n.chars().all(|c| c.is_ascii_digit()));
        let mut day_sessions: Vec<Session> = self
            .inner
            .read()
            .sessions
            .values()
            .filter(|s| s.game == game && s.started_at.date_naive() == day && is_auto(&s.title))
            .cloned()
            .collect();
        day_sessions.sort_by_key(|s| s.started_at);
        let mut renamed = 0;
        for (i, mut s) in day_sessions.into_iter().enumerate() {
            let title = format!("Match {:02}", i + 1);
            if s.title != title {
                s.title = title;
                let _ = self.save_session(&s);
            }
            renamed += self.sync_session_names(&s);
        }
        renamed
    }

    /// `merge_multikills` for every recording (made before streaks were merged); returns how many
    /// recordings changed.
    pub fn merge_all_multikills(&self) -> usize {
        let recordings: Vec<Recording> = self.inner.read().recordings.values().cloned().collect();
        let mut changed = 0;
        for mut r in recordings {
            r.events.sort_by(|a, b| a.t.total_cmp(&b.t));
            if merge_multikills(&mut r.events) && self.save_recording(&mut r).is_ok() {
                changed += 1;
            }
        }
        changed
    }

    /// `sync_names` for every recording of a session; returns how many changed.
    fn sync_session_names(&self, s: &Session) -> usize {
        self.recordings_of(&s.id).iter().filter(|r| self.sync_names(s, r)).count()
    }

    /// Keep a recording's numbered name in step with its session: after "Match 02" became
    /// "Match 03", the recording "Match 02" / "Match 02 supercut" and its files ("Match 02.mp4",
    /// its thumbnail and sidecar) take the new number. Names the user chose and clips named after
    /// events ("Kill.mp4") are left alone. A file in use (playing, still being written) keeps its
    /// name until the next try. Returns whether anything changed.
    fn sync_names(&self, s: &Session, r: &Recording) -> bool {
        let mut next = r.clone();
        if let (Some((kind, n, rest)), Some((s_kind, s_n, ""))) = (numbered(&r.title), numbered(&s.title)) {
            if kind == s_kind && n != s_n {
                next.title = format!("{}{rest}", s.title);
            }
        }
        let stem = Path::new(&r.file).file_stem().and_then(|x| x.to_str()).unwrap_or_default();
        let wanted = crate::paths::sanitize(&next.title);
        // Only numbered names on both sides: a file the user named, or a recording they renamed, stays.
        let file_ok = numbered(stem).is_none() || numbered(&next.title).is_none() || strip_copy_suffix(stem) == wanted;
        if file_ok {
            return next.title != r.title && self.save_recording(&mut next).is_ok();
        }
        let ext = Path::new(&r.file).extension().and_then(|x| x.to_str()).unwrap_or("mp4");
        let free = |stem: &str| [format!("{stem}.{ext}"), thumb_name(stem), format!("{stem}.mgr.json")].iter().all(|f| !r.dir.join(f).exists());
        let Some(new_stem) = std::iter::once(wanted.clone()).chain((2..100).map(|k| format!("{wanted} ({k})"))).find(|x| free(x)) else { return false };
        next.file = format!("{new_stem}.{ext}");
        next.thumb = r.thumb.as_ref().map(|_| thumb_name(&next.file));
        // The new sidecar goes first: if anything stops halfway, a reload keeps whichever sidecar's
        // video exists, so the recording is never lost.
        if write_json(&next.sidecar(), &next).is_err() {
            return false;
        }
        if let Err(e) = std::fs::rename(r.path(), next.path()) {
            log::info!("{} keeps its name for now: {e}", r.path().display());
            let _ = std::fs::remove_file(next.sidecar());
            next.file = r.file.clone();
            next.thumb = r.thumb.clone();
            return next.title != r.title && self.save_recording(&mut next).is_ok();
        }
        if let (Some(old), Some(new)) = (r.thumb_path(), next.thumb_path()) {
            if std::fs::rename(old, new).is_err() {
                next.thumb = r.thumb.clone();
            }
        }
        let _ = std::fs::remove_file(r.sidecar());
        self.save_recording(&mut next).is_ok()
    }

    /// Results of matches converted from Outplayed, worked out again from their recordings with
    /// the rule of `import::match_result`. Imports before 2026-11-02 trusted Outplayed's win flag,
    /// which is wrong for most wins. Returns how many matches changed.
    pub fn repair_imported_results(&self) -> usize {
        let (sessions, recordings): (Vec<Session>, Vec<Recording>) = {
            let i = self.inner.read();
            (i.sessions.values().cloned().collect(), i.recordings.values().cloned().collect())
        };
        let mut changed = 0;
        for mut s in sessions.into_iter().filter(|s| s.game == crate::game::LOL_GAME) {
            let recs: Vec<&Recording> = recordings.iter().filter(|r| r.session_id == s.id).collect();
            // Converted from Outplayed: every video carries its source fingerprint. Our own
            // recordings get their result from the game itself and are left alone.
            // A result looked up in the League client's history is authoritative.
            if recs.is_empty() || !recs.iter().all(|r| r.source_fingerprint.is_some()) || s.result_source.is_some() {
                continue;
            }
            let won = s.result.as_deref() == Some("win") || recs.iter().any(|r| r.events.iter().any(|e| e.kind == "victory"));
            let full = recs.iter().any(|r| r.kind == "match" || r.kind == "session");
            let result = if won { Some("win") } else if full { Some("loss") } else { None };
            if s.result.as_deref() != result {
                s.result = result.map(String::from);
                if self.save_session(&s).is_ok() {
                    changed += 1;
                }
            }
        }
        changed
    }

    /// `renumber_matches` for every day that has sessions, then names in step for the rest
    /// (sessions, screen recordings). Returns how many recordings were renamed.
    pub fn renumber_all(&self) -> usize {
        let days: HashSet<(String, chrono::NaiveDate)> = self.inner.read().sessions.values().map(|s| (s.game.clone(), s.started_at.date_naive())).collect();
        let mut renamed: usize = days.into_iter().map(|(game, day)| self.renumber_matches(&game, day)).sum();
        let sessions: Vec<Session> = self.inner.read().sessions.values().filter(|s| !s.title.starts_with("Match ")).cloned().collect();
        for s in sessions {
            renamed += self.sync_session_names(&s);
        }
        renamed
    }

    pub fn create_session(&self, game: &str, title: &str, capture_mode: &str) -> Result<Session> {
        self.create_session_at(game, title, capture_mode, Local::now())
    }

    /// The "Video editor" session that collects exports or supercuts ("Exports", "Supercuts").
    pub fn editor_session(&self, title: &str, folder: &Path) -> Result<Session> {
        match self.sessions_where(|s, _| s.game == "Video editor" && s.title == title && s.dir.starts_with(folder)).into_iter().next() {
            Some(s) => Ok(s),
            None => self.create_session_in(folder, "Video editor", title, "export", Local::now()),
        }
    }

    /// Create a session dated `now` (imports use the original recording time).
    pub fn create_session_at(&self, game: &str, title: &str, capture_mode: &str, now: DateTime<Local>) -> Result<Session> {
        self.create_session_in(&self.root(), game, title, capture_mode, now)
    }

    /// `create_session_at` in one of the recording folders.
    pub fn create_session_in(&self, root: &Path, game: &str, title: &str, capture_mode: &str, now: DateTime<Local>) -> Result<Session> {
        let base = root.join(paths::sanitize(game)).join(now.format("%Y-%m-%d %H-%M-%S").to_string());
        let mut dir = base.clone();
        let mut n = 2;
        while dir.exists() {
            dir = PathBuf::from(format!("{} ({n})", base.display()));
            n += 1;
        }
        std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
        let s = Session {
            id: uuid::Uuid::new_v4().simple().to_string(),
            game: game.into(),
            title: title.into(),
            started_at: now,
            ended_at: None,
            champion: None,
            champion_key: None,
            kda: None,
            result: None,
            result_source: None,
            game_mode: None,
            capture_mode: capture_mode.into(),
            rel_dir: rel(root, &dir),
            dir,
        };
        self.save_session(&s)?;
        Ok(s)
    }

    pub fn save_session(&self, s: &Session) -> Result<()> {
        write_json(&s.dir.join(SESSION_FILE), s)?;
        self.write().sessions.insert(s.id.clone(), s.clone());
        Ok(())
    }

    /// Fill size/probe data and persist a new or changed recording.
    pub fn save_recording(&self, r: &mut Recording) -> Result<()> {
        r.rel_dir = rel(&self.folder_of(&r.dir), &r.dir);
        if let Ok(meta) = std::fs::metadata(r.path()) {
            r.size = meta.len();
        }
        write_json(&r.sidecar(), r)?;
        self.write().recordings.insert(r.id.clone(), r.clone());
        Ok(())
    }

    /// Register a finished media file: probe it, make a thumbnail, write its sidecar.
    #[allow(clippy::too_many_arguments)] // mirrors the sidecar fields one to one
    pub fn add_file(&self, session: &Session, kind: &str, title: &str, file: &Path, events: Vec<RecEvent>, apm: Vec<u16>, source_id: Option<String>) -> Result<Recording> {
        let probe = crate::ffmpeg::probe(file).unwrap_or_default();
        let name = file.file_name().and_then(|n| n.to_str()).context("bad file name")?.to_string();
        let dir = file.parent().context("no parent")?.to_path_buf();
        let thumb = thumb_name(&name);
        let at = if kind == "match" || kind == "session" { probe.duration * 0.3 } else { probe.duration * 0.5 };
        let has_thumb = crate::ffmpeg::thumbnail(file, at, probe.duration, &dir.join(&thumb)).is_ok();
        let mut r = Recording {
            id: uuid::Uuid::new_v4().simple().to_string(),
            session_id: session.id.clone(),
            kind: kind.into(),
            title: title.into(),
            file: name,
            thumb: has_thumb.then_some(thumb),
            created_at: Local::now(),
            duration: probe.duration,
            size: 0,
            width: probe.width,
            height: probe.height,
            fps: probe.fps,
            codec: probe.codec,
            match_start: None,
            favorite: kind == "export",
            events,
            apm,
            source_id,
            imported_from: None,
            source_fingerprint: None,
            deleted_at: None,
            original_dir: None,
            rel_dir: String::new(),
            dir,
        };
        self.save_recording(&mut r)?;
        Ok(r)
    }

    /// Original paths of everything already imported (live or soft-deleted), lowercased.
    pub fn imported_sources(&self) -> std::collections::HashSet<String> {
        self.inner.read().recordings.values().filter_map(|r| r.imported_from.as_ref().map(|p| p.to_lowercase())).collect()
    }

    pub fn has_session(&self, id: &str) -> bool {
        self.inner.read().sessions.contains_key(id)
    }

    /// Recordings imported before the ledger existed (no fingerprint yet).
    pub fn imported_without_fingerprint(&self) -> Vec<Recording> {
        self.inner.read().recordings.values().filter(|r| r.imported_from.is_some() && r.source_fingerprint.is_none()).cloned().collect()
    }

    pub fn has_recording(&self, id: &str) -> bool {
        self.inner.read().recordings.contains_key(id)
    }

    pub fn update<F: FnOnce(&mut Recording)>(&self, id: &str, f: F) -> Result<Recording> {
        let mut r = self.recording(id).context(crate::i18n::recording_not_found())?;
        f(&mut r);
        self.save_recording(&mut r)?;
        Ok(r)
    }

    fn files_of(r: &Recording) -> Vec<String> {
        let mut v = vec![r.file.clone()];
        if let Some(t) = &r.thumb {
            v.push(t.clone());
        }
        v.push(r.sidecar().file_name().unwrap().to_string_lossy().to_string());
        v
    }

    /// Move a recording and its metadata together, restoring any files moved before an error.
    fn relocate(&self, mut r: Recording, dest: &Path) -> Result<()> {
        std::fs::create_dir_all(dest)?;
        let source = r.dir.clone();
        let mut moved = Vec::new();
        let result = (|| {
            for f in Self::files_of(&r) {
                let from = source.join(&f);
                if r.thumb.as_ref() == Some(&f) && !from.try_exists()? {
                    continue;
                }
                let to = dest.join(&f);
                if to.try_exists()? {
                    bail!("Cannot move {}: destination already exists", to.display());
                }
                std::fs::rename(&from, &to).with_context(|| format!("Moving {}", from.display()))?;
                moved.push((from, to));
            }
            r.dir = dest.to_path_buf();
            self.save_recording(&mut r)
        })();
        if result.is_err() {
            for (from, to) in moved.into_iter().rev() {
                if let Err(err) = std::fs::rename(&to, &from) {
                    log::error!("Could not roll back {} to {}: {err}", to.display(), from.display());
                }
            }
        }
        result
    }

    /// A failed selection should not leave earlier recordings silently in the trash.
    pub fn soft_delete_batch(&self, ids: &[String]) -> Result<()> {
        let mut moved: Vec<&str> = Vec::new();
        for id in ids {
            match self.soft_delete(id) {
                Ok(true) => moved.push(id),
                Ok(false) => {}
                Err(err) => {
                    for id in moved.into_iter().rev() {
                        if let Err(restore) = self.restore(id) {
                            log::error!("Could not undo deletion of {id}: {restore:#}");
                        }
                    }
                    return Err(err);
                }
            }
        }
        Ok(())
    }

    /// Move files into "Recently Deleted". False means this recording was already there.
    pub fn soft_delete(&self, id: &str) -> Result<bool> {
        let mut r = self.recording(id).context(crate::i18n::recording_not_found())?;
        if r.deleted_at.is_some() {
            return Ok(false);
        }
        let root = self.folder_of(&r.dir);
        let dest = root.join(DELETED_DIR).join(&r.id);
        let session_id = r.session_id.clone();
        r.original_dir = Some(rel(&root, &r.dir));
        r.deleted_at = Some(Local::now());
        if let Err(err) = self.relocate(r, &dest) {
            let _ = std::fs::remove_dir(&dest);
            return Err(err);
        }
        self.prune_empty_session(&session_id, None);
        Ok(true)
    }

    pub fn restore(&self, id: &str) -> Result<()> {
        let mut r = self.recording(id).context(crate::i18n::recording_not_found())?;
        let Some(orig) = r.original_dir.take() else { return Ok(()) };
        let root = self.folder_of(&r.dir);
        let dest = root.join(&orig);
        let old_dir = r.dir.clone();
        let session_id = r.session_id.clone();
        r.deleted_at = None;
        self.relocate(r, &dest)?;
        let _ = std::fs::remove_dir(&old_dir);
        // Bring the session back too if it was pruned.
        if self.session(&session_id).is_none() {
            if let Some(mut s) = read_json::<Session>(&dest.join(SESSION_FILE)) {
                s.dir = dest.clone();
                s.rel_dir = rel(&root, &dest);
                self.write().sessions.insert(s.id.clone(), s);
            }
        }
        Ok(())
    }

    /// Permanently delete a recording's files.
    pub fn purge(&self, id: &str) -> Result<()> {
        let r = self.recording(id).context(crate::i18n::recording_not_found())?;
        for f in Self::files_of(&r) {
            let path = r.dir.join(f);
            if let Err(err) = std::fs::remove_file(&path) {
                if err.kind() != std::io::ErrorKind::NotFound {
                    return Err(err).with_context(|| format!("Deleting {}", path.display()));
                }
            }
        }
        if r.deleted_at.is_some() {
            let _ = std::fs::remove_dir(&r.dir);
        }
        self.write().recordings.remove(id);
        crate::platform::count_deleted(&r.path(), r.size);
        let original = r.original_dir.as_deref().map(|d| self.folder_of(&r.dir).join(d));
        self.prune_empty_session(&r.session_id, original);
        Ok(())
    }

    /// Hide sessions that have no live recordings left (their folder stays for restores).
    fn prune_empty_session(&self, session_id: &str, original_dir: Option<PathBuf>) {
        if !self.recordings_of(session_id).is_empty() {
            return;
        }
        let mut inner = self.write();
        let session = inner.sessions.remove(session_id);
        if !inner.recordings.values().any(|r| r.session_id == session_id) {
            if let Some(dir) = session.map(|s| s.dir).or(original_dir) {
                let _ = std::fs::remove_file(dir.join(SESSION_FILE));
                let _ = std::fs::remove_dir(&dir);
            }
        }
    }

    /// Permanently delete soft-deleted recordings older than `days`.
    pub fn purge_expired(&self, days: u32) -> usize {
        let cutoff = Local::now() - chrono::Duration::days(days as i64);
        let expired: Vec<String> = self
            .inner
            .read()
            .recordings
            .values()
            .filter(|r| r.deleted_at.is_some_and(|d| d < cutoff))
            .map(|r| r.id.clone())
            .collect();
        expired.iter().filter(|id| match self.purge(id) {
            Ok(()) => true,
            Err(err) => {
                log::warn!("Could not purge an expired recording: {err:#}");
                false
            }
        }).count()
    }

    pub fn total_size(&self) -> u64 {
        self.inner.read().recordings.values().filter(|r| r.deleted_at.is_none()).map(|r| r.size).sum()
    }

    /// Move the oldest non-favorite recordings to Recently deleted until the library fits in `limit` bytes.
    /// `protected` ids (used by protected editor projects) are skipped.
    pub fn enforce_limit(&self, limit: u64, protected: &[String]) -> usize {
        let mut total = self.total_size();
        if total <= limit {
            return 0;
        }
        let mut candidates: Vec<Recording> = self
            .inner
            .read()
            .recordings
            .values()
            .filter(|r| r.deleted_at.is_none() && !r.favorite && !protected.contains(&r.id))
            .cloned()
            .collect();
        candidates.sort_by_key(|r| self.played_at(r));
        let mut n = 0;
        for r in candidates {
            if total <= limit {
                break;
            }
            if matches!(self.soft_delete(&r.id), Ok(true)) {
                total = total.saturating_sub(r.size);
                n += 1;
            }
        }
        n
    }

    /// When the recorded game was played: its session's start (imports keep the original
    /// date), falling back to the file's creation time.
    fn played_at(&self, r: &Recording) -> DateTime<Local> {
        self.inner.read().sessions.get(&r.session_id).map(|s| s.started_at).unwrap_or(r.created_at)
    }

    /// Move recordings of matches played more than `days` ago to Recently deleted.
    /// Favorites and `protected` ids (protected editor projects) are kept.
    pub fn enforce_age(&self, days: u32, protected: &[String]) -> usize {
        let cutoff = Local::now() - chrono::Duration::days(days as i64);
        let live: Vec<Recording> =
            self.inner.read().recordings.values().filter(|r| r.deleted_at.is_none() && !r.favorite && !protected.contains(&r.id)).cloned().collect();
        let old: Vec<String> = live.into_iter().filter(|r| self.played_at(r) < cutoff).map(|r| r.id).collect();
        old.iter().filter(|id| matches!(self.soft_delete(id), Ok(true))).count()
    }

    /// Finalize recordings left as `.part.mp4` by a crash or power loss. The fragmented file is
    /// playable up to the last complete fragment; it becomes a normal recording (without events).
    pub fn recover_partials(&self) -> usize {
        self.recover_partials_with(&self.connected(), crate::space::free)
    }

    /// `recover_partials` in `folders` only.
    pub fn recover_partials_in(&self, folders: &[PathBuf]) -> usize {
        self.recover_partials_with(folders, crate::space::free)
    }

    fn recover_partials_with(&self, folders: &[PathBuf], free: impl Fn(&Path) -> Option<u64>) -> usize {
        let mut found = Vec::new();
        let mut stack: Vec<(PathBuf, u32)> = folders.iter().map(|f| (f.clone(), 0)).collect();
        while let Some((dir, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if p.is_dir() && depth < 3 && name != DELETED_DIR && name != ".cache" {
                    stack.push((p, depth + 1));
                } else if name.ends_with(".part.mp4") {
                    found.push(p);
                } else if name.starts_with("buffer-") && name.ends_with(".tmp") && dir.file_name().is_some_and(|d| d == ".buffer") {
                    // A disk replay buffer a crash left behind.
                    let _ = std::fs::remove_file(&p);
                } else if name.ends_with(crate::import::PARTIAL_EXT) {
                    // An import conversion that never finished; the import redoes it.
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        let mut n = 0;
        for part in found {
            let dir = part.parent().unwrap().to_path_buf();
            let Some(mut session) = read_json::<Session>(&dir.join(SESSION_FILE)) else {
                log::warn!("missing session metadata for {}", part.display());
                continue;
            };
            session.dir = dir.clone();
            let stem = part.file_name().unwrap().to_string_lossy().trim_end_matches(".part.mp4").to_string();
            let fin = paths::unique_file(&dir, &stem, "mp4");
            // The same rule as at the end of a recording: without room for a second copy the
            // fragmented file is kept as it is.
            let rewritten = match crate::capture::finalize(&part, &fin, free(&dir)) {
                Ok(done) => done,
                Err(err) => {
                    log::warn!("could not recover {}: {err:#}", part.display());
                    continue;
                }
            };
            if !rewritten && std::fs::rename(&part, &fin).is_err() {
                log::warn!("could not recover {}", part.display());
                continue;
            }
            let kind = if session.capture_mode == "session" { "session" } else if session.capture_mode == "screen" { "screen" } else { "match" };
            if self.add_file(&session, kind, &stem, &fin, vec![], vec![], None).is_ok() {
                if rewritten {
                    let _ = std::fs::remove_file(&part);
                }
                self.write().sessions.insert(session.id.clone(), session);
                log::info!("recovered {}", fin.display());
                n += 1;
            } else if rewritten {
                let _ = std::fs::remove_file(&fin);
            } else {
                // The only copy: put it back for the next start.
                let _ = std::fs::rename(&fin, &part);
            }
        }
        // Sessions that never produced anything (crash before the first frame).
        let empty: Vec<Session> = {
            let inner = self.inner.read();
            inner.sessions.values().filter(|s| !inner.recordings.values().any(|r| r.session_id == s.id)).cloned().collect()
        };
        for s in empty {
            self.discard_empty_session(&s);
        }
        n
    }

    /// A capture can have media but no sidecar if the final save failed.
    pub fn discard_empty_session(&self, session: &Session) -> bool {
        let dir = &session.dir;
        let Ok(mut files) = std::fs::read_dir(dir) else { return false };
        if !files.all(|entry| entry.is_ok_and(|e| e.file_name() == SESSION_FILE || e.file_name() == ".buffer")) {
            return false;
        }
        if let Err(err) = std::fs::remove_dir(dir.join(".buffer")) {
            if err.kind() != std::io::ErrorKind::NotFound {
                return false;
            }
        }
        if std::fs::remove_file(dir.join(SESSION_FILE)).is_err() {
            return false;
        }
        let _ = std::fs::remove_dir(dir);
        self.write().sessions.remove(&session.id);
        true
    }

    pub fn ensure_not_protected(&self, id: &str, protected: &[String]) -> Result<()> {
        if protected.iter().any(|p| p == id) {
            bail!(tr!("This video is used by a protected editor project. Turn off \"Protect project videos\" in that project to delete it.",
                zh: "这个视频被一个受保护的剪辑项目使用。要删除它，请先在该项目中关闭“保护项目视频”。", tw: "這個影片被一個受保護的編輯專案使用。要刪除它，請先在該專案中關閉「保護專案影片」。",
                es: "Este vídeo lo usa un proyecto protegido del editor. Desactiva \"Proteger los vídeos del proyecto\" en ese proyecto para eliminarlo.", fr: "Cette vidéo est utilisée par un projet protégé de l'éditeur. Désactivez « Protéger les vidéos du projet » dans ce projet pour la supprimer.",
                ja: "このビデオは保護されたエディタープロジェクトで使われています。削除するには、そのプロジェクトで「プロジェクトのビデオを保護」をオフにしてください。", ko: "이 동영상은 보호된 편집기 프로젝트에서 사용 중입니다. 삭제하려면 그 프로젝트에서 \"프로젝트 동영상 보호\"를 끄세요.", ru: "Это видео используется в защищённом проекте редактора. Чтобы удалить его, отключите «Защитить видео проекта» в этом проекте."));
        }
        Ok(())
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finishing_an_import_or_failed_capture_preserves_unindexed_game_video() {
        let root = std::env::temp_dir().join(format!("mgr-active-{}", uuid::Uuid::new_v4().simple()));
        let lib = Library::new(root.clone());
        let game = lib.create_session("Teamfight Tactics", "Match 01", "match").unwrap();
        let import = lib.create_session("League of Legends", "Match 01", "match").unwrap();
        let partial = game.dir.join("Match 01.part.mp4");
        std::fs::write(&partial, b"active").unwrap();
        assert!(lib.discard_empty_session(&import));
        assert!(!lib.discard_empty_session(&game));
        let saved = game.dir.join("Match 01.mp4");
        std::fs::rename(partial, &saved).unwrap();
        assert!(!lib.discard_empty_session(&game));
        assert_eq!(std::fs::read(saved).unwrap(), b"active");
        assert!(game.dir.join(SESSION_FILE).exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_without_room_keeps_the_fragmented_file() {
        let root = std::env::temp_dir().join(format!("mgr-noroom-{}", uuid::Uuid::new_v4().simple()));
        let lib = Library::new(root.clone());
        let s = lib.create_session(crate::game::LOL_GAME, "Match 01", "match").unwrap();
        std::fs::write(s.dir.join("Match 01.part.mp4"), b"fragments").unwrap();
        assert_eq!(lib.recover_partials_with(std::slice::from_ref(&root), |_| Some(0)), 1);
        assert!(!s.dir.join("Match 01.part.mp4").exists());
        assert_eq!(std::fs::read(s.dir.join("Match 01.mp4")).unwrap(), b"fragments", "not rewritten");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_crashed_highlights_match_keeps_its_clips_and_loses_only_its_disk_buffer() {
        let root = std::env::temp_dir().join(format!("mgr-crash-{}", uuid::Uuid::new_v4().simple()));
        let lib = Library::new(root.clone());
        let mut s = lib.create_session(crate::game::LOL_GAME, "Match 01", "highlights").unwrap();
        s.champion_key = Some("Ahri".into());
        lib.save_session(&s).unwrap();
        // A sidecar from before `matchStart` existed.
        std::fs::write(s.dir.join("Kill.mp4"), b"clip").unwrap();
        std::fs::write(s.dir.join("Kill.mgr.json"), serde_json::json!({
            "id": "k", "sessionId": s.id, "kind": "highlight", "title": "Kill", "file": "Kill.mp4", "createdAt": Local::now(),
        }).to_string()).unwrap();
        let buffer = s.dir.join(".buffer");
        std::fs::create_dir_all(&buffer).unwrap();
        for f in ["buffer-1.tmp", "other.tmp", "buffer-note.txt"] {
            std::fs::write(buffer.join(f), b"x").unwrap();
        }
        std::fs::write(s.dir.join("buffer-outside.tmp"), b"x").unwrap();
        let lib = Library::new(root.clone());
        assert_eq!(lib.recover_partials(), 0);
        assert!(!buffer.join("buffer-1.tmp").exists());
        for kept in [buffer.join("other.tmp"), buffer.join("buffer-note.txt"), s.dir.join("buffer-outside.tmp"), s.dir.join("Kill.mp4")] {
            assert!(kept.exists(), "{}", kept.display());
        }
        assert_eq!(lib.session(&s.id).unwrap().champion_key.as_deref(), Some("Ahri"));
        assert_eq!(lib.recording("k").unwrap().match_start, None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tft_and_league_matches_have_separate_numbers_and_results() {
        let root = std::env::temp_dir().join(format!("mgr-games-{}", uuid::Uuid::new_v4().simple()));
        let lib = Library::new(root.clone());
        let at = Local::now();
        let mut ids = Vec::new();
        for game in ["Teamfight Tactics", crate::game::LOL_GAME] {
            assert_eq!(lib.next_match_number_on(game, at.date_naive()), 1);
            let s = lib.create_session_at(game, "Match 01", "match", at).unwrap();
            let mut r: Recording = serde_json::from_value(serde_json::json!({
                "id": s.id, "sessionId": s.id, "kind": "match", "title": s.title,
                "file": "Match 01.mp4", "createdAt": at, "sourceFingerprint": "imported",
            })).unwrap();
            r.dir = s.dir.clone();
            std::fs::write(r.path(), b"video").unwrap();
            lib.save_recording(&mut r).unwrap();
            ids.push(s.id);
        }
        let lib = Library::new(root.clone());
        assert_eq!(lib.repair_imported_results(), 1);
        assert!(lib.session(&ids[0]).unwrap().result.is_none());
        assert_eq!(lib.session(&ids[1]).unwrap().result.as_deref(), Some("loss"));
        assert_eq!(lib.next_match_number_on("Teamfight Tactics", at.date_naive()), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn kill(t: f64) -> RecEvent {
        RecEvent { t, kind: "kill".into(), label: "Killed X".into(), before: 12.0, after: 8.0, champion: Some("Ahri".into()), ..Default::default() }
    }

    fn multi(t: f64, n: u8) -> RecEvent {
        RecEvent { t, kind: "multikill".into(), label: "Double Kill".into(), multi: Some(n), before: 12.0, after: 8.0, ..Default::default() }
    }

    /// The real 2026-11-02 match: kill 318.4, Double Kill 324.6 (which took the second kill).
    #[test]
    fn a_double_kill_is_one_event() {
        let mut ev = vec![kill(211.4), kill(318.4), multi(324.6, 2), kill(397.1)];
        assert!(merge_multikills(&mut ev));
        let ts: Vec<(f64, &str)> = ev.iter().map(|e| (e.t, e.kind.as_str())).collect();
        assert_eq!(ts, [(211.4, "kill"), (318.4, "multikill"), (397.1, "kill")]);
        let d = &ev[1];
        assert!((d.span.unwrap() - 6.2).abs() < 1e-9);
        assert!((d.after - (8.0 + 6.2)).abs() < 1e-9, "the clip reaches past the last kill");
        assert!(d.champion.is_none());
        assert!(!merge_multikills(&mut ev), "running again changes nothing");
    }

    /// A triple: kill, Double Kill (took kill 2), Triple Kill (took kill 3). Deaths and assists in
    /// between stay.
    #[test]
    fn a_triple_takes_the_double_and_the_first_kill() {
        let mut ev = vec![kill(100.0), RecEvent { t: 101.0, kind: "assist".into(), ..Default::default() }, multi(104.0, 2), multi(110.0, 3)];
        merge_multikills(&mut ev);
        let kinds: Vec<&str> = ev.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, ["multikill", "assist"]);
        assert_eq!((ev[0].t, ev[0].multi, ev[0].span), (100.0, Some(3), Some(10.0)));
    }

    /// Kills of an earlier streak are left alone, and a recording that starts mid-streak keeps
    /// what it has.
    #[test]
    fn other_streaks_stay_apart() {
        let mut ev = vec![multi(50.0, 2), kill(60.0), multi(66.0, 2)];
        ev[0].span = Some(4.0);
        merge_multikills(&mut ev);
        let ts: Vec<f64> = ev.iter().map(|e| e.t).collect();
        assert_eq!(ts, [50.0, 60.0]);
        let mut mid = vec![multi(5.0, 3)];
        merge_multikills(&mut mid);
        assert_eq!((mid[0].t, mid[0].span), (5.0, Some(0.0)));
    }

    #[test]
    fn numbered_names() {
        assert_eq!(numbered("Match 03 supercut"), Some(("Match ", "03", " supercut")));
        assert_eq!(numbered("Screen recording 12"), Some(("Screen recording ", "12", "")));
        assert_eq!(numbered("Match against Bob"), None);
        assert_eq!(numbered("Match 3"), None);
        assert_eq!(strip_copy_suffix("Match 03 (2)"), "Match 03");
        assert_eq!(strip_copy_suffix("Match 03"), "Match 03");
    }

    /// A day renumbered from "Match 02" to "Match 03": the match video, its supercut and their
    /// thumbnails and sidecars take the new number; event clips and user-chosen names stay.
    #[test]
    fn files_follow_the_match_number() {
        let root = std::env::temp_dir().join(format!("mgr-names-{}", uuid::Uuid::new_v4().simple()));
        let dir = root.join("League of Legends").join("2026-10-31 22-32-29");
        std::fs::create_dir_all(&dir).unwrap();
        let session = serde_json::json!({
            "id": "s1", "game": "League of Legends", "title": "Match 02", "startedAt": "2026-10-31T22:32:29-04:00", "captureMode": "match",
        });
        std::fs::write(dir.join(SESSION_FILE), session.to_string()).unwrap();
        let rec = |id: &str, title: &str, file: &str| {
            std::fs::write(dir.join(file), b"video").unwrap();
            std::fs::write(dir.join(thumb_name(file)), b"jpg").unwrap();
            let r = serde_json::json!({
                "id": id, "sessionId": "s1", "kind": "match", "title": title, "file": file, "thumb": thumb_name(file),
                "createdAt": "2026-10-31T22:52:36-04:00",
            });
            std::fs::write(sidecar_for(&dir, file), r.to_string()).unwrap();
        };
        rec("a", "Match 02", "Match 02.mp4");
        rec("b", "Match 02 supercut", "Match 02 supercut.mp4");
        rec("c", "Kill", "Kill.mp4");
        rec("d", "Pentakill vs Bob", "Match 02 (2).mp4");
        // An earlier match that day, recorded after the app restarted: this one becomes Match 03.
        let earlier = root.join("League of Legends").join("2026-10-31 22-03-05");
        std::fs::create_dir_all(&earlier).unwrap();
        let s0 = serde_json::json!({
            "id": "s0", "game": "League of Legends", "title": "Match 01", "startedAt": "2026-10-31T22:03:05-04:00", "captureMode": "match",
        });
        std::fs::write(earlier.join(SESSION_FILE), s0.to_string()).unwrap();
        let other = serde_json::json!({
            "id": "s9", "game": "League of Legends", "title": "Match 01", "startedAt": "2026-10-31T22:19:23-04:00", "captureMode": "match",
        });
        let mid = root.join("League of Legends").join("2026-10-31 22-19-23");
        std::fs::create_dir_all(&mid).unwrap();
        std::fs::write(mid.join(SESSION_FILE), other.to_string()).unwrap();

        let lib = Library::new(root.clone());
        let renamed = lib.renumber_all();
        let titles: HashMap<String, (String, String)> = lib.snapshot().recordings.into_iter().map(|r| (r.id, (r.title, r.file))).collect();
        assert_eq!(titles["a"], ("Match 03".into(), "Match 03.mp4".into()));
        assert_eq!(titles["b"], ("Match 03 supercut".into(), "Match 03 supercut.mp4".into()));
        assert_eq!(titles["c"], ("Kill".into(), "Kill.mp4".into()));
        assert_eq!(titles["d"], ("Pentakill vs Bob".into(), "Match 02 (2).mp4".into()));
        assert_eq!(renamed, 2);
        for f in ["Match 03.mp4", "Match 03.thumb.jpg", "Match 03.mgr.json", "Match 03 supercut.mp4", "Kill.mp4"] {
            assert!(dir.join(f).exists(), "{f} missing");
        }
        for f in ["Match 02.mp4", "Match 02.thumb.jpg", "Match 02.mgr.json", "Match 02 supercut.mgr.json"] {
            assert!(!dir.join(f).exists(), "{f} left behind");
        }
        // Survives a restart: the index rebuilt from disk agrees.
        let again = Library::new(root.clone());
        assert_eq!(again.recording("a").unwrap().file, "Match 03.mp4");
        assert_eq!(again.renumber_all(), 0);
        let _ = std::fs::remove_dir_all(root);
    }

    /// A video another program holds open without delete sharing (a media player, Explorer's
    /// preview) cannot be renamed: it keeps its name, its recording stays intact, and the next try
    /// renames it once it is closed. (The app's own media server shares delete, so playing a video
    /// in the app never blocks this.) Windows only: other systems do not lock open files.
    #[cfg(windows)]
    #[test]
    fn a_file_in_use_waits() {
        let root = std::env::temp_dir().join(format!("mgr-names-{}", uuid::Uuid::new_v4().simple()));
        let dir = root.join("League of Legends").join("2026-10-31 22-32-29");
        std::fs::create_dir_all(&dir).unwrap();
        let session = serde_json::json!({
            "id": "s1", "game": "League of Legends", "title": "Match 01", "startedAt": "2026-10-31T22:32:29-04:00", "captureMode": "match",
        });
        std::fs::write(dir.join(SESSION_FILE), session.to_string()).unwrap();
        std::fs::write(dir.join("Match 02.mp4"), b"video").unwrap();
        let r = serde_json::json!({ "id": "a", "sessionId": "s1", "kind": "match", "title": "Match 02", "file": "Match 02.mp4", "createdAt": "2026-10-31T22:52:36-04:00" });
        std::fs::write(dir.join("Match 02.mgr.json"), r.to_string()).unwrap();

        let lib = Library::new(root.clone());
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        let open = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(dir.join("Match 02.mp4")).unwrap();
        lib.renumber_all();
        let r = lib.recording("a").unwrap();
        assert_eq!((r.title.as_str(), r.file.as_str()), ("Match 01", "Match 02.mp4"));
        assert!(dir.join("Match 02.mgr.json").exists() && !dir.join("Match 01.mgr.json").exists());
        assert_eq!(Library::new(root.clone()).recording("a").unwrap().title, "Match 01");
        drop(open);
        assert_eq!(lib.renumber_all(), 1);
        assert_eq!(lib.recording("a").unwrap().file, "Match 01.mp4");
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(windows)]
    #[test]
    fn locked_media_keeps_its_library_state() {
        use std::fs::OpenOptions;
        use std::os::windows::fs::OpenOptionsExt;

        let root = std::env::temp_dir().join(format!("mgr-trash-{}", uuid::Uuid::new_v4().simple()));
        let lib = Library::new(root.clone());
        let session = lib.create_session("League of Legends", "Match 01", "match").unwrap();
        let file = session.dir.join("Match 01.mp4");
        std::fs::write(&file, b"original video").unwrap();
        let mut r: Recording = serde_json::from_value(serde_json::json!({
            "id": "locked", "sessionId": session.id, "kind": "match", "title": "Match 01",
            "file": "Match 01.mp4", "thumb": "Match 01.thumb.jpg", "createdAt": session.started_at,
        })).unwrap();
        r.dir = session.dir.clone();
        std::fs::write(r.thumb_path().unwrap(), b"thumbnail").unwrap();
        lib.save_recording(&mut r).unwrap();

        let lock = |file: &Path| OpenOptions::new().read(true).share_mode(1).open(file).unwrap();
        let open = lock(&file);
        let rejected = lib.soft_delete(&r.id).is_err();
        let mut clip = Recording { id: "clip".into(), file: "clip.mp4".into(), thumb: None, ..r.clone() };
        std::fs::write(clip.path(), b"second video").unwrap();
        lib.save_recording(&mut clip).unwrap();
        assert!(lib.soft_delete_batch(&[clip.id.clone(), r.id.clone()]).is_err());
        assert!(Library::new(root.clone()).recording(&clip.id).unwrap().deleted_at.is_none());
        assert_eq!(std::fs::read(clip.path()).unwrap(), b"second video");
        lib.soft_delete(&clip.id).unwrap();
        assert!(lib.soft_delete_batch(&[clip.id.clone(), r.id.clone()]).is_err());
        assert!(lib.recording(&clip.id).unwrap().deleted_at.is_some());
        lib.purge(&clip.id).unwrap();
        drop(open);
        let still_live = Library::new(root.clone()).recording(&r.id).is_some_and(|r| r.deleted_at.is_none());
        if !rejected || !still_live {
            std::fs::remove_dir_all(&root).unwrap();
        }
        assert!(rejected && still_live, "delete rejected={rejected}, recording still live after reload={still_live}");

        let open = lock(&r.sidecar());
        assert!(lib.soft_delete(&r.id).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"original video");
        assert!(r.thumb_path().unwrap().exists());
        drop(open);

        lib.soft_delete(&r.id).unwrap();
        let deleted = lib.recording(&r.id).unwrap();
        assert!(deleted.deleted_at.is_some() && !file.exists());
        let open = lock(&deleted.path());
        assert!(lib.restore(&r.id).is_err());
        assert!(lib.purge(&r.id).is_err());
        assert_eq!(lib.purge_expired(0), 0);
        let reopened = Library::new(root.clone()).recording(&r.id).unwrap();
        assert!(reopened.deleted_at.is_some());
        assert_eq!(std::fs::read(reopened.path()).unwrap(), b"original video");
        drop(open);

        std::fs::write(&file, b"conflicting file").unwrap();
        assert!(lib.restore(&r.id).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"conflicting file");
        assert!(deleted.path().exists());
        std::fs::remove_file(&file).unwrap();

        lib.restore(&r.id).unwrap();
        let restored = Library::new(root.clone()).recording(&r.id).unwrap();
        assert!(restored.deleted_at.is_none());
        assert_eq!(restored.path(), file);
        assert_eq!(std::fs::read(restored.thumb_path().unwrap()).unwrap(), b"thumbnail");
        lib.soft_delete(&r.id).unwrap();
        assert_eq!(lib.purge_expired(0), 1);
        assert!(Library::new(root.clone()).recording(&r.id).is_none());
        assert!(!session.dir.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
