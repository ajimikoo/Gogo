//! Versioned JSON settings store with debounced async writer.
//!
//! The on-disk schema is shared with the C++ implementation:
//! `"version": 1` plus lowercase enum strings (`"notch"`/`"capsule"`,
//! `"small"`/`"standard"`/`"large"`, `"id"`/`"en"`). Loading also accepts the
//! capitalized Rust enum spellings case-insensitively, ignores unknown keys,
//! and keeps fallback values for missing or mistyped fields.

use std::ffi::{c_void, OsStr, OsString};
use std::fs;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};

use crate::core::model::{
    normalize_hover_open_delay_ms, AppConfig, FullscreenStyle, IslandOpenMode, Language,
    OverlayShape, PanelMode, PanelScale, PanelTab, SurfaceSkin, DEFAULT_HOVER_OPEN_DELAY_MS,
    DEFAULT_WIDGET_ORDER,
};

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsLoadWarning {
    FutureVersion(u64),
    InvalidVersion,
    ReadError,
    CorruptBackupFailed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoadedSettings {
    pub config: AppConfig,
    pub can_write: bool,
    pub warning: Option<SettingsLoadWarning>,
}

#[derive(Serialize)]
struct ConfigDto<'a> {
    surface_skin: SurfaceSkin,
    widget_order: [PanelTab; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    picker_order: Option<Vec<PanelMode>>,
    version: u32,
    shape: &'a str,
    scale: &'a str,
    hide_when_idle: bool,
    language: &'a str,
    reduced_motion: bool,
    slow_motion: bool,
    monitor_device: &'a str,
    hud_volume_enabled: bool,
    hud_brightness_enabled: bool,
    show_battery: bool,
    show_mascot: bool,
    hotkey_enabled: bool,
    first_run_hint_shown: bool,
    lyrics_enabled: bool,
    lyrics_online_enabled: bool,
    auto_hide_fullscreen: bool,
    fullscreen_style: FullscreenStyle,
    hover_open_delay_ms: u32,
    open_mode: IslandOpenMode,
    auto_hide_maximized: bool,
    auto_check_updates: bool,
    last_update_check_sec: u64,
    quiet_focus_mode: bool,
    daily_focus_date: &'a str,
    daily_focus_sessions: u32,
    daily_focus_minutes: u32,
    last_seen_changelog_version: &'a str,
    disabled_widgets: Vec<PanelMode>,
}

impl<'a> ConfigDto<'a> {
    fn from_config(cfg: &'a AppConfig) -> Self {
        let shape = match cfg.shape {
            OverlayShape::Notch => "notch",
            OverlayShape::Capsule => "capsule",
        };
        let scale = match cfg.scale {
            PanelScale::Tiny => "tiny",
            PanelScale::ExtraSmall => "extra_small",
            PanelScale::Small => "small",
            PanelScale::Standard => "standard",
            PanelScale::Large => "large",
        };
        let language = match cfg.language {
            Language::Id => "id",
            Language::En => "en",
        };
        Self {
            version: SETTINGS_SCHEMA_VERSION,
            surface_skin: cfg.surface_skin,
            widget_order: cfg.widget_order,
            picker_order: cfg.picker_order.clone(),
            shape,
            scale,
            hide_when_idle: cfg.hide_when_idle,
            language,
            reduced_motion: cfg.reduced_motion,
            slow_motion: cfg.slow_motion,
            monitor_device: cfg.monitor_device.as_str(),
            hud_volume_enabled: cfg.hud_volume_enabled,
            hud_brightness_enabled: cfg.hud_brightness_enabled,
            show_battery: cfg.show_battery,
            show_mascot: cfg.show_mascot,
            hotkey_enabled: cfg.hotkey_enabled,
            first_run_hint_shown: cfg.first_run_hint_shown,
            lyrics_enabled: cfg.lyrics_enabled,
            lyrics_online_enabled: cfg.lyrics_online_enabled,
            auto_hide_fullscreen: cfg.auto_hide_fullscreen,
            fullscreen_style: cfg.fullscreen_style,
            hover_open_delay_ms: cfg.hover_open_delay_ms,
            open_mode: cfg.open_mode,
            auto_hide_maximized: cfg.auto_hide_maximized,
            auto_check_updates: cfg.auto_check_updates,
            last_update_check_sec: cfg.last_update_check_sec,
            quiet_focus_mode: cfg.quiet_focus_mode,
            daily_focus_date: cfg.daily_focus_date.as_str(),
            daily_focus_sessions: cfg.daily_focus_sessions,
            daily_focus_minutes: cfg.daily_focus_minutes,
            last_seen_changelog_version: cfg.last_seen_changelog_version.as_str(),
            disabled_widgets: AppConfig::sanitize_disabled_widgets(
                &cfg.disabled_widgets,
                &cfg.picker_modes(),
            ),
        }
    }
}

fn wide_nul(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os: OsString = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

pub(super) fn local_app_data_dir() -> Option<PathBuf> {
    unsafe {
        if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KNOWN_FOLDER_FLAG(0), None)
        {
            if !pwstr.is_null() {
                let dir = pwstr.to_string().ok();
                CoTaskMemFree(Some(pwstr.0 as *const c_void));
                if let Some(dir) = dir.filter(|dir| !dir.is_empty()) {
                    return Some(PathBuf::from(dir));
                }
            }
        }
    }
    std::env::var_os("LOCALAPPDATA")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

/// Uses the local app data directory, with a temp-directory fallback for settings.
pub fn default_settings_path() -> PathBuf {
    local_app_data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("GogoIsland")
        .join("settings.json")
}

/// Optional portable config: a `portable`/`portable.txt` marker or an existing
/// `settings.json` beside the executable. The C++ app has no portable mode;
/// this helper is opt-in for callers that want it.
pub fn portable_settings_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let beside = dir.join("settings.json");
    if dir.join("portable").exists() || dir.join("portable.txt").exists() || beside.is_file() {
        Some(beside)
    } else {
        None
    }
}

fn backup_corrupt_file(path: &Path) -> bool {
    let bak = append_suffix(path, ".bak");
    if bak.exists() && fs::remove_file(&bak).is_err() {
        return false;
    }
    fs::rename(path, &bak).is_ok() || fs::copy(path, &bak).is_ok()
}

/// Load a config from `path`, starting from `fallback` and overriding only
/// fields that are present with a valid JSON type. Missing files return the
/// fallback silently. Corrupt/unparseable JSON is moved to `<path>.bak` and
/// the fallback is returned.
pub fn load_config_from_path(path: &Path, fallback: &AppConfig) -> AppConfig {
    load_settings_from_path(path, fallback).config
}

/// Loads known fields, while preventing writes to settings whose schema cannot
/// safely be replaced by this version of the application.
pub fn load_settings_from_path(path: &Path, fallback: &AppConfig) -> LoadedSettings {
    let raw = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return LoadedSettings {
                config: fallback.clone(),
                can_write: true,
                warning: None,
            };
        }
        Err(_) => {
            return LoadedSettings {
                config: fallback.clone(),
                can_write: false,
                warning: Some(SettingsLoadWarning::ReadError),
            };
        }
    };

    let value: serde_json::Value = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(_) => {
            let backed_up = backup_corrupt_file(path);
            return LoadedSettings {
                config: fallback.clone(),
                can_write: backed_up,
                warning: (!backed_up).then_some(SettingsLoadWarning::CorruptBackupFailed),
            };
        }
    };
    let Some(obj) = value.as_object() else {
        let backed_up = backup_corrupt_file(path);
        return LoadedSettings {
            config: fallback.clone(),
            can_write: backed_up,
            warning: (!backed_up).then_some(SettingsLoadWarning::CorruptBackupFailed),
        };
    };

    let mut cfg = fallback.clone();
    if let Some(skin) = obj
        .get("surface_skin")
        .and_then(|v| serde_json::from_value::<SurfaceSkin>(v.clone()).ok())
    {
        cfg.surface_skin = skin.normalize_supported();
    }
    cfg.surface_skin = cfg.surface_skin.normalize_supported();
    if let Some(order) = obj
        .get("widget_order")
        .and_then(|v| serde_json::from_value::<[PanelTab; 3]>(v.clone()).ok())
        .filter(|order| DEFAULT_WIDGET_ORDER.iter().all(|tab| order.contains(tab)))
    {
        cfg.widget_order = order;
    }
    if let Some(order) = obj
        .get("picker_order")
        .and_then(|v| v.as_array())
        .map(|order| {
            order
                .iter()
                .filter_map(|mode| serde_json::from_value(mode.clone()).ok())
                .collect::<Vec<_>>()
        })
        .filter(|order| order.iter().any(|mode: &PanelMode| mode.implemented()))
    {
        cfg.picker_order = Some(order);
    }
    let warning = match obj.get("version") {
        None => None,
        Some(version) => match version.as_u64() {
            Some(version) if version <= u64::from(SETTINGS_SCHEMA_VERSION) => None,
            Some(version) => Some(SettingsLoadWarning::FutureVersion(version)),
            None => Some(SettingsLoadWarning::InvalidVersion),
        },
    };

    if let Some(s) = obj.get("shape").and_then(|v| v.as_str()) {
        match s.to_ascii_lowercase().as_str() {
            "capsule" => cfg.shape = OverlayShape::Capsule,
            "notch" => cfg.shape = OverlayShape::Notch,
            _ => {}
        }
    }
    if let Some(s) = obj.get("scale").and_then(|v| v.as_str()) {
        match s.to_ascii_lowercase().as_str() {
            "tiny" => cfg.scale = PanelScale::Tiny,
            "extra_small" => cfg.scale = PanelScale::ExtraSmall,
            "small" => cfg.scale = PanelScale::Small,
            "large" => cfg.scale = PanelScale::Large,
            "auto" => cfg.scale = PanelScale::Standard,
            "standard" => cfg.scale = PanelScale::Standard,
            _ => {}
        }
    }
    if let Some(s) = obj.get("language").and_then(|v| v.as_str()) {
        match s.to_ascii_lowercase().as_str() {
            "en" => cfg.language = Language::En,
            "id" => cfg.language = Language::Id,
            _ => {}
        }
    }
    if let Some(s) = obj.get("monitor_device").and_then(|v| v.as_str()) {
        cfg.monitor_device = s.to_string();
    }

    if let Some(b) = obj.get("hide_when_idle").and_then(|v| v.as_bool()) {
        cfg.hide_when_idle = b;
    }
    if let Some(b) = obj.get("reduced_motion").and_then(|v| v.as_bool()) {
        cfg.reduced_motion = b;
    }
    if let Some(b) = obj.get("slow_motion").and_then(|v| v.as_bool()) {
        cfg.slow_motion = b;
    }
    if let Some(b) = obj.get("hud_volume_enabled").and_then(|v| v.as_bool()) {
        cfg.hud_volume_enabled = b;
    }
    if let Some(b) = obj.get("hud_brightness_enabled").and_then(|v| v.as_bool()) {
        cfg.hud_brightness_enabled = b;
    }
    if let Some(b) = obj.get("show_battery").and_then(|v| v.as_bool()) {
        cfg.show_battery = b;
    }
    if let Some(b) = obj.get("show_mascot").and_then(|v| v.as_bool()) {
        cfg.show_mascot = b;
    }
    if let Some(b) = obj.get("hotkey_enabled").and_then(|v| v.as_bool()) {
        cfg.hotkey_enabled = b;
    }
    if let Some(b) = obj.get("first_run_hint_shown").and_then(|v| v.as_bool()) {
        cfg.first_run_hint_shown = b;
    }
    if let Some(b) = obj.get("lyrics_enabled").and_then(|v| v.as_bool()) {
        cfg.lyrics_enabled = b;
    }
    if let Some(b) = obj.get("lyrics_online_enabled").and_then(|v| v.as_bool()) {
        cfg.lyrics_online_enabled = b;
    }
    if let Some(b) = obj.get("auto_hide_fullscreen").and_then(|v| v.as_bool()) {
        cfg.auto_hide_fullscreen = b;
    }
    if let Some(b) = obj.get("auto_hide_maximized").and_then(|v| v.as_bool()) {
        cfg.auto_hide_maximized = b;
    }
    if let Some(s) = obj.get("fullscreen_style").and_then(|v| v.as_str()) {
        match s.to_ascii_lowercase().as_str() {
            "smart_peek" | "smartpeek" => cfg.fullscreen_style = FullscreenStyle::SmartPeek,
            "total_hide" | "totalhide" => cfg.fullscreen_style = FullscreenStyle::TotalHide,
            _ => {}
        }
    }
    if let Some(s) = obj.get("open_mode").and_then(|v| v.as_str()) {
        match s.to_ascii_lowercase().as_str() {
            "hover" => cfg.open_mode = IslandOpenMode::Hover,
            "click" => cfg.open_mode = IslandOpenMode::Click,
            _ => {}
        }
    }
    cfg.hover_open_delay_ms = obj
        .get("hover_open_delay_ms")
        .and_then(|v| v.as_u64())
        .map(|v| normalize_hover_open_delay_ms(v.min(u32::MAX as u64) as u32))
        .unwrap_or(DEFAULT_HOVER_OPEN_DELAY_MS);
    if let Some(b) = obj.get("auto_check_updates").and_then(|v| v.as_bool()) {
        cfg.auto_check_updates = b;
    }
    if let Some(ts) = obj.get("last_update_check_sec").and_then(|v| v.as_u64()) {
        cfg.last_update_check_sec = ts;
    }
    if let Some(b) = obj.get("quiet_focus_mode").and_then(|v| v.as_bool()) {
        cfg.quiet_focus_mode = b;
    }
    if let Some(s) = obj.get("daily_focus_date").and_then(|v| v.as_str()) {
        cfg.daily_focus_date = s.to_string();
    }
    if let Some(n) = obj.get("daily_focus_sessions").and_then(|v| v.as_u64()) {
        cfg.daily_focus_sessions = n.min(u32::MAX as u64) as u32;
    }
    if let Some(n) = obj.get("daily_focus_minutes").and_then(|v| v.as_u64()) {
        cfg.daily_focus_minutes = n.min(u32::MAX as u64) as u32;
    }
    if let Some(s) = obj
        .get("last_seen_changelog_version")
        .and_then(|v| v.as_str())
    {
        cfg.last_seen_changelog_version = s.to_string();
    }
    if let Some(arr) = obj.get("disabled_widgets").and_then(|v| v.as_array()) {
        let parsed: Vec<PanelMode> = arr
            .iter()
            .filter_map(|v| serde_json::from_value::<PanelMode>(v.clone()).ok())
            .collect();
        cfg.disabled_widgets = AppConfig::sanitize_disabled_widgets(&parsed, &cfg.picker_modes());
    } else {
        cfg.disabled_widgets =
            AppConfig::sanitize_disabled_widgets(&cfg.disabled_widgets, &cfg.picker_modes());
    }

    LoadedSettings {
        config: cfg,
        can_write: warning.is_none(),
        warning,
    }
}

/// Atomically save `cfg` as versioned JSON: write `<path>.tmp`, flush, then
/// `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`.
pub fn save_config_to_path(path: &Path, cfg: &AppConfig) -> bool {
    if path.as_os_str().is_empty() {
        return false;
    }
    if !existing_schema_allows_write(path) {
        return false;
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }

    let dto = ConfigDto::from_config(cfg);
    let mut body = match serde_json::to_string_pretty(&dto) {
        Ok(s) => s,
        Err(_) => return false,
    };
    body.push('\n');

    let tmp = append_suffix(path, ".tmp");
    let write_result = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(body.as_bytes())?;
        f.flush()?;
        let _ = f.sync_all();
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }

    unsafe {
        let src = wide_nul(tmp.as_os_str());
        let dst = wide_nul(path.as_os_str());
        let moved = MoveFileExW(
            PCWSTR(src.as_ptr()),
            PCWSTR(dst.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .is_ok();
        if !moved {
            let _ = fs::remove_file(&tmp);
        }
        moved
    }
}

fn existing_schema_allows_write(path: &Path) -> bool {
    let raw = match fs::read(path) {
        Ok(raw) => raw,
        Err(err) => return err.kind() == std::io::ErrorKind::NotFound,
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return false;
    };
    let Some(obj) = value.as_object() else {
        return false;
    };
    match obj.get("version") {
        None => true,
        Some(version) => version
            .as_u64()
            .is_some_and(|version| version <= u64::from(SETTINGS_SCHEMA_VERSION)),
    }
}

struct WriterShared {
    pending: Option<AppConfig>,
    flush_at: Option<Instant>,
    stopping: bool,
    stopped: bool,
}

/// Debounced background settings writer. Rapid `request_save` calls coalesce
/// onto the latest config; the worker waits `debounce_ms` after the last edit
/// before writing. `flush_and_stop` (and `Drop`) writes any pending config
/// synchronously before returning.
pub struct AsyncSettingsWriter {
    path: PathBuf,
    can_write: bool,
    debounce: Duration,
    shared: Arc<(Mutex<WriterShared>, Condvar)>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl AsyncSettingsWriter {
    pub fn new(path: PathBuf, debounce_ms: u64) -> Self {
        Self::new_with_write_permission(path, debounce_ms, true)
    }

    pub fn new_with_write_permission(path: PathBuf, debounce_ms: u64, can_write: bool) -> Self {
        let shared = Arc::new((
            Mutex::new(WriterShared {
                pending: None,
                flush_at: None,
                stopping: false,
                stopped: false,
            }),
            Condvar::new(),
        ));
        let handle = if can_write && !path.as_os_str().is_empty() {
            let worker_path = path.clone();
            let worker_shared = Arc::clone(&shared);
            thread::Builder::new()
                .name("gogoisland-settings-writer".into())
                .spawn(move || writer_loop(worker_path, worker_shared))
                .ok()
        } else {
            None
        };
        Self {
            path,
            can_write,
            debounce: Duration::from_millis(debounce_ms),
            shared,
            worker: Mutex::new(handle),
        }
    }

    pub fn request_save(&self, cfg: &AppConfig) -> bool {
        if !self.can_write || self.path.as_os_str().is_empty() {
            return false;
        }
        let (lock, cv) = &*self.shared;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if guard.stopped || guard.stopping {
            return false;
        }
        guard.pending = Some(cfg.clone());
        guard.flush_at = Some(Instant::now() + self.debounce);
        drop(guard);
        cv.notify_one();
        true
    }

    pub fn flush_and_stop(&self) {
        {
            let (lock, cv) = &*self.shared;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            if guard.stopped {
                return;
            }
            guard.stopping = true;
            cv.notify_all();
        }
        let handle = {
            let mut guard = self.worker.lock().unwrap_or_else(|e| e.into_inner());
            guard.take()
        };
        if let Some(handle) = handle {
            let _ = handle.join();
        }
        {
            let (lock, _cv) = &*self.shared;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.stopped = true;
            guard.pending = None;
        }
    }
}

impl Drop for AsyncSettingsWriter {
    fn drop(&mut self) {
        self.flush_and_stop();
    }
}

fn writer_loop(path: PathBuf, shared: Arc<(Mutex<WriterShared>, Condvar)>) {
    let (lock, cv) = &*shared;
    loop {
        let to_write: Option<AppConfig>;
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            while guard.pending.is_none() && !guard.stopping {
                guard = cv.wait(guard).unwrap_or_else(|e| e.into_inner());
            }
            if guard.pending.is_some() && !guard.stopping {
                while let Some(flush_at) = guard.flush_at {
                    let now = Instant::now();
                    if now >= flush_at {
                        break;
                    }
                    let wait_for = flush_at.saturating_duration_since(now);
                    let (next, _timeout) = cv
                        .wait_timeout(guard, wait_for)
                        .unwrap_or_else(|e| e.into_inner());
                    guard = next;
                    if guard.stopping || guard.pending.is_none() {
                        break;
                    }
                }
            }
            if let Some(cfg) = guard.pending.take() {
                to_write = Some(cfg);
            } else if guard.stopping {
                break;
            } else {
                continue;
            }
        }
        if let Some(cfg) = to_write {
            let _ = save_config_to_path(&path, &cfg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::AppConfig;

    fn temp_test_dir(name: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "gogoisland_settings_test_{}_{}_{}",
            std::process::id(),
            name,
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn invalid_widget_order_and_skin_preserve_other_settings() {
        let dir = temp_test_dir("invalid_order");
        let path = dir.join("settings.json");
        fs::write(&path,r#"{"widget_order":["music","music","device"],"surface_skin":"invalid","reduced_motion":true}"#).unwrap();
        let cfg = load_config_from_path(&path, &AppConfig::default());
        assert!(cfg.reduced_motion);
        assert_eq!(cfg.widget_order, DEFAULT_WIDGET_ORDER);
        assert_eq!(cfg.surface_skin, SurfaceSkin::AppleOled);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migrates_legacy_picker_and_filters_removed_widgets() {
        use PanelMode::*;
        let dir = temp_test_dir("control_center_order");
        let path = dir.join("settings.json");
        fs::write(
            &path,
            r#"{"picker_order":["Today","Notes","Music","Focus"],"clipboard_enabled":true,"disabled_widgets":["Notes","Today"]}"#,
        )
        .unwrap();
        let fallback = AppConfig::default();
        let legacy = load_config_from_path(&path, &fallback);
        assert_eq!(legacy.picker_modes(), [Music, Focus, ControlCenter]);
        assert_eq!(legacy.enabled_picker_modes(), [Music, Focus, ControlCenter]);
        assert!(legacy.disabled_widgets.is_empty());

        fs::write(
            &path,
            r#"{"widget_order":["time","device","music"],"disabled_widgets":[]}"#,
        )
        .unwrap();
        let mut saved = load_config_from_path(&path, &fallback);
        assert_eq!(saved.enabled_picker_modes(), [Focus, Music, ControlCenter]);
        saved.picker_order = Some(vec![ControlCenter, Music, Focus]);
        assert!(save_config_to_path(&path, &saved));
        let restored = load_config_from_path(&path, &fallback);
        assert_eq!(
            restored.enabled_picker_modes(),
            [ControlCenter, Music, Focus]
        );
        assert!(restored.disabled_widgets.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn scale_migrates_auto_to_standard() {
        use PanelScale::*;
        assert_eq!(AppConfig::default().scale, Standard);
        assert!(!AppConfig::default().hotkey_enabled);
        assert_eq!(
            PanelScale::ALL.map(PanelScale::factor),
            [0.7, 0.8, 0.9, 1.0, 1.2]
        );
        assert_eq!(Large.factor(), 1.2);
        let dir = std::env::temp_dir().join(format!("gogo-scale-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        for (key, scale) in [
            ("tiny", Tiny),
            ("extra_small", ExtraSmall),
            ("small", Small),
            ("standard", Standard),
            ("large", Large),
            ("auto", Standard),
        ] {
            fs::write(&path, format!(r#"{{"scale":"{key}"}}"#)).unwrap();
            let cfg = load_config_from_path(&path, &AppConfig::default());
            assert_eq!(cfg.scale, scale);
            assert!(save_config_to_path(&path, &cfg));
            assert_eq!(
                load_config_from_path(&path, &AppConfig::default()).scale,
                scale
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn legacy_skin_and_hover_delay_auto_migrate() {
        let dir = temp_test_dir("legacy_skin_and_delay");
        let path = dir.join("settings.json");

        for (raw_skin, raw_delay, expected_skin, expected_delay) in [
            ("frosted_glass", 290, SurfaceSkin::AppleOled, 200),
            ("frost_light", 200, SurfaceSkin::WarmPaper, 200),
            ("warm_paper", 100, SurfaceSkin::WarmPaper, 100),
            ("apple_oled", 60, SurfaceSkin::AppleOled, 60),
            ("apple_oled", 0, SurfaceSkin::AppleOled, 60),
            ("apple_oled", 999, SurfaceSkin::AppleOled, 200),
        ] {
            fs::write(
                &path,
                format!(
                    r#"{{"version": 1, "surface_skin": "{raw_skin}", "hover_open_delay_ms": {raw_delay}}}"#
                ),
            )
            .unwrap();
            let loaded = load_config_from_path(&path, &AppConfig::default());
            assert_eq!(loaded.surface_skin, expected_skin);
            assert_eq!(loaded.hover_open_delay_ms, expected_delay);
            assert!(save_config_to_path(&path, &loaded));
            let reloaded = load_config_from_path(&path, &AppConfig::default());
            assert_eq!(reloaded.hover_open_delay_ms, expected_delay);
        }

        let _ = fs::remove_dir_all(&dir);
    }

    fn all_nondefault_config() -> AppConfig {
        AppConfig {
            surface_skin: SurfaceSkin::WarmPaper,
            widget_order: [PanelTab::Device, PanelTab::Music, PanelTab::Time],
            picker_order: Some(vec![
                PanelMode::ControlCenter,
                PanelMode::Music,
                PanelMode::Focus,
            ]),
            shape: OverlayShape::Capsule,
            scale: PanelScale::Large,
            hide_when_idle: true,
            language: Language::En,
            reduced_motion: true,
            slow_motion: true,
            monitor_device: "\\\\.\\DISPLAY2".to_string(),
            hud_volume_enabled: false,
            hud_brightness_enabled: false,
            show_battery: false,
            show_mascot: false,
            hotkey_enabled: true,
            first_run_hint_shown: true,
            lyrics_enabled: true,
            lyrics_online_enabled: true,
            auto_hide_fullscreen: false,
            auto_hide_maximized: true,
            fullscreen_style: FullscreenStyle::TotalHide,
            open_mode: IslandOpenMode::Click,
            hover_open_delay_ms: DEFAULT_HOVER_OPEN_DELAY_MS,
            auto_check_updates: false,
            last_update_check_sec: 1_700_000_123,
            quiet_focus_mode: true,
            daily_focus_date: "2026-12-20".to_string(),
            daily_focus_sessions: 3,
            daily_focus_minutes: 150,
            last_seen_changelog_version: "0.3.6".to_string(),
            disabled_widgets: vec![PanelMode::Focus],
        }
    }

    #[test]
    fn roundtrip_all_fields() {
        let dir = temp_test_dir("roundtrip");
        let path = dir.join("nested").join("settings.json");
        let cfg = all_nondefault_config();

        assert!(save_config_to_path(&path, &cfg));
        assert!(path.is_file());
        assert!(!append_suffix(&path, ".tmp").exists());

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"version\": 1"));
        assert!(text.contains("\"shape\": \"capsule\""));
        assert!(text.contains("\"scale\": \"large\""));
        assert!(text.contains("\"language\": \"en\""));
        // Key order parity with the C++ writer.
        let keys = [
            "\"version\"",
            "\"shape\"",
            "\"scale\"",
            "\"hide_when_idle\"",
            "\"language\"",
            "\"reduced_motion\"",
            "\"slow_motion\"",
            "\"monitor_device\"",
            "\"hud_volume_enabled\"",
            "\"hud_brightness_enabled\"",
            "\"show_battery\"",
            "\"show_mascot\"",
            "\"hotkey_enabled\"",
            "\"first_run_hint_shown\"",
            "\"lyrics_enabled\"",
            "\"lyrics_online_enabled\"",
            "\"auto_hide_fullscreen\"",
            "\"fullscreen_style\"",
            "\"hover_open_delay_ms\"",
            "\"open_mode\"",
            "\"auto_hide_maximized\"",
        ];
        let mut last = 0usize;
        for key in keys {
            let pos = text
                .find(key)
                .unwrap_or_else(|| panic!("missing key {key}"));
            assert!(pos >= last, "key {key} out of order");
            last = pos;
        }

        let loaded = load_config_from_path(&path, &AppConfig::default());
        assert_eq!(loaded, cfg);

        // Defaults serialize with the C++ lowercase names.
        let default_path = dir.join("default.json");
        assert!(save_config_to_path(&default_path, &AppConfig::default()));
        let default_text = fs::read_to_string(&default_path).unwrap();
        assert!(default_text.contains("\"shape\": \"notch\""));
        assert!(default_text.contains("\"scale\": \"standard\""));
        assert!(default_text.contains("\"language\": \"id\""));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_and_unknown_keys_tolerated() {
        let dir = temp_test_dir("tolerant");
        let path = dir.join("settings.json");
        let fallback = all_nondefault_config();
        fs::write(
            &path,
            r#"{
                "version": 1,
                "shape": "notch",
                "scale": "not-a-real-scale",
                "language": "ID",
                "hide_when_idle": "not-a-bool",
                "show_battery": false,
                "future_key": {"nested": [1, 2, 3]},
                "monitor_device": "\\\\.\\DISPLAY3"
            }"#,
        )
        .unwrap();

        let loaded = load_config_from_path(&path, &fallback);
        assert_eq!(loaded.shape, OverlayShape::Notch);
        assert_eq!(loaded.language, Language::Id);
        assert!(!loaded.show_battery);
        assert_eq!(loaded.monitor_device, "\\\\.\\DISPLAY3");
        // Invalid/missing fields keep fallback values.
        assert_eq!(loaded.scale, fallback.scale);
        assert_eq!(loaded.hide_when_idle, fallback.hide_when_idle);
        assert_eq!(loaded.slow_motion, fallback.slow_motion);
        assert_eq!(loaded.lyrics_enabled, fallback.lyrics_enabled);

        // Empty object preserves the whole fallback.
        let empty_path = dir.join("empty.json");
        fs::write(&empty_path, "{}").unwrap();
        assert_eq!(load_config_from_path(&empty_path, &fallback), fallback);

        // Legacy settings without open_mode or auto_hide_maximized load defaults.
        let legacy_path = dir.join("legacy.json");
        fs::write(
            &legacy_path,
            r#"{"version": 1, "auto_hide_fullscreen": false, "hover_open_delay_ms": 100}"#,
        )
        .unwrap();
        let legacy = load_config_from_path(&legacy_path, &AppConfig::default());
        assert!(legacy.disabled_widgets.is_empty());
        assert_eq!(legacy.open_mode, IslandOpenMode::Hover);
        assert!(!legacy.auto_hide_maximized);
        assert!(!legacy.auto_hide_fullscreen);
        assert_eq!(legacy.hover_open_delay_ms, 100);

        // Case-insensitive open_mode and invalid values preserve fallback.
        let case_path = dir.join("open_mode_case.json");
        fs::write(
            &case_path,
            r#"{"version": 1, "open_mode": "Click", "auto_hide_maximized": true}"#,
        )
        .unwrap();
        let parsed = load_config_from_path(&case_path, &AppConfig::default());
        assert_eq!(parsed.open_mode, IslandOpenMode::Click);
        assert!(parsed.auto_hide_maximized);

        let bad_path = dir.join("open_mode_bad.json");
        fs::write(
            &bad_path,
            r#"{"version": 1, "open_mode": "double_click", "auto_hide_maximized": "yes"}"#,
        )
        .unwrap();
        let kept = load_config_from_path(&bad_path, &parsed);
        assert_eq!(kept.open_mode, IslandOpenMode::Click);
        assert!(kept.auto_hide_maximized);

        // Missing file returns fallback silently without creating a backup.
        let missing = dir.join("does-not-exist.json");
        assert_eq!(load_config_from_path(&missing, &fallback), fallback);
        assert!(!append_suffix(&missing, ".bak").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn future_schema_is_loaded_read_only_and_never_replaced() {
        let dir = temp_test_dir("future_schema");
        let path = dir.join("settings.json");
        let original = r#"{"version": 2, "shape": "capsule", "future": {"keep": true}}"#;
        fs::write(&path, original).unwrap();

        let loaded = load_settings_from_path(&path, &AppConfig::default());
        assert_eq!(loaded.config.shape, OverlayShape::Capsule);
        assert!(!loaded.can_write);
        assert_eq!(loaded.warning, Some(SettingsLoadWarning::FutureVersion(2)));
        assert!(!save_config_to_path(&path, &AppConfig::default()));

        let writer = AsyncSettingsWriter::new_with_write_permission(path.clone(), 0, false);
        assert!(!writer.request_save(&AppConfig::default()));
        writer.flush_and_stop();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_schema_version_is_read_only() {
        let dir = temp_test_dir("invalid_schema_version");
        let path = dir.join("settings.json");
        fs::write(&path, r#"{"version": "next", "shape": "capsule"}"#).unwrap();

        let loaded = load_settings_from_path(&path, &AppConfig::default());
        assert_eq!(loaded.config.shape, OverlayShape::Capsule);
        assert!(!loaded.can_write);
        assert_eq!(loaded.warning, Some(SettingsLoadWarning::InvalidVersion));
        assert!(!save_config_to_path(&path, &AppConfig::default()));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_json_backs_up_and_falls_back() {
        let dir = temp_test_dir("corrupt");
        let path = dir.join("settings.json");
        let fallback = all_nondefault_config();
        let corrupt = "{ this is not valid json";
        fs::write(&path, corrupt).unwrap();

        let loaded = load_config_from_path(&path, &fallback);
        assert_eq!(loaded, fallback);
        assert!(!path.exists());
        let bak = append_suffix(&path, ".bak");
        assert!(bak.is_file());
        assert_eq!(fs::read_to_string(&bak).unwrap(), corrupt);

        // Subsequent load silently uses the fallback.
        let loaded_again = load_config_from_path(&path, &fallback);
        assert_eq!(loaded_again, fallback);
        assert_eq!(fs::read_to_string(&bak).unwrap(), corrupt);

        // Valid JSON that is not an object is also treated as corrupt.
        let array_path = dir.join("array.json");
        fs::write(&array_path, "[1, 2, 3]").unwrap();
        assert_eq!(load_config_from_path(&array_path, &fallback), fallback);
        assert!(!array_path.exists());
        assert!(append_suffix(&array_path, ".bak").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn async_writer_coalesces_and_flushes() {
        let dir = temp_test_dir("async_flush");
        let path = dir.join("settings.json");
        let cfg_a = AppConfig::default();
        let cfg_b = all_nondefault_config();

        let writer = AsyncSettingsWriter::new(path.clone(), 60_000);
        writer.request_save(&cfg_a);
        writer.request_save(&cfg_b);
        writer.flush_and_stop();
        assert!(path.is_file());
        assert_eq!(load_config_from_path(&path, &AppConfig::default()), cfg_b);

        // Idempotent stop, and saves after stop are ignored.
        writer.flush_and_stop();
        writer.request_save(&cfg_a);
        assert_eq!(load_config_from_path(&path, &AppConfig::default()), cfg_b);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn async_writer_writes_after_debounce() {
        let dir = temp_test_dir("async_debounce");
        let path = dir.join("settings.json");
        let cfg = all_nondefault_config();

        let writer = AsyncSettingsWriter::new(path.clone(), 25);
        writer.request_save(&cfg);
        let deadline = Instant::now() + Duration::from_secs(3);
        while !path.is_file() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(path.is_file(), "debounced writer did not create the file");
        assert_eq!(load_config_from_path(&path, &AppConfig::default()), cfg);
        writer.flush_and_stop();

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_path_is_in_localappdata_gogoisland() {
        let p = default_settings_path();
        assert_eq!(
            p.file_name().and_then(|n| n.to_str()),
            Some("settings.json")
        );
        let parent = p
            .parent()
            .and_then(|d| d.file_name())
            .and_then(|n| n.to_str());
        assert_eq!(parent, Some("GogoIsland"));
        // Portable lookup is opt-in and must never panic.
        let _ = portable_settings_path();
    }

    #[test]
    fn async_writer_drop_flushes_pending() {
        let dir = temp_test_dir("async_drop");
        let path = dir.join("settings.json");
        let cfg = all_nondefault_config();
        {
            let writer = AsyncSettingsWriter::new(path.clone(), 60_000);
            writer.request_save(&cfg);
        }
        assert!(path.is_file());
        assert_eq!(load_config_from_path(&path, &AppConfig::default()), cfg);

        // Empty path writer is a no-op.
        let noop = AsyncSettingsWriter::new(PathBuf::new(), 10);
        noop.request_save(&cfg);
        noop.flush_and_stop();

        let _ = fs::remove_dir_all(&dir);
    }
}
