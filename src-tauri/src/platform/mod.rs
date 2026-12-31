//! What the recorder needs from the operating system, with one implementation per platform:
//! processes, windows, displays, disks, fonts and the file manager.
//!
//! Window and display handles are plain integers: an `HWND` / `HMONITOR` on Windows, a
//! `CGWindowID` / `CGDirectDisplayID` on macOS. Only this module and the capture backends look
//! inside them.

use serde::Serialize;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::*;

/// "windows" or "macos": the frontend adapts labels and the title bar to it.
pub const NAME: &str = if cfg!(target_os = "macos") { "macos" } else { "windows" };

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub pid: u32,
    pub name: String,
}

pub fn find_process(procs: &[ProcInfo], name: &str) -> Option<u32> {
    procs.iter().find(|p| p.name.eq_ignore_ascii_case(name)).map(|p| p.pid)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    pub index: u32,
    pub handle: isize,
    pub name: String,
    pub primary: bool,
    /// Position and size in physical pixels.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Both paths are on the same volume, so a file moves between them by renaming (instantly).
pub fn same_volume(a: &std::path::Path, b: &std::path::Path) -> bool {
    matches!((volume_of(a), volume_of(b)), (Some(x), Some(y)) if x == y)
}

/// Debug builds: what the app has removed for good since it started, by folder.
static DELETED: std::sync::Mutex<Vec<(std::path::PathBuf, u64)>> = std::sync::Mutex::new(Vec::new());

pub fn count_deleted(path: &std::path::Path, bytes: u64) {
    if cfg!(debug_assertions) {
        DELETED.lock().unwrap().push((path.to_path_buf(), bytes));
    }
}

/// Debug builds: `MGR_FAKE_FREE_GB` stands in for the free space, so a full drive can be tried
/// without filling one. `8` is every drive's; `D:\\a=8;E:\\b=40` is those folders', each counted
/// as a drive of its own. Returns the folder (none for every drive) and the bytes.
fn fake(path: &std::path::Path) -> Option<(Option<std::path::PathBuf>, u64)> {
    if !cfg!(debug_assertions) {
        return None;
    }
    parse_fake(&std::env::var("MGR_FAKE_FREE_GB").ok()?, path)
}

fn parse_fake(value: &str, path: &std::path::Path) -> Option<(Option<std::path::PathBuf>, u64)> {
    if let Ok(gb) = value.parse::<u64>() {
        return Some((None, gb << 30));
    }
    value.split(';').filter_map(|e| e.split_once('=')).find_map(|(folder, gb)| {
        let folder = std::path::PathBuf::from(folder);
        path.starts_with(&folder).then_some(())?;
        Some((Some(folder), gb.parse::<u64>().ok()? << 30))
    })
}

/// The fake free space rises by what the app deletes, as a real drive's would.
fn fake_free(path: &std::path::Path) -> Option<u64> {
    let (folder, bytes) = fake(path)?;
    let deleted: u64 = DELETED.lock().unwrap().iter().filter(|(p, _)| folder.as_ref().is_none_or(|f| p.starts_with(f))).map(|(_, n)| n).sum();
    Some(bytes + deleted)
}

/// Tells drives apart, so each is counted once.
pub fn drive_key(path: &std::path::Path) -> String {
    match fake(path) {
        Some((Some(folder), _)) => folder.to_string_lossy().into_owned(),
        _ => volume_of(path).unwrap_or_else(|| path.to_string_lossy().into_owned()),
    }
}

#[cfg(test)]
#[test]
fn fake_free_space_is_per_listed_folder() {
    let of = |value, path| parse_fake(value, std::path::Path::new(path)).map(|(folder, b)| (folder.is_some(), b >> 30));
    assert_eq!(of("8", "a/b"), Some((false, 8)));
    assert_eq!(of("a=1;c=40", "c/x"), Some((true, 40)));
    assert_eq!(of("a=1;c=40", "d"), None);
}

/// What the drive holding `path` is called in messages: "D:" on Windows, the volume's name on macOS.
pub fn drive_name(path: &std::path::Path) -> String {
    #[cfg(windows)]
    {
        let volume = volume_of(path).unwrap_or_else(|| path.to_string_lossy().into_owned());
        volume.trim_start_matches(r"\\?\").trim_end_matches('\\').to_uppercase()
    }
    #[cfg(target_os = "macos")]
    {
        let path = existing_ancestor(path).and_then(|p| p.canonicalize().ok()).unwrap_or_else(|| path.to_path_buf());
        if let Ok(rest) = path.strip_prefix("/Volumes") {
            if let Some(name) = rest.components().next() {
                return name.as_os_str().to_string_lossy().into_owned();
            }
        }
        // The system volume appears in /Volumes as a link to "/".
        std::fs::read_dir("/Volumes")
            .into_iter()
            .flatten()
            .flatten()
            .find(|e| std::fs::read_link(e.path()).is_ok_and(|to| to == std::path::Path::new("/")))
            .map_or_else(|| "Macintosh HD".into(), |e| e.file_name().to_string_lossy().into_owned())
    }
}

/// The nearest existing ancestor of `path` (itself if it exists).
fn existing_ancestor(path: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut probe = path.to_path_buf();
    while !probe.exists() {
        probe = probe.parent()?.to_path_buf();
    }
    Some(probe)
}
