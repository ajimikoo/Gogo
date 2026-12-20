use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use windows::{
    core::PCWSTR,
    Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH},
};

use crate::core::notes::{normalize_note, MAX_NOTE_BYTES};

pub fn path() -> Option<PathBuf> {
    crate::platform::settings_store::local_app_data_dir()
        .map(|dir| dir.join("GogoIsland").join("scratchpad.txt"))
}

pub fn load(path: &Path) -> io::Result<String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(err) => return Err(err),
    };
    let mut text = String::new();
    file.take(MAX_NOTE_BYTES as u64 + 1)
        .read_to_string(&mut text)?;
    if text.len() > MAX_NOTE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "scratchpad exceeds its size limit",
        ));
    }
    Ok(normalize_note(&text))
}

pub fn save(path: &Path, text: &str) -> io::Result<()> {
    if text.len() > MAX_NOTE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "scratchpad exceeds its size limit",
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = path.with_extension(format!("{}-{stamp}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = (|| {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        let wide = |path: &Path| {
            path.as_os_str()
                .encode_wide()
                .chain([0])
                .collect::<Vec<u16>>()
        };
        let src = wide(&temp);
        let dst = wide(path);
        unsafe {
            MoveFileExW(
                PCWSTR(src.as_ptr()),
                PCWSTR(dst.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(io::Error::other)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomically_replaces_and_clears_only_the_draft() {
        let dir = std::env::temp_dir().join(format!("gogo-scratchpad-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("scratchpad.txt");
        assert!(load(&path).unwrap().is_empty());
        let text = "Draft 📝\nCatatan";
        save(&path, text).unwrap();
        assert_eq!(load(&path).unwrap(), text);
        assert!(save(&path, &"x".repeat(MAX_NOTE_BYTES + 1)).is_err());
        assert_eq!(load(&path).unwrap(), text);
        save(&path, "").unwrap();
        assert!(load(&path).unwrap().is_empty());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
