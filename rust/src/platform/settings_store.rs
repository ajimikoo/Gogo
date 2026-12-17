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

use crate::core::model::{AppConfig, Language, OverlayShape, PanelScale};

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Serialize)]
struct ConfigDto<'a> {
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
}

impl<'a> ConfigDto<'a> {
    fn from_config(cfg: &'a AppConfig) -> Self {
        let shape = match cfg.shape {
            OverlayShape::Notch => "notch",
            OverlayShape::Capsule => "capsule",
        };
        let scale = match cfg.scale {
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

/// `%LOCALAPPDATA%\GogoIsland\settings.json` via `SHGetKnownFolderPath`, with
/// `LOCALAPPDATA` and temp-directory fallbacks.
pub fn default_settings_path() -> PathBuf {
    unsafe {
        if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KNOWN_FOLDER_FLAG(0), None) {
            if !pwstr.is_null() {
                let dir = pwstr.to_string().ok();
                CoTaskMemFree(Some(pwstr.0 as *const c_void));
                if let Some(dir) = dir {
                    if !dir.is_empty() {
                        return PathBuf::from(dir).join("GogoIsland").join("settings.json");
                    }
                }
            }
        }
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(std::env::temp_dir);
    base.join("GogoIsland").join("settings.json")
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

fn backup_corrupt_file(path: &Path) {
    let bak = append_suffix(path, ".bak");
    let _ = fs::remove_file(&bak);
    if fs::rename(path, &bak).is_err() {
        let _ = fs::copy(path, &bak);
    }
}

/// Load a config from `path`, starting from `fallback` and overriding only
/// fields that are present with a valid JSON type. Missing files return the
/// fallback silently. Corrupt/unparseable JSON is moved to `<path>.bak` and
/// the fallback is returned.
pub fn load_config_from_path(path: &Path, fallback: &AppConfig) -> AppConfig {
    let raw = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => return fallback.clone(),
    };

    let value: serde_json::Value = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(_) => {
            backup_corrupt_file(path);
            return fallback.clone();
        }
    };
    let Some(obj) = value.as_object() else {
        backup_corrupt_file(path);
        return fallback.clone();
    };

    let mut cfg = fallback.clone();

    if let Some(s) = obj.get("shape").and_then(|v| v.as_str()) {
        match s.to_ascii_lowercase().as_str() {
            "capsule" => cfg.shape = OverlayShape::Capsule,
            "notch" => cfg.shape = OverlayShape::Notch,
            _ => {}
        }
    }
    if let Some(s) = obj.get("scale").and_then(|v| v.as_str()) {
        match s.to_ascii_lowercase().as_str() {
            "small" => cfg.scale = PanelScale::Small,
            "large" => cfg.scale = PanelScale::Large,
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

    cfg
}

/// Atomically save `cfg` as versioned JSON: write `<path>.tmp`, flush, then
/// `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`.
pub fn save_config_to_path(path: &Path, cfg: &AppConfig) -> bool {
    if path.as_os_str().is_empty() {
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
    debounce: Duration,
    shared: Arc<(Mutex<WriterShared>, Condvar)>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl AsyncSettingsWriter {
    pub fn new(path: PathBuf, debounce_ms: u64) -> Self {
        let shared = Arc::new((
            Mutex::new(WriterShared {
                pending: None,
                flush_at: None,
                stopping: false,
                stopped: false,
            }),
            Condvar::new(),
        ));
        let handle = if !path.as_os_str().is_empty() {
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
            debounce: Duration::from_millis(debounce_ms),
            shared,
            worker: Mutex::new(handle),
        }
    }

    pub fn request_save(&self, cfg: &AppConfig) {
        if self.path.as_os_str().is_empty() {
            return;
        }
        let (lock, cv) = &*self.shared;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if guard.stopped || guard.stopping {
            return;
        }
        guard.pending = Some(cfg.clone());
        guard.flush_at = Some(Instant::now() + self.debounce);
        drop(guard);
        cv.notify_one();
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
                loop {
                    let Some(flush_at) = guard.flush_at else {
                        break;
                    };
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

    fn all_nondefault_config() -> AppConfig {
        AppConfig {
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
        ];
        let mut last = 0usize;
        for key in keys {
            let pos = text.find(key).unwrap_or_else(|| panic!("missing key {key}"));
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

        // Missing file returns fallback silently without creating a backup.
        let missing = dir.join("does-not-exist.json");
        assert_eq!(load_config_from_path(&missing, &fallback), fallback);
        assert!(!append_suffix(&missing, ".bak").exists());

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
        assert_eq!(p.file_name().and_then(|n| n.to_str()), Some("settings.json"));
        let parent = p.parent().and_then(|d| d.file_name()).and_then(|n| n.to_str());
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
