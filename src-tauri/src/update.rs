//! App updates from the latest GitHub release: the release workflow publishes a signed
//! `latest.json` next to the installer, so checking and downloading need no GitHub account.
//! Updates are only offered; the user starts the install, and never while a game is running or
//! a match is being recorded or saved (the installer closes the app). An import in progress
//! resumes by itself after the restart (see `import::pending`).

use crate::core::Core;
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;
use tauri::Emitter;
use tauri_plugin_updater::{Update, UpdaterExt};

/// How often to look for a new version while the app runs.
const INTERVAL: Duration = Duration::from_secs(6 * 3600);
/// First check after start, once startup work (library scan, resumed imports) has settled.
const FIRST_CHECK: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    /// "idle", "checking", "available", "downloading", "installing" or "error".
    pub phase: &'static str,
    /// The newer version, once one was found.
    pub version: Option<String>,
    /// Download progress 0-1 (`None` while the size is unknown).
    pub progress: Option<f64>,
    pub error: Option<String>,
    /// When the last check finished (ms since epoch).
    pub checked_at: Option<i64>,
}

static STATE: Mutex<UpdateState> = Mutex::new(UpdateState { phase: "idle", version: None, progress: None, error: None, checked_at: None });
static PENDING: Mutex<Option<Update>> = Mutex::new(None);
/// The version this install was updated from, when this is the first start after an update.
static UPDATED_FROM: Mutex<Option<String>> = Mutex::new(None);

fn marker() -> std::path::PathBuf {
    crate::paths::config_dir().join("updated-from")
}

/// Call once at startup: true when the app was just restarted by an update.
pub fn take_marker() -> bool {
    let Ok(from) = std::fs::read_to_string(marker()) else { return false };
    let _ = std::fs::remove_file(marker());
    log::info!("started after updating from {}", from.trim());
    *UPDATED_FROM.lock() = Some(from.trim().to_string());
    true
}

/// The previous version once after an update (for an "Updated to ..." note), then `None`.
pub fn updated_from() -> Option<String> {
    UPDATED_FROM.lock().take()
}

pub fn state() -> UpdateState {
    STATE.lock().clone()
}

fn set(core: &Core, f: impl FnOnce(&mut UpdateState)) {
    let st = {
        let mut st = STATE.lock();
        f(&mut st);
        st.clone()
    };
    let _ = core.app.emit("update", st);
}

fn busy() -> bool {
    matches!(STATE.lock().phase, "checking" | "downloading" | "installing")
}

/// Why an update cannot install right now, if it cannot: the installer closes the app, which
/// would cut a recording short.
pub fn blocked(core: &Core) -> Option<String> {
    let game = crate::platform::find_process(&crate::platform::processes(), crate::game::GAME_EXE).is_some();
    let status = core.status.read();
    (game || status.screen_recording || matches!(status.state.as_str(), "waiting" | "recording" | "saving")).then(|| tr!("Update after your game: installing closes the app and would stop the recording.",
        zh: "请在游戏结束后更新：安装会关闭应用并中断录制。", tw: "請在遊戲結束後更新：安裝會關閉應用程式並中斷錄製。",
        es: "Actualiza después de la partida: instalar cierra la app y detendría la grabación.", fr: "Mettez à jour après votre partie : l'installation ferme l'app et arrêterait l'enregistrement.",
        ja: "ゲームが終わってからアップデートしてください。インストールするとアプリが閉じ、録画が止まります。", ko: "게임이 끝난 뒤에 업데이트하세요. 설치하면 앱이 닫혀 녹화가 중지됩니다.", ru: "Обновите после игры: установка закрывает приложение и остановит запись."))
}

/// Checks in the background: shortly after start, then every few hours (if enabled).
pub fn spawn(core: Arc<Core>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            if core.settings().general.check_updates {
                check(&core).await;
            }
            tokio::time::sleep(INTERVAL).await;
        }
    });
}

/// Looks for a newer release. Errors end up in the state, not here.
pub async fn check(core: &Core) -> UpdateState {
    if busy() {
        return state();
    }
    set(core, |s| {
        s.phase = "checking";
        s.error = None;
    });
    // The installer closes this app; the marker tells the next start it was an update.
    let current = core.app.package_info().version.to_string();
    let updater = core.app.updater_builder().on_before_exit(move || {
        let _ = std::fs::write(marker(), &current);
    });
    let found = match updater.build() {
        Ok(u) => u.check().await,
        Err(e) => Err(e),
    };
    let now = Some(chrono::Utc::now().timestamp_millis());
    match found {
        Ok(Some(update)) => {
            log::info!("update available: {} -> {}", update.current_version, update.version);
            let version = update.version.clone();
            *PENDING.lock() = Some(update);
            set(core, |s| {
                s.phase = "available";
                s.version = Some(version);
                s.checked_at = now;
            });
        }
        Ok(None) => {
            *PENDING.lock() = None;
            set(core, |s| {
                s.phase = "idle";
                s.version = None;
                s.checked_at = now;
            });
        }
        Err(e) => {
            log::warn!("update check failed: {e}");
            // Keep offering an update found earlier.
            let had = PENDING.lock().is_some();
            set(core, |s| {
                s.phase = if had { "available" } else { "error" };
                s.error = Some(e.to_string());
                s.checked_at = now;
            });
        }
    }
    state()
}

/// Downloads the update, verifies its signature and runs the installer, which closes this app
/// and starts the new version when it is done.
pub async fn install(core: &Core) -> anyhow::Result<()> {
    if let Some(why) = blocked(core) {
        anyhow::bail!(why);
    }
    if busy() {
        return Ok(());
    }
    let Some(update) = PENDING.lock().clone() else {
        anyhow::bail!(tr!("No update to install.",
            zh: "没有可安装的更新。", tw: "沒有可安裝的更新。",
            es: "No hay ninguna actualización para instalar.", fr: "Aucune mise à jour à installer.",
            ja: "インストールするアップデートはありません。", ko: "설치할 업데이트가 없습니다.", ru: "Нет обновления для установки."));
    };
    set(core, |s| {
        s.phase = "downloading";
        s.progress = Some(0.0);
        s.error = None;
    });
    let mut done = 0u64;
    let mut shown = -1i64;
    let result = update
        .download(
            |chunk, total| {
                done += chunk as u64;
                let p = total.filter(|t| *t > 0).map(|t| (done as f64 / t as f64).min(1.0));
                // One event per percent.
                let pct = p.map_or(-1, |p| (p * 100.0) as i64);
                if pct != shown {
                    shown = pct;
                    set(core, |s| s.progress = p);
                }
            },
            || {},
        )
        .await
        .map_err(anyhow::Error::from)
        .and_then(|bytes| {
            // A match can start while the installer is downloading.
            if let Some(why) = blocked(core) {
                anyhow::bail!(why);
            }
            set(core, |s| s.phase = "installing");
            update.install(bytes).map_err(anyhow::Error::from)
        });
    // On Windows a successful install exits the process before this point (the installer closes
    // the app and starts the new version).
    if let Err(e) = result {
        log::warn!("update install failed: {e}");
        set(core, |s| {
            s.phase = "available";
            s.progress = None;
            s.error = Some(e.to_string());
        });
        anyhow::bail!(tr!("Update failed: {e}",
            zh: "更新失败：{e}", tw: "更新失敗：{e}",
            es: "Error al actualizar: {e}", fr: "Échec de la mise à jour : {e}",
            ja: "アップデートに失敗しました: {e}", ko: "업데이트 실패: {e}", ru: "Не удалось обновить: {e}"));
    }
    // macOS: the new app bundle is now in place, but nothing starts it, so restart into it.
    // `on_before_exit` only runs on Windows, so the marker is written here.
    #[cfg(not(windows))]
    {
        let _ = std::fs::write(marker(), core.app.package_info().version.to_string());
        log::info!("update installed, restarting");
        core.app.request_restart();
    }
    Ok(())
}
