//! Native Windows self-updater via GitHub Releases + SHA-256 verification.
//!
//! Pure WinHTTP + FIPS 180-4 SHA-256 + Windows atomic `.exe` swap (`MoveFileExW`),
//! with zero external runtime dependencies, zero idle timers, and zero telemetry.

use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpQueryOption, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts, INTERNET_DEFAULT_HTTPS_PORT,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_URL,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING};

const API_HOST: &str = "api.github.com";
const WEB_HOST: &str = "github.com";
const REPO_SLUG: &str = "ajimikoo/GogoIsland";
const USER_AGENT: &str = concat!("GogoIsland/", env!("CARGO_PKG_VERSION"));
const ASSET_EXE_NAME: &str = "GogoIsland.exe";
const MAX_JSON_BYTES: usize = 512 * 1024;
const MAX_EXE_BYTES: usize = 32 * 1024 * 1024;
const MIN_EXE_BYTES: usize = 64 * 1024;
const HTTP_TIMEOUT_MS: i32 = 15_000;

fn latest_release_api_path() -> String {
    format!("/repos/{REPO_SLUG}/releases/latest")
}

fn default_release_html_url() -> String {
    format!("https://{WEB_HOST}/{REPO_SLUG}/releases/latest")
}

/// Metadata for an available GitHub Release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub html_url: String,
    pub asset_name: String,
    pub is_zip: bool,
    pub download_url: String,
    pub sha256: Option<String>,
    pub sha256_url: Option<String>,
    /// Safe bounded plain-text preview extracted from the existing release JSON `body`.
    pub body: Option<String>,
}

/// Current state of the self-updater.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate {
        version: String,
    },
    Available(ReleaseInfo),
    Downloading {
        version: String,
    },
    ReadyToRestart {
        version: String,
    },
    ReadOnlyDir {
        version: String,
        html_url: String,
    },
    Error(String),
}

struct Shared {
    status: Mutex<UpdateStatus>,
    on_update: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn set_status(&self, next: UpdateStatus) {
        *self.status.lock().unwrap() = next;
        (self.on_update)();
    }
}

/// Non-blocking self-update coordinator. Spawns short-lived worker threads only
/// when explicitly invoked; uses zero timers and zero background polling.
pub struct UpdateBridge {
    shared: Arc<Shared>,
}

impl UpdateBridge {
    pub fn new(on_update: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            shared: Arc::new(Shared {
                status: Mutex::new(UpdateStatus::Idle),
                on_update: Box::new(on_update),
            }),
        }
    }

    pub fn status(&self) -> UpdateStatus {
        self.shared.status.lock().unwrap().clone()
    }

    /// Check GitHub Releases for a newer version on a background thread.
    pub fn check_now(&self) {
        {
            let mut st = self.shared.status.lock().unwrap();
            if matches!(
                *st,
                UpdateStatus::Checking | UpdateStatus::Downloading { .. }
            ) {
                return;
            }
            *st = UpdateStatus::Checking;
        }
        (self.shared.on_update)();

        let shared = Arc::clone(&self.shared);
        let _ = thread::Builder::new()
            .name("gogoisland-update-check".into())
            .spawn(move || {
                let current = env!("CARGO_PKG_VERSION");
                let result = check_latest_release(current);
                shared.set_status(result);
            });
    }

    /// Download, verify SHA-256, swap `.exe`, and launch the updated binary.
    pub fn install_available(&self) {
        let info = {
            let mut st = self.shared.status.lock().unwrap();
            let UpdateStatus::Available(info) = st.clone() else {
                return;
            };
            *st = UpdateStatus::Downloading {
                version: info.version.clone(),
            };
            info
        };
        (self.shared.on_update)();

        let shared = Arc::clone(&self.shared);
        let _ = thread::Builder::new()
            .name("gogoisland-update-install".into())
            .spawn(move || {
                let result = download_and_install(&info);
                shared.set_status(result);
            });
    }
}

/// Delete leftover `.old` / `.new` files from a prior self-update on startup.
pub fn cleanup_stale_old_exe() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let old_path = sibling_with_suffix(&exe, ".old");
    let new_path = sibling_with_suffix(&exe, ".new");
    let _ = fs::remove_file(old_path);
    let _ = fs::remove_file(new_path);
}

fn sibling_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn check_latest_release(current_version: &str) -> UpdateStatus {
    let path = latest_release_api_path();
    let body = match https_get_host_path(
        API_HOST,
        &path,
        "application/vnd.github+json",
        MAX_JSON_BYTES,
    ) {
        Ok(b) => b,
        Err(e) => return UpdateStatus::Error(e),
    };
    let text = match String::from_utf8(body) {
        Ok(t) => t,
        Err(_) => return UpdateStatus::Error("Respons server bukan UTF-8 valid.".into()),
    };
    match parse_release_json(&text, current_version) {
        Ok(Some(info)) => UpdateStatus::Available(info),
        Ok(None) => UpdateStatus::UpToDate {
            version: current_version.to_string(),
        },
        Err(e) => UpdateStatus::Error(e),
    }
}

fn download_and_install(info: &ReleaseInfo) -> UpdateStatus {
    let exe_path = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return UpdateStatus::Error(format!("Gagal membaca lokasi exe: {e}")),
    };

    // Quick writability probe before downloading the binary.
    let probe_path = sibling_with_suffix(&exe_path, ".new");
    if fs::write(&probe_path, b"").is_err() {
        return UpdateStatus::ReadOnlyDir {
            version: info.version.clone(),
            html_url: info.html_url.clone(),
        };
    }
    let _ = fs::remove_file(&probe_path);

    let expected_sha256 = if let Some(ref digest) = info.sha256 {
        Some(digest.clone())
    } else if let Some(ref sum_url) = info.sha256_url {
        match https_get_url(sum_url, "text/plain", MAX_JSON_BYTES) {
            Ok(bytes) => String::from_utf8(bytes)
                .ok()
                .and_then(|s| parse_sha256sums(&s, &info.asset_name)),
            Err(e) => return UpdateStatus::Error(format!("Gagal mengunduh checksum SHA-256: {e}")),
        }
    } else {
        None
    };

    let payload = match https_get_url(
        &info.download_url,
        "application/octet-stream",
        MAX_EXE_BYTES,
    ) {
        Ok(b) => b,
        Err(e) => return UpdateStatus::Error(format!("Gagal mengunduh pembaruan: {e}")),
    };

    let exe_bytes = if info.is_zip {
        if let Err(e) = verify_sha256(&payload, expected_sha256.as_deref()) {
            return UpdateStatus::Error(e);
        }
        let extracted = match extract_exe_from_zip(&payload) {
            Ok(b) => b,
            Err(e) => return UpdateStatus::Error(e),
        };
        if let Err(e) = validate_pe_binary(&extracted, None) {
            return UpdateStatus::Error(e);
        }
        extracted
    } else {
        if let Err(e) = validate_pe_binary(&payload, expected_sha256.as_deref()) {
            return UpdateStatus::Error(e);
        }
        payload
    };

    match atomic_swap_and_restart(&exe_path, &exe_bytes) {
        Ok(()) => UpdateStatus::ReadyToRestart {
            version: info.version.clone(),
        },
        Err(SwapError::ReadOnly) => UpdateStatus::ReadOnlyDir {
            version: info.version.clone(),
            html_url: info.html_url.clone(),
        },
        Err(SwapError::Other(msg)) => UpdateStatus::Error(msg),
    }
}

enum SwapError {
    ReadOnly,
    Other(String),
}

fn atomic_swap_and_restart(current_exe: &Path, new_bytes: &[u8]) -> Result<(), SwapError> {
    let new_path = sibling_with_suffix(current_exe, ".new");
    let old_path = sibling_with_suffix(current_exe, ".old");

    fs::write(&new_path, new_bytes).map_err(|e| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            SwapError::ReadOnly
        } else {
            SwapError::Other(format!("Gagal menulis file sementara: {e}"))
        }
    })?;

    // Windows allows renaming a running executable, just not overwriting/deleting it.
    if let Err(e) = move_file_replace(current_exe, &old_path) {
        let _ = fs::remove_file(&new_path);
        return Err(SwapError::Other(format!(
            "Gagal memindahkan binary lama: {e}"
        )));
    }

    if let Err(e) = move_file_replace(&new_path, current_exe) {
        // Roll back the original binary if moving the new one into place fails.
        let _ = move_file_replace(&old_path, current_exe);
        let _ = fs::remove_file(&new_path);
        return Err(SwapError::Other(format!("Gagal memasang binary baru: {e}")));
    }

    if let Err(e) = Command::new(current_exe).arg("--after-update").spawn() {
        return Err(SwapError::Other(format!(
            "Update terpasang, tetapi gagal memulai ulang otomatis: {e}"
        )));
    }

    Ok(())
}

fn move_file_replace(from: &Path, to: &Path) -> Result<(), String> {
    let src = HSTRING::from(from.as_os_str());
    let dst = HSTRING::from(to.as_os_str());
    unsafe { MoveFileExW(&src, &dst, MOVEFILE_REPLACE_EXISTING) }
        .map_err(|e| format!("MoveFileExW: {e}"))
}

fn verify_sha256(bytes: &[u8], expected_sha256: Option<&str>) -> Result<(), String> {
    if let Some(expected) = expected_sha256 {
        let actual = sha256_hex(bytes);
        if !actual.eq_ignore_ascii_case(expected.trim()) {
            return Err("Verifikasi SHA-256 gagal — file pembaruan ditolak.".into());
        }
    }
    Ok(())
}

fn extract_exe_from_zip(zip_bytes: &[u8]) -> Result<Vec<u8>, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    if zip_bytes.len() < 64 || &zip_bytes[..4] != b"PK\x03\x04" {
        return Err("Arsip pembaruan bukan file ZIP yang valid.".into());
    }
    let stage = std::env::temp_dir().join(format!("gogoisland-upd-{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage)
        .map_err(|e| format!("Gagal membuat folder sementara pembaruan: {e}"))?;

    let zip_path = stage.join("update.zip");
    let write_res = fs::write(&zip_path, zip_bytes);
    let result = if let Err(e) = write_res {
        Err(format!("Gagal menyimpan arsip pembaruan sementara: {e}"))
    } else {
        let status = Command::new("tar.exe")
            .args(["-xf"])
            .arg(&zip_path)
            .arg("-C")
            .arg(&stage)
            .arg(ASSET_EXE_NAME)
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        match status {
            Ok(s) if s.success() => fs::read(stage.join(ASSET_EXE_NAME))
                .map_err(|e| format!("Gagal membaca {ASSET_EXE_NAME} dari arsip pembaruan: {e}")),
            Ok(s) => Err(format!(
                "Gagal mengekstrak arsip pembaruan (exit code {}).",
                s.code().unwrap_or(-1)
            )),
            Err(e) => Err(format!(
                "Gagal menjalankan ekstraktor ZIP bawaan Windows: {e}"
            )),
        }
    };
    let _ = fs::remove_dir_all(&stage);
    result
}

/// Validate that the downloaded payload is a plausible Windows PE executable
/// and matches the expected SHA-256 digest (when provided).
pub fn validate_pe_binary(bytes: &[u8], expected_sha256: Option<&str>) -> Result<(), String> {
    if bytes.len() < MIN_EXE_BYTES {
        return Err("File pembaruan terlalu kecil atau tidak lengkap.".into());
    }
    if bytes.len() > MAX_EXE_BYTES {
        return Err("File pembaruan melebihi batas ukuran aman.".into());
    }
    if &bytes[..2] != b"MZ" {
        return Err("File pembaruan bukan executable Windows (.exe) yang valid.".into());
    }
    verify_sha256(bytes, expected_sha256)
}

/// Check whether a host is an allowed GitHub release endpoint.
pub fn is_allowed_update_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h == API_HOST
        || h == WEB_HOST
        || h.ends_with(".githubusercontent.com")
        || h.ends_with(".github.io")
}

fn parse_https_url(url: &str) -> Result<(String, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "URL pembaruan wajib menggunakan HTTPS.".to_string())?;
    let (host, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if host.is_empty() || host.contains('@') || host.contains(':') {
        return Err("Host URL pembaruan tidak valid.".into());
    }
    if !is_allowed_update_host(host) {
        return Err(format!("Domain pembaruan tidak diizinkan: {host}"));
    }
    Ok((host.to_string(), path.to_string()))
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn https_get_url(url: &str, accept: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let (host, path) = parse_https_url(url)?;
    https_get_host_path(&host, &path, accept, max_bytes)
}

fn https_get_host_path(
    host: &str,
    path: &str,
    accept: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    if !is_allowed_update_host(host) {
        return Err(format!("Domain pembaruan tidak diizinkan: {host}"));
    }

    let ua_w = HSTRING::from(USER_AGENT);
    let host_w = HSTRING::from(host);
    let path_w = HSTRING::from(path);
    let verb_w = HSTRING::from("GET");

    unsafe {
        let session = WinHttpHandle(WinHttpOpen(
            PCWSTR(ua_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err("Gagal membuka sesi WinHTTP.".into());
        }
        let _ = WinHttpSetTimeouts(
            session.0,
            HTTP_TIMEOUT_MS,
            HTTP_TIMEOUT_MS,
            HTTP_TIMEOUT_MS,
            HTTP_TIMEOUT_MS,
        );

        let connect = WinHttpHandle(WinHttpConnect(
            session.0,
            PCWSTR(host_w.as_ptr()),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ));
        if connect.0.is_null() {
            return Err("Gagal terhubung ke server GitHub.".into());
        }

        let request = WinHttpHandle(WinHttpOpenRequest(
            connect.0,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err("Gagal membuat request HTTPS.".into());
        }

        let headers_u16: Vec<u16> = format!("Accept: {accept}\r\n").encode_utf16().collect();
        if WinHttpSendRequest(request.0, Some(&headers_u16), None, 0, 0, 0).is_err() {
            return Err("Tidak dapat menghubungi GitHub (periksa koneksi internet).".into());
        }

        if WinHttpReceiveResponse(request.0, std::ptr::null_mut()).is_err() {
            return Err("Server GitHub tidak merespons.".into());
        }

        // Verify the final URL after any HTTPS redirect is still on an allowed GitHub host.
        let mut final_url_bytes = 0u32;
        let _ = WinHttpQueryOption(request.0, WINHTTP_OPTION_URL, None, &mut final_url_bytes);
        if final_url_bytes >= 2 {
            let mut buf = vec![0u16; (final_url_bytes as usize).div_ceil(2)];
            if WinHttpQueryOption(
                request.0,
                WINHTTP_OPTION_URL,
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut final_url_bytes,
            )
            .is_ok()
            {
                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                let final_url = String::from_utf16_lossy(&buf[..len]);
                parse_https_url(&final_url)?;
            }
        }

        let mut status: u32 = 0;
        let mut status_size = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut status_size,
            std::ptr::null_mut(),
        )
        .is_err()
        {
            return Err("Gagal membaca status HTTP.".into());
        }
        if status == 404 {
            return Err("Belum ada rilis resmi yang dipublikasikan di GitHub.".into());
        }
        if status != 200 {
            return Err(format!("GitHub mengembalikan status HTTP {status}."));
        }

        let mut out = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(request.0, &mut avail).is_err() || avail == 0 {
                break;
            }
            let remaining = max_bytes.saturating_sub(out.len());
            if remaining == 0 {
                return Err("Ukuran respons melebihi batas aman.".into());
            }
            let to_read = (avail as usize).min(remaining).min(64 * 1024);
            let start = out.len();
            out.resize(start + to_read, 0);
            let mut read: u32 = 0;
            if WinHttpReadData(
                request.0,
                out[start..].as_mut_ptr() as *mut c_void,
                to_read as u32,
                &mut read,
            )
            .is_err()
            {
                return Err("Koneksi terputus saat mengunduh data.".into());
            }
            out.truncate(start + read as usize);
            if read == 0 {
                break;
            }
        }
        Ok(out)
    }
}

/// Parse GitHub `/releases/latest` JSON and return `Some(ReleaseInfo)` only when
/// `tag_name` is strictly newer than `current_version`.
pub fn parse_release_json(
    body: &str,
    current_version: &str,
) -> Result<Option<ReleaseInfo>, String> {
    let v: serde_json::Value = serde_json::from_str(body)
        .map_err(|_| "Format JSON rilis GitHub tidak valid.".to_string())?;
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or_else(|| "Tag versi tidak ditemukan pada rilis GitHub.".to_string())?;
    let latest_version = tag.trim().trim_start_matches(['v', 'V']).to_string();

    if !is_newer_version(current_version, &latest_version) {
        return Ok(None);
    }

    let html_url = v
        .get("html_url")
        .and_then(|u| u.as_str())
        .map(str::to_string)
        .unwrap_or_else(default_release_html_url);

    let assets = v
        .get("assets")
        .and_then(|a| a.as_array())
        .ok_or_else(|| "Daftar asset rilis tidak ditemukan.".to_string())?;

    let parse_digest = |asset: &serde_json::Value| -> Option<String> {
        let hex = asset
            .get("digest")
            .and_then(|x| x.as_str())?
            .strip_prefix("sha256:")?;
        (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hex.to_ascii_lowercase())
    };

    let mut zip_asset: Option<(String, String, Option<String>)> = None;
    let mut exe_asset: Option<(String, String, Option<String>)> = None;
    let mut sha256_url: Option<String> = None;

    for asset in assets {
        let Some(name) = asset.get("name").and_then(|n| n.as_str()) else {
            continue;
        };
        let Some(url) = asset.get("browser_download_url").and_then(|u| u.as_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("gogoisland") && lower.ends_with(".zip") {
            parse_https_url(url)?;
            zip_asset = Some((name.to_string(), url.to_string(), parse_digest(asset)));
        } else if name.eq_ignore_ascii_case(ASSET_EXE_NAME) {
            parse_https_url(url)?;
            exe_asset = Some((name.to_string(), url.to_string(), parse_digest(asset)));
        } else if (name.eq_ignore_ascii_case("SHA256SUMS.txt")
            || name.eq_ignore_ascii_case("GogoIsland.exe.sha256")
            || name.eq_ignore_ascii_case("checksums.txt"))
            && parse_https_url(url).is_ok()
        {
            sha256_url = Some(url.to_string());
        }
    }

    let (asset_name, download_url, sha256, is_zip) = if let Some((n, u, d)) = zip_asset {
        (n, u, d, true)
    } else if let Some((n, u, d)) = exe_asset {
        (n, u, d, false)
    } else {
        return Err(format!(
            "Paket rilis portable ZIP atau {ASSET_EXE_NAME} tidak ditemukan pada rilis v{latest_version}."
        ));
    };

    let body_preview = v
        .get("body")
        .and_then(|b| b.as_str())
        .and_then(|raw| crate::core::changelog::sanitize_release_preview(raw, 420, 8));

    Ok(Some(ReleaseInfo {
        version: latest_version,
        html_url,
        asset_name,
        is_zip,
        download_url,
        sha256,
        sha256_url,
        body: body_preview,
    }))
}

/// Extract the 64-char hex SHA-256 digest for `target_file` from a `SHA256SUMS.txt` file.
pub fn parse_sha256sums(text: &str, target_file: &str) -> Option<String> {
    let target_lower = target_file.to_ascii_lowercase();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        match parts.next() {
            None => return Some(hash.to_ascii_lowercase()),
            Some(file) => {
                let cleaned = file
                    .trim_start_matches('*')
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(file);
                if cleaned.to_ascii_lowercase() == target_lower {
                    return Some(hash.to_ascii_lowercase());
                }
            }
        }
    }
    None
}

/// Parse `major.minor.patch` (ignoring optional `v` prefix and `-prerelease` suffix).
fn parse_semver(raw: &str) -> Option<(u32, u32, u32, bool)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let (core, is_pre) = match trimmed.split_once('-') {
        Some((c, _)) => (c, true),
        None => (trimmed, false),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch, is_pre))
}

/// Returns true when `latest` is strictly newer than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let (Some((cmaj, cmin, cpat, cpre)), Some((lmaj, lmin, lpat, lpre))) =
        (parse_semver(current), parse_semver(latest))
    else {
        return false;
    };
    if (lmaj, lmin, lpat) != (cmaj, cmin, cpat) {
        return (lmaj, lmin, lpat) > (cmaj, cmin, cpat);
    }
    // Stable release is newer than a pre-release of the same version.
    cpre && !lpre
}

/// Pure-Rust FIPS 180-4 SHA-256 returning lowercase 64-char hex.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut hex = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{word:08x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn semver_comparison_handles_prefixes_and_prereleases() {
        assert!(is_newer_version("0.3.1", "0.3.2"));
        assert!(is_newer_version("0.3.1", "v0.4.0"));
        assert!(is_newer_version("0.3.1-beta.1", "0.3.1"));
        assert!(!is_newer_version("0.3.1", "0.3.1"));
        assert!(!is_newer_version("0.3.1", "0.3.0"));
        assert!(!is_newer_version("0.3.1", "0.3.1-rc.1"));
    }

    #[test]
    fn allowed_hosts_reject_non_github_domains() {
        assert!(is_allowed_update_host("api.github.com"));
        assert!(is_allowed_update_host("github.com"));
        assert!(is_allowed_update_host("objects.githubusercontent.com"));
        assert!(!is_allowed_update_host("evil-github.com"));
        assert!(!is_allowed_update_host("example.com"));
        let bad_scheme = format!("{}://{}/{}", "http", WEB_HOST, REPO_SLUG);
        assert!(parse_https_url(&bad_scheme).is_err());
    }

    #[test]
    fn parse_release_json_extracts_exe_and_digest() {
        let base = format!("https://{WEB_HOST}/{REPO_SLUG}/releases");
        let sample = format!(
            r#"{{
            "tag_name": "v0.4.0",
            "html_url": "{base}/tag/v0.4.0",
            "assets": [
                {{
                    "name": "GogoIsland.exe",
                    "browser_download_url": "{base}/download/v0.4.0/GogoIsland.exe",
                    "digest": "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                }},
                {{
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "{base}/download/v0.4.0/SHA256SUMS.txt"
                }}
            ]
        }}"#
        );
        let info = parse_release_json(&sample, "0.3.1")
            .unwrap()
            .expect("v0.4.0 must be newer than 0.3.1");
        assert_eq!(info.version, "0.4.0");
        assert_eq!(info.asset_name, "GogoIsland.exe");
        assert!(!info.is_zip);
        assert_eq!(
            info.sha256.as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert!(info.sha256_url.is_some());
        assert!(parse_release_json(&sample, "0.4.0").unwrap().is_none());
    }

    #[test]
    fn parse_release_json_prefers_portable_zip_over_legacy_exe() {
        let base = format!("https://{WEB_HOST}/{REPO_SLUG}/releases");
        let sample = format!(
            r#"{{
            "tag_name": "v0.4.0",
            "html_url": "{base}/tag/v0.4.0",
            "assets": [
                {{
                    "name": "GogoIsland-v0.4.0-Setup.exe",
                    "browser_download_url": "{base}/download/v0.4.0/GogoIsland-v0.4.0-Setup.exe"
                }},
                {{
                    "name": "GogoIsland-v0.4.0-win-x64.zip",
                    "browser_download_url": "{base}/download/v0.4.0/GogoIsland-v0.4.0-win-x64.zip",
                    "digest": "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
                }},
                {{
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "{base}/download/v0.4.0/SHA256SUMS.txt"
                }}
            ]
        }}"#
        );
        let info = parse_release_json(&sample, "0.3.3")
            .unwrap()
            .expect("v0.4.0 must be newer than 0.3.3");
        assert_eq!(info.asset_name, "GogoIsland-v0.4.0-win-x64.zip");
        assert!(info.is_zip);
        assert_eq!(
            info.sha256.as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
    }

    #[test]
    fn parse_release_json_extracts_whats_new_body_only_and_falls_back_on_legacy() {
        let base = format!("https://{WEB_HOST}/{REPO_SLUG}/releases");
        let with_notes = serde_json::json!({
            "tag_name": "v0.4.0",
            "html_url": format!("{base}/tag/v0.4.0"),
            "body": "## GogoIsland v0.4.0 (Pre-release)\n\n### What's New\n\n- feat(ui): click mode (#41)\n\n### Windows x64 (Rust Native)\n\nCommit sumber terverifikasi: `abc1234`",
            "assets": [{
                "name": "GogoIsland-v0.4.0-win-x64.zip",
                "browser_download_url": format!("{base}/download/v0.4.0/GogoIsland-v0.4.0-win-x64.zip")
            }]
        })
        .to_string();
        let info = parse_release_json(&with_notes, "0.3.6").unwrap().unwrap();
        let preview = info.body.expect("preview should be extracted");
        assert!(preview.contains("Click mode"));
        assert!(!preview.contains("Commit sumber terverifikasi"));

        let legacy_only = serde_json::json!({
            "tag_name": "v0.4.0",
            "html_url": format!("{base}/tag/v0.4.0"),
            "body": "## GogoIsland v0.4.0 (Pre-release)\n\n### Windows x64 (Rust Native)\n\nCommit sumber terverifikasi: `abc1234`",
            "assets": [{
                "name": "GogoIsland-v0.4.0-win-x64.zip",
                "browser_download_url": format!("{base}/download/v0.4.0/GogoIsland-v0.4.0-win-x64.zip")
            }]
        })
        .to_string();
        let info = parse_release_json(&legacy_only, "0.3.6").unwrap().unwrap();
        assert_eq!(info.body, None);
    }

    #[test]
    fn parse_sha256sums_matches_target_filename() {
        let sums = "\
# Release checksums
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  GogoIsland.zip
ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad *build/GogoIsland.exe
";
        assert_eq!(
            parse_sha256sums(sums, "GogoIsland.exe").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }

    #[test]
    fn validate_pe_binary_checks_magic_size_and_sha256() {
        let mut fake_exe = vec![0u8; MIN_EXE_BYTES + 16];
        fake_exe[0] = b'M';
        fake_exe[1] = b'Z';
        let good_hash = sha256_hex(&fake_exe);
        assert!(validate_pe_binary(&fake_exe, Some(&good_hash)).is_ok());
        assert!(validate_pe_binary(&fake_exe, Some(&"0".repeat(64))).is_err());
        fake_exe[0] = b'X';
        assert!(validate_pe_binary(&fake_exe, None).is_err());
    }
}
