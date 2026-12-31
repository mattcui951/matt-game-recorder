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

/// Debug builds: what the app has removed for good since it started.
static DELETED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn count_deleted(bytes: u64) {
    DELETED.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed);
}

/// Debug builds: `MGR_FAKE_FREE_GB` stands in for the free space, so a full drive can be tried
/// without filling one. It rises by what the app deletes, as a real drive's would.
fn fake_free() -> Option<u64> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let fake = std::env::var("MGR_FAKE_FREE_GB").ok()?.parse::<u64>().ok()? << 30;
    Some(fake + DELETED.load(std::sync::atomic::Ordering::Relaxed))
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
