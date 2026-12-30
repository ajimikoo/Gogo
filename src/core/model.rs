//! Shared domain types for the Gogo core.

use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const MODE_COUNT: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OverlayShape {
    #[default]
    Notch,
    Capsule,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PanelScale {
    Tiny,
    ExtraSmall,
    Small,
    #[default]
    Standard,
    Large,
}

impl PanelScale {
    pub const ALL: [Self; 5] = [
        Self::Tiny,
        Self::ExtraSmall,
        Self::Small,
        Self::Standard,
        Self::Large,
    ];

    pub fn factor(self) -> f32 {
        match self {
            Self::Tiny => 0.70,
            Self::ExtraSmall => 0.80,
            PanelScale::Small => 0.90,
            PanelScale::Large => 1.20,
            PanelScale::Standard => 1.00,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VisualState {
    Hidden,
    #[default]
    Idle,
    CompactMusic,
    Expanded,
    Hud,
    SmartPeek,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelTab {
    Music,
    Time,
    Device,
    Tasks,
    Notes,
    ControlCenter,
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
    Notes,
    ControlCenter,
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
        PanelMode::Notes,
        PanelMode::ControlCenter,
    ];

    pub fn implemented(self) -> bool {
        DEFAULT_PICKER_ORDER.contains(&self)
    }

    pub fn accent(self) -> Rgb {
        match self {
            PanelMode::Music => Rgb {
                r: 255,
                g: 45,
                b: 85,
            },
            PanelMode::Focus => Rgb {
                r: 0xFF,
                g: 159,
                b: 10,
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
                r: 10,
                g: 132,
                b: 255,
            },
            PanelMode::ControlCenter => Rgb {
                r: 10,
                g: 132,
                b: 255,
            },
            PanelMode::Notes | PanelMode::System => Rgb {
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
            PanelMode::Today => PanelTab::Tasks,
            PanelMode::Notes => PanelTab::Notes,
            PanelMode::ControlCenter => PanelTab::ControlCenter,
            _ => PanelTab::Music,
        }
    }

    pub fn from_tab(tab: PanelTab) -> PanelMode {
        match tab {
            PanelTab::Music => PanelMode::Music,
            PanelTab::Time => PanelMode::Focus,
            PanelTab::Device => PanelMode::Device,
            PanelTab::Tasks => PanelMode::Today,
            PanelTab::Notes => PanelMode::Notes,
            PanelTab::ControlCenter => PanelMode::ControlCenter,
        }
    }

    pub fn from_index(idx: usize) -> PanelMode {
        PanelMode::ALL.get(idx).copied().unwrap_or(PanelMode::Music)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    Id,
    En,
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
    /// RGBA8 pixels for compositor artwork rendering.
    pub cover_rgba: Arc<[u8]>,
    pub cover_hash: u64,
    pub anchor_position_sec: u32,
    pub anchor_fraction_ms: u16,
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
            anchor_fraction_ms: 0,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LyricsStatus {
    #[default]
    Disabled,
    Loading,
    Synced,
    Unsynced,
    NotFound,
    Simulated,
    LocalOnly,
    Offline,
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
    PomodoroDone,
    Charging,
    BluetoothConnected,
    MicMute,
    CapsLock,
    BatteryWarning,
    PowerSaver,
    IncomingCall,
    ConnectedCall,
    CallEnded,
    LowBattery,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HudState {
    pub kind: HudKind,
    pub value_pct: i32,
    pub flag: bool,
    pub expires_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Peripheral {
    pub id: String,
    pub name: String,
    pub battery: Option<u8>,
    pub mouse: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAction {
    Output,
    Wifi,
    Bluetooth,
    Dnd,
    Mic,
    Brightness(i32),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceStatus {
    pub peripherals: Vec<Peripheral>,
    pub mic_muted: Option<bool>,
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub dnd: Option<bool>,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceSkin {
    #[default]
    AppleOled,
    FrostedGlass,
    WarmPaper,
    FrostLight,
}

/// Shared visual material parameters for the real compositor island, offscreen
/// captures, and the Settings preview/swatches (aligned with the Laguna mockup).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialSpec {
    pub tint_rgb: (u8, u8, u8),
    /// Alpha applied when composited over an active blurred backdrop.
    pub alpha: u8,
    /// Higher-opacity fallback alpha when transparency or backdrop blur is unavailable.
    pub fallback_alpha: u8,
    /// Gaussian blur sigma in logical DIPs (`0.0` for opaque skins).
    pub blur_sigma: f32,
    /// Notch specular rim color and thickness (DIPs).
    pub rim_rgba: (u8, u8, u8, u8),
    pub rim_thickness: f32,
    /// Capsule key-line rim color and thickness (DIPs) when no album accent overrides it.
    pub capsule_rim_rgba: (u8, u8, u8, u8),
    pub capsule_rim_thickness: f32,
    /// Primary text and glyph RGB on this surface.
    pub fg_primary: (u8, u8, u8),
    /// Settings material picker swatch gradient start (top-left, 140deg).
    pub swatch_start: (u8, u8, u8),
    /// Settings material picker swatch gradient end (bottom-right, 140deg).
    pub swatch_end: (u8, u8, u8),
}

impl SurfaceSkin {
    pub const fn normalize_supported(self) -> Self {
        match self {
            Self::AppleOled | Self::FrostedGlass => Self::AppleOled,
            Self::WarmPaper | Self::FrostLight => Self::WarmPaper,
        }
    }

    pub const fn from_index(index: i32) -> Self {
        match index {
            1 => Self::FrostedGlass,
            2 => Self::WarmPaper,
            3 => Self::FrostLight,
            _ => Self::AppleOled,
        }
    }

    pub const fn is_light(self) -> bool {
        matches!(self, Self::WarmPaper | Self::FrostLight)
    }

    pub const fn is_frosted(self) -> bool {
        matches!(self, Self::FrostedGlass | Self::FrostLight)
    }

    pub const fn material(self) -> MaterialSpec {
        match self {
            Self::AppleOled => MaterialSpec {
                tint_rgb: (0, 0, 0),
                alpha: 255,
                fallback_alpha: 255,
                blur_sigma: 0.0,
                rim_rgba: (255, 255, 255, 38),
                rim_thickness: 1.0,
                capsule_rim_rgba: (255, 255, 255, 38),
                capsule_rim_thickness: 1.0,
                fg_primary: (255, 255, 255),
                swatch_start: (0x03, 0x03, 0x04),
                swatch_end: (0x03, 0x03, 0x04),
            },
            // Laguna mockup: #282536a3 (WCAG AA >= 4.5 over black & white), swatch linear-gradient(140deg,#716a80,#363446)
            Self::FrostedGlass => MaterialSpec {
                tint_rgb: (0x28, 0x25, 0x36),
                alpha: 0xA3,
                fallback_alpha: 232,
                blur_sigma: 22.0,
                rim_rgba: (255, 255, 255, 48),
                rim_thickness: 0.9,
                capsule_rim_rgba: (255, 255, 255, 42),
                capsule_rim_thickness: 0.85,
                fg_primary: (255, 255, 255),
                swatch_start: (0x71, 0x6A, 0x80),
                swatch_end: (0x36, 0x34, 0x46),
            },
            // Laguna mockup: #ffffff99 (WCAG AA >= 4.5 over black & white), text #201e29, swatch linear-gradient(140deg,#fafaff,#bbc4d7)
            Self::FrostLight => MaterialSpec {
                tint_rgb: (0xFF, 0xFF, 0xFF),
                alpha: 0x99,
                fallback_alpha: 242,
                blur_sigma: 20.0,
                rim_rgba: (0x20, 0x1E, 0x29, 30),
                rim_thickness: 0.75,
                capsule_rim_rgba: (0x20, 0x1E, 0x29, 30),
                capsule_rim_thickness: 0.75,
                fg_primary: (0x20, 0x1E, 0x29),
                swatch_start: (0xFA, 0xFA, 0xFF),
                swatch_end: (0xBB, 0xC4, 0xD7),
            },
            Self::WarmPaper => MaterialSpec {
                tint_rgb: (245, 243, 238),
                alpha: 255,
                fallback_alpha: 255,
                blur_sigma: 0.0,
                rim_rgba: (0, 0, 0, 0),
                rim_thickness: 0.0,
                capsule_rim_rgba: (0, 0, 0, 0),
                capsule_rim_thickness: 0.0,
                fg_primary: (25, 25, 31),
                swatch_start: (245, 243, 238),
                swatch_end: (245, 243, 238),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FullscreenStyle {
    #[default]
    SmartPeek,
    TotalHide,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandOpenMode {
    #[default]
    Hover,
    Click,
}

pub const DEFAULT_HOVER_OPEN_DELAY_MS: u32 = 60;
pub const HOVER_DELAY_PRESETS_MS: [u32; 4] = [60, 100, 200, 290];

pub const WIDGET_ORDERS: [[PanelTab; 3]; 6] = {
    use PanelTab::*;
    [
        [Music, Time, Device],
        [Music, Device, Time],
        [Time, Music, Device],
        [Time, Device, Music],
        [Device, Music, Time],
        [Device, Time, Music],
    ]
};
const REGULAR_PICKER_MODES: [PanelMode; 4] = [
    PanelMode::Music,
    PanelMode::Focus,
    PanelMode::Today,
    PanelMode::Notes,
];
pub const DEFAULT_PICKER_ORDER: [PanelMode; REGULAR_PICKER_MODES.len() + 1] = {
    let mut order = [PanelMode::ControlCenter; REGULAR_PICKER_MODES.len() + 1];
    let mut i = 0;
    while i < REGULAR_PICKER_MODES.len() {
        order[i] = REGULAR_PICKER_MODES[i];
        i += 1;
    }
    order
};
pub const DEFAULT_WIDGET_ORDER: [PanelTab; 3] = WIDGET_ORDERS[0];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub surface_skin: SurfaceSkin,
    pub widget_order: [PanelTab; 3],
    pub picker_order: Option<Vec<PanelMode>>,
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
    pub auto_hide_fullscreen: bool,
    pub auto_hide_maximized: bool,
    pub fullscreen_style: FullscreenStyle,
    pub open_mode: IslandOpenMode,
    pub hover_open_delay_ms: u32,
    pub auto_check_updates: bool,
    pub last_update_check_sec: u64,
    pub quiet_focus_mode: bool,
    pub daily_focus_date: String,
    pub daily_focus_sessions: u32,
    pub daily_focus_minutes: u32,
    pub last_seen_changelog_version: String,
    pub clipboard_enabled: bool,
    pub disabled_widgets: Vec<PanelMode>,
}

impl AppConfig {
    pub fn picker_modes(&self) -> Vec<PanelMode> {
        let legacy = visible_order(self.widget_order);
        let legacy = [
            PanelMode::from_tab(legacy[0]),
            PanelMode::from_tab(legacy[1]),
        ];
        merge_picker_order(
            self.picker_order.as_deref().unwrap_or(&legacy),
            &DEFAULT_PICKER_ORDER,
        )
    }

    /// Filter to valid picker modes, deduplicate, and ensure at least one widget stays enabled.
    pub fn sanitize_disabled_widgets(raw: &[PanelMode], order: &[PanelMode]) -> Vec<PanelMode> {
        let mut out = Vec::new();
        for &mode in raw {
            if DEFAULT_PICKER_ORDER.contains(&mode) && !out.contains(&mode) {
                out.push(mode);
            }
        }
        if out.len() >= DEFAULT_PICKER_ORDER.len() {
            let keep = order[0];
            out.retain(|&m| m != keep);
        }
        out
    }

    pub fn enabled_picker_modes(&self) -> Vec<PanelMode> {
        let order = self.picker_modes();
        let disabled = Self::sanitize_disabled_widgets(&self.disabled_widgets, &order);
        let enabled: Vec<PanelMode> = order
            .iter()
            .copied()
            .filter(|m| !disabled.contains(m))
            .collect();
        if enabled.is_empty() {
            vec![order[0]]
        } else {
            enabled
        }
    }

    pub fn is_widget_enabled(&self, mode: PanelMode) -> bool {
        let order = self.picker_modes();
        let disabled = Self::sanitize_disabled_widgets(&self.disabled_widgets, &order);
        DEFAULT_PICKER_ORDER.contains(&mode) && !disabled.contains(&mode)
    }
}

fn merge_picker_order(saved: &[PanelMode], defaults: &[PanelMode]) -> Vec<PanelMode> {
    let mut order = Vec::with_capacity(defaults.len());
    for &mode in saved.iter().chain(defaults) {
        if defaults.contains(&mode) && !order.contains(&mode) {
            order.push(mode);
        }
    }
    order
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            surface_skin: SurfaceSkin::default(),
            widget_order: DEFAULT_WIDGET_ORDER,
            picker_order: None,
            shape: OverlayShape::Notch,
            scale: PanelScale::default(),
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
            lyrics_online_enabled: true,
            auto_hide_fullscreen: true,
            auto_hide_maximized: false,
            fullscreen_style: FullscreenStyle::SmartPeek,
            open_mode: IslandOpenMode::Hover,
            hover_open_delay_ms: DEFAULT_HOVER_OPEN_DELAY_MS,
            auto_check_updates: true,
            last_update_check_sec: 0,
            quiet_focus_mode: false,
            daily_focus_date: String::new(),
            daily_focus_sessions: 0,
            daily_focus_minutes: 0,
            last_seen_changelog_version: String::new(),
            clipboard_enabled: false,
            disabled_widgets: vec![PanelMode::Notes],
        }
    }
}

impl AppConfig {
    /// Resets daily focus progress if `today` (`"YYYY-MM-DD"`) differs from the stored date.
    /// Returns `true` when counters were rolled over.
    pub fn sync_daily_focus_date(&mut self, today: &str) -> bool {
        if !today.is_empty() && self.daily_focus_date != today {
            self.daily_focus_date = today.to_string();
            self.daily_focus_sessions = 0;
            self.daily_focus_minutes = 0;
            return true;
        }
        false
    }

    /// Records a completed focus session for `today` (`"YYYY-MM-DD"`).
    pub fn record_focus_completion(&mut self, today: &str, minutes: u32) {
        self.sync_daily_focus_date(today);
        self.daily_focus_sessions = self.daily_focus_sessions.saturating_add(1);
        self.daily_focus_minutes = self.daily_focus_minutes.saturating_add(minutes);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PomodoroMode {
    #[default]
    Focus,
    Break,
}
pub const FOCUS_PRESETS: [u32; 3] = [25, 50, 90];
pub const BREAK_PRESETS: [u32; 3] = [5, 10, 20];
pub const BREAK_MINUTES: u32 = 5;

/// Paired break duration for a given focus preset.
pub fn paired_break_minutes(focus_minutes: u32) -> u32 {
    match focus_minutes {
        25 => 5,
        50 => 10,
        90 => 20,
        _ => BREAK_MINUTES,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimerState {
    pub mode: PomodoroMode,
    pub sessions_done: u8,
    pub focus_minutes: u32,
    pub break_minutes: u32,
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
            mode: PomodoroMode::Focus,
            sessions_done: 0,
            focus_minutes: 25,
            break_minutes: BREAK_MINUTES,
            configured_sec: 25 * 60,
            remaining_ms: 25 * 60 * 1000,
            running: false,
            finished: false,
            anchor_mono_ms: 0,
        }
    }
}

impl TimerState {
    pub fn select_mode(&mut self, mode: PomodoroMode, now: u64) {
        self.mode = mode;
        self.configured_sec = 60
            * match mode {
                PomodoroMode::Focus => self.focus_minutes,
                PomodoroMode::Break => self.break_minutes,
            };
        self.reset_to_configured(now);
    }
    pub fn start(&mut self, now: u64) {
        if self.mode == PomodoroMode::Focus && self.sessions_done == 4 {
            self.sessions_done = 0;
        }
        self.running = true;
        self.anchor_mono_ms = now;
    }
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

    /// Set the configured duration (5..=1439 minutes) and reset.
    pub fn set_minutes(&mut self, minutes: u32, now_ms: u64) {
        let clamped = minutes.clamp(5, 1439);
        if self.mode == PomodoroMode::Focus {
            self.focus_minutes = clamped;
            self.break_minutes = paired_break_minutes(clamped);
        } else {
            self.break_minutes = clamped;
        }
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
    pub presets_open: bool,
    pub mode_grid_open: bool,
    pub control_center_height_dip: f32,
    pub grid_keyboard_focus: bool,
    pub grid_focus_idx: i32,
    pub media: Option<MediaTrack>,
    pub sessions: Vec<MediaSessionInfo>,
    /// Explicit session choice, independent of the current playback winner.
    pub preferred_session_id: Option<String>,
    pub selected_session_id: Option<String>,
    pub playlist_index: usize,
    pub playlist: Vec<MediaTrack>,
    pub hud: Option<HudState>,
    pub incoming: Option<String>,
    pub caller: Option<String>,
    pub call_source: Option<String>,
    pub pending_level: Option<i32>,
    pub charge_until: Option<u64>,
    pub low_pending: bool,
    pub flash_until: Option<u64>,
    pub pages_until: Option<u64>,
    pub connected: Option<Peripheral>,
    pub device: DeviceStatus,
    pub clock_hour: u8,
    pub clock_minute: u8,
    pub clock_text: String,
    pub today_date: String,
    pub high_contrast: bool,
    pub tray_paused: bool,
    pub fullscreen_suppressed: bool,
    pub maximized_suppressed: bool,
    pub fullscreen_peeked: bool,
    pub session_locked: bool,
    pub screen_off: bool,
    pub system_reduced_motion: bool,
    pub hover_inside: bool,
    pub hovered_zone: crate::core::layout::HitZone,
    pub panel_open: bool,
    pub panel_pinned: bool,
    pub music_volume_open: bool,
    pub lyrics: LyricsState,
    pub active_lyric_idx: i32,
    pub timer: TimerState,
    pub stopwatch: StopwatchState,
    pub time_subtab_stopwatch: bool,
    pub today_tab: super::today::TodayTab,
    pub today_composer: super::today::TodayComposer,
    pub agenda: Vec<super::today::Occurrence>,
    pub agenda_scroll: usize,
    pub agenda_now: i64,
    pub calendar_syncing: bool,
    pub calendar_status: Option<bool>,
    pub calendar_synced_at: Option<i64>,
    pub tasks: crate::core::tasks::TaskListState,
    pub notes: crate::core::notes::NotesState,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            grid_modes: AppConfig::default().enabled_picker_modes(),
            config: AppConfig::default(),
            visual_state: VisualState::Idle,
            active_tab: PanelTab::Music,
            active_mode: PanelMode::Music,
            presets_open: false,
            mode_grid_open: false,
            control_center_height_dip: super::layout::CONTROL_CENTER_HEIGHT_DIP,
            grid_keyboard_focus: false,
            grid_focus_idx: 0,
            media: None,
            sessions: Vec::new(),
            preferred_session_id: None,
            selected_session_id: None,
            playlist_index: 0,
            playlist: simulated_playlist(),
            hud: None,
            incoming: None,
            caller: None,
            call_source: None,
            pending_level: None,
            charge_until: None,
            low_pending: false,
            flash_until: None,
            pages_until: None,
            connected: None,
            device: DeviceStatus::default(),
            clock_hour: 9,
            clock_minute: 41,
            clock_text: "09:41".into(),
            today_date: String::new(),
            high_contrast: false,
            tray_paused: false,
            fullscreen_suppressed: false,
            maximized_suppressed: false,
            fullscreen_peeked: false,
            session_locked: false,
            screen_off: false,
            system_reduced_motion: false,
            hover_inside: false,
            hovered_zone: crate::core::layout::HitZone::Outside,
            panel_open: false,
            panel_pinned: false,
            music_volume_open: false,
            lyrics: LyricsState::default(),
            active_lyric_idx: -1,
            timer: TimerState::default(),
            stopwatch: StopwatchState::default(),
            time_subtab_stopwatch: false,
            today_tab: Default::default(),
            today_composer: Default::default(),
            agenda: Vec::new(),
            agenda_scroll: 0,
            agenda_now: 0,
            calendar_syncing: false,
            calendar_status: None,
            calendar_synced_at: None,
            tasks: crate::core::tasks::TaskListState::default(),
            notes: Default::default(),
        }
    }
}

impl AppState {
    pub fn agenda_max_scroll(&self) -> usize {
        self.agenda
            .len()
            .saturating_sub(super::layout::AGENDA_VISIBLE_ROWS)
    }

    pub fn visible_agenda(&self) -> &[super::today::Occurrence] {
        let start = self.agenda_scroll.min(self.agenda_max_scroll());
        &self.agenda[start
            ..self
                .agenda
                .len()
                .min(start + super::layout::AGENDA_VISIBLE_ROWS)]
    }

    pub fn notes_visible(&self) -> bool {
        self.visual_state == VisualState::Expanded
            && self.active_tab == PanelTab::Notes
            && !self.mode_grid_open
    }

    pub fn effective_reduced_motion(&self) -> bool {
        self.config.reduced_motion || self.system_reduced_motion
    }

    /// True when at least two controllable media sessions exist.
    pub fn has_multi_sessions(&self) -> bool {
        count_controllable_sessions(&self.sessions) > 1
    }

    /// Width-expanding lyrics layout condition used by the app controller.
    pub fn has_synced_lyrics(&self) -> bool {
        matches!(
            self.lyrics.status,
            LyricsStatus::Synced | LyricsStatus::Simulated
        ) && !self.lyrics.lines.is_empty()
    }
    pub fn lyrics_panel_open(&self) -> bool {
        self.visual_state == VisualState::Expanded
            && self.active_mode == PanelMode::Music
            && self.config.lyrics_enabled
            && self.media.is_some()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AppEvent {
    SetSurfaceSkin(SurfaceSkin),
    SetWidgetOrder([PanelTab; 3]),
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
    SetAutoHideFullscreen(bool),
    SetAutoHideMaximized(bool),
    SetFullscreenStyle(FullscreenStyle),
    SetOpenMode(IslandOpenMode),
    SetHoverOpenDelayMs(u32),
    ToggleFullscreenPeek,
    FullscreenChanged(bool),
    MaximizedChanged(bool),
    SessionLockChanged(bool),
    ScreenOffChanged(bool),
    ClockUpdated {
        hour: u8,
        minute: u8,
        text: String,
    },
    DateUpdated(String),
    SetQuietFocusMode(bool),
    PointerHoverChanged(bool),
    PointerZoneChanged(crate::core::layout::HitZone),
    CompactClicked,
    SummonFromKeyboard,
    EscapePressed,
    ClickedOutside,
    MoveWidget(usize, usize),
    MoveWidgetOrder(usize, usize),
    SetWidgetEnabled(PanelMode, bool),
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
    SetAutoCheckUpdates(bool),
    RecordUpdateCheck(u64),
    MarkChangelogSeen(String),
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
    CapsLock(bool),
    DeviceAction(DeviceAction),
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
    SelectPomodoroMode(PomodoroMode),
    PomodoroDismiss,
    PomodoroContinue,
    IncomingCall(String),
    ResolveCall(bool),
    EndCall,
    PowerSaverConfirmed,
    TogglePresets,
    TimerToggle,
    TimerReset,
    TimerSetMinutes(u32),
    TimerAddMinutes(i32),
    TimerExtendMinutes(i32),
    StopwatchToggle,
    StopwatchReset,
    TimeSelectStopwatch(bool),
    // Quick Tasks / Mini Checklist
    TaskSave(Option<u64>, String, Option<i64>),
    TaskAdd(String),
    TaskToggle(u64),
    TaskDelete(u64),
    TaskClearCompleted,
    TaskDraftChar(char),
    TaskDraftBackspace,
    TaskDraftSubmit,
    TaskDraftSet(String),
    TaskInputFocus(bool),
    TaskScrollDelta(i32),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum RemoteCmd {
    #[default]
    None,
    PlayPause,
    Prev,
    Next,
    SeekSec(u32),
    ToggleMute,
    SetVolumePct(i32),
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
    pub hover_changed: bool,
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
    pub device_action: Option<DeviceAction>,
    pub remote_cmd: RemoteCmd,
    pub remote_session_id: String,
    /// Set once when the countdown timer transitions to finished.
    pub timer_finished: bool,
    /// Set when persisted task list items changed.
    pub tasks_dirty: bool,
    /// Set when the current surface content requires a repaint.
    pub needs_redraw: bool,
}

/// Device is retained only as a legacy serialized order entry.
pub fn visible_order(order: [PanelTab; 3]) -> [PanelTab; 3] {
    if order.iter().position(|t| *t == PanelTab::Time)
        < order.iter().position(|t| *t == PanelTab::Music)
    {
        WIDGET_ORDERS[2]
    } else {
        DEFAULT_WIDGET_ORDER
    }
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Signal {
    Timer,
    Power,
    Idle,
    Wave,
    Pause,
}
impl Signal {
    pub fn resolve(timer: bool, power: bool, media: bool, playing: bool) -> Self {
        if timer {
            Self::Timer
        } else if power {
            Self::Power
        } else if !media {
            Self::Idle
        } else if playing {
            Self::Wave
        } else {
            Self::Pause
        }
    }
    pub fn lyrics(self, playing: bool) -> bool {
        playing && matches!(self, Self::Wave | Self::Power)
    }
}
impl AppState {
    pub fn inline_volume(&self) -> bool {
        self.music_volume_open
            || (self.active_tab == PanelTab::Music
                && self.media.is_some()
                && !self.mode_grid_open
                && self
                    .hud
                    .as_ref()
                    .is_some_and(|h| matches!(h.kind, HudKind::Volume | HudKind::Mute)))
    }
    pub fn power_visible(&self) -> bool {
        self.config.show_battery
            && self.device.has_battery
            && (self.charge_until.is_some()
                || (!self.device.charging && (0..=15).contains(&self.device.battery_pct)))
    }
    pub fn next_compact_event(&self) -> Option<&super::today::Occurrence> {
        self.agenda
            .iter()
            .filter(|event| event.start - self.agenda_now <= 86400)
            .min_by_key(|event| {
                (
                    !event.can_join(self.agenda_now),
                    event.all_day,
                    event.start,
                    event.end,
                )
            })
    }

    pub fn compact_today(&self) -> Option<super::today::CompactToday> {
        use super::today::CompactToday::*;
        if self.caller.is_some() || self.incoming.is_some() {
            return None;
        }
        let next = self.next_compact_event();
        if self.timer.running {
            return next.map(|_| TimerAgenda);
        }
        if next.is_some_and(|event| event.can_join(self.agenda_now)) {
            return Some(Join);
        }
        let playing = self.media.as_ref().is_some_and(|media| media.playing);
        if next.is_some() {
            return Some(if playing {
                AgendaMusic
            } else if self.power_visible() {
                AgendaBattery
            } else {
                Agenda
            });
        }
        if playing {
            return (self.tasks.remaining_count() > 0).then_some(TasksMusic);
        }
        if self.power_visible() {
            return None;
        }
        if self.tasks.items.iter().any(|task| {
            !task.done
                && task
                    .due
                    .is_some_and(|due| due.saturating_sub(self.agenda_now) <= 86400)
        }) {
            return Some(Due);
        }
        if self.tasks.remaining_count() > 0 {
            Some(Tasks)
        } else if self.tasks.all_done() && self.active_mode == PanelMode::Today {
            Some(Done)
        } else {
            None
        }
    }

    pub fn signal(&self) -> Signal {
        Signal::resolve(
            self.timer.running,
            self.power_visible(),
            self.media.is_some(),
            self.media.as_ref().is_some_and(|m| m.playing),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_widgets_filters_duplicates_unknowns_and_keeps_at_least_one_enabled() {
        let order = DEFAULT_PICKER_ORDER;
        assert_eq!(
            AppConfig::sanitize_disabled_widgets(
                &[
                    PanelMode::Notes,
                    PanelMode::Notes,
                    PanelMode::Device,
                    PanelMode::Today
                ],
                &order
            ),
            vec![PanelMode::Notes, PanelMode::Today]
        );
        let sanitized = AppConfig::sanitize_disabled_widgets(&order, &order);
        assert!(!sanitized.contains(&order[0]));
        assert_eq!(sanitized.len(), order.len() - 1);

        let cfg = AppConfig {
            picker_order: Some(vec![
                PanelMode::Focus,
                PanelMode::Music,
                PanelMode::Today,
                PanelMode::Notes,
            ]),
            disabled_widgets: order.to_vec(),
            ..Default::default()
        };
        assert_eq!(cfg.enabled_picker_modes(), vec![PanelMode::Focus]);
        assert!(cfg.is_widget_enabled(PanelMode::Focus));
        assert!(!cfg.is_widget_enabled(PanelMode::Music));
    }

    #[test]
    fn new_default_widgets_precede_control_center_and_preserve_a_saved_position() {
        use PanelMode::*;
        let future = [Music, Focus, Today, Notes, System, ControlCenter];
        assert_eq!(merge_picker_order(&[], &future), future);
        assert_eq!(
            merge_picker_order(&[Notes, Music, Focus, Today], &future),
            [Notes, Music, Focus, Today, System, ControlCenter]
        );
        assert_eq!(
            merge_picker_order(&[Music, ControlCenter, Focus, Today, Notes], &future),
            [Music, ControlCenter, Focus, Today, Notes, System]
        );
    }
}
