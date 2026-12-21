//! Versioned local-only JSON store for Quick Tasks (`tasks.json`).
//!
//! Uses atomic temp-file write + `MoveFileExW` replacement following the same
//! persistence pattern as `settings_store.rs`. Zero network or telemetry.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

pub const TASKS_SCHEMA_VERSION: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedTask {
    pub id: u64,
    pub title: String,
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
struct TaskItemDto {
    id: u64,
    title: String,
    done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    due: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
struct TasksFileDto {
    version: u32,
    items: Vec<TaskItemDto>,
}

fn wide_nul(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os: OsString = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Resolves `%LOCALAPPDATA%\GogoIsland\tasks.json`, matching `settings_store::default_settings_path`.
pub fn tasks_file_path() -> Option<PathBuf> {
    let settings = crate::platform::settings_store::default_settings_path();
    settings.parent().map(|dir| dir.join("tasks.json"))
}

/// Loads persisted tasks from the default path.
/// Returns an empty `Vec` on missing or corrupt files and never panics.
pub fn load_tasks() -> Vec<PersistedTask> {
    let Some(path) = tasks_file_path() else {
        return Vec::new();
    };
    load_tasks_from_path(&path).unwrap_or_default()
}

/// Loads persisted tasks from an explicit file path.
pub fn load_tasks_from_path(path: &Path) -> Result<Vec<PersistedTask>, String> {
    let raw = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(format!("failed to read tasks file: {err}")),
    };

    let dto: TasksFileDto =
        serde_json::from_slice(&raw).map_err(|err| format!("invalid tasks JSON: {err}"))?;

    if dto.version > TASKS_SCHEMA_VERSION {
        return Err(format!("unsupported tasks schema version {}", dto.version));
    }

    Ok(dto
        .items
        .into_iter()
        .map(|item| PersistedTask {
            id: item.id,
            title: item.title,
            done: item.done,
            due: item.due,
        })
        .collect())
}

/// Atomically saves tasks to the default `%LOCALAPPDATA%\GogoIsland\tasks.json` path.
pub fn save_tasks(items: &[PersistedTask]) -> Result<(), String> {
    let path = tasks_file_path().ok_or_else(|| "unable to resolve tasks file path".to_string())?;
    save_tasks_to_path(&path, items)
}

/// Atomically saves tasks to `path`: creates parent directory, writes `<path>.tmp`,
/// flushes and syncs to disk, then replaces `path` with `MoveFileExW`.
pub fn save_tasks_to_path(path: &Path, items: &[PersistedTask]) -> Result<(), String> {
    let dto = TasksFileDto {
        version: TASKS_SCHEMA_VERSION,
        items: items
            .iter()
            .map(|item| TaskItemDto {
                id: item.id,
                title: item.title.clone(),
                done: item.done,
                due: item.due,
            })
            .collect(),
    };

    let mut body = serde_json::to_string_pretty(&dto)
        .map_err(|err| format!("failed to serialize tasks: {err}"))?;
    body.push('\n');

    atomic_write(path, body.as_bytes()).map_err(|err| err.to_string())
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let tmp = append_suffix(path, ".tmp");
    let write_result = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.flush()?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }

    let moved = unsafe {
        let src = wide_nul(tmp.as_os_str());
        let dst = wide_nul(path.as_os_str());
        MoveFileExW(
            PCWSTR(src.as_ptr()),
            PCWSTR(dst.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if let Err(err) = moved {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(name: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "gogoisland_tasks_test_{}_{}_{}",
            std::process::id(),
            name,
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn roundtrip_save_and_load() {
        let dir = temp_test_dir("roundtrip");
        let path = dir.join("nested").join("tasks.json");
        let items = vec![
            PersistedTask {
                id: 1,
                title: "UX audit".to_string(),
                done: false,
                due: None,
            },
            PersistedTask {
                id: 2,
                title: "Ship Phase 1".to_string(),
                done: true,
                due: None,
            },
        ];

        save_tasks_to_path(&path, &items).expect("save succeeds");
        assert!(path.is_file());
        assert!(!append_suffix(&path, ".tmp").exists());

        let text = fs::read_to_string(&path).expect("read saved file");
        assert!(text.contains("\"version\": 2"));
        assert!(text.contains("\"UX audit\""));

        let loaded = load_tasks_from_path(&path).expect("load succeeds");
        assert_eq!(loaded, items);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_legacy_order_and_persists_optional_due_date() {
        let dir = temp_test_dir("migration");
        let path = dir.join("tasks.json");
        fs::write(&path, br#"{"version":1,"items":[{"id":8,"title":"First","done":true},{"id":3,"title":"Second","done":false}]}"#).unwrap();
        let mut tasks = load_tasks_from_path(&path).unwrap();
        assert_eq!(tasks.iter().map(|task| task.id).collect::<Vec<_>>(), [8, 3]);
        assert!(tasks[0].done && tasks.iter().all(|task| task.due.is_none()));
        tasks[1].due = Some(1797868800);
        save_tasks_to_path(&path, &tasks).unwrap();
        assert_eq!(load_tasks_from_path(&path).unwrap(), tasks);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_returns_empty_vec() {
        let dir = temp_test_dir("missing");
        let path = dir.join("does_not_exist.json");

        let loaded = load_tasks_from_path(&path).expect("missing file is Ok(empty)");
        assert!(loaded.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_json_returns_error_gracefully() {
        let dir = temp_test_dir("corrupt");
        let path = dir.join("tasks.json");
        fs::write(&path, "{not valid json!!!").expect("write corrupt file");

        assert!(load_tasks_from_path(&path).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preserves_empty_titles_and_many_items() {
        let dir = temp_test_dir("many");
        let path = dir.join("tasks.json");
        let mut items: Vec<PersistedTask> = (1..=64)
            .map(|id| PersistedTask {
                id,
                title: if id % 2 == 0 {
                    String::new()
                } else {
                    format!("Task #{id}")
                },
                done: id % 3 == 0,
                due: None,
            })
            .collect();
        items.push(PersistedTask {
            id: 65,
            title: String::new(),
            done: false,
            due: None,
        });

        save_tasks_to_path(&path, &items).expect("save succeeds");
        let loaded = load_tasks_from_path(&path).expect("load succeeds");
        assert_eq!(loaded.len(), items.len());
        assert_eq!(loaded, items);

        let _ = fs::remove_dir_all(&dir);
    }
}
