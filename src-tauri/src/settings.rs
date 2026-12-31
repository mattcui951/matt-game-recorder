//! User settings, persisted as JSON in the app config dir.
//! Every struct uses `#[serde(default)]` so older files keep loading after new fields are added.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Event kinds that can be auto-bookmarked. Keys are stable strings shared with the UI.
pub const EVENT_KINDS: &[&str] = &[
    "victory", "kill", "death", "assist", "ultimate", "baron", "dragon", "herald", "turret", "inhibitor",
];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Timing {
    pub before: f64,
    pub after: f64,
}

pub fn default_timing(kind: &str) -> Timing {
    let (before, after) = match kind {
        "victory" => (10.0, 1.0),
        "kill" | "assist" => (12.0, 8.0),
        "death" => (12.0, 3.0),
        "ultimate" => (5.0, 5.0),
        "bookmark" => (20.0, 0.0),
        _ => (10.0, 5.0),
    };
    Timing { before, after }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct General {
    /// Show the recorder's own windows in captures (false = exclude them via display affinity).
    pub capture_own_windows: bool,
    pub capture_notifications: bool,
    pub discord_presence: bool,
    pub discord_app_id: String,
    pub watermark: bool,
    pub start_with_windows: bool,
    /// "art" shows champion art behind the UI, "plain" hides it.
    pub layout: String,
    /// system | en | zh-CN | zh-TW | es | fr | ja | ko | ru
    pub language: String,
    /// Look for new versions on GitHub in the background.
    pub check_updates: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            capture_own_windows: false,
            capture_notifications: false,
            discord_presence: false,
            discord_app_id: String::new(),
            watermark: false,
            start_with_windows: true,
            layout: "art".into(),
            language: "system".into(),
            check_updates: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Video {
    /// low | medium | high | custom
    pub preset: String,
    /// Output height in pixels; 0 means the game's native size.
    pub resolution: u32,
    pub bitrate_kbps: u32,
    pub fps: u32,
    pub force_16_9: bool,
    /// fit | stretch (only used with force_16_9)
    pub crop_mode: String,
    /// ffmpeg encoder name, e.g. av1_nvenc
    pub encoder: String,
    /// default | quality | performance | lowlatency | perf_lowlatency | quality_lowlatency
    pub encoder_preset: String,
    /// ram | disk
    pub buffer: String,
}

impl Default for Video {
    fn default() -> Self {
        Self {
            preset: "high".into(),
            resolution: 1080,
            bitrate_kbps: 8000,
            fps: 60,
            force_16_9: false,
            crop_mode: "fit".into(),
            encoder: if cfg!(target_os = "macos") { "hevc_videotoolbox" } else { "av1_nvenc" }.into(),
            encoder_preset: "default".into(),
            buffer: "ram".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Audio {
    pub system_enabled: bool,
    /// WASAPI endpoint id, or "default"
    pub system_device: String,
    pub system_volume: u32,
    pub mic_enabled: bool,
    pub mic_device: String,
    pub mic_volume: u32,
    /// Capture only the game process audio instead of the whole output device.
    pub game_only: bool,
    pub mic_mono: bool,
}

impl Default for Audio {
    fn default() -> Self {
        Self {
            system_enabled: true,
            system_device: "default".into(),
            system_volume: 100,
            mic_enabled: true,
            mic_device: "default".into(),
            mic_volume: 100,
            game_only: false,
            mic_mono: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Webcam {
    pub enabled: bool,
    pub device: String,
    /// always | visible
    pub mode: String,
}

impl Default for Webcam {
    fn default() -> Self {
        Self { enabled: false, device: String::new(), mode: "always".into() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScreenRecorder {
    pub capture_cursor: bool,
    pub show_border: bool,
    /// Index into the monitor list.
    pub display: u32,
    pub hotkey_toggle: String,
    pub hotkey_bookmark: String,
    pub bookmark_before: f64,
    pub bookmark_after: f64,
}

impl Default for ScreenRecorder {
    fn default() -> Self {
        Self {
            capture_cursor: true,
            show_border: true,
            display: 0,
            hotkey_toggle: "Ctrl+F4".into(),
            hotkey_bookmark: "F8".into(),
            bookmark_before: 20.0,
            bookmark_after: 0.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Storage {
    /// "auto" keeps the library under `limit_gb`; "manual" has no size limit.
    pub mode: String,
    pub limit_gb: u32,
    /// Remove recordings of matches older than `age_limit_months`.
    pub age_limit_enabled: bool,
    pub age_limit_months: u32,
    /// Days a deleted recording stays in Recently deleted before it is removed for good.
    pub keep_deleted_days: u32,
    pub media_folder: String,
    /// More folders to record into, on other disks.
    pub extra_folders: Vec<String>,
    /// The folder used before the others; empty for the main one.
    pub record_first: String,
    /// Warn when there is room for this many matches or fewer.
    pub low_space_matches: u32,
    /// What happens then: warn | deleteOldest | smaller | highlights.
    pub when_low: String,
}

impl Default for Storage {
    fn default() -> Self {
        Self {
            mode: "manual".into(),
            limit_gb: 200,
            age_limit_enabled: false,
            age_limit_months: 6,
            keep_deleted_days: 3,
            low_space_matches: 5,
            when_low: "warn".into(),
            media_folder: default_media_folder().to_string_lossy().into_owned(),
            extra_folders: Vec::new(),
            record_first: String::new(),
        }
    }
}

/// New installs record into Videos; Settings > Storage moves the library anywhere.
fn default_media_folder() -> PathBuf {
    dirs::video_dir().unwrap_or_else(|| PathBuf::from(r"C:\")).join("Matt Game Recorder")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Notifications {
    pub session_start: bool,
    pub match_start: bool,
    pub match_end: bool,
    pub manual_capture: bool,
    pub game_event_capture: bool,
    /// Off: no system notification at all, errors included.
    pub enabled: bool,
    pub low_space: bool,
}

impl Default for Notifications {
    fn default() -> Self {
        Self { session_start: true, match_start: true, match_end: true, manual_capture: true, game_event_capture: true, enabled: true, low_space: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GameHotkeys {
    pub bookmark_toggle: String,
    pub bookmark_toggle_before: f64,
    pub place_bookmark: String,
    pub place_before: f64,
    pub place_after: f64,
    pub screenshot: String,
    pub toggle_app: String,
    pub toggle_webcam: String,
    pub toggle_dashboard: String,
    pub dashboard_layout: String,
    /// Key used to cast the ultimate in game, for the Ultimate event.
    pub ultimate_key: String,
}

impl Default for GameHotkeys {
    fn default() -> Self {
        Self {
            bookmark_toggle: "Ctrl+F4".into(),
            bookmark_toggle_before: 5.0,
            place_bookmark: "F8".into(),
            place_before: 20.0,
            place_after: 0.0,
            screenshot: "Ctrl+F2".into(),
            toggle_app: "Ctrl+O".into(),
            toggle_webcam: "Ctrl+F10".into(),
            toggle_dashboard: "Ctrl+F11".into(),
            dashboard_layout: "Ctrl+L".into(),
            ultimate_key: "R".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GameSettings {
    pub enabled: bool,
    pub open_app_on_end: bool,
    pub dashboard_on_secondary: bool,
    pub collect_apm: bool,
    pub capture_cursor: bool,
    /// manual | highlights | match | session
    pub capture_mode: String,
    /// Highlights without event data: match (record the full match) | nothing
    pub no_events: String,
    pub events: BTreeMap<String, bool>,
    pub timing: BTreeMap<String, Timing>,
    pub hotkeys: GameHotkeys,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            open_app_on_end: true,
            dashboard_on_secondary: false,
            collect_apm: false,
            capture_cursor: true,
            capture_mode: "match".into(),
            no_events: "match".into(),
            events: EVENT_KINDS.iter().map(|k| (k.to_string(), true)).collect(),
            timing: EVENT_KINDS.iter().map(|k| (k.to_string(), default_timing(k))).collect(),
            hotkeys: GameHotkeys::default(),
        }
    }
}

impl GameSettings {
    pub fn event_enabled(&self, kind: &str) -> bool {
        match kind {
            "bookmark" => true,
            // Multikills ride on the kill toggle.
            "multikill" => self.events.get("kill").copied().unwrap_or(true),
            k => self.events.get(k).copied().unwrap_or(true),
        }
    }

    pub fn timing_for(&self, kind: &str) -> Timing {
        let key = if kind == "multikill" { "kill" } else { kind };
        self.timing.get(key).copied().unwrap_or_else(|| default_timing(key))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Games {
    pub lol: GameSettings,
    pub tft: TftSettings,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TftSettings {
    pub enabled: bool,
    pub open_app_on_end: bool,
}

impl Default for TftSettings {
    fn default() -> Self {
        Self { enabled: false, open_app_on_end: true }
    }
}

/// Theme and look. Colors are `#rrggbb` keyed by UI token (bg, panel, text, you, ...); the
/// theme list and the token set live in the UI (src/lib/themes.ts).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Appearance {
    pub theme: String,
    /// Follow Windows light/dark mode, using `light_theme` and `dark_theme`.
    pub follow_system: bool,
    pub light_theme: String,
    pub dark_theme: String,
    /// Tweaks to built-in themes: theme id -> token -> color.
    pub overrides: BTreeMap<String, BTreeMap<String, String>>,
    /// Empty = Automatic.
    #[serde(deserialize_with = "text_or_default")]
    pub font_ui: String,
    #[serde(deserialize_with = "text_or_default")]
    pub font_score: String,
    /// Interface zoom, percent.
    #[serde(deserialize_with = "scale_or_default")]
    pub ui_scale: u32,
    /// "sharp" | "default" | "round"
    #[serde(deserialize_with = "corners_or_default")]
    pub corners: String,
    /// Letters and numbers only, percent: 80 to 150 in steps of 5.
    #[serde(deserialize_with = "text_size_or_default")]
    pub text_size: u32,
    /// "" (from the theme) | "soft" | "bright" | "warm" | "#rrggbb"
    #[serde(deserialize_with = "text_color_or_default")]
    pub text_color: String,
    /// "compact" | "standard" | "spacious"
    #[serde(deserialize_with = "density_or_default")]
    pub density: String,
    /// "simple" | "standard" | "full"
    #[serde(deserialize_with = "detail_or_default")]
    pub detail: String,
    pub custom_themes: Vec<CustomTheme>,
    /// The active theme's background, so new windows open in it instead of flashing.
    pub window_bg: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "cafe".into(),
            follow_system: false,
            light_theme: "cafe-day".into(),
            dark_theme: "cafe".into(),
            overrides: BTreeMap::new(),
            font_ui: String::new(),
            font_score: String::new(),
            ui_scale: 100,
            corners: "default".into(),
            text_size: 100,
            text_color: String::new(),
            density: "standard".into(),
            detail: "standard".into(),
            custom_themes: Vec::new(),
            window_bg: "#0d1014".into(),
        }
    }
}

// Readers for Appearance. As with the zoom, a bad value falls back on its own: an error here
// would reset every setting, the media folder included.

fn text_or_default<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_str().unwrap_or_default().into())
}

fn word<'de, D: serde::Deserializer<'de>>(d: D, allowed: &[&str], fallback: &str) -> Result<String, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(v.as_str().filter(|w| allowed.contains(w)).unwrap_or(fallback).into())
}

fn corners_or_default<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    word(d, &["sharp", "default", "round"], "default")
}

fn density_or_default<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    word(d, &["compact", "standard", "spacious"], "standard")
}

fn detail_or_default<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    word(d, &["simple", "standard", "full"], "standard")
}

fn text_color_or_default<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    let hex = |c: &str| c.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    Ok(v.as_str().filter(|c| ["", "soft", "bright", "warm"].contains(c) || hex(c)).unwrap_or_default().into())
}

fn scale_or_default<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_u64().and_then(|n| n.try_into().ok()).unwrap_or(100))
}

/// Between steps: the nearest one. Outside the range: the nearest limit.
fn text_size_or_default<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(v.as_f64().map_or(100, |n| ((n / 5.0).round() * 5.0).clamp(80.0, 150.0) as u32))
}

impl Appearance {
    /// `window_bg` as RGB, falling back to the default theme's background.
    pub fn window_rgb(&self) -> (u8, u8, u8) {
        let hex = self.window_bg.trim_start_matches('#');
        match u32::from_str_radix(hex, 16) {
            Ok(n) if hex.len() == 6 => ((n >> 16) as u8, (n >> 8) as u8, n as u8),
            _ => (16, 13, 38),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    pub dark: bool,
    pub colors: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub general: General,
    pub ui: UiPrefs,
    pub video: Video,
    pub audio: Audio,
    pub webcam: Webcam,
    pub screen_recorder: ScreenRecorder,
    pub storage: Storage,
    pub notifications: Notifications,
    pub games: Games,
    pub appearance: Appearance,
}

/// What the windows remember between runs: views and filters. Kept here rather than in the
/// WebView's storage so updates, reinstalls and other windows never lose or overwrite them.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiPrefs {
    /// table | grid
    pub library_view: String,
    pub show_apm: bool,
    /// Player volume, 0-1.
    pub volume: f64,
    /// Event kinds the match timeline shows; empty shows all.
    pub timeline_filter: Vec<String>,
    /// Ctrl+wheel zoom of the main window, percent, on top of `Appearance::ui_scale`.
    #[serde(deserialize_with = "zoom_or_default")]
    pub zoom: u32,
}

/// A bad value becomes 100 instead of making the whole settings file unreadable.
fn zoom_or_default<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(v.as_u64().filter(|z| (50..=200).contains(z)).map_or(100, |z| z as u32))
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self { library_view: "table".into(), show_apm: false, volume: 1.0, timeline_filter: Vec::new(), zoom: 100 }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        crate::paths::config_dir().join("settings.json")
    }

    pub fn load() -> Settings {
        match std::fs::read_to_string(Self::path()) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                log::warn!("settings.json unreadable ({e}); using defaults");
                Settings::default()
            }),
            Err(_) => Settings::default(),
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::path();
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn media_folder(&self) -> PathBuf {
        PathBuf::from(&self.storage.media_folder)
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn zoom_is_remembered_and_bad_values_fall_back() {
        let mut s = Settings::default();
        s.ui.zoom = 150;
        let saved = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap().ui.zoom, 150);
        for bad in ["49", "201", "-10", "110.5", "\"150\"", "null", "{}"] {
            let s: Settings = serde_json::from_str(&format!(r#"{{"ui":{{"zoom":{bad},"volume":0.5}}}}"#)).unwrap();
            assert_eq!((s.ui.zoom, s.ui.volume), (100, 0.5), "{bad}");
        }
        assert_eq!(serde_json::from_str::<Settings>("{}").unwrap().ui.zoom, 100);
    }

    /// Written by 1.2.7, with values that are not the defaults.
    const V127: &str = include_str!("../tests/fixtures/settings-1.2.7.json");

    fn json(s: &Settings) -> serde_json::Value {
        serde_json::to_value(s).unwrap()
    }

    /// Every value of `old` is in `new`, unchanged.
    fn assert_kept(old: &serde_json::Value, new: &serde_json::Value, at: &str) {
        match old.as_object() {
            Some(map) => map.iter().for_each(|(k, v)| assert_kept(v, &new[k.as_str()], &format!("{at}.{k}"))),
            None => assert_eq!(old, new, "{at}"),
        }
    }

    #[test]
    fn a_1_2_7_file_loads_unchanged_and_new_fields_get_defaults() {
        let s: Settings = serde_json::from_str(V127).unwrap();
        assert_kept(&serde_json::from_str(V127).unwrap(), &json(&s), "");
        let a = &s.appearance;
        assert_eq!((a.text_size, a.text_color.as_str(), a.density.as_str(), a.detail.as_str()), (100, "", "standard", "standard"));
        assert_eq!((s.storage.low_space_matches, s.storage.when_low.as_str()), (5, "warn"));
        assert!(s.notifications.enabled && s.notifications.low_space);
        assert!(s.storage.extra_folders.is_empty() && s.storage.record_first.is_empty());
    }

    /// Each broken value gives what the table says, and every other setting stays as it was.
    #[test]
    fn a_broken_appearance_value_falls_back_on_its_own() {
        let cases = [
            ("textSize", r#""120""#, "100"), ("textSize", "null", "100"), ("textSize", "79", "80"), ("textSize", "151", "150"),
            ("textSize", "102", "100"), ("textSize", "103", "105"), ("textSize", "-5", "80"), ("textSize", "150", "150"),
            ("textColor", "5", r#""""#), ("textColor", r#""pink""#, r#""""#), ("textColor", r##""#12345""##, r#""""#),
            ("textColor", "79", r#""""#), ("textColor", r##""#A0b1C2""##, r##""#A0b1C2""##), ("textColor", r#""warm""#, r#""warm""#),
            ("density", "102", r#""standard""#), ("density", r#""roomy""#, r#""standard""#), ("density", r#""compact""#, r#""compact""#),
            ("detail", "151", r#""standard""#), ("detail", r#""all""#, r#""standard""#), ("detail", r#""simple""#, r#""simple""#),
            ("corners", "8", r#""default""#), ("corners", r#""oval""#, r#""default""#), ("corners", "null", r#""default""#),
            ("uiScale", "null", "100"), ("uiScale", "-10", "100"), ("uiScale", r#""110""#, "100"), ("uiScale", "99999999999", "100"),
            ("fontUi", "null", r#""""#), ("fontScore", "7", r#""""#),
        ];
        for (field, bad, expected) in cases {
            let mut file: serde_json::Value = serde_json::from_str(V127).unwrap();
            file["appearance"][field] = serde_json::from_str(bad).unwrap();
            let s: Settings = serde_json::from_value(file.clone()).unwrap_or_else(|e| panic!("{field}={bad}: {e}"));
            file["appearance"][field] = serde_json::from_str(expected).unwrap();
            assert_kept(&file, &json(&s), &format!("{field}={bad}"));
        }
    }

    #[test]
    fn appearance_survives_save_and_load() {
        let mut s: Settings = serde_json::from_str(V127).unwrap();
        s.appearance.text_size = 135;
        s.appearance.text_color = "#aabbcc".into();
        s.appearance.density = "spacious".into();
        s.appearance.detail = "full".into();
        let again: Settings = serde_json::from_slice(&serde_json::to_vec_pretty(&s).unwrap()).unwrap();
        assert_eq!(json(&again), json(&s));
    }

    /// 1.2.7 resets every setting when a field it knows has another type, so none may change.
    #[test]
    fn the_saved_file_stays_readable_for_1_2_7() {
        fn same_types(old: &serde_json::Value, new: &serde_json::Value, at: &str) {
            use serde_json::Value::*;
            match (old, new) {
                (Object(o), Object(n)) => o.iter().filter_map(|(k, v)| Some((k, v, n.get(k)?))).for_each(|(k, v, new)| same_types(v, new, &format!("{at}.{k}"))),
                // Whole numbers of 0 or more must stay that way.
                (Number(o), Number(n)) => assert!(!o.is_u64() || n.is_u64(), "{at}: {n}"),
                (String(_), String(_)) | (Bool(_), Bool(_)) | (Array(_), Array(_)) => {}
                _ => panic!("{at}: {old} became {new}"),
            }
        }
        let broken = r#"{"appearance":{"uiScale":null,"corners":8,"fontUi":null,"fontScore":null}}"#;
        for text in [V127, broken, "{}"] {
            let s: Settings = serde_json::from_str(text).unwrap();
            same_types(&serde_json::from_str(V127).unwrap(), &json(&s), "");
        }
    }

    #[test]
    fn older_settings_record_the_full_match_without_events() {
        let old: Settings = serde_json::from_str(r#"{"games":{"lol":{"captureMode":"highlights","events":{"assist":false}}}}"#).unwrap();
        assert_eq!(old.games.lol.no_events, "match");
        assert_eq!(old.games.lol.capture_mode, "highlights");
        assert!(!old.games.lol.event_enabled("assist"));
        assert!(old.games.lol.event_enabled("kill"));
    }

    #[test]
    fn older_settings_keep_tft_opted_out() {
        let old: Settings = serde_json::from_str(r#"{"games":{"lol":{"enabled":false}}}"#).unwrap();
        assert!(!old.games.lol.enabled);
        assert!(!old.games.tft.enabled);
        assert!(old.games.tft.open_app_on_end);

        let tft: Settings = serde_json::from_str(r#"{"games":{"tft":{"enabled":true,"openAppOnEnd":false}}}"#).unwrap();
        assert!(tft.games.tft.enabled);
        assert!(!tft.games.tft.open_app_on_end);
    }
}
