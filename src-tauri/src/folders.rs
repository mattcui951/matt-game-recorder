//! Several recording folders: the order they are used in, which one takes the next file, and what
//! there is room for over all of them. With one folder everything is as it was.

use crate::core::Core;
use crate::library::Snapshot;
use crate::settings::{Settings, Storage};
use crate::space::{self, Figures};
use chrono::{DateTime, Local};
use std::path::{Path, PathBuf};

/// The configured folders in library order: the main folder, then the extra ones.
pub fn all(s: &Storage) -> Vec<PathBuf> {
    std::iter::once(&s.media_folder).chain(&s.extra_folders).map(PathBuf::from).collect()
}

/// The order of use: "record here first", the main folder, the others.
pub fn in_order(s: &Storage) -> Vec<PathBuf> {
    let mut v = all(s);
    if let Some(i) = v.iter().position(|f| f.as_os_str() == s.record_first.as_str()) {
        let first = v.remove(i);
        v.insert(0, first);
    }
    v
}

/// Whether a file can be saved in `dir`, which is never made for this.
pub fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".mgr-write-{}", uuid::Uuid::new_v4().simple()));
    let ok = std::fs::write(&probe, b"x").is_ok();
    let _ = std::fs::remove_file(probe);
    ok
}

/// `a` is `b`, holds it or lies inside it.
pub fn overlaps(a: &Path, b: &Path) -> bool {
    let fold = |p: PathBuf| if cfg!(windows) { PathBuf::from(p.to_string_lossy().to_lowercase()) } else { p };
    let related = |a: PathBuf, b: PathBuf| a.starts_with(&b) || b.starts_with(&a);
    related(fold(a.to_path_buf()), fold(b.to_path_buf())) || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if related(fold(a.clone()), fold(b.clone())))
}

/// Whether `path` is `folder` or lies inside it.
pub fn inside(path: &Path, folder: &Path) -> bool {
    let fold = |p: &Path| if cfg!(windows) { PathBuf::from(p.to_string_lossy().to_lowercase()) } else { p.to_path_buf() };
    fold(path).starts_with(fold(folder)) || matches!((path.canonicalize(), folder.canonicalize()), (Ok(p), Ok(f)) if fold(&p).starts_with(fold(&f)))
}

/// What the choice of a folder depends on.
pub struct Candidate {
    /// Matches there is room for; none when unknown, which stops nothing.
    pub left: Option<u64>,
    pub free: Option<u64>,
    /// When the oldest match automatic deletion could remove was played.
    pub oldest: Option<DateTime<Local>>,
    /// Whether a recording could start there now.
    pub ready: bool,
}

/// The first folder with room for 2 matches where a recording can start; with none, the one
/// holding the oldest deletable match; with none of that either, the one with the most room.
pub fn choose(c: &[Candidate]) -> usize {
    c.iter()
        .position(|c| c.ready && c.left.is_none_or(|n| n >= 2))
        .or_else(|| (0..c.len()).filter(|&i| c[i].oldest.is_some()).min_by_key(|&i| c[i].oldest))
        .or_else(|| (0..c.len()).rev().max_by_key(|&i| c[i].free))
        .unwrap_or(0)
}

/// `choose` over `folders`, measured with `free`. `protected` is given when old matches may be
/// deleted; `mode` and `after_stop` are those of the recording that is to start.
#[allow(clippy::too_many_arguments)] // what the figures and the deletion plan depend on
pub fn pick(all: &Snapshot, settings: &Settings, folders: &[PathBuf], protected: Option<&[String]>, running: Option<&str>, mode: Option<&str>, after_stop: bool, free: impl Fn(&Path) -> Option<u64>) -> usize {
    if folders.len() < 2 {
        return 0;
    }
    let want = space::Want::next(settings, &all.sessions, mode);
    let candidates: Vec<Candidate> = folders
        .iter()
        .map(|folder| {
            let have = free(folder);
            let now = space::figures(&all.sessions, &all.recordings, &want, have, settings.storage.low_space_matches);
            // A folder where deleting would not be worthwhile has no plan.
            let oldest = protected
                .and_then(|p| space::plan(all, folder, &now, have?, p, running, after_stop))
                .and_then(|(found, _)| found.iter().filter_map(|r| all.sessions.iter().find(|s| s.id == r.session_id).map(|s| s.started_at).or(Some(r.created_at))).min());
            Candidate { left: now.left, free: have, oldest, ready: space::may_start(have, after_stop.then_some(now.full_match)) }
        })
        .collect();
    choose(&candidates)
}

/// Each drive once.
pub fn once_per_drive<T: Copy>(folders: &[(PathBuf, T)]) -> Vec<T> {
    once_by(folders, crate::platform::drive_key)
}

fn once_by<T: Copy>(folders: &[(PathBuf, T)], drive: impl Fn(&Path) -> String) -> Vec<T> {
    let mut seen = std::collections::HashSet::new();
    folders.iter().filter(|(f, _)| seen.insert(drive(f))).map(|(_, v)| *v).collect()
}

/// The folders of `order` a file can be saved in; the main one when none can. One folder is
/// used as it is.
pub fn usable(mut order: Vec<PathBuf>, main: PathBuf) -> Vec<PathBuf> {
    if order.len() > 1 {
        order.retain(|f| writable(f));
    }
    if order.is_empty() {
        order.push(main);
    }
    order
}

/// Matches there is room for over all connected folders.
pub fn total_left(folders: &[(PathBuf, Option<u64>)]) -> Option<u64> {
    once_per_drive(folders).into_iter().flatten().reduce(|a, b| a + b)
}

/// Where the library stands: the folder the next match goes to, and the room over all of them.
pub struct Overall {
    pub next: PathBuf,
    /// Figures of `next`.
    pub now: Figures,
    pub left: Option<u64>,
    pub level: space::Level,
}

impl Core {
    /// Connected folders a new file can go to, in order of use. One folder is used as it is.
    pub fn usable_folders(&self) -> Vec<PathBuf> {
        usable(in_order(&self.settings().storage), self.library.root())
    }

    /// The folder a new match, session or screen recording goes to (`mode`: see `Want::next`).
    pub fn recording_folder(&self, running: Option<&str>, mode: Option<&str>, after_stop: bool) -> PathBuf {
        let s = self.settings();
        let mut folders = self.usable_folders();
        let protected = (s.storage.when_low == "deleteOldest").then(|| crate::editor::known_protected_ids(&self.library.root())).flatten();
        let i = pick(&self.library.snapshot(), &s, &folders, protected.as_deref(), running, mode, after_stop, space::free);
        folders.swap_remove(i)
    }

    /// Where a montage, export or import of `bytes` goes: the first folder with room for it.
    pub fn folder_for(&self, bytes: u64) -> anyhow::Result<PathBuf> {
        let folders = self.usable_folders();
        if let Some(f) = folders.iter().find(|f| !space::below(space::free(f), bytes.saturating_add(space::FLOOR))) {
            return Ok(f.clone());
        }
        space::need(&folders[0], bytes)?;
        Ok(folders[0].clone())
    }

    pub fn overall(&self, settings: &Settings) -> Overall {
        let next = self.recording_folder(None, None, false);
        let now = space::look(&self.library, &next, settings, None);
        let all = all(&settings.storage);
        let left = if all.len() < 2 {
            now.left
        } else {
            let rows: Vec<_> = all.into_iter().filter(|f| f.is_dir()).map(|f| (f.clone(), space::look(&self.library, &f, settings, None).left)).collect();
            total_left(&rows)
        };
        Overall { level: space::level(left, settings.storage.low_space_matches), next, now, left }
    }
}

#[cfg(test)]
mod tests;
