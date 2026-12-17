//! Shared domain types for the GogoIsland core.

use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const MODE_COUNT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverlayShape {
    Notch,
    Capsule,
}

impl Default for OverlayShape {
    fn default() -> Self {
        OverlayShape::Notch
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanelScale {
    Small,
    Standard,
    Large,
}

impl Default for PanelScale {
    fn default() -> Self {
        PanelScale::Standard
    }
}

impl PanelScale {
    pub fn factor(self) -> f32 {
        match self {
            PanelScale::Small => 0.90,
            PanelScale::Large => 1.15,
            PanelScale::Standard => 1.00,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualState {
    Hidden,
    Idle,
    CompactMusic,
    Expanded,
    Hud,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelTab {
    Music,
    Time,
    Device,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanelMode {
    Music,
    Focus,
    Today,
    Shelf,
    Messages,
    Weather,
    Device,
    System,
}

impl PanelMode {
    pub const ALL: [PanelMode; MODE_COUNT] = [
        PanelMode::Music,
        PanelMode::Focus,
        PanelMode::Today,
        PanelMode::Shelf,
        PanelMode::Messages,
        PanelMode::Weather,
        PanelMode::Device,
        PanelMode::System,
    ];

    pub fn implemented(self) -> bool {
        matches!(
            self,
            PanelMode::Music | PanelMode::Device | PanelMode::Focus
        )
    }

    pub fn accent(self) -> Rgb {
        match self {
            PanelMode::Music => Rgb {
                r: 0xFF,
                g: 0x95,
                b: 0x85,
            },
            PanelMode::Focus => Rgb {
                r: 0xFF,
                g: 0xAC,
                b: 0x42,
            },
            PanelMode::Today => Rgb {
                r: 0xFF,
                g: 0x64,
                b: 0x5E,
            },
            PanelMode::Shelf => Rgb {
                r: 0x6A,
                g: 0xC9,
                b: 0xFF,
            },
            PanelMode::Messages => Rgb {
                r: 0x54,
                g: 0xE4,
                b: 0x87,
            },
            PanelMode::Weather => Rgb {
                r: 0x73,
                g: 0xCA,
                b: 0xFF,
            },
            PanelMode::Device => Rgb {
                r: 0x5B,
                g: 0xEF,
                b: 0xB1,
            },
            PanelMode::System => Rgb {
                r: 0xBA,
                g: 0x9D,
                b: 0xFF,
            },
        }
    }

    pub fn tab(self) -> PanelTab {
        match self {
            PanelMode::Device => PanelTab::Device,
            PanelMode::Focus => PanelTab::Time,
            _ => PanelTab::Music,
        }
    }

    pub fn from_tab(tab: PanelTab) -> PanelMode {
        match tab {
            PanelTab::Music => PanelMode::Music,
            PanelTab::Time => PanelMode::Focus,
            PanelTab::Device => PanelMode::Device,
        }
    }

    pub fn from_index(idx: usize) -> PanelMode {
        PanelMode::ALL.get(idx).copied().unwrap_or(PanelMode::Music)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    Id,
    En,
}

impl Default for Language {
    fn default() -> Self {
        Language::Id
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaSessionInfo {
    pub id: String,
    pub app_name: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub controllable: bool,
}

/// Number of sessions that can receive transport commands.
pub fn count_controllable_sessions(sessions: &[MediaSessionInfo]) -> usize {
    sessions.iter().filter(|s| s.controllable).count()
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaTrack {
    pub title: String,
    pub artist: String,
    pub duration_sec: u32,
    pub position_sec: u32,
    pub accent: Rgb,
    pub cover_seed: u32,
    pub playing: bool,
    pub simulated: bool,
    pub session_id: String,
    pub source_app: String,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    pub cover_w: i32,
    pub cover_h: i32,
    /// RGBA8 pixels for Slint image rendering.
    pub cover_rgba: Arc<[u8]>,
    pub cover_hash: u64,
    pub anchor_position_sec: u32,
    pub anchor_mono_ms: u64,
}

impl Default for MediaTrack {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            duration_sec: 0,
            position_sec: 0,
            accent: Rgb::default(),
            cover_seed: 1,
            playing: false,
            simulated: true,
            session_id: String::new(),
            source_app: String::new(),
            can_play_pause: true,
            can_next: true,
            can_prev: true,
            can_seek: true,
            cover_w: 0,
            cover_h: 0,
            cover_rgba: Arc::from([]),
            cover_hash: 0,
            anchor_position_sec: 0,
            anchor_mono_ms: 0,
        }
    }
}

pub fn simulated_playlist() -> Vec<MediaTrack> {
    vec![
        MediaTrack {
            title: "Pasang".into(),
            artist: "Ranu".into(),
            duration_sec: 222,
            position_sec: 72,
            accent: Rgb {
                r: 0x64,
                g: 0xD2,
                b: 0xFF,
            },
            cover_seed: 1,
            playing: true,
            simulated: true,
            ..Default::default()
        },
        MediaTrack {
            title: "Senja di Pelabuhan".into(),
            artist: "Nusa".into(),
            duration_sec: 255,
            position_sec: 48,
            accent: Rgb {
                r: 0xFF,
                g: 0xB4,
                b: 0x5C,
            },
            cover_seed: 2,
            playing: true,
            simulated: true,
            ..Default::default()
        },
    ]
}

#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    pub time_ms: u32,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LyricsStatus {
    Disabled,
    Loading,
    Synced,
    Unsynced,
    NotFound,
    Simulated,
    LocalOnly,
    Offline,
}

impl Default for LyricsStatus {
    fn default() -> Self {
        LyricsStatus::Disabled
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LyricsState {
    pub status: LyricsStatus,
    pub track_key: String,
    pub lines: Vec<LyricLine>,
    pub from_online: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudKind {
    Volume,
    Mute,
    Brightness,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HudState {
    pub kind: HudKind,
    pub value_pct: i32,
    pub flag: bool,
    pub expires_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceStatus {
    pub audio_available: bool,
    pub volume_pct: i32,
    pub muted: bool,
    pub output_name: String,
    pub has_battery: bool,
    pub battery_pct: i32,
    pub charging: bool,
    pub brightness_supported: bool,
    pub brightness_pct: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub shape: OverlayShape,
    pub scale: PanelScale,
    pub hide_when_idle: bool,
    pub language: Language,
    pub reduced_motion: bool,
    pub slow_motion: bool,
    pub monitor_device: String,
    pub hud_volume_enabled: bool,
    pub hud_brightness_enabled: bool,
    pub show_battery: bool,
    pub show_mascot: bool,
    pub hotkey_enabled: bool,
    pub first_run_hint_shown: bool,
    pub lyrics_enabled: bool,
    pub lyrics_online_enabled: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            shape: OverlayShape::Notch,
            scale: PanelScale::Standard,
            hide_when_idle: false,
            language: Language::Id,
            reduced_motion: false,
            slow_motion: false,
            monitor_device: String::new(),
            hud_volume_enabled: true,
            hud_brightness_enabled: true,
            show_battery: true,
            show_mascot: true,
            hotkey_enabled: false,
            first_run_hint_shown: false,
            lyrics_enabled: false,
            lyrics_online_enabled: false,
        }
    }
}

/// Countdown timer state (Waktu widget, local to the process lifetime).
#[derive(Clone, Debug, PartialEq)]
pub struct TimerState {
    /// Last configured duration in seconds (default 25 minutes).
    pub configured_sec: u32,
    /// Remaining milliseconds at `anchor_mono_ms` when running, or frozen remaining when paused.
    pub remaining_ms: u64,
    pub running: bool,
    pub finished: bool,
    pub anchor_mono_ms: u64,
}

impl Default for TimerState {
    fn default() -> Self {
        Self {
            configured_sec: 25 * 60,
            remaining_ms: 25 * 60 * 1000,
            running: false,
            finished: false,
            anchor_mono_ms: 0,
        }
    }
}

impl TimerState {
    /// Configured duration in whole minutes.
    pub fn configured_minutes(&self) -> u32 {
        self.configured_sec / 60
    }

    /// Remaining milliseconds at `now_ms`, accounting for monotonic elapsed
    /// time since the last re-anchor while running.
    pub fn remaining_at(&self, now_ms: u64) -> u64 {
        if self.running && !self.finished {
            self.remaining_ms
                .saturating_sub(now_ms.saturating_sub(self.anchor_mono_ms))
        } else {
            self.remaining_ms
        }
    }

    /// Absolute monotonic deadline while the timer is running.
    pub fn deadline_ms(&self) -> Option<u64> {
        if self.running && !self.finished {
            Some(self.anchor_mono_ms.saturating_add(self.remaining_ms))
        } else {
            None
        }
    }

    /// Stop and restore the configured duration.
    pub fn reset_to_configured(&mut self, now_ms: u64) {
        self.remaining_ms = self.configured_sec as u64 * 1000;
        self.running = false;
        self.finished = false;
        self.anchor_mono_ms = now_ms;
    }

    /// Set the configured duration (1..=1439 minutes) and reset.
    pub fn set_minutes(&mut self, minutes: u32, now_ms: u64) {
        let clamped = minutes.clamp(1, 1439);
        self.configured_sec = clamped * 60;
        self.anchor_mono_ms = now_ms;
        self.reset_to_configured(now_ms);
    }
}

/// Stopwatch state (Waktu widget).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StopwatchState {
    pub elapsed_ms: u64,
    pub running: bool,
    pub anchor_mono_ms: u64,
}

impl StopwatchState {
    /// Elapsed milliseconds at `now_ms`, accounting for monotonic elapsed time
    /// since the last re-anchor while running.
    pub fn elapsed_at(&self, now_ms: u64) -> u64 {
        if self.running {
            self.elapsed_ms
                .saturating_add(now_ms.saturating_sub(self.anchor_mono_ms))
        } else {
            self.elapsed_ms
        }
    }
}

#[derive(Clone, Debug)]
pub struct AppState {
    pub grid_modes: Vec<PanelMode>,
    pub config: AppConfig,
    pub visual_state: VisualState,
    pub active_tab: PanelTab,
    pub active_mode: PanelMode,
    pub mode_grid_open: bool,
    pub grid_keyboard_focus: bool,
    pub grid_focus_idx: i32,
    pub media: Option<MediaTrack>,
    pub sessions: Vec<MediaSessionInfo>,
    pub selected_session_id: Option<String>,
    pub playlist_index: usize,
    pub playlist: Vec<MediaTrack>,
    pub hud: Option<HudState>,
    pub device: DeviceStatus,
    pub clock_hour: u8,
    pub clock_minute: u8,
    pub clock_text: String,
    pub high_contrast: bool,
    pub tray_paused: bool,
    pub fullscreen_suppressed: bool,
    pub session_locked: bool,
    pub screen_off: bool,
    pub system_reduced_motion: bool,
    pub hover_inside: bool,
    pub panel_open: bool,
    pub panel_pinned: bool,
    pub music_volume_open: bool,
    pub lyrics: LyricsState,
    pub active_lyric_idx: i32,
    pub timer: TimerState,
    pub stopwatch: StopwatchState,
    pub time_subtab_stopwatch: bool,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            grid_modes: vec![PanelMode::Music, PanelMode::Device, PanelMode::Focus],
            config: AppConfig::default(),
            visual_state: VisualState::Idle,
            active_tab: PanelTab::Music,
            active_mode: PanelMode::Music,
            mode_grid_open: false,
            grid_keyboard_focus: false,
            grid_focus_idx: 0,
            media: None,
            sessions: Vec::new(),
            selected_session_id: None,
            playlist_index: 0,
            playlist: simulated_playlist(),
            hud: None,
            device: DeviceStatus::default(),
            clock_hour: 9,
            clock_minute: 41,
            clock_text: "09:41".into(),
            high_contrast: false,
            tray_paused: false,
            fullscreen_suppressed: false,
            session_locked: false,
            screen_off: false,
            system_reduced_motion: false,
            hover_inside: false,
            panel_open: false,
            panel_pinned: false,
            music_volume_open: false,
            lyrics: LyricsState::default(),
            active_lyric_idx: -1,
            timer: TimerState::default(),
            stopwatch: StopwatchState::default(),
            time_subtab_stopwatch: false,
        }
    }
}

impl AppState {
    pub fn effective_reduced_motion(&self) -> bool {
        self.config.reduced_motion || self.system_reduced_motion
    }

    /// True when at least two controllable media sessions exist.
    pub fn has_multi_sessions(&self) -> bool {
        count_controllable_sessions(&self.sessions) > 1
    }

    /// Width-expanding lyrics layout condition used by the app controller.
    pub fn lyrics_panel_open(&self) -> bool {
        self.visual_state == VisualState::Expanded
            && self.active_mode == PanelMode::Music
            && self.config.lyrics_enabled
            && self.media.is_some()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AppEvent {
    SetShape(OverlayShape),
    SetScale(PanelScale),
    SetHideWhenIdle(bool),
    SetLanguage(Language),
    SetMonitorDevice(String),
    SetHudVolumeEnabled(bool),
    SetHudBrightnessEnabled(bool),
    SetShowBattery(bool),
    SetShowMascot(bool),
    SetHotkeyEnabled(bool),
    SetFirstRunHintShown(bool),
    ResetDefaults {
        language: Language,
    },
    SetTrayPaused(bool),
    SetHighContrast(bool),
    SetReducedMotion(bool),
    SetSystemReducedMotion(bool),
    SetSlowMotion(bool),
    FullscreenChanged(bool),
    SessionLockChanged(bool),
    ScreenOffChanged(bool),
    ClockUpdated {
        hour: u8,
        minute: u8,
        text: String,
    },
    PointerHoverChanged(bool),
    SummonFromKeyboard,
    EscapePressed,
    ClickedOutside,
    SelectTab(PanelTab),
    SelectMode(PanelMode),
    ToggleModeGrid,
    GridNavigate(i32),
    GridConfirmFocused,
    CycleModeStep(i32),
    TogglePinClicked,
    SettingsClicked,
    CycleMediaSession,
    SessionPrevClicked,
    SessionNextClicked,
    ToggleLyricsClicked,
    SetLyricsOnlineEnabled(bool),
    ToggleMusicVolumeClicked,
    LyricsUpdated(LyricsState),
    LyricTick,
    RealMediaUpdated {
        media: Option<MediaTrack>,
        sessions: Vec<MediaSessionInfo>,
    },
    RealDeviceUpdated {
        device: DeviceStatus,
        suppress_hud: bool,
    },
    DeviceMuteToggleClicked,
    DeviceVolumeRatio(f32),
    DeviceVolumeDelta(i32),
    PlayPauseClicked,
    PrevTrackClicked,
    NextTrackClicked,
    SeekRatio(f32),
    ToggleSimulatedMedia,
    ClearMedia,
    PlaybackTick1s,
    TickTimers,
    TrayQuit,
    // Student widgets: Waktu (timer + stopwatch)
    TimerToggle,
    TimerReset,
    TimerSetMinutes(u32),
    TimerAddMinutes(i32),
    StopwatchToggle,
    StopwatchReset,
    TimeSelectStopwatch(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum RemoteCmd {
    None,
    PlayPause,
    Prev,
    Next,
    SeekSec(u32),
    ToggleMute,
    SetVolumePct(i32),
}

impl Default for RemoteCmd {
    fn default() -> Self {
        RemoteCmd::None
    }
}

#[derive(Clone, Debug, Default)]
pub struct AppEffects {
    pub visual_changed: bool,
    pub track_changed: bool,
    pub playback_ticked: bool,
    pub lyrics_changed: bool,
    pub request_lyrics_fetch: bool,
    pub cancel_lyrics_fetch: bool,
    pub lyrics_allow_online: bool,
    pub clock_changed: bool,
    pub tab_changed: bool,
    pub mode_changed: bool,
    pub grid_changed: bool,
    pub header_changed: bool,
    pub open_settings: bool,
    pub mode_switch_dir: i32,
    pub session_switch_dir: i32,
    pub theme_changed: bool,
    pub hud_changed: bool,
    pub device_changed: bool,
    pub save_config: bool,
    pub monitor_changed: bool,
    pub hotkey_changed: bool,
    pub take_focus: bool,
    pub restore_previous_focus: bool,
    pub sync_tray: bool,
    pub immediate: bool,
    pub exit: bool,
    pub remote_cmd: RemoteCmd,
    pub remote_session_id: String,
    /// Set once when the countdown timer transitions to finished.
    pub timer_finished: bool,
}
