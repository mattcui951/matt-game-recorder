//! Shared application state and the services every module uses: settings, library, windows,
//! notifications, global hotkeys and storage housekeeping.

use crate::game::Cmd;
use crate::jobs::Jobs;
use crate::library::Library;
use crate::settings::Settings;
use crate::space;
use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};
use tauri::webview::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
use tauri_plugin_notification::NotificationExt;

static CORE: OnceLock<Arc<Core>> = OnceLock::new();

/// A monitor's size without the taskbar (macOS: menu bar and Dock), in the units windows are sized in.
fn free_area(m: &tauri::Monitor) -> (f64, f64) {
    let size = m.work_area().size.to_logical::<f64>(m.scale_factor());
    (size.width, size.height)
}

/// The main window's first and smallest size: 1440x900 and 1100x680, each no larger than the screen.
fn main_window_size(free: Option<(f64, f64)>) -> ((f64, f64), (f64, f64)) {
    let (w, h) = free.unwrap_or((f64::MAX, f64::MAX));
    ((w.min(1440.0), h.min(900.0)), (w.min(1100.0), h.min(680.0)))
}

/// The live dashboard grows with the text size (percent), and keeps 24 px to the screen's edges.
fn dashboard_size(text_size: u32, free: Option<(f64, f64)>) -> (f64, f64) {
    let k = 0.35 + 0.65 * f64::from(text_size) / 100.0;
    let (w, h) = free.unwrap_or((f64::MAX, f64::MAX));
    ((400.0 * k).min(w - 48.0), (640.0 * k).min(h - 48.0))
}

/// Debug builds: `MGR_DEVTOOLS_PORT=9333` opens the webviews to DevTools-protocol test scripts.
/// Every window must use the same arguments, since they share one WebView2 environment.
/// Debug builds get a WebView data folder of their own, so a test run never changes what the
/// installed app's windows remember; and the DevTools port when `MGR_DEVTOOLS_PORT` is set.
fn with_debug_port<'a>(b: WebviewWindowBuilder<'a, tauri::Wry, AppHandle>) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    #[cfg(all(debug_assertions, not(test)))]
    {
        let b = b.data_directory(crate::paths::config_dir().join("webview-dev"));
        #[cfg(windows)]
        if let Ok(port) = std::env::var("MGR_DEVTOOLS_PORT") {
            // Keep wry's defaults; setting arguments replaces them.
            return b.additional_browser_args(&format!(
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --remote-debugging-port={port}"
            ));
        }
        b
    }
    #[cfg(all(not(debug_assertions), not(test)))]
    {
        b
    }
    #[cfg(test)]
    b.data_directory(std::env::temp_dir().join("mgr-test-webview"))
}

#[cfg(windows)]
fn set_alt_tab_icon(window: &tauri::WebviewWindow) -> anyhow::Result<()> {
    use tauri::utils::platform::WINDOWS_APP_ICON_RESOURCE_ID;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        LoadImageW, SendMessageW, ICON_BIG, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, WM_SETICON,
    };

    let hwnd = window.hwnd()?;
    let resource = PCWSTR(WINDOWS_APP_ICON_RESOURCE_ID as usize as *const u16);
    // Tao sets ICON_SMALL through Tauri's default window icon. Alt+Tab uses ICON_BIG.
    unsafe {
        let module = GetModuleHandleW(PCWSTR::null())?;
        // Load the shared, standard-size icon from the executable. Windows owns its lifetime
        // across window recreation, so the window can keep using it until it is destroyed.
        let icon = LoadImageW(
            Some(module.into()),
            resource,
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        )?;
        SendMessageW(
            hwnd,
            WM_SETICON,
            Some(WPARAM(ICON_BIG as usize)),
            Some(LPARAM(icon.0 as isize)),
        );
    }
    Ok(())
}

pub fn get() -> Option<&'static Arc<Core>> {
    CORE.get()
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// idle | waiting | recording | saving | error
    pub state: String,
    /// match | highlights | manual | session
    pub mode: Option<String>,
    pub game: Option<String>,
    pub session_id: Option<String>,
    pub title: Option<String>,
    pub elapsed: f64,
    pub champion: Option<String>,
    pub champion_key: Option<String>,
    pub kda: Option<crate::lol::Kda>,
    /// good | partial | down | idle
    pub events_status: String,
    pub events: Vec<crate::library::RecEvent>,
    pub clips_saved: u32,
    pub bookmarking: bool,
    pub screen_recording: bool,
    pub screen_elapsed: f64,
    pub message: Option<String>,
    pub apm: u32,
}

pub struct Core {
    pub app: AppHandle,
    pub settings: RwLock<Settings>,
    pub library: Library,
    pub jobs: Jobs,
    pub status: RwLock<Status>,
    pub media_url: RwLock<String>,
    pub cmd: Mutex<Option<Sender<Cmd>>>,
    main_window: Mutex<MainWindow>,
    in_game_hotkeys: AtomicBool,
    quitting: AtomicBool,
}

/// Never hold its lock during a call that can wait for the main thread.
#[derive(Default)]
struct MainWindow {
    /// The window is being created.
    opening: bool,
    /// It was asked for again meanwhile.
    again: bool,
}

/// Ends a creation of the main window on drop, so also after an error or a panic.
struct Opening<'a>(&'a Core);

impl Drop for Opening<'_> {
    fn drop(&mut self) {
        let state = std::mem::take(&mut *self.0.main_window.lock());
        if state.again {
            self.0.focus_main();
        }
    }
}

/// Hotkey actions. Several can share one key; the game loop decides by context.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hotkey {
    BookmarkToggle,
    PlaceBookmark,
    Screenshot,
    ToggleApp,
    ToggleWebcam,
    ToggleDashboard,
    DashboardLayout,
    ScreenToggle,
    ScreenBookmark,
}

impl Core {
    pub fn init(app: AppHandle) -> Arc<Core> {
        let settings = Settings::load();
        crate::i18n::set(&settings.general.language);
        let library = Library::with_folders(settings.media_folder(), crate::folders::all(&settings.storage).split_off(1));
        let core = Arc::new(Core {
            app,
            settings: RwLock::new(settings),
            library,
            jobs: Jobs::default(),
            status: RwLock::new(Status { state: "idle".into(), events_status: "idle".into(), ..Default::default() }),
            media_url: RwLock::new(String::new()),
            cmd: Mutex::new(None),
            main_window: Mutex::default(),
            in_game_hotkeys: AtomicBool::new(false),
            quitting: AtomicBool::new(false),
        });
        let _ = CORE.set(core.clone());
        core
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().clone()
    }

    pub fn send(&self, cmd: Cmd) {
        if let Some(tx) = self.cmd.lock().as_ref() {
            let _ = tx.send(cmd);
        }
    }

    pub fn emit_status(&self) {
        let s = self.status.read().clone();
        let _ = self.app.emit("status", s);
    }

    pub fn library_changed(&self) {
        let _ = self.app.emit("library-changed", ());
    }

    pub fn notify(&self, title: &str, body: &str) {
        // Recursive: some callers already hold the settings for their own switch.
        if !self.settings.read_recursive().notifications.enabled {
            return;
        }
        // Windows shows a debug build's notification under PowerShell's name, so it is only logged.
        if cfg!(debug_assertions) {
            log::info!("notification: {title}: {body}");
            return;
        }
        let _ = self.app.notification().builder().title(title).body(body).show();
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::Relaxed)
    }

    pub fn quit(&self) {
        self.quitting.store(true, Ordering::Relaxed);
        self.send(Cmd::Shutdown);
    }

    // ---------- windows ----------

    /// Bring the main window to the front. False if there is none.
    fn focus_main(&self) -> bool {
        let Some(w) = self.app.get_webview_window("main") else { return false };
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        true
    }

    /// Show the main window, creating it if it was closed (closing frees the webview's memory).
    /// Any thread may call this at any time; only one creates the window.
    pub fn show_main(&self) {
        if self.focus_main() {
            return;
        }
        {
            let mut state = self.main_window.lock();
            if state.opening {
                state.again = true;
                return;
            }
            // Another thread may have finished creating it since the first look.
            state.opening = self.app.get_webview_window("main").is_none();
            if !state.opening {
                drop(state);
                self.focus_main();
                return;
            }
        }
        let _opening = Opening(self);
        let free = self.app.primary_monitor().ok().flatten().map(|m| free_area(&m));
        let (size, smallest) = main_window_size(free);
        let built = WebviewWindowBuilder::new(&self.app, "main", WebviewUrl::App("index.html".into()))
            .title("Matt Game Recorder")
            .inner_size(size.0, size.1)
            .min_inner_size(smallest.0, smallest.1)
            .background_color(self.window_color())
            .center();
        // The app draws its own title bar. Windows: no frame at all, the bar has its own window
        // buttons. macOS: the bar runs under a transparent system title bar, so the native
        // traffic lights (and full screen, window snapping) stay; the bar leaves room for them.
        #[cfg(windows)]
        let built = built.decorations(false);
        #[cfg(target_os = "macos")]
        let built = built
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true)
            .traffic_light_position(tauri::LogicalPosition::new(14.0, 20.0));
        if let Err(e) = self.create_window(built) {
            log::error!("cannot open main window: {e}");
        }
    }

    fn create_window(
        &self,
        builder: WebviewWindowBuilder<'_, tauri::Wry, AppHandle>,
    ) -> tauri::Result<()> {
        // Set the native icon before a newly created window appears in the shell.
        #[cfg(windows)]
        let builder = builder.visible(false);
        let window = with_debug_port(builder).build()?;
        self.apply_capture_affinity(&window);
        #[cfg(windows)]
        {
            let window_to_show = window.clone();
            window.run_on_main_thread(move || {
                if let Err(e) = set_alt_tab_icon(&window_to_show) {
                    log::warn!("cannot set Alt+Tab icon for {}: {e}", window_to_show.label());
                }
                if let Err(e) = window_to_show.show() {
                    log::error!("cannot show window {}: {e}", window_to_show.label());
                }
            })?;
        }
        Ok(())
    }

    /// The theme's background, painted before the page loads so windows never flash another color.
    fn window_color(&self) -> Color {
        let (r, g, b) = self.settings().appearance.window_rgb();
        Color(r, g, b, 255)
    }

    pub fn toggle_main_on_top(&self) {
        match self.app.get_webview_window("main") {
            Some(w) if w.is_visible().unwrap_or(false) && w.is_always_on_top().unwrap_or(false) => {
                let _ = w.set_always_on_top(false);
                let _ = w.minimize();
            }
            _ => {
                self.show_main();
                if let Some(w) = self.app.get_webview_window("main") {
                    let _ = w.set_always_on_top(true);
                }
            }
        }
    }

    /// Our windows are hidden from capture only while a match is recorded (per the Capture
    /// settings). Outside games they stay visible to screen recordings and screenshots.
    fn apply_capture_affinity(&self, w: &tauri::WebviewWindow) {
        let in_game = self.in_game_hotkeys.load(Ordering::Relaxed);
        let show = !in_game
            || match w.label() {
                "main" => self.settings.read().general.capture_own_windows,
                _ => self.settings.read().general.capture_notifications,
            };
        crate::platform::exclude_from_capture(w, !show);
    }

    pub fn refresh_capture_affinity(&self) {
        // Window display affinity is changed on the UI thread.
        let _ = self.app.run_on_main_thread(|| {
            if let Some(core) = get() {
                for (_, w) in core.app.webview_windows() {
                    core.apply_capture_affinity(&w);
                }
            }
        });
    }

    /// The in-game dashboard on a monitor other than the game's.
    pub fn open_dashboard(&self, game_hwnd: isize) {
        if self.app.get_webview_window("dashboard").is_some() {
            return;
        }
        let game_mon = crate::platform::monitor_of_window(game_hwnd);
        let Some(mon) = crate::platform::monitors().into_iter().find(|m| m.handle != game_mon) else { return };
        let scale = 1.0_f64.max(self.app.primary_monitor().ok().flatten().map(|m| m.scale_factor()).unwrap_or(1.0));
        let monitors = self.app.available_monitors().unwrap_or_default();
        let free = monitors.iter().find(|m| (m.position().x, m.position().y) == (mon.x, mon.y)).map(free_area);
        let (w, h) = dashboard_size(self.settings().appearance.text_size, free);
        let x = mon.x as f64 / scale + mon.width as f64 / scale - w - 24.0;
        let y = mon.y as f64 / scale + 24.0;
        let built = WebviewWindowBuilder::new(&self.app, "dashboard", WebviewUrl::App("index.html#dashboard".into()))
            .title("Matt Game Recorder - Live")
            .inner_size(w, h)
            .position(x, y)
            .decorations(false)
            .resizable(true)
            .background_color(self.window_color());
        if let Err(e) = self.create_window(built) {
            log::error!("cannot open dashboard window: {e}");
        }
    }

    pub fn close_dashboard(&self) {
        if let Some(w) = self.app.get_webview_window("dashboard") {
            let _ = w.close();
        }
    }

    pub fn toggle_dashboard(&self, game_hwnd: isize) {
        if self.app.get_webview_window("dashboard").is_some() {
            self.close_dashboard();
        } else {
            self.open_dashboard(game_hwnd);
        }
    }

    // ---------- hotkeys ----------

    /// (Re)register global hotkeys. In-game keys (bookmarks, screenshot, Ctrl+O...) are only
    /// grabbed while a match is being recorded so they never steal shortcuts from other apps.
    pub fn register_hotkeys(&self, in_game: bool) {
        self.in_game_hotkeys.store(in_game, Ordering::Relaxed);
        // Entering or leaving a match changes whether our windows may appear in captures.
        self.refresh_capture_affinity();
        let gs = self.app.global_shortcut();
        let _ = gs.unregister_all();
        // One key can serve several actions; register each distinct key once.
        let mut keys: Vec<Shortcut> = Vec::new();
        for (key, _) in self.hotkey_table(in_game) {
            match key.parse::<Shortcut>() {
                Ok(sc) if !keys.contains(&sc) => keys.push(sc),
                Ok(_) => {}
                Err(e) => log::warn!("hotkey {key} is not valid: {e}"),
            }
        }
        for sc in keys {
            if let Err(e) = gs.register(sc) {
                log::warn!("hotkey {sc:?} unavailable (another app may own it): {e}");
            }
        }
    }

    pub fn reregister_hotkeys(&self) {
        self.register_hotkeys(self.in_game_hotkeys.load(Ordering::Relaxed));
    }

    fn hotkey_table(&self, in_game: bool) -> Vec<(String, Hotkey)> {
        let s = self.settings.read();
        let sr = &s.screen_recorder;
        let mut v = vec![(sr.hotkey_toggle.clone(), Hotkey::ScreenToggle), (sr.hotkey_bookmark.clone(), Hotkey::ScreenBookmark)];
        if in_game {
            let h = &s.games.lol.hotkeys;
            v.extend([
                (h.bookmark_toggle.clone(), Hotkey::BookmarkToggle),
                (h.place_bookmark.clone(), Hotkey::PlaceBookmark),
                (h.screenshot.clone(), Hotkey::Screenshot),
                (h.toggle_app.clone(), Hotkey::ToggleApp),
                (h.toggle_webcam.clone(), Hotkey::ToggleWebcam),
                (h.toggle_dashboard.clone(), Hotkey::ToggleDashboard),
                (h.dashboard_layout.clone(), Hotkey::DashboardLayout),
            ]);
        }
        v.retain(|(k, _)| !k.trim().is_empty());
        v
    }

    pub fn on_shortcut(&self, shortcut: &Shortcut) {
        let in_game = self.in_game_hotkeys.load(Ordering::Relaxed);
        let actions: Vec<Hotkey> = self
            .hotkey_table(in_game)
            .into_iter()
            .filter(|(k, _)| k.parse::<Shortcut>().ok().as_ref() == Some(shortcut))
            .map(|(_, a)| a)
            .collect();
        // A key bound to both a game action and a screen-recorder action means the game action in game.
        let pick = |game: Hotkey, screen: Hotkey| if in_game && actions.contains(&game) { Some(game) } else if actions.contains(&screen) { Some(screen) } else { None };
        let chosen = pick(Hotkey::BookmarkToggle, Hotkey::ScreenToggle)
            .or_else(|| pick(Hotkey::PlaceBookmark, Hotkey::ScreenBookmark))
            .or_else(|| actions.first().copied());
        if let Some(a) = chosen {
            self.send(Cmd::Hotkey(a));
        }
    }

    // ---------- storage ----------

    /// "Delete the oldest matches": make room before a recording and after a saved match, in the
    /// folder whose oldest deletable match is the oldest, when no folder has room for 2.
    /// `running` is the session being recorded, which is left alone. `mode` is that of the game
    /// starting or just played, `after_stop` whether the drive stopped its recording. Returns the
    /// folder that was deleted from.
    pub fn make_room(&self, running: Option<&str>, mode: &str, after_stop: bool) -> Option<std::path::PathBuf> {
        let s = self.settings();
        if s.storage.when_low != "deleteOldest" {
            return None;
        }
        let root = self.library.root();
        let Some(protected) = crate::editor::known_protected_ids(&root) else {
            log::warn!("not deleting anything: the editor projects cannot be read");
            return None;
        };
        let folder = self.recording_folder(running, Some(mode), after_stop);
        let now = space::look(&self.library, &folder, &s, Some(mode));
        let free = now.free?;
        let n = space::make_room(&self.library, &folder, &now, free, || space::free(&folder), &protected, running, after_stop);
        if n == 0 {
            return None;
        }
        self.library_changed();
        if s.notifications.low_space {
            self.notify("Matt Game Recorder", &space::deleted(n));
        }
        Some(folder)
    }

    /// Warn when the room for matches has got worse since `told`. Not called while recording.
    pub fn check_space(&self, told: &mut space::Level) {
        let s = self.settings();
        let all = self.overall(&s);
        if !space::worsened(told, all.level) || !s.notifications.low_space {
            return;
        }
        let mut when_low = s.storage.when_low.as_str();
        // When deleting cannot help, say what to do instead.
        let helps = |protected: Vec<String>| {
            let library = self.library.snapshot();
            self.usable_folders().iter().any(|f| space::would_delete(&library, f, &space::look(&self.library, f, &s, None), &protected))
        };
        if when_low == "deleteOldest" && !crate::editor::known_protected_ids(&self.library.root()).is_some_and(helps) {
            when_low = "warn";
        }
        let drive = (self.library.folders().len() < 2).then(|| crate::platform::drive_name(&all.next));
        let (title, body) = space::warning(all.left.unwrap_or(0), drive.as_deref(), when_low);
        self.notify(&title, &body);
    }

    /// Apply the retention rules: age and size limits move recordings to Recently deleted,
    /// and Recently deleted is emptied of anything older than its retention period.
    pub fn housekeeping(&self) {
        let s = self.settings();
        let st = &s.storage;
        let removed = enforce_limits(&self.library, st);
        // Without the main folder nothing is removed by itself.
        let main_there = self.library.root().is_dir();
        let purged = if main_there { self.library.purge_expired(st.keep_deleted_days) } else { 0 };
        if removed + purged > 0 {
            log::info!("retention: {removed} recordings moved to Recently deleted, {purged} removed for good");
            self.library_changed();
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::time::Duration;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, HWND_MESSAGE, SendMessageTimeoutW, SMTO_NORMAL, WM_COPYDATA};

    /// Tauri's dialogs need common controls 6, which the app gets from its manifest. Ask the
    /// linker for one next to the test program too, or Windows refuses to start it.
    #[used]
    #[link_section = ".drectve"]
    static MANIFEST: [u8; 168] = *b" /MANIFESTDEPENDENCY:\"type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'\" ";

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain([0]).collect()
    }

    /// Compile the stand-in WebView2 runtime and make this process use it, so no browser starts.
    fn use_stub_webview2(dir: &Path) {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let bin = dir.join("EBWebView").join("x64");
        std::fs::create_dir_all(&bin).unwrap();
        let built = std::process::Command::new("rustc")
            .args(["--edition", "2021", "--crate-type", "cdylib", "-C", "panic=abort", "-o"])
            .arg(bin.join("EmbeddedBrowserWebView.dll"))
            .arg("-C")
            .arg(format!("link-arg={}", fixtures.join("webview2_stub.res").display()))
            .arg(fixtures.join("webview2_stub.rs"))
            .output()
            .unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", dir);
        // Never go on with the real runtime: it would start a browser.
        assert_eq!(tauri::webview_version().unwrap(), "999.0.0.0");
    }

    /// What a second launch of the app does (tauri-plugin-single-instance): hand over its
    /// arguments with WM_COPYDATA and wait. Returns the Windows error if nobody answers.
    fn second_launch(identifier: &str) -> Result<(), u32> {
        let (class, name) = (wide(&format!("{identifier}-sic")), wide(&format!("{identifier}-siw")));
        let data = b"C:\\\0app.exe";
        #[repr(C)]
        struct CopyData(usize, u32, *const u8);
        // The plugin's id for NUL-separated arguments.
        let copy = CopyData(1543, data.len() as u32, data.as_ptr());
        unsafe {
            let hwnd = FindWindowW(PCWSTR(class.as_ptr()), PCWSTR(name.as_ptr())).unwrap();
            let sent = SendMessageTimeoutW(hwnd, WM_COPYDATA, WPARAM(0), LPARAM(&copy as *const _ as isize), SMTO_NORMAL, 8_000, None);
            if sent.0 == 0 { Err(GetLastError().0) } else { Ok(()) }
        }
    }

    /// The stub makes one window for each webview it is asked for.
    fn webviews_created() -> usize {
        let name = wide(&format!("mgr-webview2-stub-{}", std::process::id()));
        let next = |after| unsafe { FindWindowExW(Some(HWND_MESSAGE), after, PCWSTR::null(), PCWSTR(name.as_ptr())) }.ok();
        std::iter::successors(next(None), |w| next(Some(*w))).count()
    }

    fn wait_for<T>(or_else: &str, ready: impl Fn() -> Option<T>) -> T {
        for _ in 0..200 {
            if let Some(found) = ready() {
                return found;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{or_else}");
    }

    #[test]
    fn windows_fit_the_screen_and_the_dashboard_grows_with_the_text() {
        assert_eq!(main_window_size(Some((2752.0, 1104.0))), ((1440.0, 900.0), (1100.0, 680.0)));
        // 1920x1080 at 200%: both sizes shrink to what is free.
        assert_eq!(main_window_size(Some((960.0, 516.0))), ((960.0, 516.0), (960.0, 516.0)));
        assert_eq!(main_window_size(None), ((1440.0, 900.0), (1100.0, 680.0)));
        assert_eq!(dashboard_size(100, Some((2752.0, 1104.0))), (400.0, 640.0));
        assert_eq!(dashboard_size(150, None), (530.0, 848.0));
        assert_eq!(dashboard_size(150, Some((960.0, 516.0))), (530.0, 468.0));
    }

    /// A second launch while the main window is still being created must not freeze the app, and
    /// the window is created once however many ask for it. One test, as a process has one app.
    #[test]
    fn main_window_opens_once_and_a_second_launch_never_freezes_the_main_thread() {
        let id = format!("com.matt.gamerecorder.test-{}", uuid::Uuid::new_v4().simple());
        let tmp = std::env::temp_dir().join(&id);
        use_stub_webview2(&tmp.join("webview2"));

        let (identifier, library) = (id.clone(), tmp.join("library"));
        std::thread::spawn(move || {
            let mut context = tauri::generate_context!();
            context.config_mut().identifier = identifier;
            tauri::Builder::default()
                .any_thread()
                .plugin(tauri_plugin_single_instance::init(crate::on_second_launch))
                .setup(move |app| {
                    let core = Arc::new(Core {
                        app: app.handle().clone(),
                        settings: RwLock::default(),
                        library: Library::new(library),
                        jobs: Jobs::default(),
                        status: RwLock::default(),
                        media_url: RwLock::default(),
                        cmd: Mutex::new(None),
                        main_window: Mutex::default(),
                        in_game_hotkeys: AtomicBool::new(false),
                        quitting: AtomicBool::new(false),
                    });
                    let _ = CORE.set(core.clone());
                    core.show_main();
                    Ok(())
                })
                .build(context)
                .unwrap()
                .run(|_, _| {});
        });

        let core = wait_for("the main window was never created", || get().filter(|_| webviews_created() == 1));

        let answered = "the main thread stopped answering (1460 = timed out)";
        assert_eq!((second_launch(&id), second_launch(&id)), (Ok(()), Ok(())), "{answered}");
        // The stub makes every creation fail, and nothing retries.
        let idle = || (!core.main_window.lock().opening).then_some(());
        wait_for("the first creation never ended", idle);
        assert_eq!(webviews_created(), 1);

        // The same while another window is being created and there is no main window.
        std::thread::spawn(|| {
            let core = get().unwrap();
            let _ = core.create_window(WebviewWindowBuilder::new(&core.app, "dashboard", WebviewUrl::default()));
        });
        wait_for("the dashboard was never created", || (webviews_created() == 2).then_some(()));
        assert_eq!(second_launch(&id), Ok(()), "{answered}");
        wait_for("the second launch did not open the main window", || (webviews_created() == 3).then_some(()));
        wait_for("the second creation never ended", idle);

        // Several calls at once lead to one creation.
        let start = std::sync::Barrier::new(5);
        std::thread::scope(|s| {
            for _ in 0..5 {
                s.spawn(|| {
                    start.wait();
                    core.show_main();
                });
            }
        });
        wait_for("the third creation never ended", idle);
        assert_eq!(webviews_created(), 4);
        assert!(!core.main_window.lock().again);

        // A panic during the creation must not block the next one.
        core.main_window.lock().opening = true;
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _opening = Opening(core);
            panic!("expected by this test");
        }));
        assert!(panicked.is_err() && idle().is_some());
        let _ = std::fs::remove_dir_all(tmp.join("library"));
    }
}

/// The age and size limits. Returns how many recordings moved to Recently deleted.
pub(crate) fn enforce_limits(library: &Library, st: &crate::settings::Storage) -> usize {
    let Some(protected) = crate::editor::known_protected_ids(&library.root()) else {
        if st.age_limit_enabled || st.mode == "auto" {
            log::warn!("age and size limits skipped: the editor projects cannot be read");
        }
        return 0;
    };
    let mut removed = 0;
    if st.age_limit_enabled && st.age_limit_months > 0 {
        removed += library.enforce_age(st.age_limit_months.saturating_mul(30), &protected);
    }
    if st.mode == "auto" {
        removed += library.enforce_limit(st.limit_gb as u64 * 1024 * 1024 * 1024, &protected);
    }
    removed
}
