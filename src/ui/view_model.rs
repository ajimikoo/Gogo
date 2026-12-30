//! Flat view model passed from the app controller to the retained compositor UI layer.
//!
//! The UI layer is purely presentational: the controller owns the state machine,
//! spring motion and hit testing, then fills a `UiState` snapshot on every frame
//! that may need a redraw. Nothing in this module touches Win32 directly.

use crate::core::i18n::UiStrings;
use std::sync::Arc;

/// Decoded cover art for the current track (non-premultiplied RGBA8, row-major).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoverImage {
    pub w: u32,
    pub h: u32,
    pub hash: u64,
    pub rgba8: Arc<[u8]>,
}

impl CoverImage {
    pub fn is_valid(&self) -> bool {
        self.w > 0
            && self.h > 0
            && self.rgba8.len()
                == (self.w as usize)
                    .saturating_mul(self.h as usize)
                    .saturating_mul(4)
    }
}

/// HUD overlay descriptor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudView {
    pub kind: crate::core::model::HudKind,
    pub flag: bool,
    pub value_pct: i32,
}

/// Layout rectangle relative to the island body (`(x, y)` in body-local DIPs at target scale).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub fn from_body_rel(
        rect: crate::core::layout::RectDip,
        body: crate::core::layout::RectDip,
    ) -> Self {
        Self {
            x: rect.x - body.x,
            y: rect.y - body.y,
            w: rect.width,
            h: rect.height,
        }
    }
}

/// Complete Single-Source-of-Truth layout snapshot derived from `OverlayGeometry`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiLayout {
    pub target_body_w: f32,
    pub target_body_h: f32,
    pub ui_scale: f32,
    pub header_mode: UiRect,
    pub header_eyes: UiRect,
    pub header_clock: UiRect,
    pub header_pin: UiRect,
    pub header_settings: UiRect,
    pub cover: UiRect,
    pub cover_radius: f32,
    pub badge: UiRect,
    pub session_prev: UiRect,
    pub session_next: UiRect,
    pub title: UiRect,
    pub subtitle_y: f32,
    pub lyric_box: UiRect,
    pub time_elapsed_x: f32,
    pub time_duration_x: f32,
    pub time_w: f32,
    pub time_y: f32,
    pub seek_track: UiRect,
    pub music_vol_mute: UiRect,
    pub music_vol_track: UiRect,
    pub music_vol_close: UiRect,
    pub lyric_btn: UiRect,
    pub prev_btn: UiRect,
    pub play_btn: UiRect,
    pub next_btn: UiRect,
    pub music_vol_btn: UiRect,
    pub footer_switcher: [UiRect; 2],
    pub connect: UiRect,
    pub quick: [UiRect; 4],
    pub brightness: UiRect,
    pub device_mute: UiRect,
    pub device_vol_track: UiRect,
    pub timer_ring: UiRect,
    pub timer_progress_track: UiRect,
    pub timer_reset: UiRect,
    pub timer_plus5: UiRect,
    pub timer_step_minus: UiRect,
    pub timer_step_plus: UiRect,
    pub break_skip: UiRect,
    pub timer_display: UiRect,
    pub timer_toggle: UiRect,
    pub presets: [UiRect; 3],
    pub pomodoro_modes: [UiRect; 2],
    pub done_actions: [UiRect; 2],
    pub task_clear_done: UiRect,
}

impl Default for UiLayout {
    fn default() -> Self {
        let state = crate::core::model::AppState::default();
        let geom = crate::core::layout::compute_geometry_for_state(
            &state,
            crate::core::layout::WorkAreaDip::default(),
            1.0,
        );
        Self::from_geometry(&geom, 1.0)
    }
}

impl UiLayout {
    pub fn from_geometry(g: &crate::core::layout::OverlayGeometry, ui_scale: f32) -> Self {
        let b = g.local_body;
        let f = if ui_scale.is_finite() && ui_scale > 0.1 {
            ui_scale
        } else {
            1.0
        };
        let rel = |r| UiRect::from_body_rel(r, b);
        Self {
            target_body_w: b.width.max(1.0),
            target_body_h: b.height.max(1.0),
            ui_scale: f,
            header_mode: rel(g.header_mode_hit),
            header_eyes: rel(g.header_eyes_rect),
            header_clock: rel(g.header_clock_rect),
            header_pin: rel(g.header_pin_hit),
            header_settings: rel(g.header_settings_hit),
            cover: UiRect {
                x: g.cover_x - b.x,
                y: g.cover_y - b.y,
                w: g.cover_size,
                h: g.cover_size,
            },
            cover_radius: g.cover_radius,
            badge: rel(g.badge_rect),
            session_prev: rel(g.session_prev_hit),
            session_next: rel(g.session_next_hit),
            title: UiRect {
                x: g.title_x - b.x,
                y: g.title_y - b.y,
                w: g.title_w,
                h: g.title_h,
            },
            subtitle_y: (g.title_y - b.y) + 24. * f,
            lyric_box: rel(g.lyric_rect),
            time_elapsed_x: g.time_elapsed_x - b.x,
            time_duration_x: g.time_duration_x - b.x,
            time_w: 40.0 * f,
            time_y: g.time_y - b.y,
            seek_track: rel(g.seek_track),
            music_vol_mute: rel(g.music_vol_mute_hit),
            music_vol_track: rel(g.music_vol_track),
            music_vol_close: rel(g.music_vol_close),
            lyric_btn: rel(g.lyric_hit),
            prev_btn: rel(g.prev_hit),
            play_btn: rel(g.play_hit),
            next_btn: rel(g.next_hit),
            music_vol_btn: rel(g.music_vol_hit),
            footer_switcher: g.footer_switcher.map(rel),
            connect: rel(g.connect),
            quick: g.quick.map(rel),
            brightness: rel(g.brightness_track),
            device_mute: rel(g.device_mute_hit),
            device_vol_track: rel(g.device_vol_track),
            timer_ring: rel(g.timer_ring_rect),
            timer_progress_track: rel(g.timer_progress_track),
            timer_reset: rel(g.timer_reset),
            timer_plus5: rel(g.timer_plus5),
            timer_step_minus: rel(g.timer_step_minus),
            timer_step_plus: rel(g.timer_step_plus),
            break_skip: rel(g.break_skip),
            timer_display: rel(g.timer_display_rect),
            timer_toggle: rel(g.timer_toggle),
            presets: g.presets.map(rel),
            pomodoro_modes: g.pomodoro_modes.map(rel),
            done_actions: g.done_actions.map(rel),
            task_clear_done: rel(g.task_clear_done),
        }
    }
}

/// Mode Grid item projected to the compositor scene.
#[derive(Clone, Debug, PartialEq)]
pub struct GridModeView {
    pub kind: i32,
    pub name: String,
    pub accent: (u8, u8, u8),
    pub selected: bool,
    pub focused: bool,
    pub rect: UiRect,
}

/// Localized strings displayed by the overlay.
///
/// The controller normally fills these from [`UiLabels::from_ui_strings`] with the
/// active `core::i18n::UiStrings` table. Defaults are Indonesian.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiLabels {
    pub tab_music: String,
    pub tab_time: String,
    pub tab_device: String,
    pub no_media_prompt: String,
    pub simulated_badge: String,
    pub lyrics_loading: String,
    pub lyrics_not_found: String,
    pub lyrics_unsynced: String,
    pub lyrics_local_only: String,
    pub lyrics_offline: String,
    pub lyrics_disabled: String,
    pub time_subtab_timer: String,
    pub time_subtab_stopwatch: String,
    pub timer_start: String,
    pub timer_pause: String,
    pub timer_reset: String,
    pub timer_finished: String,
    pub timer_again: String,
    pub timer_done: String,
    pub timer_minutes_unit: String,
    pub device_volume: String,
    pub device_muted: String,
    pub device_battery: String,
    pub device_charging: String,
    pub device_brightness: String,
    pub device_unavailable: String,
    pub device_output: String,
    pub hud_volume: String,
    pub hud_muted: String,
    pub hud_brightness: String,
    pub pin: String,
    pub settings: String,
    pub all_modes_title: String,
}

impl UiLabels {
    pub fn indonesian() -> Self {
        Self {
            tab_music: "Musik".into(),
            tab_time: "Waktu".into(),
            tab_device: "Perangkat".into(),
            no_media_prompt: "Tidak Ada Media".into(),
            simulated_badge: "Simulasi lokal".into(),
            lyrics_loading: "Mencari lirik sinkron...".into(),
            lyrics_not_found: "Lirik tidak tersedia untuk lagu ini".into(),
            lyrics_unsynced: "Lirik tanpa stempel waktu".into(),
            lyrics_local_only: "Tidak ada .lrc lokal \u{2014} Daring mati".into(),
            lyrics_offline: "Offline \u{2014} Lirik tidak tersedia".into(),
            lyrics_disabled: "Lirik dimatikan".into(),
            time_subtab_timer: "Timer".into(),
            time_subtab_stopwatch: "Stopwatch".into(),
            timer_start: "Mulai".into(),
            timer_pause: "Jeda".into(),
            timer_reset: "Reset".into(),
            timer_finished: "Waktu habis".into(),
            timer_again: "Ulangi".into(),
            timer_done: "Selesai".into(),
            timer_minutes_unit: "mnt".into(),
            device_volume: "Volume".into(),
            device_muted: "Dibisukan".into(),
            device_battery: "Baterai".into(),
            device_charging: "Mengisi".into(),
            device_brightness: "Kecerahan".into(),
            device_unavailable: "Tidak tersedia".into(),
            device_output: "Output".into(),
            hud_volume: "Volume".into(),
            hud_muted: "Bisu".into(),
            hud_brightness: "Kecerahan".into(),
            pin: "Sematkan".into(),
            settings: "Pengaturan".into(),
            all_modes_title: "Semua mode".into(),
        }
    }

    pub fn english() -> Self {
        Self {
            tab_music: "Music".into(),
            tab_time: "Time".into(),
            tab_device: "Device".into(),
            no_media_prompt: "No Media".into(),
            simulated_badge: "Local simulation".into(),
            lyrics_loading: "Finding synced lyrics...".into(),
            lyrics_not_found: "Lyrics unavailable for this song".into(),
            lyrics_unsynced: "Unsynced lyrics".into(),
            lyrics_local_only: "No local .lrc \u{2014} Online lookup off".into(),
            lyrics_offline: "Offline \u{2014} Lyrics unavailable".into(),
            lyrics_disabled: "Lyrics off".into(),
            time_subtab_timer: "Timer".into(),
            time_subtab_stopwatch: "Stopwatch".into(),
            timer_start: "Start".into(),
            timer_pause: "Pause".into(),
            timer_reset: "Reset".into(),
            timer_finished: "Time's up".into(),
            timer_again: "Again".into(),
            timer_done: "Done".into(),
            timer_minutes_unit: "min".into(),
            device_volume: "Volume".into(),
            device_muted: "Muted".into(),
            device_battery: "Battery".into(),
            device_charging: "Charging".into(),
            device_brightness: "Brightness".into(),
            device_unavailable: "Unavailable".into(),
            device_output: "Output".into(),
            hud_volume: "Volume".into(),
            hud_muted: "Muted".into(),
            hud_brightness: "Brightness".into(),
            pin: "Pin".into(),
            settings: "Settings".into(),
            all_modes_title: "All modes".into(),
        }
    }

    /// Build labels from the `core::i18n` table used by the rest of the app.
    pub fn from_ui_strings(s: &UiStrings) -> Self {
        Self {
            tab_music: s.tab_music.into(),
            tab_time: s.tab_time.into(),
            tab_device: s.tab_device.into(),
            no_media_prompt: s.no_media_prompt.into(),
            simulated_badge: s.simulated_badge.into(),
            lyrics_loading: s.lyrics_loading.into(),
            lyrics_not_found: s.lyrics_not_found.into(),
            lyrics_unsynced: s.lyrics_unsynced.into(),
            lyrics_local_only: s.lyrics_local_only.into(),
            lyrics_offline: s.lyrics_offline.into(),
            lyrics_disabled: s.lyrics.to_string(),
            time_subtab_timer: s.time_subtab_timer.into(),
            time_subtab_stopwatch: s.time_subtab_stopwatch.into(),
            timer_start: s.timer_start.into(),
            timer_pause: s.timer_pause.into(),
            timer_reset: s.timer_reset.into(),
            timer_finished: s.timer_finished.into(),
            timer_again: s.timer_again.into(),
            timer_done: s.timer_done.into(),
            timer_minutes_unit: if s.tab_music == "Musik" {
                "mnt".into()
            } else {
                "min".into()
            },
            device_volume: s.device_volume.into(),
            device_muted: s.device_muted.into(),
            device_battery: s.device_battery.into(),
            device_charging: s.device_charging.into(),
            device_brightness: s.device_brightness.into(),
            device_unavailable: s.device_unavailable.into(),
            device_output: "Output".into(),
            hud_volume: s.hud_volume.into(),
            hud_muted: s.hud_muted.into(),
            hud_brightness: s.hud_brightness.into(),
            pin: s.pin.into(),
            settings: s.settings.into(),
            all_modes_title: s.all_modes_title.into(),
        }
    }
}

impl Default for UiLabels {
    fn default() -> Self {
        Self::indonesian()
    }
}

/// Lyric status values carried by [`UiState::lyrics_status`].
pub mod lyric_status {
    pub const DISABLED: i32 = 0;
    pub const LOADING: i32 = 1;
    pub const SYNCED: i32 = 2;
    pub const UNSYNCED: i32 = 3;
    pub const NOT_FOUND: i32 = 4;
    pub const SIMULATED: i32 = 5;
    pub const LOCAL_ONLY: i32 = 6;
    pub const OFFLINE: i32 = 7;
}

/// Visual state enum values carried by [`UiState::visual_state`].
pub mod visual_state {
    pub const HIDDEN: i32 = 0;
    pub const IDLE: i32 = 1;
    pub const COMPACT_MUSIC: i32 = 2;
    pub const EXPANDED: i32 = 3;
    pub const HUD: i32 = 4;
    pub const SMART_PEEK: i32 = 5;
}

/// One complete frame of presentational state for the overlay.
///
/// All geometry is expressed in logical surface DIPs relative to the fixed overlay
/// canvas (`canvas_w` x `canvas_h`), matching `core::layout::OverlayGeometry`.
#[derive(Clone, PartialEq)]
pub struct NotesView {
    pub(crate) state: crate::core::notes::NotesState,
    pub(crate) rects: crate::core::layout::NotesRects,
    pub(crate) body: crate::core::layout::RectDip,
    pub(crate) now_ms: u64,
    pub(crate) keyboard_focus: crate::core::layout::HitZone,
}

impl std::fmt::Debug for NotesView {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NotesView")
            .field("tab", &self.state.tab)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiState {
    pub(crate) control_center: Option<super::control_center::View>,
    pub motion_state: crate::core::motion::MotionState,
    pub slow_motion: bool,
    pub pressed: crate::core::layout::HitZone,
    pub skin: crate::core::model::SurfaceSkin,
    pub hover: bool,
    pub hovered_zone: crate::core::layout::HitZone,
    pub break_mode: bool,
    pub break_minutes: u32,
    pub sessions_done: u8,
    pub daily_focus_minutes: u32,
    pub daily_focus_sessions: u32,
    pub indonesian: bool,
    pub timer_remaining_ms: u64,
    pub timer_progress: u8,
    pub dragged_widget: Option<(i32, f32)>,
    pub reduced_motion: bool,
    pub layout: UiLayout,
    pub focus: crate::core::layout::RectDip,
    pub high_contrast: bool,
    pub pinned: bool,
    pub multi_session: bool,
    pub mode_grid_open: bool,
    pub pages_visible: bool,
    pub active_mode_name: String,
    pub active_mode_accent: (u8, u8, u8),
    pub grid_items: Vec<GridModeView>,
    pub music_volume_open: bool,
    pub visible: bool,
    /// 0 Hidden, 1 Idle, 2 CompactMusic, 3 Expanded, 4 Hud.
    pub visual_state: i32,
    /// 0 Notch, 1 Capsule.
    pub shape: i32,
    /// 0 Music, 1 Time, 2 Device, 3 Tasks, 4 Notes.
    pub active_tab: i32,
    pub compact_today: Option<crate::core::today::CompactToday>,
    pub today: crate::core::layout::TodayRects,
    pub today_tab: crate::core::today::TodayTab,
    pub today_composer: crate::core::today::TodayComposer,
    pub agenda: Vec<crate::core::today::Occurrence>,
    pub agenda_scroll: usize,
    pub agenda_max_scroll: usize,
    pub agenda_now: i64,
    pub calendar_syncing: bool,
    pub calendar_status: Option<bool>,
    pub calendar_synced_at: Option<i64>,
    pub tasks: crate::core::tasks::TaskListState,
    pub notes: Option<NotesView>,

    pub canvas_w: f32,
    pub canvas_h: f32,
    pub body_x: f32,
    pub body_y: f32,
    pub body_w: f32,
    pub body_h: f32,
    pub corner_radius: f32,
    pub shoulder: f32,
    pub shoulder_height: f32,
    pub top_gap: f32,
    pub accent: (u8, u8, u8),

    // Media / music panel.
    pub has_media: bool,
    pub title: String,
    pub artist: String,
    pub source_app: String,
    pub session_index: usize,
    pub session_count: usize,
    /// 0 = audio note, 1 = Spotify, 2 = video/browser
    pub source_badge_kind: i32,
    pub cover_seed: u32,
    pub cover_accent: (u8, u8, u8),
    pub playing: bool,
    pub position_sec: u32,
    pub position_ms: u64,
    pub position_anchor_us: u64,
    pub is_scrubbing: bool,
    pub duration_sec: u32,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    pub cover: Option<CoverImage>,
    pub lyrics_prev_line: String,
    pub lyrics_line: String,
    pub lyric_index: i32,
    pub lyric_track_key: String,
    pub lyrics_next_line: String,
    pub lyrics_enabled: bool,
    /// One of the values in [`lyric_status`].
    pub lyrics_status: i32,
    /// True when the controller is showing the tall lyrics variant (244 DIP).
    pub lyrics_panel_open: bool,
    pub simulated: bool,

    // Time panel.
    pub time_show_stopwatch: bool,
    pub timer_text: String,
    pub focus_end_time: String,
    pub timer_running: bool,
    pub timer_finished: bool,
    pub timer_minutes: i32,
    pub stopwatch_text: String,
    pub stopwatch_running: bool,

    // Device panel.
    pub audio_available: bool,
    pub volume_pct: i32,
    pub muted: bool,
    pub output_name: String,
    pub has_battery: bool,
    pub battery_pct: i32,
    pub charging: bool,
    pub brightness_supported: bool,
    pub brightness_pct: i32,

    // Idle.
    pub clock_text: String,
    pub caller: Option<String>,
    pub hud_detail: Option<String>,
    pub waiting: usize,
    pub show_mascot: bool,
    pub show_battery: bool,

    pub device: crate::core::model::DeviceStatus,
    pub connected: Option<crate::core::model::Peripheral>,
    pub flash: bool,

    pub hud: Option<HudView>,
    pub labels: UiLabels,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            control_center: None,
            hovered_zone: crate::core::layout::HitZone::Outside,
            reduced_motion: false,
            motion_state: Default::default(),
            slow_motion: false,
            pressed: crate::core::layout::HitZone::Outside,
            layout: UiLayout::default(),
            visible: false,
            focus: Default::default(),
            high_contrast: false,
            pinned: false,
            multi_session: false,
            mode_grid_open: false,
            pages_visible: false,
            active_mode_name: "Musik".into(),
            active_mode_accent: (0xFF, 0x95, 0x85),
            grid_items: Vec::new(),
            music_volume_open: false,
            visual_state: visual_state::HIDDEN,
            shape: 0,
            active_tab: 0,
            compact_today: None,
            today: Default::default(),
            today_tab: Default::default(),
            today_composer: Default::default(),
            agenda: Vec::new(),
            agenda_scroll: 0,
            agenda_max_scroll: 0,
            agenda_now: 0,
            calendar_syncing: false,
            calendar_status: None,
            calendar_synced_at: None,
            tasks: Default::default(),
            notes: None,
            canvas_w: 480.0,
            canvas_h: 272.0,
            body_x: 44.0,
            body_y: 28.0,
            body_w: 392.0,
            body_h: 182.0,
            corner_radius: 24.0,
            shoulder: 16.0,
            shoulder_height: 18.0,
            top_gap: 0.0,
            accent: (0x05, 0xCE, 0xEC),
            has_media: false,
            title: String::new(),
            artist: String::new(),
            source_app: String::new(),
            session_index: 0,
            session_count: 0,
            source_badge_kind: 0,
            cover_seed: 1,
            cover_accent: (0x05, 0xCE, 0xEC),
            playing: false,
            position_sec: 0,
            position_ms: 0,
            position_anchor_us: 0,
            is_scrubbing: false,
            duration_sec: 0,
            can_play_pause: false,
            can_next: false,
            can_prev: false,
            can_seek: false,
            cover: None,
            lyrics_prev_line: String::new(),
            lyrics_line: String::new(),
            lyric_index: -1,
            lyric_track_key: String::new(),
            lyrics_next_line: String::new(),
            lyrics_enabled: false,
            lyrics_status: lyric_status::DISABLED,
            lyrics_panel_open: false,
            simulated: false,
            time_show_stopwatch: false,
            timer_text: "25:00".into(),
            focus_end_time: String::new(),
            timer_running: false,
            timer_finished: false,
            timer_minutes: 25,
            stopwatch_text: "00:00.0".into(),
            stopwatch_running: false,
            audio_available: false,
            volume_pct: 0,
            muted: false,
            output_name: String::new(),
            has_battery: false,
            battery_pct: 0,
            charging: false,
            brightness_supported: false,
            brightness_pct: 0,
            skin: Default::default(),
            hover: false,
            break_mode: false,
            break_minutes: crate::core::model::BREAK_MINUTES,
            sessions_done: 0,
            daily_focus_minutes: 0,
            daily_focus_sessions: 0,
            indonesian: true,
            timer_remaining_ms: 0,
            timer_progress: 0,
            dragged_widget: None,
            clock_text: "00:00".into(),
            caller: None,
            hud_detail: None,
            waiting: 0,
            show_mascot: true,
            show_battery: false,
            device: Default::default(),
            connected: None,
            flash: false,

            hud: None,
            labels: UiLabels::default(),
        }
    }
}

impl UiState {
    /// Returns the lyric status/resolved line to show in the Music panel, or an
    /// empty string when lyrics are off.
    pub fn resolved_lyric_text(&self) -> String {
        if !self.lyrics_enabled {
            return String::new();
        }
        if !self.lyrics_line.trim().is_empty() {
            return self.lyrics_line.clone();
        }
        match self.lyrics_status {
            lyric_status::LOADING => self.labels.lyrics_loading.clone(),
            lyric_status::SYNCED | lyric_status::SIMULATED => String::new(),
            lyric_status::UNSYNCED => self.labels.lyrics_unsynced.clone(),
            lyric_status::NOT_FOUND => self.labels.lyrics_not_found.clone(),
            lyric_status::LOCAL_ONLY => self.labels.lyrics_local_only.clone(),
            lyric_status::OFFLINE => self.labels.lyrics_offline.clone(),
            _ => String::new(),
        }
    }

    /// True when the lyrics variant of the Music panel should be laid out.
    pub fn is_music_lyrics_open(&self) -> bool {
        self.visual_state == visual_state::EXPANDED
            && self.active_tab == 0
            && self.has_media
            && (self.lyrics_panel_open
                || (self.lyrics_enabled && self.body_w > 0.0 && self.body_h / self.body_w > 0.54))
    }
}

/// Format whole seconds as `M:SS` (or `H:MM:SS` for long tracks).
pub fn format_media_time(total_sec: u32) -> String {
    let sec = total_sec % 60;
    let min = (total_sec / 60) % 60;
    let hr = total_sec / 3600;
    if hr > 0 {
        format!("{hr}:{min:02}:{sec:02}")
    } else {
        format!("{min}:{sec:02}")
    }
}

/// Format remaining duration as `−M:SS` using true minus sign `U+2212`.
pub fn format_remaining_time(position_sec: u32, duration_sec: u32) -> String {
    let rem = duration_sec.saturating_sub(position_sec);
    format!("\u{2212}{}", format_media_time(rem))
}

/// Classify source app string into badge glyph kind (`0 = audio`, `1 = Spotify`, `2 = video/browser`).
pub fn classify_source_badge(source_app: &str) -> i32 {
    let lower = source_app.to_ascii_lowercase();
    if lower.contains("spotify") {
        1
    } else if [
        "youtube", "chrome", "edge", "firefox", "brave", "opera", "vlc", "mpv",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        2
    } else {
        0
    }
}

/// Format percent as e.g. `"72%"`.
pub fn format_percent(pct: i32) -> String {
    format!("{}%", pct.clamp(0, 100))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::i18n;

    #[test]
    fn defaults_are_hidden_and_sane() {
        let s = UiState::default();
        assert!(!s.visible);
        assert_eq!(s.visual_state, 0);
        assert_eq!(s.accent, (0x05, 0xCE, 0xEC));
        assert_eq!(s.labels.tab_music, "Musik");
        assert_eq!(s.labels.timer_done, "Selesai");
        assert!(s.hud.is_none());
    }

    #[test]
    fn cover_validation() {
        let c = CoverImage {
            w: 2,
            h: 2,
            hash: 7,
            rgba8: vec![0; 16].into(),
        };
        assert!(c.is_valid());
        let bad = CoverImage {
            w: 2,
            h: 2,
            hash: 7,
            rgba8: vec![0; 15].into(),
        };
        assert!(!bad.is_valid());
        let zero = CoverImage::default();
        assert!(!zero.is_valid());
    }

    #[test]
    fn time_formatting() {
        assert_eq!(format_media_time(0), "0:00");
        assert_eq!(format_media_time(72), "1:12");
        assert_eq!(format_media_time(222), "3:42");
        assert_eq!(format_media_time(3600), "1:00:00");
        assert_eq!(format_media_time(3661), "1:01:01");
        assert_eq!(format_percent(142), "100%");
        assert_eq!(format_percent(-4), "0%");
        assert_eq!(format_percent(70), "70%");
    }

    #[test]
    fn labels_from_ui_strings() {
        let id = UiLabels::from_ui_strings(i18n::ui_strings(crate::core::model::Language::Id));
        assert_eq!(id.tab_time, "Waktu");
        assert_eq!(id.tab_device, "Perangkat");
        assert_eq!(id.hud_muted, "Bisu");
        assert_eq!(id.timer_minutes_unit, "mnt");
        let en = UiLabels::from_ui_strings(i18n::ui_strings(crate::core::model::Language::En));
        assert_eq!(en.tab_time, "Time");
        assert_eq!(en.tab_device, "Device");
        assert_eq!(en.hud_muted, "Muted");
        assert_eq!(en.timer_minutes_unit, "min");
    }

    #[test]
    fn lyric_resolution() {
        let mut s = UiState::default();
        assert_eq!(s.resolved_lyric_text(), "");
        s.lyrics_enabled = true;
        s.lyrics_status = lyric_status::LOADING;
        assert_eq!(s.resolved_lyric_text(), "Mencari lirik sinkron...");
        s.lyrics_status = lyric_status::NOT_FOUND;
        assert_eq!(
            s.resolved_lyric_text(),
            "Lirik tidak tersedia untuk lagu ini"
        );
        s.lyrics_line = "Baris aktif".into();
        assert_eq!(s.resolved_lyric_text(), "Baris aktif");
        s.labels = UiLabels::english();
        s.lyrics_line.clear();
        assert_eq!(s.resolved_lyric_text(), "Lyrics unavailable for this song");
    }

    #[test]
    fn wide_lyrics_inference() {
        let mut s = UiState {
            visual_state: visual_state::EXPANDED,
            has_media: true,
            lyrics_enabled: true,
            body_w: 392.0,
            body_h: 182.0,
            ..Default::default()
        };
        assert!(!s.is_music_lyrics_open());
        s.body_h = 244.0;
        assert!(s.is_music_lyrics_open());
        s.lyrics_enabled = false;
        s.body_h = 182.0;
        s.lyrics_panel_open = true;
        assert!(s.is_music_lyrics_open());
    }
}
