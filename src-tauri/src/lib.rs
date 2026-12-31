// First, so `tr!` is in scope in every module below.
#[macro_use]
pub mod i18n;
pub mod capture;
mod commands;
pub mod core;
mod discord;
pub mod editor;
pub mod ffmpeg;
pub mod import;
mod game;
mod highlights;
pub mod input;
mod jobs;
pub mod ledger;
pub mod library;
pub mod lol;
mod media_server;
pub mod paths;
mod results;
pub mod update;
pub mod settings;
pub mod platform;
mod space;
mod folders;
pub mod supercut;
#[cfg(windows)]
mod tft;

use std::io::Write;
use tauri::menu::{Menu, MenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, RunEvent};
use tauri_plugin_global_shortcut::ShortcutState;

/// Minimal file logger: %APPDATA%/Matt Game Recorder/app.log, rotated at 5 MB.
struct FileLogger {
    file: parking_lot::Mutex<Option<std::fs::File>>,
}

impl log::Log for FileLogger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info || (m.level() <= log::Level::Debug && m.target().starts_with("mgr_lib"))
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) || record.level() == log::Level::Debug {
            return;
        }
        if let Some(f) = self.file.lock().as_mut() {
            let _ = writeln!(f, "{} {:5} {}: {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), record.level(), record.target(), record.args());
        }
    }

    fn flush(&self) {}
}

fn init_logging() {
    let path = paths::config_dir().join("app.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 5 * 1024 * 1024) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    let file = std::fs::OpenOptions::new().create(true).append(true).open(path).ok();
    let logger = Box::leak(Box::new(FileLogger { file: parking_lot::Mutex::new(file) }));
    let _ = log::set_logger(logger);
    log::set_max_level(log::LevelFilter::Info);
}

/// `--import-outplayed <folder>` / `--import-library <folder>` start an import (also when passed
/// to a second launch, which forwards its arguments to the running app). Returns true if handled.
fn handle_cli(core: &std::sync::Arc<core::Core>, args: &[String]) -> bool {
    let pos = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    if let Some(folder) = pos("--import-outplayed") {
        let opts = import::Options { include_deleted: args.iter().any(|a| a == "--include-deleted"), delete_sources: false };
        import::start(core, "outplayed", folder.into(), false, opts);
        return true;
    }
    if let Some(folder) = pos("--import-library") {
        import::start(core, "library", folder.into(), false, Default::default());
        return true;
    }
    false
}

/// The single-instance callback. It runs inside a window message, possibly while this same thread
/// is still creating a window: opening another one here would wait for itself forever. So it only
/// starts a thread and returns.
fn on_second_launch(app: &tauri::AppHandle, args: Vec<String>, _cwd: String) {
    let app = app.clone();
    std::thread::spawn(move || second_launch(&app, &args));
}

fn second_launch(app: &tauri::AppHandle, args: &[String]) {
    if let Some(core) = core::get() {
        if !handle_cli(core, args) {
            core.show_main();
        }
    } else if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
    }
}

pub fn run() {
    init_logging();
    // After an update the installer restarts us with the old arguments; show the window anyway.
    let just_updated = update::take_marker();
    {
        let s = settings::Settings::load();
        log::info!("settings: language {} ({}), theme {}", i18n::resolve(&s.general.language), s.general.language, s.appearance.theme);
    }
    let started_minimized = std::env::args().any(|a| a == "--minimized") && !just_updated;

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(on_second_launch))
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--minimized"])))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|_app, shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        if let Some(core) = core::get() {
                            core.on_shortcut(shortcut);
                        }
                    }
                })
                .build(),
        )
        .setup(move |app| {
            if let Ok(dir) = app.path().resource_dir() {
                paths::set_resource_dir(dir);
            }
            let core = core::Core::init(app.handle().clone());
            app.manage(core.clone());
            match media_server::start() {
                Ok(url) => {
                    log::info!("media server at {url}");
                    #[cfg(debug_assertions)]
                    let _ = std::fs::write(paths::config_dir().join("dev-media-url.txt"), &url);
                    *core.media_url.write() = url;
                }
                Err(e) => log::error!("media server: {e:#}"),
            }

            // Keep the startup entry (Windows registry, macOS login item) pointing at this exe (it moves when the app is
            // reinstalled or updated). Dev builds never touch it.
            #[cfg(not(debug_assertions))]
            {
                use tauri_plugin_autostart::ManagerExt;
                let al = app.autolaunch();
                let result = if core.settings().general.start_with_windows { al.enable() } else { al.disable() };
                if let Err(e) = result {
                    log::warn!("could not update start-with-Windows entry: {e}");
                }
            }
            let first_start = !settings::Settings::path().exists();
            if first_start {
                let _ = core.settings().save();
            }
            // macOS asks once for Screen Recording; ask on the first start, not in the first game.
            #[cfg(target_os = "macos")]
            if first_start && !platform::screen_capture_allowed() {
                platform::request_screen_capture();
            }

            #[cfg(target_os = "macos")]
            {
                app.set_menu(app_menu(app.handle())?)?;
                app.on_menu_event(|_app, event| {
                    if event.id() == "app-quit" {
                        if let Some(core) = core::get() {
                            core.quit();
                        }
                    }
                });
            }
            let menu = tray_menu(app.handle())?;
            TrayIconBuilder::with_id("tray")
                .icon(app.default_window_icon().cloned().expect("icon"))
                .tooltip("Matt Game Recorder")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| {
                    let Some(core) = core::get() else { return };
                    match event.id().as_ref() {
                        "open" => core.show_main(),
                        "screen" => core.send(game::Cmd::ToggleScreenRecorder),
                        "quit" => {
                            core.quit();
                            let _ = app;
                        }
                        _ => {}
                    }
                })
                .on_tray_icon_event(|_tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        if let Some(core) = core::get() {
                            core.show_main();
                        }
                    }
                })
                .build(app)?;

            core.register_hotkeys(false);
            {
                let core = core.clone();
                std::thread::spawn(move || {
                    // Recover crash leftovers before any new recording can start.
                    if core.library.recover_partials() > 0 {
                        core.library_changed();
                    }
                    let merged = core.library.merge_all_multikills();
                    if merged > 0 {
                        log::info!("merged multikill streaks in {merged} recordings");
                        core.library_changed();
                    }
                    let renamed = core.library.renumber_all();
                    if renamed > 0 {
                        log::info!("renamed {renamed} recordings to match their match numbers");
                        core.library_changed();
                    }
                    let fixed = core.library.repair_imported_results();
                    if fixed > 0 {
                        log::info!("corrected the result of {fixed} imported matches");
                        core.library_changed();
                    }
                    game::spawn(core.clone());
                    results::spawn(core.clone());
                    update::spawn(core.clone());
                    let args: Vec<String> = std::env::args().collect();
                    if !handle_cli(&core, &args) {
                        // Continue an import that a restart or crash interrupted.
                        if let Some(p) = import::pending() {
                            log::info!("resuming {} import from {}{}", p.kind, p.folder.display(), if p.paused { " (paused)" } else { "" });
                            import::start(&core, &p.kind, p.folder, p.paused, p.options);
                        }
                    }
                    // Warm the encoder probe so Settings opens instantly, then tidy storage.
                    let _ = ffmpeg::encoders();
                    core.housekeeping();
                });
            }
            if !started_minimized {
                core.show_main();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::save_settings,
            commands::list_devices,
            commands::get_library,
            commands::get_status,
            commands::set_favorite,
            commands::rename_recording,
            commands::rename_session,
            commands::delete_recordings,
            commands::restore_recordings,
            commands::purge_recordings,
            commands::reveal_recording,
            commands::open_media_folder,
            commands::add_folder,
            commands::remove_folder,
            commands::record_first,
            commands::disk_info,
            commands::quick_trim,
            commands::supercut,
            commands::supercut_range,
            commands::cancel_job,
            commands::get_sprite,
            commands::toggle_screen_recorder,
            commands::ensure_art,
            commands::champion_names,
            commands::check_update,
            commands::install_update,
            commands::list_projects,
            commands::get_project,
            commands::create_project,
            commands::save_project,
            commands::delete_project,
            commands::export_project,
            commands::change_media_folder,
            commands::create_backup,
            commands::empty_recently_deleted,
            commands::quit_app,
            commands::scan_outplayed,
            commands::import_outplayed,
            commands::import_library,
            commands::list_jobs,
            commands::pause_job,
            commands::import_cpu_assist,
            commands::system_fonts,
            commands::read_theme_file,
            commands::write_theme_file,
            commands::set_import_cpu_assist,
            commands::delete_sessions,
            commands::permissions,
            commands::open_privacy_settings,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Matt Game Recorder");

    app.run(|_app, event| match event {
        // Closing every window keeps the recorder running in the tray; only Quit exits.
        RunEvent::ExitRequested { api, code, .. } => {
            let quitting = core::get().is_some_and(|c| c.is_quitting());
            if code.is_none() && !quitting {
                api.prevent_exit();
            }
        }
        // macOS: clicking the Dock icon brings the window back.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => {
            if let Some(core) = core::get() {
                core.show_main();
            }
        }
        _ => {}
    });
}

/// macOS: the menu bar. The standard Edit menu makes copy and paste work in text fields; Quit
/// (Cmd+Q) goes through the app's own quit, which saves a recording in progress first.
#[cfg(target_os = "macos")]
fn app_menu(app: &tauri::AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    use tauri::menu::{MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
    let quit = MenuItemBuilder::with_id("app-quit", tr!("Quit Matt Game Recorder",
        zh: "退出 Matt Game Recorder", tw: "結束 Matt Game Recorder",
        es: "Salir de Matt Game Recorder", fr: "Quitter Matt Game Recorder",
        ja: "Matt Game Recorder を終了", ko: "Matt Game Recorder 종료", ru: "Выйти из Matt Game Recorder"))
    .accelerator("CmdOrCtrl+Q")
    .build(app)?;
    let app_sub = SubmenuBuilder::new(app, "Matt Game Recorder")
        .item(&PredefinedMenuItem::about(app, None, None)?)
        .separator()
        .item(&PredefinedMenuItem::hide(app, None)?)
        .item(&PredefinedMenuItem::hide_others(app, None)?)
        .item(&PredefinedMenuItem::show_all(app, None)?)
        .separator()
        .item(&quit)
        .build()?;
    let edit = SubmenuBuilder::new(app, tr!("Edit", zh: "编辑", tw: "編輯", es: "Edición", fr: "Édition", ja: "編集", ko: "편집", ru: "Правка"))
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let window = SubmenuBuilder::new(app, tr!("Window", zh: "窗口", tw: "視窗", es: "Ventana", fr: "Fenêtre", ja: "ウインドウ", ko: "윈도우", ru: "Окно"))
        .minimize()
        .item(&PredefinedMenuItem::maximize(app, None)?)
        .separator()
        .close_window()
        .build()?;
    MenuBuilder::new(app).items(&[&app_sub, &edit, &window]).build()
}

/// The tray icon's menu, in the current language.
pub fn tray_menu(app: &tauri::AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    MenuBuilder::new(app)
        .text("open", tr!("Open Matt Game Recorder",
            zh: "打开 Matt Game Recorder", tw: "開啟 Matt Game Recorder",
            es: "Abrir Matt Game Recorder", fr: "Ouvrir Matt Game Recorder",
            ja: "Matt Game Recorder を開く", ko: "Matt Game Recorder 열기", ru: "Открыть Matt Game Recorder"))
        .text("screen", tr!("Start / stop screen recording",
            zh: "开始 / 停止屏幕录制", tw: "開始 / 停止螢幕錄製",
            es: "Iniciar / detener grabación de pantalla", fr: "Démarrer / arrêter l'enregistrement d'écran",
            ja: "画面録画の開始 / 停止", ko: "화면 녹화 시작 / 중지", ru: "Начать / остановить запись экрана"))
        .separator()
        .text("quit", tr!("Quit", zh: "退出", tw: "結束", es: "Salir", fr: "Quitter", ja: "終了", ko: "종료", ru: "Выйти"))
        .build()
}
