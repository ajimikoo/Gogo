//! GSMTC media session bridge (worker thread + windows-rs WinRT).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::{Duration, Instant};

use windows::core::{Interface, RuntimeType};
use windows::Foundation::{
    AsyncStatus, IAsyncOperation, IAsyncOperationWithProgress, TypedEventHandler,
};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties,
    GlobalSystemMediaTransportControlsSessionPlaybackControls,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, SessionsChangedEventArgs, TimelinePropertiesChangedEventArgs,
};
use windows::Storage::Streams::{
    Buffer, DataReader, DataWriter, IRandomAccessStream, IRandomAccessStreamReference,
    InMemoryRandomAccessStream, InputStreamOptions,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64};

use crate::core::color::{cover_wave_accent_from_rgba, FALLBACK_ACCENT};
use crate::core::lyrics::make_track_key;
use crate::core::model::{MediaSessionInfo, MediaTrack, Rgb};

const MAX_THUMB_BYTES: u64 = 6 * 1024 * 1024;
const THUMB_CHUNK_MAX: u64 = 262_144;
const COVER_MAX_DIM: u32 = 128;
const COVER_LRU_CAP: usize = 3;
const POLL_FALLBACK_DISCONNECTED: Duration = Duration::from_millis(400);
const POLL_IDLE_WITH_EVENTS: Duration = Duration::from_secs(15);
const POLL_ACTIVE_WITH_EVENTS: Duration = Duration::from_secs(3);
const MANAGER_RETRY_INTERVAL: Duration = Duration::from_millis(3000);
const LAZY_THUMB_RETRY_DELAY: Duration = Duration::from_millis(300);
const OP_POLL_SLEEP: Duration = Duration::from_millis(10);

#[derive(Clone, Debug, Default)]
pub struct GsmtcSnapshot {
    pub media: Option<MediaTrack>,
    pub sessions: Vec<MediaSessionInfo>,
}

enum Command {
    PlayPause(String),
    Next(String),
    Prev(String),
    SeekSec(String, u32),
}

struct BridgeState {
    stopping: bool,
    queue: VecDeque<Command>,
    need_refresh: bool,
    props_dirty: bool,
    preferred_session_id: Option<String>,
    snapshot: GsmtcSnapshot,
    generation: u64,
}

struct Shared {
    state: Mutex<BridgeState>,
    cv: Condvar,
    on_update: Box<dyn Fn() + Send + Sync>,
    worker_tid: Mutex<Option<ThreadId>>,
}

impl Shared {
    fn is_stopping(&self) -> bool {
        self.state.lock().unwrap().stopping
    }

    fn schedule_refresh(&self, dirty_props: bool) {
        {
            let mut st = self.state.lock().unwrap();
            if st.stopping {
                return;
            }
            if dirty_props {
                st.props_dirty = true;
            }
            st.need_refresh = true;
        }
        self.cv.notify_one();
    }

    fn take_props_dirty(&self) -> bool {
        let mut st = self.state.lock().unwrap();
        std::mem::take(&mut st.props_dirty)
    }

    fn notify(&self) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.on_update)()));
    }
}

pub struct GsmtcBridge {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl GsmtcBridge {
    pub fn new<F: Fn() + Send + Sync + 'static>(on_update: F) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(BridgeState {
                stopping: false,
                queue: VecDeque::new(),
                need_refresh: false,
                props_dirty: true,
                preferred_session_id: None,
                snapshot: GsmtcSnapshot::default(),
                generation: 0,
            }),
            cv: Condvar::new(),
            on_update: Box::new(on_update),
            worker_tid: Mutex::new(None),
        });
        let worker_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("gogoisland-gsmtc".into())
            .spawn(move || worker_loop(worker_shared))
            .ok();
        Self {
            shared,
            worker: Mutex::new(handle),
        }
    }

    pub fn latest_snapshot(&self) -> GsmtcSnapshot {
        self.shared.state.lock().unwrap().snapshot.clone()
    }

    pub fn request_refresh(&self) {
        let mut st = self.shared.state.lock().unwrap();
        if st.stopping {
            return;
        }
        st.generation = st.generation.wrapping_add(1);
        st.props_dirty = true;
        st.need_refresh = true;
        drop(st);
        self.shared.cv.notify_one();
    }

    pub fn set_preferred_session(&self, session_id: Option<String>) {
        let mut st = self.shared.state.lock().unwrap();
        if st.stopping {
            return;
        }
        st.preferred_session_id = session_id;
        st.generation = st.generation.wrapping_add(1);
        st.props_dirty = true;
        st.need_refresh = true;
        drop(st);
        self.shared.cv.notify_one();
    }

    pub fn send_play_pause(&self, session_id: &str) {
        self.enqueue(Command::PlayPause(session_id.to_string()));
    }

    pub fn send_next(&self, session_id: &str) {
        self.enqueue(Command::Next(session_id.to_string()));
    }

    pub fn send_prev(&self, session_id: &str) {
        self.enqueue(Command::Prev(session_id.to_string()));
    }

    pub fn send_seek_sec(&self, session_id: &str, sec: u32) {
        self.enqueue(Command::SeekSec(session_id.to_string(), sec));
    }

    pub fn stop(&self) {
        {
            let mut st = self.shared.state.lock().unwrap();
            st.stopping = true;
            st.queue.clear();
            st.need_refresh = false;
            st.generation = st.generation.wrapping_add(1);
        }
        self.shared.cv.notify_all();
        self.join_worker();
    }

    fn enqueue(&self, command: Command) {
        {
            let mut st = self.shared.state.lock().unwrap();
            if st.stopping {
                return;
            }
            st.queue.push_back(command);
        }
        self.shared.cv.notify_one();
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
}

impl Drop for GsmtcBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

struct SessionEntry {
    id: String,
    aumid: String,
    session: GlobalSystemMediaTransportControlsSession,
}

#[derive(Default)]
struct SessionTokens {
    props: Option<i64>,
    playback: Option<i64>,
    timeline: Option<i64>,
}

#[derive(Default)]
struct ManagerTokens {
    sessions: Option<i64>,
    current: Option<i64>,
}

struct CoverCacheEntry {
    thumb_hash: u64,
    w: i32,
    h: i32,
    rgba: Arc<[u8]>,
    accent: Rgb,
}

struct Worker {
    shared: Arc<Shared>,
    manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
    manager_tokens: ManagerTokens,
    active_session: Option<GlobalSystemMediaTransportControlsSession>,
    active_session_id: String,
    active_tokens: SessionTokens,
    aumid_seq: HashMap<String, u32>,
    session_entries: Vec<SessionEntry>,
    cached_key: String,
    cached_w: i32,
    cached_h: i32,
    cached_rgba: Arc<[u8]>,
    cached_thumb_hash: u64,
    prev_track_thumb_hash: u64,
    lazy_thumb_retries_left: u32,
    cached_accent: Rgb,
    cover_lru: Vec<CoverCacheEntry>,
}

enum Work {
    Stop,
    AttemptManager,
    Command(Command),
    Refresh,
}

impl Worker {
    fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            manager: None,
            manager_tokens: ManagerTokens::default(),
            active_session: None,
            active_session_id: String::new(),
            active_tokens: SessionTokens::default(),
            aumid_seq: HashMap::new(),
            session_entries: Vec::new(),
            cached_key: String::new(),
            cached_w: 0,
            cached_h: 0,
            cached_rgba: Arc::from([]),
            cached_thumb_hash: 0,
            prev_track_thumb_hash: 0,
            lazy_thumb_retries_left: 0,
            cached_accent: FALLBACK_ACCENT,
            cover_lru: Vec::new(),
        }
    }

    fn poll_interval(&self) -> Duration {
        let manager_events =
            self.manager_tokens.sessions.is_some() && self.manager_tokens.current.is_some();
        if self.active_session.is_none() {
            if manager_events {
                return POLL_IDLE_WITH_EVENTS;
            }
            return POLL_FALLBACK_DISCONNECTED;
        }
        let session_events = self.active_tokens.props.is_some()
            && self.active_tokens.playback.is_some()
            && self.active_tokens.timeline.is_some();
        if manager_events && session_events {
            POLL_ACTIVE_WITH_EVENTS
        } else {
            POLL_FALLBACK_DISCONNECTED
        }
    }

    fn run(&mut self) {
        let mut next_poll = Instant::now();
        let mut next_manager_retry = Instant::now();
        let mut lazy_deadline: Option<Instant> = None;

        loop {
            let work =
                self.wait_for_work(&mut next_poll, &mut next_manager_retry, &mut lazy_deadline);
            match work {
                Work::Stop => break,
                Work::AttemptManager => {
                    if self.try_acquire_manager() {
                        let mut st = self.shared.state.lock().unwrap();
                        st.props_dirty = true;
                        st.need_refresh = true;
                        drop(st);
                        next_poll = Instant::now() + self.poll_interval();
                    }
                }
                Work::Command(command) => {
                    self.execute_command(command);
                }
                Work::Refresh => {
                    self.refresh();
                    next_poll = Instant::now() + self.poll_interval();
                    lazy_deadline = if self.lazy_thumb_retries_left > 0 {
                        Some(Instant::now() + LAZY_THUMB_RETRY_DELAY)
                    } else {
                        None
                    };
                }
            }
        }
        self.unhook_manager();
    }

    fn wait_for_work(
        &mut self,
        next_poll: &mut Instant,
        next_manager_retry: &mut Instant,
        lazy_deadline: &mut Option<Instant>,
    ) -> Work {
        let mut st = self.shared.state.lock().unwrap();
        loop {
            if st.stopping {
                return Work::Stop;
            }
            if let Some(command) = st.queue.pop_front() {
                return Work::Command(command);
            }
            let now = Instant::now();
            if self.manager.is_none() {
                if now >= *next_manager_retry {
                    *next_manager_retry = now + MANAGER_RETRY_INTERVAL;
                    return Work::AttemptManager;
                }
                let timeout = next_manager_retry.saturating_duration_since(now);
                let (guard, _) = self.shared.cv.wait_timeout(st, timeout).unwrap();
                st = guard;
                continue;
            }

            if st.need_refresh {
                st.need_refresh = false;
                return Work::Refresh;
            }
            if now >= *next_poll {
                return Work::Refresh;
            }
            if let Some(deadline) = *lazy_deadline {
                if now >= deadline {
                    *lazy_deadline = None;
                    self.lazy_thumb_retries_left = self.lazy_thumb_retries_left.saturating_sub(1);
                    st.props_dirty = true;
                    return Work::Refresh;
                }
            }

            let mut timeout = next_poll.saturating_duration_since(now);
            if let Some(deadline) = *lazy_deadline {
                let lazy_wait = deadline.saturating_duration_since(now);
                if lazy_wait < timeout {
                    timeout = lazy_wait;
                }
            }
            let (guard, _) = self.shared.cv.wait_timeout(st, timeout).unwrap();
            st = guard;
        }
    }

    fn try_acquire_manager(&mut self) -> bool {
        let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
            return false;
        };
        let deadline = Instant::now() + Duration::from_millis(2500);
        let Some(manager) = wait_completed(&op, deadline, &self.shared) else {
            return false;
        };
        if self.shared.is_stopping() {
            return false;
        }
        self.attach_manager(manager);
        true
    }

    fn attach_manager(&mut self, manager: GlobalSystemMediaTransportControlsSessionManager) {
        let sessions_handler = event_handler::<
            GlobalSystemMediaTransportControlsSessionManager,
            SessionsChangedEventArgs,
        >(&self.shared, true);
        let sessions_token = manager.SessionsChanged(&sessions_handler).ok();

        let current_handler = event_handler::<
            GlobalSystemMediaTransportControlsSessionManager,
            CurrentSessionChangedEventArgs,
        >(&self.shared, true);
        let current_token = manager.CurrentSessionChanged(&current_handler).ok();

        self.manager_tokens = ManagerTokens {
            sessions: sessions_token,
            current: current_token,
        };
        self.manager = Some(manager);
    }

    fn unhook_active_session(&mut self) {
        if let Some(session) = self.active_session.take() {
            if let Some(token) = self.active_tokens.props.take() {
                let _ = session.RemoveMediaPropertiesChanged(token);
            }
            if let Some(token) = self.active_tokens.playback.take() {
                let _ = session.RemovePlaybackInfoChanged(token);
            }
            if let Some(token) = self.active_tokens.timeline.take() {
                let _ = session.RemoveTimelinePropertiesChanged(token);
            }
        }
        self.active_session_id.clear();
    }

    fn unhook_manager(&mut self) {
        self.unhook_active_session();
        if let Some(manager) = self.manager.take() {
            if let Some(token) = self.manager_tokens.sessions.take() {
                let _ = manager.RemoveSessionsChanged(token);
            }
            if let Some(token) = self.manager_tokens.current.take() {
                let _ = manager.RemoveCurrentSessionChanged(token);
            }
        }
        self.session_entries.clear();
    }

    fn rebind_active(
        &mut self,
        new_session: Option<GlobalSystemMediaTransportControlsSession>,
        new_id: &str,
    ) {
        let same = self.active_session_id == new_id
            && match (&self.active_session, &new_session) {
                (None, None) => true,
                (Some(a), Some(b)) => a == b,
                _ => false,
            };
        if same {
            return;
        }
        self.unhook_active_session();
        self.active_session = new_session;
        self.active_session_id = new_id.to_string();
        {
            let mut st = self.shared.state.lock().unwrap();
            st.props_dirty = true;
        }
        if let Some(session) = self.active_session.clone() {
            let props_handler = event_handler::<
                GlobalSystemMediaTransportControlsSession,
                MediaPropertiesChangedEventArgs,
            >(&self.shared, true);
            self.active_tokens.props = session.MediaPropertiesChanged(&props_handler).ok();

            let playback_handler = event_handler::<
                GlobalSystemMediaTransportControlsSession,
                PlaybackInfoChangedEventArgs,
            >(&self.shared, false);
            self.active_tokens.playback = session.PlaybackInfoChanged(&playback_handler).ok();

            let timeline_handler = event_handler::<
                GlobalSystemMediaTransportControlsSession,
                TimelinePropertiesChangedEventArgs,
            >(&self.shared, false);
            self.active_tokens.timeline = session.TimelinePropertiesChanged(&timeline_handler).ok();
        }
    }

    fn clear_cover_state(&mut self) {
        self.cached_key.clear();
        self.cached_w = 0;
        self.cached_h = 0;
        self.cached_rgba = Arc::from([]);
        self.cached_thumb_hash = 0;
        self.prev_track_thumb_hash = 0;
        self.lazy_thumb_retries_left = 0;
        self.cached_accent = FALLBACK_ACCENT;
    }

    fn lookup_or_decode(&mut self, raw_bytes: &[u8], raw_hash: u64) -> bool {
        if let Some(pos) = self
            .cover_lru
            .iter()
            .position(|entry| entry.thumb_hash == raw_hash)
        {
            let hit = self.cover_lru.remove(pos);
            self.cached_w = hit.w;
            self.cached_h = hit.h;
            self.cached_rgba = Arc::clone(&hit.rgba);
            self.cached_thumb_hash = hit.thumb_hash;
            self.cached_accent = hit.accent;
            self.cover_lru.push(hit);
            return true;
        }
        let Some((w, h, rgba)) = decode_thumbnail_bytes(raw_bytes, &self.shared) else {
            return false;
        };
        let accent = cover_wave_accent_from_rgba(&rgba, w, h);
        if self.cover_lru.len() >= COVER_LRU_CAP {
            self.cover_lru.remove(0);
        }
        let rgba: Arc<[u8]> = rgba.into();
        self.cover_lru.push(CoverCacheEntry {
            thumb_hash: raw_hash,
            w,
            h,
            rgba: Arc::clone(&rgba),
            accent,
        });
        self.cached_w = w;
        self.cached_h = h;
        self.cached_rgba = rgba;
        self.cached_thumb_hash = raw_hash;
        self.cached_accent = accent;
        true
    }

    fn publish(&self, snapshot: GsmtcSnapshot, generation: u64) {
        let changed = {
            let mut st = self.shared.state.lock().unwrap();
            if st.stopping || st.generation != generation {
                return;
            }
            let changed = !snapshots_equal(&st.snapshot, &snapshot);
            st.snapshot = snapshot;
            changed
        };
        if changed {
            self.shared.notify();
        }
    }

    fn execute_command(&mut self, command: Command) {
        enum Action {
            PlayPause,
            Next,
            Prev,
            SeekSec(u32),
        }
        let (session_id, action) = match command {
            Command::PlayPause(id) => (id, Action::PlayPause),
            Command::Next(id) => (id, Action::Next),
            Command::Prev(id) => (id, Action::Prev),
            Command::SeekSec(id, sec) => (id, Action::SeekSec(sec)),
        };
        let Some(session) = self
            .session_entries
            .iter()
            .find(|entry| entry.id == session_id)
            .map(|entry| entry.session.clone())
        else {
            return;
        };
        let deadline = Instant::now() + Duration::from_millis(1500);
        match action {
            Action::PlayPause => {
                let playback_info = session.GetPlaybackInfo().ok();
                let playing = playback_info
                    .as_ref()
                    .and_then(|info| info.PlaybackStatus().ok())
                    .map(|status| {
                        status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
                    })
                    .unwrap_or(false);
                let controls = playback_info.as_ref().and_then(|info| info.Controls().ok());
                let (can_toggle, can_pause, can_play) = match controls {
                    Some(c) => (
                        c.IsPlayPauseToggleEnabled().unwrap_or(false),
                        c.IsPauseEnabled().unwrap_or(false),
                        c.IsPlayEnabled().unwrap_or(false),
                    ),
                    None => (false, false, false),
                };
                for &method in choose_play_pause_methods(playing, can_toggle, can_pause, can_play) {
                    let op = match method {
                        PlayPauseMethod::Pause => session.TryPauseAsync(),
                        PlayPauseMethod::Play => session.TryPlayAsync(),
                        PlayPauseMethod::Toggle => session.TryTogglePlayPauseAsync(),
                    };
                    if let Ok(op) = op {
                        if wait_completed(&op, deadline, &self.shared) == Some(true) {
                            break;
                        }
                    }
                }
                self.shared.schedule_refresh(false);
            }
            Action::Next => {
                if let Ok(op) = session.TrySkipNextAsync() {
                    let _ = wait_completed(&op, deadline, &self.shared);
                }
                self.shared.schedule_refresh(true);
            }
            Action::Prev => {
                if let Ok(op) = session.TrySkipPreviousAsync() {
                    let _ = wait_completed(&op, deadline, &self.shared);
                }
                self.shared.schedule_refresh(true);
            }
            Action::SeekSec(sec) => {
                let start_ticks = session
                    .GetTimelineProperties()
                    .ok()
                    .and_then(|tl| tl.StartTime().ok())
                    .map(|time| time.ticks())
                    .unwrap_or(0);
                let target_ticks =
                    start_ticks.saturating_add((sec as i64).saturating_mul(10_000_000));
                if let Ok(op) = session.TryChangePlaybackPositionAsync(target_ticks) {
                    let _ = wait_completed(&op, deadline, &self.shared);
                }
                self.shared.schedule_refresh(false);
            }
        }
    }

    fn refresh(&mut self) {
        let Some(manager) = self.manager.clone() else {
            return;
        };
        let generation = {
            let mut st = self.shared.state.lock().unwrap();
            if st.stopping {
                return;
            }
            st.generation = st.generation.wrapping_add(1);
            st.generation
        };

        let Ok(sessions_view) = manager.GetSessions() else {
            return;
        };
        let count = sessions_view.Size().unwrap_or(0);
        let prev_entries = std::mem::take(&mut self.session_entries);
        let mut entries: Vec<SessionEntry> = Vec::new();
        let mut info_list: Vec<MediaSessionInfo> = Vec::new();

        for i in 0..count {
            let Ok(session) = sessions_view.GetAt(i) else {
                continue;
            };
            let aumid = session
                .SourceAppUserModelId()
                .map(|value| value.to_string_lossy())
                .unwrap_or_default();
            let Ok(playback_info) = session.GetPlaybackInfo() else {
                continue;
            };
            let status = playback_info
                .PlaybackStatus()
                .unwrap_or(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed);
            if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed {
                continue;
            }
            let Ok(controls) = playback_info.Controls() else {
                continue;
            };
            if !controls_are_controllable(&controls) {
                continue;
            }

            let mut uid = String::new();
            for prev in &prev_entries {
                if prev.session == session && prev.aumid == aumid && !uid_in_use(&entries, &prev.id)
                {
                    uid = prev.id.clone();
                    break;
                }
            }
            if uid.is_empty() {
                let seq = self.aumid_seq.entry(aumid.clone()).or_insert(0);
                loop {
                    *seq = seq.wrapping_add(1);
                    let candidate = if *seq == 1 {
                        aumid.clone()
                    } else {
                        format!("{}#{}", aumid, *seq)
                    };
                    if !uid_in_use(&entries, &candidate) {
                        uid = candidate;
                        break;
                    }
                }
            }

            entries.push(SessionEntry {
                id: uid.clone(),
                aumid: aumid.clone(),
                session,
            });
            info_list.push(MediaSessionInfo {
                id: uid,
                app_name: friendly_app_name(&aumid),
                title: String::new(),
                artist: String::new(),
                playing: status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing,
                controllable: true,
            });
        }
        drop(prev_entries);

        let preferred = self
            .shared
            .state
            .lock()
            .unwrap()
            .preferred_session_id
            .clone();
        let pref = preferred
            .as_deref()
            .and_then(|id| entries.iter().position(|e| e.id == id));
        if preferred.is_some() && pref.is_none() {
            let mut st = self.shared.state.lock().unwrap();
            if st.preferred_session_id == preferred {
                st.preferred_session_id = None;
            }
        }
        let current = manager
            .GetCurrentSession()
            .ok()
            .and_then(|s| entries.iter().position(|e| e.session == s));
        let chosen = select_session(&info_list, pref, current)
            .map(|i| (entries[i].id.clone(), entries[i].session.clone()));
        self.session_entries = entries;

        let Some((chosen_id, chosen_session)) = chosen else {
            self.rebind_active(None, "");
            self.clear_cover_state();
            self.publish(
                GsmtcSnapshot {
                    media: None,
                    sessions: info_list,
                },
                generation,
            );
            return;
        };

        self.rebind_active(Some(chosen_session.clone()), &chosen_id);

        let props = read_media_properties(&chosen_session, &self.shared);
        let aumid = chosen_session
            .SourceAppUserModelId()
            .map(|value| value.to_string_lossy())
            .unwrap_or_default();
        let source_app = friendly_app_name(&aumid);
        let mut title = props
            .as_ref()
            .and_then(|p| p.Title().ok())
            .map(|value| value.to_string_lossy())
            .unwrap_or_default();
        let artist = props
            .as_ref()
            .and_then(|p| p.Artist().ok())
            .map(|value| value.to_string_lossy())
            .unwrap_or_default();
        if title.is_empty() {
            title = source_app.clone();
        }

        let playback_info = chosen_session.GetPlaybackInfo().ok();
        let status = playback_info
            .as_ref()
            .and_then(|info| info.PlaybackStatus().ok())
            .unwrap_or(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped);
        let playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        let controls = playback_info.as_ref().and_then(|info| info.Controls().ok());
        let (can_play_pause, can_next, can_prev, position_enabled) =
            controls_flags(controls.as_ref());

        let timeline = chosen_session.GetTimelineProperties().ok();
        let start_t = timeline
            .as_ref()
            .and_then(|tl| tl.StartTime().ok())
            .map(|time| time.ticks())
            .unwrap_or(0);
        let end_t = timeline
            .as_ref()
            .and_then(|tl| tl.EndTime().ok())
            .map(|time| time.ticks())
            .unwrap_or(0);
        let pos_t = timeline
            .as_ref()
            .and_then(|tl| tl.Position().ok())
            .map(|time| time.ticks())
            .unwrap_or(0);
        let last_updated_100ns = timeline
            .as_ref()
            .and_then(|tl| tl.LastUpdatedTime().ok())
            .map(|time| time.ticks())
            .unwrap_or(0);

        let dur_sec = if end_t > start_t {
            (end_t - start_t) / 10_000_000
        } else {
            0
        };
        let mut pos_ms = pos_t.saturating_sub(start_t).max(0) / 10_000;
        if playing && last_updated_100ns > 0 && (dur_sec > 0 || pos_ms > 0) {
            let ft = unsafe { GetSystemTimeAsFileTime() };
            let now_100ns = (((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)) as i64;
            if now_100ns > last_updated_100ns {
                let age_ms = (now_100ns - last_updated_100ns) / 10_000;
                let max_age = if dur_sec > 0 { dur_sec } else { 86400 };
                if age_ms <= max_age * 1000 {
                    pos_ms = pos_ms.saturating_add(age_ms);
                }
            }
        }
        let duration_sec = if dur_sec > 0 {
            dur_sec.min(86400) as u32
        } else {
            0u32
        };
        let pos_sec = pos_ms / 1000;
        let position_sec = if duration_sec > 0 {
            pos_sec.clamp(0, duration_sec as i64) as u32
        } else if pos_sec > 0 {
            pos_sec.min(86400) as u32
        } else {
            0u32
        };
        let anchor_position_sec = position_sec;
        let anchor_mono_ms = unsafe { GetTickCount64() };
        let can_seek = position_enabled && duration_sec > 0;

        let cache_key = make_track_key(&chosen_id, &title, &artist);
        let track_key_changed = cache_key != self.cached_key;
        if track_key_changed {
            if !self.cached_key.is_empty() && self.cached_thumb_hash != 0 {
                self.prev_track_thumb_hash = self.cached_thumb_hash;
            }
            self.cached_key = cache_key.clone();
            self.cached_w = 0;
            self.cached_h = 0;
            self.cached_rgba = Arc::from([]);
            self.cached_thumb_hash = 0;
            self.cached_accent = fallback_accent_for_key(&cache_key);
            self.lazy_thumb_retries_left = 2;
        }

        let dirty_props = self.shared.take_props_dirty();
        let should_try_cover = track_key_changed
            || dirty_props
            || (self.cached_rgba.is_empty() && self.lazy_thumb_retries_left > 0);
        if should_try_cover {
            let raw = props
                .as_ref()
                .and_then(|p| p.Thumbnail().ok())
                .and_then(|thumb| read_thumbnail_bytes(&thumb, &self.shared));
            if let Some((raw_bytes, raw_hash)) = raw {
                if raw_hash != self.cached_thumb_hash || self.cached_rgba.is_empty() {
                    self.lookup_or_decode(&raw_bytes, raw_hash);
                }
                if raw_hash != self.prev_track_thumb_hash {
                    self.lazy_thumb_retries_left = 0;
                }
            } else if track_key_changed {
                self.cached_w = 0;
                self.cached_h = 0;
                self.cached_rgba = Arc::from([]);
                self.cached_thumb_hash = 0;
                self.cached_accent = fallback_accent_for_key(&cache_key);
            }
        }

        let track = MediaTrack {
            title,
            artist,
            duration_sec,
            position_sec,
            accent: self.cached_accent,
            cover_seed: cover_seed_from_key(&cache_key),
            playing,
            simulated: false,
            session_id: chosen_id,
            source_app,
            can_play_pause,
            can_next,
            can_prev,
            can_seek,
            cover_w: self.cached_w,
            cover_h: self.cached_h,
            cover_rgba: self.cached_rgba.clone(),
            cover_hash: self.cached_thumb_hash,
            anchor_position_sec,
            anchor_fraction_ms: (pos_ms % 1000) as u16,
            anchor_mono_ms,
        };

        self.publish(
            GsmtcSnapshot {
                media: Some(track),
                sessions: info_list,
            },
            generation,
        );
    }

    fn shutdown(&mut self) {
        self.unhook_manager();
    }
}

fn worker_loop(shared: Arc<Shared>) {
    *shared.worker_tid.lock().unwrap() = Some(thread::current().id());
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    {
        let mut worker = Worker::new(shared);
        worker.run();
        worker.shutdown();
    }
    if com_initialized {
        unsafe {
            CoUninitialize();
        }
    }
}

fn event_handler<TSender, TResult>(
    shared: &Arc<Shared>,
    dirty_props: bool,
) -> TypedEventHandler<TSender, TResult>
where
    TSender: RuntimeType + 'static,
    TResult: RuntimeType + 'static,
{
    let shared = Arc::clone(shared);
    TypedEventHandler::<TSender, TResult>::new(move |_sender, _args| {
        shared.schedule_refresh(dirty_props);
        Ok(())
    })
}

fn wait_completed<T: RuntimeType + 'static>(
    op: &IAsyncOperation<T>,
    deadline: Instant,
    shared: &Shared,
) -> Option<T> {
    loop {
        match op.Status() {
            Ok(status) if status == AsyncStatus::Completed => return op.GetResults().ok(),
            Ok(status) if status == AsyncStatus::Started => {
                if shared.is_stopping() || Instant::now() >= deadline {
                    let _ = op.Cancel();
                    return None;
                }
                thread::sleep(OP_POLL_SLEEP);
            }
            _ => return None,
        }
    }
}

fn wait_completed_progress<T, P>(
    op: &IAsyncOperationWithProgress<T, P>,
    deadline: Instant,
    shared: &Shared,
) -> Option<T>
where
    T: RuntimeType + 'static,
    P: RuntimeType + 'static,
{
    loop {
        match op.Status() {
            Ok(status) if status == AsyncStatus::Completed => return op.GetResults().ok(),
            Ok(status) if status == AsyncStatus::Started => {
                if shared.is_stopping() || Instant::now() >= deadline {
                    let _ = op.Cancel();
                    return None;
                }
                thread::sleep(OP_POLL_SLEEP);
            }
            _ => return None,
        }
    }
}

fn read_media_properties(
    session: &GlobalSystemMediaTransportControlsSession,
    shared: &Shared,
) -> Option<GlobalSystemMediaTransportControlsSessionMediaProperties> {
    let op = session.TryGetMediaPropertiesAsync().ok()?;
    let deadline = Instant::now() + Duration::from_millis(2000);
    wait_completed(&op, deadline, shared)
}

fn read_thumbnail_bytes(
    thumb_ref: &IRandomAccessStreamReference,
    shared: &Shared,
) -> Option<(Vec<u8>, u64)> {
    let deadline = Instant::now() + Duration::from_millis(2500);
    let open_op = thumb_ref.OpenReadAsync().ok()?;
    let stream = wait_completed(&open_op, deadline, shared)?;
    let _ = stream.Seek(0);
    let raw_size = stream.Size().ok()?;
    if raw_size > MAX_THUMB_BYTES {
        return None;
    }
    let chunk_sz = if raw_size > 0 {
        raw_size.min(THUMB_CHUNK_MAX) as u32
    } else {
        65536
    };
    let buf = Buffer::Create(chunk_sz).ok()?;
    let mut out: Vec<u8> = Vec::new();
    while (out.len() as u64) < MAX_THUMB_BYTES {
        let _ = buf.SetLength(0);
        let read_op = stream
            .ReadAsync(&buf, chunk_sz, InputStreamOptions::ReadAhead)
            .ok()?;
        let read_buf = wait_completed_progress(&read_op, deadline, shared)?;
        let got = read_buf.Length().unwrap_or(0);
        if got == 0 {
            break;
        }
        let reader = DataReader::FromBuffer(&read_buf).ok()?;
        let mut tmp = vec![0u8; got as usize];
        reader.ReadBytes(&mut tmp).ok()?;
        let remaining = (MAX_THUMB_BYTES - out.len() as u64) as usize;
        let take = (got as usize).min(remaining);
        out.extend_from_slice(&tmp[..take]);
        if (out.len() as u64) >= MAX_THUMB_BYTES {
            break;
        }
        if raw_size > 0 && out.len() as u64 >= raw_size {
            break;
        }
    }
    if out.is_empty() {
        return None;
    }
    let hash = fnv1a_64(&out);
    Some((out, hash))
}

fn scaled_cover_dimensions(src_w: u32, src_h: u32) -> (u32, u32) {
    if src_w <= COVER_MAX_DIM && src_h <= COVER_MAX_DIM {
        return (src_w, src_h);
    }
    let max_side = src_w.max(src_h) as f64;
    let scale = COVER_MAX_DIM as f64 / max_side;
    let dst_w = ((src_w as f64) * scale).round().max(1.0) as u32;
    let dst_h = ((src_h as f64) * scale).round().max(1.0) as u32;
    (dst_w.min(COVER_MAX_DIM), dst_h.min(COVER_MAX_DIM))
}

fn decode_thumbnail_bytes(raw: &[u8], shared: &Shared) -> Option<(i32, i32, Vec<u8>)> {
    if raw.is_empty() || raw.len() as u64 > MAX_THUMB_BYTES {
        return None;
    }
    let deadline = Instant::now() + Duration::from_millis(2500);
    let stream = InMemoryRandomAccessStream::new().ok()?;
    let writer = DataWriter::new().ok()?;
    writer.WriteBytes(raw).ok()?;
    let buffer = writer.DetachBuffer().ok()?;
    let write_op = stream.WriteAsync(&buffer).ok()?;
    wait_completed_progress(&write_op, deadline, shared)?;
    let _ = writer.Close();
    stream.Seek(0).ok()?;

    let raw_stream = stream.cast::<IRandomAccessStream>().ok()?;
    let create_op = BitmapDecoder::CreateAsync(&raw_stream).ok()?;
    let decoder = wait_completed(&create_op, deadline, shared)?;
    let frame_op = decoder.GetFrameAsync(0).ok()?;
    let frame = wait_completed(&frame_op, deadline, shared)?;
    let src_w = frame.PixelWidth().ok()?;
    let src_h = frame.PixelHeight().ok()?;
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let (dst_w, dst_h) = scaled_cover_dimensions(src_w, src_h);

    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(dst_w).ok()?;
    transform.SetScaledHeight(dst_h).ok()?;
    transform
        .SetInterpolationMode(BitmapInterpolationMode::Fant)
        .ok()?;
    let pixel_op = frame
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?;
    let provider = wait_completed(&pixel_op, deadline, shared)?;
    let data = provider.DetachPixelData().ok()?;
    let expected = (dst_w as usize)
        .checked_mul(dst_h as usize)?
        .checked_mul(4)?;
    if data.len() < expected {
        return None;
    }
    let rgba = data.as_slice()[..expected].to_vec();
    Some((dst_w as i32, dst_h as i32, rgba))
}

fn controls_are_controllable(
    controls: &GlobalSystemMediaTransportControlsSessionPlaybackControls,
) -> bool {
    controls.IsPlayPauseToggleEnabled().unwrap_or(false)
        || controls.IsPlayEnabled().unwrap_or(false)
        || controls.IsPauseEnabled().unwrap_or(false)
        || controls.IsNextEnabled().unwrap_or(false)
        || controls.IsPreviousEnabled().unwrap_or(false)
        || controls.IsPlaybackPositionEnabled().unwrap_or(false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayPauseMethod {
    Pause,
    Play,
    Toggle,
}

fn choose_play_pause_methods(
    playing: bool,
    _can_toggle: bool,
    can_pause: bool,
    can_play: bool,
) -> &'static [PlayPauseMethod] {
    if playing {
        if can_pause {
            &[PlayPauseMethod::Pause, PlayPauseMethod::Toggle]
        } else {
            &[PlayPauseMethod::Toggle, PlayPauseMethod::Pause]
        }
    } else if can_play {
        &[PlayPauseMethod::Play, PlayPauseMethod::Toggle]
    } else {
        &[PlayPauseMethod::Toggle, PlayPauseMethod::Play]
    }
}

fn controls_flags(
    controls: Option<&GlobalSystemMediaTransportControlsSessionPlaybackControls>,
) -> (bool, bool, bool, bool) {
    match controls {
        Some(controls) => {
            let can_play_pause = controls.IsPlayPauseToggleEnabled().unwrap_or(false)
                || controls.IsPauseEnabled().unwrap_or(false)
                || controls.IsPlayEnabled().unwrap_or(false);
            let can_next = controls.IsNextEnabled().unwrap_or(false);
            let can_prev = controls.IsPreviousEnabled().unwrap_or(false);
            let can_seek = controls.IsPlaybackPositionEnabled().unwrap_or(false);
            (can_play_pause, can_next, can_prev, can_seek)
        }
        None => (false, false, false, false),
    }
}

fn select_session(
    entries: &[MediaSessionInfo],
    preferred: Option<usize>,
    current: Option<usize>,
) -> Option<usize> {
    let prioritized = [preferred, current]
        .into_iter()
        .flatten()
        .filter(|&i| i < entries.len());
    prioritized
        .clone()
        .find(|&i| entries[i].playing)
        .or_else(|| entries.iter().position(|s| s.playing))
        .or_else(|| prioritized.into_iter().next())
        .or_else(|| (!entries.is_empty()).then_some(0))
}

fn uid_in_use(entries: &[SessionEntry], candidate: &str) -> bool {
    entries.iter().any(|entry| entry.id == candidate)
}

fn friendly_app_name(aumid: &str) -> String {
    if aumid.is_empty() {
        return "Media".to_string();
    }
    let mut s = aumid.to_string();
    if let Some(bang) = s.rfind('!') {
        if bang + 1 < s.len() {
            s = s[bang + 1..].to_string();
        }
    }
    if let Some(slash) = s.rfind(['\\', '/']) {
        if slash + 1 < s.len() {
            s = s[slash + 1..].to_string();
        }
    }
    if s.ends_with(".exe") {
        let new_len = s.len() - 4;
        s.truncate(new_len);
    }
    if let Some(dot) = s.rfind('.') {
        if dot + 1 < s.len() {
            let tail = &s[dot + 1..];
            if tail.chars().count() >= 3 {
                s = tail.to_string();
            }
        }
    }
    if let Some(first) = s.chars().next() {
        let upper: String = first.to_uppercase().collect();
        let rest = &s[first.len_utf8()..];
        s = format!("{}{}", upper, rest);
    }
    s
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 14695981039346656037;
    for &byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    hash
}

fn cover_seed_from_key(cache_key: &str) -> u32 {
    (fnv1a_64(cache_key.as_bytes()) & 0xFFFF) as u32
}

fn fallback_accent_for_key(cache_key: &str) -> Rgb {
    let hash = fnv1a_64(cache_key.as_bytes());
    Rgb {
        r: 0xA0 + (hash & 0x5F) as u8,
        g: 0xA0 + ((hash >> 8) & 0x5F) as u8,
        b: 0xA0 + ((hash >> 16) & 0x5F) as u8,
    }
}

fn media_equal(a: &Option<MediaTrack>, b: &Option<MediaTrack>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.title == y.title
                && x.artist == y.artist
                && x.duration_sec == y.duration_sec
                && x.position_sec == y.position_sec
                && x.accent == y.accent
                && x.cover_seed == y.cover_seed
                && x.playing == y.playing
                && x.simulated == y.simulated
                && x.session_id == y.session_id
                && x.source_app == y.source_app
                && x.can_play_pause == y.can_play_pause
                && x.can_next == y.can_next
                && x.can_prev == y.can_prev
                && x.can_seek == y.can_seek
                && x.cover_w == y.cover_w
                && x.cover_h == y.cover_h
                && x.cover_rgba == y.cover_rgba
                && x.cover_hash == y.cover_hash
                && x.anchor_position_sec == y.anchor_position_sec
                && x.anchor_fraction_ms == y.anchor_fraction_ms
                // An identical timestamp sampled later during playback can be a rewind.
                && (!x.playing || (x.duration_sec==0 && x.position_sec==0 && x.anchor_fraction_ms==0) || x.anchor_mono_ms==y.anchor_mono_ms)
        }
        _ => false,
    }
}

fn snapshots_equal(a: &GsmtcSnapshot, b: &GsmtcSnapshot) -> bool {
    a.sessions == b.sessions && media_equal(&a.media, &b.media)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::color::relative_luminance;

    #[test]
    fn youtube_playing_beats_paused_spotify() {
        let session = |name: &str, playing| MediaSessionInfo {
            id: name.into(),
            app_name: name.into(),
            title: String::new(),
            artist: String::new(),
            playing,
            controllable: true,
        };
        let mut entries = [
            session("Spotify", false),
            session("YouTube", true),
            session("Player", true),
        ];
        assert_eq!(select_session(&entries, Some(0), Some(0)), Some(1));
        assert_eq!(select_session(&entries, Some(0), Some(2)), Some(2));
        assert_eq!(select_session(&entries, Some(1), Some(2)), Some(1));
        for entry in &mut entries {
            entry.playing = false;
        }
        assert_eq!(select_session(&entries, Some(2), Some(1)), Some(2));
        assert_eq!(select_session(&entries, None, Some(1)), Some(1));
        assert_eq!(select_session(&entries, None, None), Some(0));
        assert_eq!(select_session(&[], None, None), None);
    }
    #[test]
    fn friendly_app_name_cases() {
        assert_eq!(friendly_app_name(""), "Media");
        assert_eq!(friendly_app_name("Spotify.exe"), "Spotify");
        assert_eq!(
            friendly_app_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "ZuneMusic"
        );
        assert_eq!(
            friendly_app_name("C:\\Program Files\\Spotify.exe"),
            "Spotify"
        );
        assert_eq!(friendly_app_name("folder/app.exe"), "App");
        assert_eq!(friendly_app_name("vendor.foo!bar.qux"), "Qux");
        assert_eq!(friendly_app_name("foo"), "Foo");
        assert_eq!(friendly_app_name("a.b!c"), "C");
    }

    #[test]
    fn fnv_hash_and_cover_seed() {
        assert_eq!(fnv1a_64(b"a"), 0xaf63dc4c8601ec8c);
        assert_eq!(
            cover_seed_from_key("session:1|title:2|artist:2"),
            (fnv1a_64(b"session:1|title:2|artist:2") & 0xFFFF) as u32
        );
    }

    #[test]
    fn fallback_accent_is_deterministic_and_readable() {
        let a = fallback_accent_for_key("key-a");
        let b = fallback_accent_for_key("key-a");
        let c = fallback_accent_for_key("key-b");
        assert_eq!(a, b);
        assert_ne!(a, c);
        for color in [a, c] {
            assert!(color.r >= 0xA0 && color.g >= 0xA0 && color.b >= 0xA0);
            assert!(relative_luminance(color) > 0.35);
        }
    }

    #[test]
    fn cover_dimensions_preserve_aspect_and_bound() {
        assert_eq!(scaled_cover_dimensions(64, 32), (64, 32));
        assert_eq!(scaled_cover_dimensions(128, 128), (128, 128));
        assert_eq!(scaled_cover_dimensions(256, 128), (128, 64));
        assert_eq!(scaled_cover_dimensions(1000, 500), (128, 64));
        assert_eq!(scaled_cover_dimensions(500, 1000), (64, 128));
        let (w, h) = scaled_cover_dimensions(4000, 3000);
        assert!(w <= 128 && h <= 128);
        assert_eq!((w, h), (128, 96));
    }

    #[test]
    fn snapshot_equality_distinguishes_rewinds_from_paused_refreshes() {
        let base = GsmtcSnapshot {
            media: Some(MediaTrack {
                title: "Song".into(),
                session_id: "app".into(),
                anchor_mono_ms: 100,
                anchor_position_sec: 12,
                position_sec: 12,
                ..Default::default()
            }),
            sessions: vec![MediaSessionInfo {
                id: "app".into(),
                app_name: "App".into(),
                title: String::new(),
                artist: String::new(),
                playing: true,
                controllable: true,
            }],
        };
        let mut anchor_moved = base.clone();
        anchor_moved.media.as_mut().unwrap().anchor_mono_ms = 999;
        assert!(snapshots_equal(&base, &anchor_moved));
        let mut resumed = base.clone();
        resumed.media.as_mut().unwrap().playing = true;
        let mut seek = resumed.clone();
        seek.media.as_mut().unwrap().anchor_mono_ms = 5100;
        assert!(!snapshots_equal(&resumed, &seek));
        anchor_moved.media.as_mut().unwrap().anchor_fraction_ms = 550;
        assert!(!snapshots_equal(&base, &anchor_moved));

        let mut position_changed = base.clone();
        position_changed.media.as_mut().unwrap().position_sec = 13;
        assert!(!snapshots_equal(&base, &position_changed));

        let mut session_changed = base.clone();
        session_changed.sessions[0].playing = false;
        assert!(!snapshots_equal(&base, &session_changed));
    }

    #[test]
    fn lifecycle_and_commands_are_safe_without_sessions() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cb_calls = Arc::clone(&calls);
        let bridge = GsmtcBridge::new(move || {
            cb_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        let initial = bridge.latest_snapshot();
        assert!(initial.media.is_none());
        assert!(initial.sessions.is_empty());

        bridge.request_refresh();
        bridge.set_preferred_session(Some("missing-session".into()));
        bridge.send_play_pause("missing-session");
        bridge.send_next("missing-session");
        bridge.send_prev("missing-session");
        bridge.send_seek_sec("missing-session", 10);
        bridge.set_preferred_session(None);
        thread::sleep(Duration::from_millis(50));
        let _ = bridge.latest_snapshot();

        bridge.stop();
        bridge.stop();
        bridge.send_play_pause("after-stop");
        let _ = bridge.latest_snapshot();
    }

    #[test]
    fn choose_play_pause_methods_handles_chromium_youtube() {
        // Chromium/YouTube often reports toggle=false, pause=true, play=true.
        assert_eq!(
            choose_play_pause_methods(true, false, true, true),
            &[PlayPauseMethod::Pause, PlayPauseMethod::Toggle]
        );
        assert_eq!(
            choose_play_pause_methods(false, false, true, true),
            &[PlayPauseMethod::Play, PlayPauseMethod::Toggle]
        );
        // When only toggle is advertised, try toggle first.
        assert_eq!(
            choose_play_pause_methods(true, true, false, false),
            &[PlayPauseMethod::Toggle, PlayPauseMethod::Pause]
        );
        assert_eq!(
            choose_play_pause_methods(false, true, false, false),
            &[PlayPauseMethod::Toggle, PlayPauseMethod::Play]
        );
    }

    #[test]
    fn drop_without_stop_is_clean() {
        let bridge = GsmtcBridge::new(|| {});
        let _ = bridge.latest_snapshot();
    }
}
