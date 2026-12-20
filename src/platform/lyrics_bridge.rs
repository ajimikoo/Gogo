//! Lyrics bridge: local .lrc first, optional lrclib.net lookup when opted in.

use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle, ThreadId};

use windows::core::{GUID, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts, INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};

use crate::core::lyrics::{make_track_key, parse_lrc_text, simulated_lyrics_for};
use crate::core::model::{LyricLine, LyricsState, LyricsStatus, MediaTrack};

const USER_AGENT: &str = concat!(
    "Gogo/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/ajimikoo/GogoIsland)"
);
const LRCLIB_HOST: &str = "lrclib.net";
const MAX_BODY_BYTES: usize = 512 * 1024;
const MAX_LRC_BYTES: u64 = 512 * 1024;
const MAX_CACHE_ENTRIES: usize = 8;
const HTTP_TIMEOUT_MS: i32 = 8000;

const FOLDERID_MUSIC: GUID = GUID::from_u128(0x4bd8d571_6d19_48d3_be97_422220080e43);

#[derive(Clone)]
struct Request {
    lookup: Lookup,
    track_key: String,
    title: String,
    artist: String,
    duration_sec: u32,
    allow_online: bool,
    gen: u64,
    cancel: Arc<AtomicBool>,
}

#[derive(Clone)]
enum Lookup {
    Music,
    Video(VideoSong),
    LocalOnly,
}

#[derive(Clone)]
struct VideoSong {
    artist: String,
    title: String,
}

fn words(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn unsupported_version(title: &str) -> bool {
    let text = format!(" {} ", words(title));
    [
        " live ",
        " remix ",
        " cover ",
        " acoustic ",
        " instrumental ",
        " karaoke ",
        " slowed ",
        " sped up ",
        " reverb ",
        " mashup ",
        " nightcore ",
        " remaster ",
        " remastered ",
        " edit ",
        " version ",
    ]
    .iter()
    .any(|v| text.contains(v))
}

impl VideoSong {
    fn from_track(track: &MediaTrack) -> Option<Self> {
        let title = track.title.trim().trim_end_matches(" - YouTube").trim();
        let normalized = format!(" {} ", words(title));
        if !(30..=900).contains(&track.duration_sec)
            || unsupported_version(title)
            || [
                " podcast ",
                " interview ",
                " tutorial ",
                " gameplay ",
                " vlog ",
                " reaction ",
                " review ",
                " episode ",
                " trailer ",
                " shorts ",
                " walkthrough ",
            ]
            .iter()
            .any(|s| normalized.contains(s))
        {
            return None;
        }
        let marked = [
            " official mv ",
            " official video ",
            " music video ",
            " official audio ",
            " lyric video ",
            " lyrics ",
            " visualizer ",
            " official m v ",
        ]
        .iter()
        .any(|s| normalized.contains(s));
        let channel = track.artist.trim();
        let channel = if channel.to_ascii_lowercase().ends_with(" - topic") {
            channel[..channel.len() - " - topic".len()].trim()
        } else {
            channel
        };
        let (artist, title) = if let Some((artist, title)) = split_artist_title(title) {
            if !marked && words(&artist) != words(channel) {
                return None;
            }
            (artist, title)
        } else if marked
            || track.artist.to_lowercase().ends_with(" - topic")
            || track.source_app.eq_ignore_ascii_case("youtube music")
        {
            (channel.to_owned(), clean_title_for_search(title))
        } else {
            return None;
        };
        if words(&artist).is_empty() || words(&title).is_empty() {
            return None;
        }
        Some(Self { artist, title })
    }

    fn matches(&self, map: &serde_json::Map<String, serde_json::Value>, duration: u32) -> bool {
        let Some(title) = map
            .get("trackName")
            .or_else(|| map.get("name"))
            .and_then(|v| v.as_str())
        else {
            return false;
        };
        let Some(artist) = map.get("artistName").and_then(|v| v.as_str()) else {
            return false;
        };
        !unsupported_version(title)
            && words(&clean_title_for_search(title)) == words(&self.title)
            && words(artist) == words(&self.artist)
            && map
                .get("duration")
                .and_then(|v| v.as_f64())
                .is_some_and(|d| (d - duration as f64).abs() <= 3.)
    }
}

struct State {
    stopping: bool,
    pending: Option<Request>,
    latest: LyricsState,
    lru_cache: Vec<LyricsState>,
    active_cancel: Option<Arc<AtomicBool>>,
    generation: u64,
    online_allowed: bool,
}

/// Wrapper for an opaque WinHTTP `HINTERNET` request handle so it can be aborted
/// cross-thread on cancellation or shutdown.
///
/// # Safety
/// Access to the inner pointer is serialized exclusively via `Shared::active_handle: Mutex<Option<SendHandle>>`.
/// Both `abort_active` and `clear_active` take ownership from the `Mutex` before invoking
/// `WinHttpCloseHandle`, guaranteeing the handle is closed at most once and never aliased across threads.
struct SendHandle(*mut c_void);
unsafe impl Send for SendHandle {}

struct Shared {
    state: Mutex<State>,
    cv: Condvar,
    on_update: Box<dyn Fn() + Send + Sync>,
    local_music_dir: Option<PathBuf>,
    active_handle: Mutex<Option<SendHandle>>,
    worker_tid: Mutex<Option<ThreadId>>,
}

impl Shared {
    fn abort_active(&self) {
        let handle = {
            let mut slot = self.active_handle.lock().unwrap();
            slot.take()
        };
        if let Some(handle) = handle {
            unsafe {
                let _ = WinHttpCloseHandle(handle.0);
            }
        }
    }

    fn clear_active(&self, expected: *mut c_void) {
        let handle = {
            let mut slot = self.active_handle.lock().unwrap();
            if slot.as_ref().is_some_and(|h| h.0 == expected) {
                slot.take()
            } else {
                None
            }
        };
        if let Some(handle) = handle {
            unsafe {
                let _ = WinHttpCloseHandle(handle.0);
            }
        }
    }

    fn is_stopping(&self) -> bool {
        self.state.lock().unwrap().stopping
    }
}

struct HttpResponse {
    ok: bool,
    network_error: bool,
    cancelled: bool,
    body: Vec<u8>,
}

pub struct LyricsBridge {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl LyricsBridge {
    pub fn new<F: Fn() + Send + Sync + 'static>(on_update: F) -> Self {
        Self::new_with_dir(on_update, None)
    }

    pub fn new_with_dir<F: Fn() + Send + Sync + 'static>(
        on_update: F,
        local_music_dir: Option<PathBuf>,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                stopping: false,
                pending: None,
                latest: LyricsState::default(),
                lru_cache: Vec::new(),
                active_cancel: None,
                generation: 0,
                online_allowed: false,
            }),
            cv: Condvar::new(),
            on_update: Box::new(on_update),
            local_music_dir,
            active_handle: Mutex::new(None),
            worker_tid: Mutex::new(None),
        });
        let worker_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("gogoisland-lyrics".into())
            .spawn(move || worker_loop(worker_shared))
            .ok();
        Self {
            shared,
            worker: Mutex::new(handle),
        }
    }

    pub fn request_lyrics(&self, track: &MediaTrack, allow_online: bool) {
        if track.simulated {
            self.handle_simulated(track);
            return;
        }
        if track.title.is_empty() {
            return;
        }
        let key = track.lyric_key();
        let lookup = if track.needs_video_match() {
            VideoSong::from_track(track).map_or(Lookup::LocalOnly, Lookup::Video)
        } else {
            Lookup::Music
        };
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let prev_flag = {
            let mut st = self.shared.state.lock().unwrap();
            if st.stopping {
                return;
            }
            st.generation = st.generation.wrapping_add(1);
            let gen = st.generation;
            st.online_allowed = allow_online;
            let prev = st.active_cancel.clone();
            st.pending = Some(Request {
                lookup,
                track_key: key,
                title: track.title.clone(),
                artist: track.artist.clone(),
                duration_sec: track.duration_sec,
                allow_online,
                gen,
                cancel: cancel_flag,
            });
            prev
        };
        if let Some(flag) = prev_flag {
            flag.store(true, Ordering::Release);
        }
        self.shared.abort_active();
        self.shared.cv.notify_one();
    }

    pub fn cancel_all(&self) {
        let active = {
            let mut st = self.shared.state.lock().unwrap();
            st.generation = st.generation.wrapping_add(1);
            st.pending = None;
            st.active_cancel.clone()
        };
        if let Some(flag) = active {
            flag.store(true, Ordering::Release);
        }
        self.shared.abort_active();
        self.shared.cv.notify_one();
    }

    pub fn latest_result(&self) -> LyricsState {
        self.shared.state.lock().unwrap().latest.clone()
    }

    pub fn stop(&self) {
        let active = {
            let mut st = self.shared.state.lock().unwrap();
            st.stopping = true;
            st.pending = None;
            st.generation = st.generation.wrapping_add(1);
            st.online_allowed = false;
            st.active_cancel.clone()
        };
        if let Some(flag) = active {
            flag.store(true, Ordering::Release);
        }
        self.shared.abort_active();
        self.shared.cv.notify_all();
        self.join_worker();
    }

    fn join_worker(&self) {
        let on_worker = {
            let tid = self.shared.worker_tid.lock().unwrap();
            *tid == Some(thread::current().id())
        };
        if on_worker {
            return;
        }
        let handle = self.worker.lock().unwrap().take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }

    fn handle_simulated(&self, track: &MediaTrack) {
        let key = make_track_key(&track.session_id, &track.title, &track.artist);
        let state = LyricsState {
            status: LyricsStatus::Simulated,
            track_key: key,
            lines: simulated_lyrics_for(&track.title),
            from_online: false,
        };
        let prev_flag = {
            let mut st = self.shared.state.lock().unwrap();
            if st.stopping {
                return;
            }
            st.generation = st.generation.wrapping_add(1);
            st.pending = None;
            st.online_allowed = false;
            st.latest = state;
            st.active_cancel.take()
        };
        if let Some(flag) = prev_flag {
            flag.store(true, Ordering::Release);
        }
        self.shared.abort_active();
        self.shared.cv.notify_all();
        invoke_callback(&self.shared.on_update);
    }
}

impl Drop for LyricsBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

fn invoke_callback(cb: &(dyn Fn() + Send + Sync)) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(cb));
}

fn worker_loop(shared: Arc<Shared>) {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let com_initialized = hr.is_ok();
        *shared.worker_tid.lock().unwrap() = Some(thread::current().id());

        loop {
            let req = {
                let mut st = shared.state.lock().unwrap();
                while !st.stopping && st.pending.is_none() {
                    st = shared.cv.wait(st).unwrap();
                }
                if st.stopping {
                    break;
                }
                let req = st.pending.take();
                if let Some(r) = req.as_ref() {
                    st.active_cancel = Some(Arc::clone(&r.cancel));
                }
                req
            };
            let Some(req) = req else {
                continue;
            };

            handle_request(&shared, &req);

            {
                let mut st = shared.state.lock().unwrap();
                if st
                    .active_cancel
                    .as_ref()
                    .is_some_and(|active| Arc::ptr_eq(active, &req.cancel))
                {
                    st.active_cancel = None;
                }
            }
        }

        shared.abort_active();
        if com_initialized {
            CoUninitialize();
        }
    }
}

fn is_cancelled(shared: &Shared, req: &Request) -> bool {
    if req.cancel.load(Ordering::Acquire) {
        return true;
    }
    let st = shared.state.lock().unwrap();
    st.stopping || st.generation != req.gen
}

fn online_allowed(shared: &Shared) -> bool {
    shared.state.lock().unwrap().online_allowed
}

enum CachePolicy {
    None,
    Insert,
}

fn publish_state(shared: &Shared, req: &Request, state: LyricsState, policy: CachePolicy) -> bool {
    let published = {
        let mut st = shared.state.lock().unwrap();
        if st.stopping
            || st.generation != req.gen
            || req.cancel.load(Ordering::Acquire)
            || (state.from_online && (!req.allow_online || !st.online_allowed))
        {
            false
        } else {
            if matches!(policy, CachePolicy::Insert)
                && matches!(state.status, LyricsStatus::Synced | LyricsStatus::Unsynced)
            {
                st.lru_cache.retain(|s| s.track_key != state.track_key);
                if st.lru_cache.len() >= MAX_CACHE_ENTRIES {
                    st.lru_cache.remove(0);
                }
                st.lru_cache.push(state.clone());
            }
            st.latest = state;
            true
        }
    };
    if published {
        invoke_callback(&shared.on_update);
    }
    published
}

fn handle_request(shared: &Arc<Shared>, req: &Request) {
    if is_cancelled(shared, req) {
        return;
    }

    // 1. Bounded LRU cache (online entries require active online consent).
    let cached_hit = {
        let mut st = shared.state.lock().unwrap();
        let allowed = st.online_allowed;
        let pos = st
            .lru_cache
            .iter()
            .position(|s| s.track_key == req.track_key);
        match pos {
            Some(index) => {
                let entry = st.lru_cache[index].clone();
                if entry.from_online && (!req.allow_online || !allowed) {
                    None
                } else {
                    st.lru_cache.remove(index);
                    st.lru_cache.push(entry.clone());
                    Some(entry)
                }
            }
            None => None,
        }
    };
    if let Some(hit) = cached_hit {
        if is_cancelled(shared, req) {
            return;
        }
        publish_state(shared, req, hit, CachePolicy::None);
        return;
    }

    let mut res = LyricsState {
        status: LyricsStatus::NotFound,
        track_key: req.track_key.clone(),
        lines: Vec::new(),
        from_online: false,
    };

    // 2. Local offline .lrc check (always prioritized).
    if let Some((status, lines)) =
        try_load_local_lrc(shared.local_music_dir.as_deref(), &req.artist, &req.title)
    {
        res.status = status;
        res.lines = lines;
        res.from_online = false;
    } else if !req.allow_online || !online_allowed(shared) {
        res.status = LyricsStatus::LocalOnly;
        res.from_online = false;
    } else if matches!(req.lookup, Lookup::LocalOnly) {
        res.status = LyricsStatus::NotFound;
    } else {
        if is_cancelled(shared, req) {
            return;
        }
        // 3. Opt-in online lookup: announce loading before touching the network.
        let loading = LyricsState {
            status: LyricsStatus::Loading,
            track_key: req.track_key.clone(),
            lines: Vec::new(),
            from_online: false,
        };
        publish_state(shared, req, loading, CachePolicy::None);
        if is_cancelled(shared, req) {
            return;
        }

        let video = match &req.lookup {
            Lookup::Video(v) => Some(v),
            _ => None,
        };
        let mut queries = if let Some(v) = video {
            build_lrclib_queries(&v.title, &v.artist, req.duration_sec)
        } else {
            build_lrclib_queries(&req.title, &req.artist, req.duration_sec)
        };
        if video.is_some() {
            queries.truncate(2);
        }

        let mut parsed = false;
        let mut had_network_error = false;
        for query in &queries {
            if is_cancelled(shared, req) || !req.allow_online || !online_allowed(shared) {
                return;
            }
            let resp = http_get(shared, query, &req.cancel);
            if is_cancelled(shared, req) || resp.cancelled {
                return;
            }
            if resp.network_error {
                had_network_error = true;
                break;
            }
            if resp.ok
                && parse_candidates(
                    &String::from_utf8_lossy(&resp.body),
                    &mut res,
                    req.duration_sec,
                    video,
                )
            {
                parsed = true;
                break;
            }
        }

        if parsed {
            res.from_online = true;
        } else if had_network_error {
            res.status = LyricsStatus::Offline;
            res.from_online = false;
        } else {
            res.status = LyricsStatus::NotFound;
            res.from_online = true;
        }
    }

    if is_cancelled(shared, req) {
        return;
    }
    if res.from_online && !online_allowed(shared) {
        return;
    }
    publish_state(shared, req, res, CachePolicy::Insert);
}

fn percent_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() * 2);
    for &byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0F) as usize] as char);
            }
        }
    }
    out
}

fn sanitize_filename(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect()
}

fn names_equal_ci(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

fn resolve_child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.exists() {
        return Some(direct);
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        if names_equal_ci(&file_name, name) {
            let path = entry.path();
            if path.exists() {
                return Some(path);
            }
        }
    }
    None
}

fn find_recursive_lrc(base: &Path, target_name: &str) -> Option<PathBuf> {
    const MAX_DEPTH: usize = 4;
    const MAX_ENTRIES: usize = 2000;
    let mut stack = vec![(base.to_path_buf(), 0usize)];
    let mut visited = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(reader) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = reader.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            visited += 1;
            if visited > MAX_ENTRIES {
                return None;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if file_type.is_dir() {
                if depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else if file_type.is_file() {
                let file_name = entry.file_name();
                let file_name = file_name.to_string_lossy();
                if names_equal_ci(&file_name, target_name) {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn try_read_lrc_file(path: &Path) -> Option<(LyricsStatus, Vec<LyricLine>)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let len = meta.len();
    if len == 0 || len > MAX_LRC_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let text_bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let text = String::from_utf8_lossy(text_bytes);
    let lines = parse_lrc_text(&text);
    if !lines.is_empty() {
        return Some((LyricsStatus::Synced, lines));
    }
    let plain = plain_text_lines(&text);
    plain.map(|lines| (LyricsStatus::Unsynced, lines))
}

fn plain_text_lines(raw: &str) -> Option<Vec<LyricLine>> {
    let lines: Vec<&str> = raw
        .lines()
        .map(|line| line.trim_end_matches('\r').trim())
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(vec![LyricLine {
        time_ms: 0,
        text: lines.join("\n"),
    }])
}

fn try_load_local_lrc(
    explicit_dir: Option<&Path>,
    artist: &str,
    title: &str,
) -> Option<(LyricsStatus, Vec<LyricLine>)> {
    if title.is_empty() {
        return None;
    }
    let base = match explicit_dir {
        Some(dir) => dir.to_path_buf(),
        None => default_music_dir()?,
    };
    let safe_title = sanitize_filename(title);
    let safe_artist = sanitize_filename(artist);

    let mut names = Vec::new();
    if !safe_artist.is_empty() {
        names.push(format!("{} - {}.lrc", safe_artist, safe_title));
    }
    names.push(format!("{}.lrc", safe_title));

    for name in &names {
        if let Some(path) = resolve_child_ci(&base, name).filter(|p| p.is_file()) {
            if let Some(found) = try_read_lrc_file(&path) {
                return Some(found);
            }
        }
        if let Some(lyrics_dir) = resolve_child_ci(&base, "Lyrics").filter(|p| p.is_dir()) {
            if let Some(path) = resolve_child_ci(&lyrics_dir, name).filter(|p| p.is_file()) {
                if let Some(found) = try_read_lrc_file(&path) {
                    return Some(found);
                }
            }
        }
    }
    for name in &names {
        if let Some(path) = find_recursive_lrc(&base, name) {
            if let Some(found) = try_read_lrc_file(&path) {
                return Some(found);
            }
        }
    }
    None
}

fn default_music_dir() -> Option<PathBuf> {
    unsafe {
        if let Ok(ptr) = SHGetKnownFolderPath(&FOLDERID_MUSIC, KF_FLAG_DEFAULT, None) {
            let text = ptr.to_string().ok();
            if !ptr.0.is_null() {
                CoTaskMemFree(Some(ptr.0 as *const c_void));
            }
            if let Some(text) = text {
                if !text.is_empty() {
                    return Some(PathBuf::from(text));
                }
            }
        }
    }
    std::env::var_os("USERPROFILE").map(|profile| PathBuf::from(profile).join("Music"))
}

fn is_noise_suffix(lower: &str) -> bool {
    lower.contains("remaster")
        || lower.contains("feat")
        || lower.contains("ft.")
        || lower.contains("with ")
        || lower.contains("from ")
        || lower.contains("radio edit")
        || lower.contains("version")
        || lower.contains("live")
        || lower.contains("acoustic")
        || lower.contains("deluxe")
        || lower.contains("bonus")
        || lower.contains("official")
        || lower.contains("lyric")
        || lower.contains("audio")
        || lower.contains("video")
        || lower.contains("explicit")
        || lower.contains("sped up")
        || lower.contains("slowed")
        || lower.contains("reverb")
        || lower.contains("visualizer")
        || lower.contains("karaoke")
        || lower.contains("instrumental")
        || lower.contains("prod.")
        || lower == "mv"
        || lower == "m/v"
        || lower.contains(" mv")
        || lower.contains(" m/v")
}

fn clean_title_for_search(title: &str) -> String {
    let mut s = title.trim().to_string();
    for sep in [" - ", " — ", " – "] {
        if let Some(idx) = s.find(sep) {
            let tail = s[idx + sep.len()..].to_ascii_lowercase();
            if is_noise_suffix(&tail) {
                s.truncate(idx);
            }
        }
    }
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut search_from = 0usize;
        while search_from < s.len() {
            let Some(rel_start) = s[search_from..].find(open) else {
                break;
            };
            let start = search_from + rel_start;
            let Some(rel_end) = s[start + 1..].find(close) else {
                break;
            };
            let end = start + 1 + rel_end;
            let inside = s[start + 1..end].to_ascii_lowercase();
            if is_noise_suffix(&inside) {
                s.replace_range(start..=end, " ");
                search_from = start;
            } else {
                search_from = end + close.len_utf8();
            }
        }
    }
    let cleaned = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        title.trim().to_string()
    } else {
        cleaned
    }
}

fn primary_artist_for_search(artist: &str) -> String {
    let trimmed = artist.trim();
    let mut cut = trimmed.len();
    for sep in [
        " — ", " – ", " - ", " • ", ", ", " & ", " / ", " × ", " feat.", " ft.",
    ] {
        if let Some(idx) = trimmed.to_ascii_lowercase().find(sep) {
            if idx > 0 && idx < cut {
                cut = idx;
            }
        }
    }
    trimmed[..cut].trim().to_string()
}

/// Split YouTube/browser style `"Artist - Song Title"` into `(artist, title)`
/// when the right-hand side is not a metadata suffix (e.g. `"Remastered 2011"`).
fn split_artist_title(title: &str) -> Option<(String, String)> {
    let trimmed = title.trim();
    for sep in [" - ", " — ", " – "] {
        if let Some(idx) = trimmed.find(sep) {
            let left = trimmed[..idx].trim();
            let right = trimmed[idx + sep.len()..].trim();
            if left.is_empty() || right.is_empty() {
                continue;
            }
            let parsed_title = clean_title_for_search(right);
            if !parsed_title.is_empty() && !is_noise_suffix(&parsed_title.to_ascii_lowercase()) {
                return Some((left.to_owned(), parsed_title));
            }
        }
    }
    None
}

fn build_lrclib_queries(raw_title: &str, raw_artist: &str, duration_sec: u32) -> Vec<String> {
    let primary_artist = primary_artist_for_search(raw_artist);
    let mut clean_title = clean_title_for_search(raw_title);
    let split = split_artist_title(raw_title);
    if let Some((ref parsed_artist, ref parsed_title)) = split {
        if !primary_artist.is_empty()
            && names_equal_ci(&primary_artist_for_search(parsed_artist), &primary_artist)
        {
            clean_title = parsed_title.clone();
        }
    }

    let mut queries: Vec<String> = Vec::with_capacity(5);
    let mut push_unique = |q: String| {
        if !queries.contains(&q) {
            queries.push(q);
        }
    };

    // 1. Exact /api/get only when both artist and duration are known (LRCLIB requires them).
    if duration_sec > 0 && !raw_artist.trim().is_empty() {
        push_unique(format!(
            "/api/get?track_name={}&artist_name={}&duration={}",
            percent_encode(raw_title.trim()),
            percent_encode(raw_artist.trim()),
            duration_sec
        ));
    }

    // 2. Normalized structured search (track + primary artist).
    if !primary_artist.is_empty() {
        push_unique(format!(
            "/api/search?track_name={}&artist_name={}",
            percent_encode(&clean_title),
            percent_encode(&primary_artist)
        ));
    }

    // 3. YouTube/browser "Artist - Track" split when title embeds the real artist.
    if let Some((parsed_artist, parsed_title)) = &split {
        push_unique(format!(
            "/api/search?track_name={}&artist_name={}",
            percent_encode(parsed_title),
            percent_encode(parsed_artist)
        ));
    }

    // 4. Broad keyword query.
    let search_term = if primary_artist.is_empty() {
        clean_title.clone()
    } else {
        format!("{primary_artist} {clean_title}")
    };
    push_unique(format!("/api/search?q={}", percent_encode(&search_term)));

    // 5. Title-only fallback (recovers when SMTC artist is a channel/publisher name).
    push_unique(format!(
        "/api/search?track_name={}",
        percent_encode(&clean_title)
    ));

    queries
}

#[cfg(test)]
fn parse_lrclib_json(body: &str, res: &mut LyricsState, duration_sec: u32) -> bool {
    parse_candidates(body, res, duration_sec, None)
}
fn parse_candidates(
    body: &str,
    res: &mut LyricsState,
    duration_sec: u32,
    video: Option<&VideoSong>,
) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    let mut candidates: Vec<&serde_json::Map<String, serde_json::Value>> = match &value {
        serde_json::Value::Object(map) => vec![map],
        serde_json::Value::Array(items) => items.iter().filter_map(|v| v.as_object()).collect(),
        _ => Vec::new(),
    };
    if let Some(v) = video {
        candidates.retain(|map| v.matches(map, duration_sec));
    }
    if duration_sec > 0 && candidates.len() > 1 {
        let target = duration_sec as f64;
        candidates.sort_by(|a, b| {
            let da = a
                .get("duration")
                .and_then(|v| v.as_f64())
                .map(|d| (d - target).abs())
                .unwrap_or(f64::MAX);
            let db = b
                .get("duration")
                .and_then(|v| v.as_f64())
                .map(|d| (d - target).abs())
                .unwrap_or(f64::MAX);
            da.total_cmp(&db)
        });
    }
    for map in &candidates {
        if let Some(synced) = map.get("syncedLyrics").and_then(|v| v.as_str()) {
            if !synced.is_empty() {
                let lines = parse_lrc_text(synced);
                if !lines.is_empty() {
                    res.lines = lines;
                    res.status = LyricsStatus::Synced;
                    return true;
                }
            }
        }
    }
    if video.is_some() {
        return false;
    }
    for map in &candidates {
        if let Some(plain) = map.get("plainLyrics").and_then(|v| v.as_str()) {
            if !plain.is_empty() {
                let first = plain
                    .split('\n')
                    .map(|line| line.strip_suffix('\r').unwrap_or(line))
                    .find(|line| !line.trim().is_empty());
                if let Some(line) = first {
                    res.lines = vec![LyricLine {
                        time_ms: 0,
                        text: line.trim_end().to_string(),
                    }];
                    res.status = LyricsStatus::Unsynced;
                    return true;
                }
            }
        }
    }
    false
}

fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn http_get(shared: &Arc<Shared>, path_and_query: &str, cancel_flag: &AtomicBool) -> HttpResponse {
    let resp = http_get_with_access(
        shared,
        path_and_query,
        cancel_flag,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    );
    if resp.network_error && !resp.cancelled {
        return http_get_with_access(
            shared,
            path_and_query,
            cancel_flag,
            WINHTTP_ACCESS_TYPE_NO_PROXY,
        );
    }
    resp
}

fn http_get_with_access(
    shared: &Arc<Shared>,
    path_and_query: &str,
    cancel_flag: &AtomicBool,
    access_type: WINHTTP_ACCESS_TYPE,
) -> HttpResponse {
    let mut resp = HttpResponse {
        ok: false,
        network_error: false,
        cancelled: false,
        body: Vec::new(),
    };
    if cancel_flag.load(Ordering::Acquire) || shared.is_stopping() {
        resp.cancelled = true;
        return resp;
    }

    unsafe {
        let agent = wide_null(USER_AGENT);
        let session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            access_type,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            resp.network_error = true;
            return resp;
        }
        let _ = WinHttpSetTimeouts(
            session,
            HTTP_TIMEOUT_MS,
            HTTP_TIMEOUT_MS,
            HTTP_TIMEOUT_MS,
            HTTP_TIMEOUT_MS,
        );

        let host = wide_null(LRCLIB_HOST);
        let conn = WinHttpConnect(
            session,
            PCWSTR(host.as_ptr()),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        );
        if conn.is_null() {
            let _ = WinHttpCloseHandle(session);
            resp.network_error = true;
            return resp;
        }

        let verb = wide_null("GET");
        let path = wide_null(path_and_query);
        let req = WinHttpOpenRequest(
            conn,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            resp.network_error = true;
            return resp;
        }

        {
            let mut slot = shared.active_handle.lock().unwrap();
            *slot = Some(SendHandle(req));
        }
        if cancel_flag.load(Ordering::Acquire) || shared.is_stopping() {
            shared.clear_active(req);
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            resp.cancelled = true;
            return resp;
        }

        let headers = wide_null("Accept: application/json\r\n");
        let sent =
            WinHttpSendRequest(req, Some(&headers[..headers.len() - 1]), None, 0, 0, 0).is_ok();
        let received = sent
            && !cancel_flag.load(Ordering::Acquire)
            && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok();
        if cancel_flag.load(Ordering::Acquire) || shared.is_stopping() {
            shared.clear_active(req);
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
            resp.cancelled = true;
            return resp;
        }

        if !sent || !received {
            resp.network_error = true;
        } else {
            let mut status: u32 = 0;
            let mut status_size = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut c_void),
                &mut status_size,
                std::ptr::null_mut(),
            );
            if (200..300).contains(&status) {
                let mut body: Vec<u8> = Vec::new();
                loop {
                    if cancel_flag.load(Ordering::Acquire)
                        || shared.is_stopping()
                        || body.len() >= MAX_BODY_BYTES
                    {
                        break;
                    }
                    let mut available: u32 = 0;
                    if WinHttpQueryDataAvailable(req, &mut available).is_err() || available == 0 {
                        break;
                    }
                    let remaining = MAX_BODY_BYTES - body.len();
                    let chunk = (available as usize).min(remaining);
                    if chunk == 0 {
                        break;
                    }
                    let previous = body.len();
                    body.resize(previous + chunk, 0);
                    let mut read: u32 = 0;
                    let ok = WinHttpReadData(
                        req,
                        body[previous..].as_mut_ptr() as *mut c_void,
                        chunk as u32,
                        &mut read,
                    )
                    .is_ok();
                    if !ok || read == 0 {
                        body.truncate(previous);
                        break;
                    }
                    body.truncate(previous + (read as usize).min(chunk));
                }
                resp.cancelled = cancel_flag.load(Ordering::Acquire) || shared.is_stopping();
                resp.ok = !resp.cancelled && !body.is_empty();
                resp.body = body;
            }
        }

        shared.clear_active(req);
        let _ = WinHttpCloseHandle(conn);
        let _ = WinHttpCloseHandle(session);
    }

    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn real_track(title: &str, artist: &str) -> MediaTrack {
        MediaTrack {
            title: title.to_string(),
            artist: artist.to_string(),
            simulated: false,
            session_id: "test-session".into(),
            duration_sec: 200,
            ..Default::default()
        }
    }

    fn make_temp_dir(tag: &str) -> PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "gogoisland_lyrics_test_{}_{}_{}",
            tag,
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn wait_for_status(bridge: &LyricsBridge, expected: LyricsStatus) -> LyricsState {
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            let latest = bridge.latest_result();
            if latest.status == expected {
                return latest;
            }
            if std::time::Instant::now() >= deadline {
                return latest;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn url_encoding_matches_rfc3986() {
        assert_eq!(percent_encode("Hello World"), "Hello%20World");
        assert_eq!(percent_encode("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(percent_encode("Caf\u{00E9}/&?"), "Caf%C3%A9%2F%26%3F");
        assert_eq!(percent_encode("A+B"), "A%2BB");
    }

    #[test]
    fn video_match_preserves_full_credit() {
        let mut track = real_track(
            "Simon & Garfunkel - Song (Official MV)",
            "Simon & Garfunkel",
        );
        track.source_app = "YouTube".into();
        let song = VideoSong::from_track(&track).unwrap();
        let matches = |artist: &str| {
            let v = serde_json::json!({"trackName":"Song","artistName":artist,"duration":200});
            song.matches(v.as_object().unwrap(), 200)
        };
        assert!(matches("Simon & Garfunkel"));
        assert!(!matches("Simon"));
        assert!(!matches("Simon, Other"));
    }
    #[test]
    fn video_match_rejects_piano_version() {
        let song =
            VideoSong::from_track(&real_track("NIKI - Lowkey (Official MV)", "NIKI")).unwrap();
        let v = serde_json::json!({"trackName":"Lowkey (Piano Version)","artistName":"NIKI","duration":200});
        assert!(!song.matches(v.as_object().unwrap(), 200));
    }
    #[test]
    fn video_match_prefers_correct_artist_over_duration() {
        let mut state = LyricsState::default();
        let body = r#"[{"artistName":"Other","trackName":"Lowkey","duration":200,"syncedLyrics":"[00:01]Wrong"},{"artistName":"NIKI","trackName":"Lowkey","duration":202,"syncedLyrics":"[00:01]Right"}]"#;
        let mut track = real_track("NIKI - Lowkey (Official MV)", "Video Channel");
        track.source_app = "Chrome".into();
        let video = VideoSong::from_track(&track).unwrap();
        assert!(parse_candidates(body, &mut state, 200, Some(&video)));
        assert_eq!(state.lines[0].text, "Right");
        for (name, duration) in [
            ("Lowkey (Live)", 200),
            ("Lowkey", 204),
            ("Lowkey (Remix)", 200),
        ] {
            let candidate = serde_json::json!({"trackName":name,"artistName":"NIKI","duration":duration,"syncedLyrics":"[00:01]Wrong"});
            assert!(!parse_candidates(
                &candidate.to_string(),
                &mut state,
                200,
                Some(&video)
            ));
        }
        let key = track.lyric_key();
        track.duration_sec += 10;
        assert_ne!(key, track.lyric_key());
        for title in [
            "NIKI - Lowkey (Cover)",
            "Podcast - Interview",
            "Just a video",
            "Game - Gameplay",
            "Daily Vlog",
        ] {
            track.title = title.into();
            assert!(VideoSong::from_track(&track).is_none());
        }
        track.source_app = "Spotify".into();
        assert!(!track.needs_video_match());
    }
    #[test]
    fn parse_lrclib_json_synced_plain_and_array() {
        let mut state = LyricsState::default();
        let body = r#"{"syncedLyrics":"[00:01.00]Hello\n[00:02.50]World","plainLyrics":"nope"}"#;
        assert!(parse_lrclib_json(body, &mut state, 200));
        assert_eq!(state.status, LyricsStatus::Synced);
        assert_eq!(state.lines.len(), 2);
        assert_eq!(state.lines[0].time_ms, 1000);
        assert_eq!(state.lines[1].text, "World");

        let mut plain = LyricsState::default();
        let body = r#"{"syncedLyrics":null,"plainLyrics":"First line\nSecond line"}"#;
        assert!(parse_lrclib_json(body, &mut plain, 200));
        assert_eq!(plain.status, LyricsStatus::Unsynced);
        assert_eq!(plain.lines.len(), 1);
        assert_eq!(plain.lines[0].time_ms, 0);
        assert_eq!(plain.lines[0].text, "First line");

        let mut array = LyricsState::default();
        let body = r#"[{"duration":120,"syncedLyrics":"[00:01.00]Wrong"},{"duration":201,"syncedLyrics":"[00:03.00]Closest"}]
"#;
        assert!(parse_lrclib_json(body, &mut array, 200));
        assert_eq!(array.status, LyricsStatus::Synced);
        assert_eq!(array.lines[0].text, "Closest");

        let mut invalid = LyricsState::default();
        assert!(!parse_lrclib_json("not json", &mut invalid, 200));
        assert!(!parse_lrclib_json(
            r#"{"syncedLyrics":null}"#,
            &mut invalid,
            200
        ));
    }

    #[test]
    fn spotify_metadata_normalization_strips_suffixes_and_secondary_artists() {
        assert_eq!(
            clean_title_for_search("Bohemian Rhapsody - Remastered 2011"),
            "Bohemian Rhapsody"
        );
        assert_eq!(
            clean_title_for_search("Die With A Smile (feat. Bruno Mars) [Explicit]"),
            "Die With A Smile"
        );
        assert_eq!(
            clean_title_for_search("Song (Part 2) (feat. Bruno Mars) [Official Video]"),
            "Song (Part 2)"
        );
        assert_eq!(
            primary_artist_for_search("Lady Gaga, Bruno Mars — Single"),
            "Lady Gaga"
        );
        assert_eq!(
            split_artist_title("NIKI - Lowkey (Official Video)"),
            Some(("NIKI".to_string(), "Lowkey".to_string()))
        );
        assert_eq!(
            split_artist_title("Bohemian Rhapsody - Remastered 2011"),
            None
        );

        let zero_dur = build_lrclib_queries("NIKI - Lowkey (Official Video)", "88rising", 0);
        assert!(!zero_dur.iter().any(|q| q.starts_with("/api/get?")));
        assert!(zero_dur
            .iter()
            .any(|q| q == "/api/search?track_name=Lowkey&artist_name=NIKI"));
        assert!(zero_dur
            .iter()
            .any(|q| q.starts_with("/api/search?track_name=") && !q.contains("&artist_name=")));
    }

    #[test]
    fn local_lrc_synced_case_insensitive_and_recursive_plain() {
        let dir = make_temp_dir("local");
        let nested = dir.join("Albums").join("Disc");
        fs::create_dir_all(&nested).unwrap();
        let mut lrc = vec![0xEF, 0xBB, 0xBF];
        lrc.extend_from_slice(b"[00:01.50]Hello\n[00:03.00]World\n");
        fs::write(nested.join("Artist - Title.LRC"), lrc).unwrap();
        fs::write(
            nested.join("Other.lrc"),
            b"Plain first line\nPlain second line\n",
        )
        .unwrap();

        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cb_calls = Arc::clone(&calls);
        let bridge = LyricsBridge::new_with_dir(
            move || {
                cb_calls.fetch_add(1, Ordering::SeqCst);
            },
            Some(dir.clone()),
        );

        let track = real_track("Title", "Artist");
        bridge.request_lyrics(&track, false);
        let synced = wait_for_status(&bridge, LyricsStatus::Synced);
        assert_eq!(synced.status, LyricsStatus::Synced);
        assert_eq!(
            synced.track_key,
            make_track_key("test-session", "Title", "Artist")
        );
        assert_eq!(synced.lines.len(), 2);
        assert_eq!(synced.lines[0].text, "Hello");
        assert_eq!(synced.lines[1].text, "World");
        assert!(!synced.from_online);
        assert!(calls.load(Ordering::SeqCst) >= 1);

        let plain_track = real_track("other", "");
        bridge.request_lyrics(&plain_track, false);
        let unsynced = wait_for_status(&bridge, LyricsStatus::Unsynced);
        assert_eq!(unsynced.status, LyricsStatus::Unsynced);
        assert_eq!(unsynced.lines.len(), 1);
        assert_eq!(unsynced.lines[0].time_ms, 0);
        assert!(unsynced.lines[0].text.contains("Plain first line"));
        assert!(unsynced.lines[0].text.contains("Plain second line"));
        bridge.stop();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_only_when_online_disabled_does_not_touch_network() {
        let dir = make_temp_dir("localonly");
        let bridge = LyricsBridge::new_with_dir(|| {}, Some(dir.clone()));
        let track = real_track("NoSuchSong", "NoSuchArtist");
        bridge.request_lyrics(&track, false);
        let state = wait_for_status(&bridge, LyricsStatus::LocalOnly);
        assert_eq!(state.status, LyricsStatus::LocalOnly);
        assert!(state.lines.is_empty());
        assert!(!state.from_online);
        assert_eq!(
            state.track_key,
            make_track_key("test-session", "NoSuchSong", "NoSuchArtist")
        );
        bridge.stop();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn simulated_track_returns_simulated_lyrics() {
        let dir = make_temp_dir("simulated");
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cb_calls = Arc::clone(&calls);
        let bridge = LyricsBridge::new_with_dir(
            move || {
                cb_calls.fetch_add(1, Ordering::SeqCst);
            },
            Some(dir.clone()),
        );
        let mut track = real_track("Pasang", "Ranu");
        track.simulated = true;
        bridge.request_lyrics(&track, true);
        let state = bridge.latest_result();
        assert_eq!(state.status, LyricsStatus::Simulated);
        assert_eq!(
            state.track_key,
            make_track_key("test-session", "Pasang", "Ranu")
        );
        assert_eq!(state.lines, simulated_lyrics_for("Pasang"));
        assert!(!state.from_online);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        bridge.stop();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn request_empty_title_is_ignored() {
        let dir = make_temp_dir("empty");
        let bridge = LyricsBridge::new_with_dir(|| {}, Some(dir.clone()));
        let mut track = real_track("", "Artist");
        track.simulated = false;
        bridge.request_lyrics(&track, false);
        thread::sleep(Duration::from_millis(80));
        assert_eq!(bridge.latest_result().status, LyricsStatus::Disabled);
        bridge.stop();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn consent_cancellation_and_track_change_reject_stale_online_lyrics() {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                stopping: false,
                pending: None,
                latest: LyricsState::default(),
                lru_cache: Vec::new(),
                active_cancel: None,
                generation: 1,
                online_allowed: true,
            }),
            cv: Condvar::new(),
            on_update: Box::new(|| {}),
            local_music_dir: None,
            active_handle: Mutex::new(None),
            worker_tid: Mutex::new(None),
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let req = Request {
            lookup: Lookup::Music,
            track_key: make_track_key("s", "Song A", "Artist A"),
            title: "Song A".into(),
            artist: "Artist A".into(),
            duration_sec: 180,
            allow_online: true,
            gen: 1,
            cancel: Arc::clone(&cancel),
        };
        let online_result = LyricsState {
            track_key: req.track_key.clone(),
            status: LyricsStatus::Synced,
            lines: vec![LyricLine {
                time_ms: 1000,
                text: "Online lyric".into(),
            }],
            from_online: true,
        };

        // Revoke online consent before background fetch finishes -> publish must be blocked!
        shared.state.lock().unwrap().online_allowed = false;
        assert!(!publish_state(
            &shared,
            &req,
            online_result.clone(),
            CachePolicy::Insert
        ));

        // Restore consent, but advance generation (simulating track change) -> stale request rejected!
        {
            let mut st = shared.state.lock().unwrap();
            st.online_allowed = true;
            st.generation = 2;
        }
        assert!(!publish_state(
            &shared,
            &req,
            online_result,
            CachePolicy::Insert
        ));
    }
}
