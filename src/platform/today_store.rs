//! Calendar sources and their offline cache. Subscription credentials use Windows DPAPI.

use crate::core::today::{https_parts, parse_ics, Event, TodayTab, MAX_ICS_BYTES};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

fn default_can_write() -> bool {
    true
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct CalendarStore {
    pub tab: TodayTab,
    pub manual: Vec<Event>,
    pub imported: Vec<Event>,
    pub subscribed: Vec<Event>,
    pub auto_sync: bool,
    pub synced_at: Option<i64>,
    credential: Vec<u8>,
    #[serde(skip, default = "default_can_write")]
    can_write: bool,
}

impl Default for CalendarStore {
    fn default() -> Self {
        Self {
            tab: TodayTab::default(),
            manual: Vec::new(),
            imported: Vec::new(),
            subscribed: Vec::new(),
            auto_sync: false,
            synced_at: None,
            credential: Vec::new(),
            can_write: true,
        }
    }
}

impl CalendarStore {
    pub fn load() -> Self {
        Self::load_from(&path())
    }

    fn load_from(file: &Path) -> Self {
        match std::fs::read(file) {
            Ok(bytes) => match serde_json::from_slice::<Self>(&bytes) {
                Ok(mut store) => {
                    store.can_write = true;
                    store
                }
                Err(_) => Self {
                    can_write: false,
                    ..Self::default()
                },
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(_) => Self {
                can_write: false,
                ..Self::default()
            },
        }
    }

    pub fn save(&self) -> bool {
        self.save_to(&path())
    }

    fn save_to(&self, file: &Path) -> bool {
        if !self.can_write {
            return false;
        }
        serde_json::to_vec(self)
            .is_ok_and(|bytes| super::tasks_store::atomic_write(file, &bytes).is_ok())
    }

    pub fn can_write(&self) -> bool {
        self.can_write
    }

    pub fn has_subscription(&self) -> bool {
        !self.credential.is_empty()
    }

    pub fn decrypt_credential(credential: &[u8]) -> Option<String> {
        String::from_utf8(dpapi(credential, false)?).ok()
    }

    pub fn decrypt_failed(&self) -> bool {
        !self.credential.is_empty() && Self::decrypt_credential(&self.credential).is_none()
    }

    pub fn set_subscription(&mut self, value: &str) -> bool {
        let value = value.trim();
        let credential = if value.is_empty() {
            self.auto_sync = false;
            Vec::new()
        } else {
            let Some(url) = subscription_url(value) else {
                return false;
            };
            let Some(blob) = dpapi(url.as_bytes(), true) else {
                return false;
            };
            blob
        };
        self.credential = credential;
        self.subscribed.clear();
        self.synced_at = None;
        true
    }

    pub fn fetch(&self) -> Option<Vec<Event>> {
        let url = Self::decrypt_credential(&self.credential)?;
        let bytes = fetch(&url)?;
        parse_ics(&bytes)
    }

    pub fn events(&self) -> impl Iterator<Item = &Event> {
        self.manual
            .iter()
            .chain(&self.subscribed)
            .chain(&self.imported)
    }
}

fn path() -> PathBuf {
    super::settings_store::default_settings_path().with_file_name("today.json")
}

pub fn import(path: &Path) -> Option<Vec<Event>> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ics"))
    {
        return None;
    }
    let mut body = Vec::new();
    File::open(path)
        .ok()?
        .take((MAX_ICS_BYTES + 1) as u64)
        .read_to_end(&mut body)
        .ok()?;
    parse_ics(&body)
}

pub fn subscription_url(value: &str) -> Option<String> {
    let url = if value
        .get(..9)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("webcal://"))
    {
        format!("https://{}", &value[9..])
    } else {
        value.to_owned()
    };
    let (_, path) = https_parts(&url)?;
    // Some private calendar endpoints omit the file extension.
    (!path.contains('#')).then_some(url)
}

fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    if data.is_empty() {
        return None;
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into().ok()?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if protect {
            CryptProtectData(
                &input,
                w!("Gogo Today calendar"),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
        .ok()?;
        let value = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        if !protect {
            std::ptr::write_bytes(output.pbData, 0, output.cbData as usize);
        }
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Some(value)
    }
}

struct HttpHandle(*mut c_void);

impl HttpHandle {
    fn new(handle: *mut c_void) -> Option<Self> {
        (!handle.is_null()).then_some(Self(handle))
    }
}

impl Drop for HttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn fetch(url: &str) -> Option<Vec<u8>> {
    let (host, path) = https_parts(url)?;
    let path = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let start = Instant::now();
    unsafe {
        let session = HttpHandle::new(WinHttpOpen(
            w!("GogoIsland"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 4000, 4000, 4000, 4000).ok()?;
        let connection = HttpHandle::new(WinHttpConnect(
            session.0,
            PCWSTR(wide(host).as_ptr()),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let request = HttpHandle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            PCWSTR(wide(&path).as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let disable =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disable.to_ne_bytes()),
        )
        .ok()?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let mut status = 0u32;
        let mut len = 4u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut len,
            std::ptr::null_mut(),
        )
        .ok()?;
        if status != 200 {
            return None;
        }
        let mut body = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            if start.elapsed() > Duration::from_secs(20) {
                return None;
            }
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read,
            )
            .ok()?;
            if read == 0 {
                return Some(body);
            }
            if body.len() + read as usize > MAX_ICS_BYTES {
                return None;
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_url_requires_https_and_rejects_user_info() {
        assert_eq!(
            subscription_url("webcal://example.test/private.ics").as_deref(),
            Some("https://example.test/private.ics")
        );
        assert!(subscription_url("http://example.test/private.ics").is_none());
        assert!(subscription_url("https://user:pass@example.test/private.ics").is_none());
    }

    #[test]
    fn private_url_stays_out_of_serialized_cache() {
        let mut store = CalendarStore::default();
        assert!(store.can_write());
        let secret = "https://example.test/private-test-token.ics";
        assert!(store.set_subscription(secret));
        let bytes = serde_json::to_string(&store).unwrap();
        assert!(!bytes.contains(secret));
        let loaded: CalendarStore = serde_json::from_str(&bytes).unwrap();
        assert!(loaded.can_write());
        assert!(!loaded.decrypt_failed());
        assert_eq!(
            CalendarStore::decrypt_credential(&loaded.credential).as_deref(),
            Some(secret)
        );
    }

    #[test]
    fn corrupt_store_disables_save_and_detects_decrypt_failure() {
        let dir =
            std::env::temp_dir().join(format!("gogo_today_store_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("today.json");
        std::fs::write(&file, b"{corrupt json").unwrap();

        let loaded = CalendarStore::load_from(&file);
        assert!(!loaded.can_write());
        assert!(!loaded.save_to(&file));
        assert_eq!(std::fs::read(&file).unwrap(), b"{corrupt json");

        let missing = CalendarStore::load_from(&dir.join("missing.json"));
        assert!(missing.can_write());

        let bad_cred = CalendarStore {
            credential: vec![1, 2, 3, 4],
            ..Default::default()
        };
        assert!(bad_cred.decrypt_failed());
        assert!(CalendarStore::decrypt_credential(&bad_cred.credential).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
