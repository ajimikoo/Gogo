//! DIP layout metrics and hit testing for the overlay.
//!
//! Pure geometry ported from `src/core/layout.cpp` plus the Waktu (Timer /
//! Stopwatch) panel hit targets. All rectangles exposed on `OverlayGeometry`
//! are surface-local DIP coordinates (origin at the top-left of the fixed
//! overlay canvas) so the UI and hit tester can share them directly.

use super::model::{
    count_controllable_sessions, AppState, OverlayShape, PanelScale, PanelTab, VisualState,
};

pub const SCREEN_MARGIN_DIP: f32 = 10.;
pub const CAPSULE_TOP_GAP_DIP: f32 = 12.;

// Five bars at 4.2 DIP pitch, ending with a 2.2 DIP bar.
pub const WAVE_BAR_WIDTH_DIP: f32 = 2.;
pub const WAVE_PITCH_DIP: f32 = 4.;
pub const WAVE_WIDTH_DIP: f32 = 3. * WAVE_PITCH_DIP + WAVE_BAR_WIDTH_DIP;
pub const WAVE_HEIGHT_DIP: f32 = 14.0;
pub const NOTCH_SHOULDER_DIP: f32 = 14.0;
pub const NOTCH_EXPANDED_SHOULDER_DIP: f32 = 14.0;
pub const COMPACT_LYRICS_MIN_WIDTH_DIP: f32 = 174.;
pub const COMPACT_LYRICS_MAX_WIDTH_DIP: f32 = 390.0;
pub const MIN_BUTTON_TARGET_DIP: f32 = 32.0;

pub const SHADOW_PADDING_DIP: f32 = 28.0;
pub const EXPANDED_WIDTH_DIP: f32 = 412.0;
pub const GENERAL_PANEL_HEIGHT_DIP: f32 = 190.0;
pub const MUSIC_PANEL_HEIGHT_DIP: f32 = 208.;
pub const MUSIC_EMPTY_HEIGHT_DIP: f32 = 128.;
pub const MUSIC_LYRICS_HEIGHT_DIP: f32 = 214.;
pub const GRID_PANEL_HEIGHT_DIP: f32 = 154.0;
pub const GRID_SHORT_HEIGHT_DIP: f32 = 154.0;
pub const EXPANDED_RADIUS_DIP: f32 = 28.0;
pub const PAUSED_WIDTH_DIP: f32 = 174.;
pub const TIMER_WIDTH_DIP: f32 = 434.;
pub const TIMER_HEIGHT_DIP: f32 = 190.;
pub const NOTES_WIDTH_DIP: f32 = 412.;
pub const NOTES_HEIGHT_DIP: f32 = 252.;
pub const TASKS_WIDTH_DIP: f32 = 412.0;
pub const TASKS_EMPTY_HEIGHT_DIP: f32 = 184.0;
pub const TASKS_ALL_DONE_HEIGHT_DIP: f32 = 160.0;
pub const TASKS_ROW_HEIGHT_DIP: f32 = 37.0;
pub const TASKS_ACTIVE_HEIGHT_DIP: f32 = 271.0;
pub const TASKS_BASE_HEIGHT_DIP: f32 = 123.0;
pub const AGENDA_VISIBLE_ROWS: usize = 3;
const NOTE_MIN_HEIGHT_DIP: f32 = 194.;
const NOTE_CHROME_HEIGHT_DIP: f32 = 145.;
const NOTE_HORIZONTAL_INSET_DIP: f32 = 36.;
pub const CLIPBOARD_ROW_HEIGHT_DIP: f32 = 42.;
pub const TODAY_TASK_COMPOSER_HEIGHT_DIP: f32 = 242.0;
pub const CONTROL_CENTER_WIDTH_DIP: f32 = 434.;
pub const CONTROL_CENTER_HEIGHT_DIP: f32 = 294.;
pub const CONTROL_CENTER_PASSWORD_HEIGHT_DIP: f32 = 212.;
pub const CONTROL_CENTER_TIMEOUT_HEIGHT_DIP: f32 = 168.;
pub const CONTROL_CENTER_CONNECTING_HEIGHT_DIP: f32 = 126.;
pub const CONTROL_CENTER_CONNECTED_HEIGHT_DIP: f32 = 122.;
pub const TODAY_TASK_PICKER_HEIGHT_DIP: f32 = 432.0;
pub const TODAY_EVENT_COMPOSER_HEIGHT_DIP: f32 = 370.0;
pub const TODAY_EVENT_PICKER_HEIGHT_DIP: f32 = 462.0;
pub const WIDE_LYRICS_WIDTH_DIP: f32 = 624.;
pub const IDLE_WIDTH_DIP: f32 = 116.;
pub const COMPACT_MUSIC_WIDTH_DIP: f32 = 190.;
pub const COMPACT_HEIGHT_DIP: f32 = 36.0;
pub const HUD_WIDTH_DIP: f32 = 246.;
pub const HUD_HEIGHT_DIP: f32 = 38.;
pub const SMART_PEEK_HANDLE_WIDTH_DIP: f32 = 48.0;
pub const SMART_PEEK_HANDLE_HEIGHT_DIP: f32 = 3.5;
pub const SMART_PEEK_HANDLE_TOP_GAP_DIP: f32 = 2.0;
pub const SMART_PEEK_TRIGGER_WIDTH_DIP: f32 = 240.;
pub const SMART_PEEK_TRIGGER_HEIGHT_DIP: f32 = 24.;
pub const COVER_COMPACT_DIP: f32 = 20.0;
pub const COVER_EXPANDED_DIP: f32 = 80.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkAreaDip {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub monitor_x: f32,
    pub monitor_width: f32,
}

impl Default for WorkAreaDip {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1032.0,
            monitor_x: 0.0,
            monitor_width: 1920.0,
        }
    }
}

impl WorkAreaDip {
    /// Horizontal center of the monitor (falls back to the work area when the
    /// monitor bounds were not supplied).
    pub fn center_x(&self) -> f32 {
        if self.monitor_width > 0.0 {
            self.monitor_x + self.monitor_width * 0.5
        } else {
            self.x + self.width * 0.5
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectDip {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl RectDip {
    pub fn right(&self) -> f32 {
        self.x + self.width
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }
    pub fn center_x(&self) -> f32 {
        self.x + self.width * 0.5
    }
    pub fn center_y(&self) -> f32 {
        self.y + self.height * 0.5
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        self.width > 0.0
            && self.height > 0.0
            && px >= self.x
            && px <= self.right()
            && py >= self.y
            && py <= self.bottom()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectPx {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl RectPx {
    pub fn right(&self) -> i32 {
        self.x + self.width
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StateMetricsDip {
    pub width: f32,
    pub height: f32,
    pub corner_radius: f32,
    pub shoulder: f32,
    pub top_gap: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PanelLayoutVariant {
    /// 392 x 132 DIP (Time / Device / no-media panel).
    #[default]
    General,
    /// 392 x 182 DIP (Music).
    Music,
    /// 392 x 244 DIP (Music with vertical flush lyrics).
    MusicWideLyrics,
    /// 392 x 124/204 DIP (mode grid, up to 4 cells).
    Grid,
    /// 392 x 124/204 DIP (mode grid, wide/lyrics layout).
    GridWide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitZone {
    Outside,
    Body,
    HeaderMode,
    HeaderPin,
    HeaderSettings,
    TabMusic,
    TabTime,
    TabDevice,
    SessionPrev,
    SessionNext,
    SessionCycle,
    MusicLyric,
    MusicVolume,
    MusicVolumeTrack,
    Prev,
    PlayPause,
    Next,
    SeekBar,
    DeviceMute,
    DeviceVolumeBar,
    DeviceBrightness,
    Device(super::model::DeviceAction),
    Call(bool),
    Footer(usize),
    LyricLine(i32),
    TimerReset,
    TogglePresets,
    TimerToggle,
    FocusPreset(u8),
    FocusMode,
    BreakMode,
    PomodoroDismiss,
    PomodoroContinue,
    TodayAgenda,
    TodayTasks,
    TodayAdd,
    TodayEmptyAdd,
    TodayRefresh,
    TodayJoin,
    TodayCalendar,
    TodayEdit(u8),
    TodayComposerField(u8),
    TodayComposerSave,
    TodayComposerCancel,
    TodayComposerDelete,
    TodayDueToday,
    TodayDueTomorrow,
    TodayDueClear,
    TodayPickerToggle(u8),
    TodayCalPrevMonth,
    TodayCalNextMonth,
    TodayCalDay(u8),
    TodayTimeStep(i8),
    TodayTimePreset(u8),
    TaskInput,
    TaskSubmit,
    TaskClearDone,
    TaskRow(u8),
    TaskDelete(u8),
    NotesTab,
    ClipboardTab,
    NoteEditor,
    NoteTopAction,
    NoteClear,
    ClipboardEnable,
    ClipboardList,
    ClipboardClear,
    ClipboardDisable,
    ClipboardRow(u8),
    ClipboardDelete(u8),
    GridCell0,
    GridCell1,
    GridCell2,
    GridCell3,
    GridCell4,
    GridCell5,
    GridCell6,
    GridCell7,
}

impl HitZone {
    pub fn is_control(self) -> bool {
        !matches!(
            self,
            HitZone::Outside | HitZone::Body | HitZone::ClipboardList
        )
    }

    pub fn is_grid_cell_zone(self) -> bool {
        matches!(
            self,
            HitZone::GridCell0
                | HitZone::GridCell1
                | HitZone::GridCell2
                | HitZone::GridCell3
                | HitZone::GridCell4
                | HitZone::GridCell5
                | HitZone::GridCell6
                | HitZone::GridCell7
        )
    }

    pub fn grid_cell_index(self) -> i32 {
        match self {
            HitZone::GridCell0 => 0,
            HitZone::GridCell1 => 1,
            HitZone::GridCell2 => 2,
            HitZone::GridCell3 => 3,
            HitZone::GridCell4 => 4,
            HitZone::GridCell5 => 5,
            HitZone::GridCell6 => 6,
            HitZone::GridCell7 => 7,
            _ => -1,
        }
    }
}

pub fn grid_zone_for_index(idx: i32) -> HitZone {
    match idx {
        0 => HitZone::GridCell0,
        1 => HitZone::GridCell1,
        2 => HitZone::GridCell2,
        3 => HitZone::GridCell3,
        4 => HitZone::GridCell4,
        5 => HitZone::GridCell5,
        6 => HitZone::GridCell6,
        7 => HitZone::GridCell7,
        _ => HitZone::Outside,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NotesRects {
    pub tabs: [RectDip; 2],
    pub action: RectDip,
    pub card: RectDip,
    pub text: RectDip,
    pub status: RectDip,
    pub footer: RectDip,
    pub enable: RectDip,
    pub rows: [RectDip; super::notes::VISIBLE_CLIPBOARD_ROWS],
    pub deletes: [RectDip; super::notes::VISIBLE_CLIPBOARD_ROWS],
    pub clipboard: bool,
    pub history_enabled: bool,
    pub has_action: bool,
    pub has_note_text: bool,
}

impl NotesRects {
    fn controls(self) -> impl Iterator<Item = (HitZone, RectDip)> {
        use HitZone::*;

        let tabs = [(NotesTab, self.tabs[0]), (ClipboardTab, self.tabs[1])];
        let (actions, footer) = if !self.clipboard {
            (
                [(NoteTopAction, self.action), (NoteEditor, self.card)],
                (NoteClear, self.footer),
            )
        } else if self.history_enabled {
            (
                [(ClipboardClear, self.action), (Outside, self.card)],
                (ClipboardDisable, self.footer),
            )
        } else {
            (
                [(ClipboardEnable, self.enable), (Outside, self.action)],
                (Outside, self.footer),
            )
        };
        let rows = self
            .rows
            .into_iter()
            .zip(self.deletes)
            .enumerate()
            .flat_map(|(i, (row, delete))| {
                [
                    (ClipboardRow(i as u8), row),
                    (ClipboardDelete(i as u8), delete),
                ]
            });
        tabs.into_iter()
            .chain(actions)
            .chain(rows)
            .chain([footer])
            .filter(move |(z, r)| {
                r.width > 0.
                    && *z != Outside
                    && (self.has_action || !matches!(z, NoteTopAction | ClipboardClear))
                    && (self.has_note_text || *z != NoteClear)
            })
    }

    fn hit_test(self, x: f32, y: f32) -> HitZone {
        use HitZone::*;
        let zone = self
            .controls()
            .filter(|(_, r)| r.contains(x, y))
            .last()
            .map(|(z, _)| z);
        zone.unwrap_or_else(|| {
            if self.clipboard && self.history_enabled && self.card.contains(x, y) {
                ClipboardList
            } else {
                Body
            }
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct OverlayGeometry {
    pub shape: OverlayShape,
    pub state: VisualState,
    pub dpi_scale: f32,
    pub visible: bool,
    pub mode_grid_open: bool,
    pub has_multi_sessions: bool,
    pub has_media: bool,
    pub music_volume_open: bool,
    /// True when the Waktu (Time) panel is showing the Stopwatch subtab.
    pub time_stopwatch_selected: bool,
    pub visible_grid_count: i32,
    pub surface_dip: RectDip,
    pub surface_px: RectPx,
    pub body_dip: RectDip,
    pub body_px: RectPx,
    pub metrics: StateMetricsDip,
    pub local_body: RectDip,
    // Hit rects are filled by compute_geometry.
    pub header_mode_hit: RectDip,
    pub header_eyes_rect: RectDip,
    pub header_clock_rect: RectDip,
    pub header_pin_hit: RectDip,
    pub header_settings_hit: RectDip,
    pub tab_music: RectDip,
    pub tab_time: RectDip,
    pub tab_device: RectDip,
    pub session_prev_hit: RectDip,
    pub session_next_hit: RectDip,
    pub session_hit: RectDip,
    pub lyric_hit: RectDip,
    pub lyric_rect: RectDip,
    pub lyric_divider: RectDip,
    pub music_vol_hit: RectDip,
    pub music_vol_mute_hit: RectDip,
    pub music_vol_track: RectDip,
    pub music_vol_track_hit: RectDip,
    pub prev_hit: RectDip,
    pub play_hit: RectDip,
    pub next_hit: RectDip,
    pub seek_hit: RectDip,
    pub seek_track: RectDip,
    pub incoming_call: bool,
    pub connect: RectDip,
    pub quick: [RectDip; 4],
    pub brightness_track: RectDip,
    pub brightness_hit: RectDip,
    pub device_mute_hit: RectDip,
    pub device_vol_track: RectDip,
    pub device_vol_hit: RectDip,
    pub timer_reset: RectDip,
    pub ui_scale: f32,
    pub timer_toggle: RectDip,
    pub timer_display_rect: RectDip,
    pub pomodoro_modes: [RectDip; 2],
    pub presets: [RectDip; 3],
    pub done_actions: [RectDip; 2],
    pub cover_x: f32,
    pub cover_y: f32,
    pub cover_size: f32,
    pub cover_radius: f32,
    pub badge_rect: RectDip,
    pub title_x: f32,
    pub title_y: f32,
    pub title_w: f32,
    pub title_h: f32,
    pub wave_x: f32,
    pub wave_y: f32,
    pub compact_wave_x: f32,
    pub music_wave_x: f32,
    pub music_wave_y: f32,
    pub music_wave_scale: f32,
    pub time_elapsed_x: f32,
    pub time_duration_x: f32,
    pub time_y: f32,
    pub wide_music_left_col: RectDip,
    pub wide_music_right_col: RectDip,
    pub task_input: RectDip,
    pub task_submit: RectDip,
    pub task_clear_done: RectDip,
    pub task_rows: [RectDip; 4],
    pub task_deletes: [RectDip; 4],
    pub grid_cells: [RectDip; 8],
    pub notes: NotesRects,
    pub today: TodayRects,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TodayRects {
    pub body: RectDip,
    pub tabs: [RectDip; 2],
    pub add: RectDip,
    pub empty_add: RectDip,
    pub refresh: RectDip,
    pub join: RectDip,
    pub calendar: RectDip,
    pub list: RectDip,
    pub status: RectDip,
    pub edit_events: [RectDip; 3],
    pub edit_tasks: [RectDip; 4],
    pub composer_open: bool,
    pub composer_fields: [RectDip; 5],
    pub composer_save: RectDip,
    pub composer_cancel: RectDip,
    pub composer_delete: RectDip,
    pub due_today: RectDip,
    pub due_tomorrow: RectDip,
    pub due_clear: RectDip,
    pub picker_toggles: [RectDip; 6],
    pub cal_prev: RectDip,
    pub cal_next: RectDip,
    pub cal_days: [RectDip; 42],
    pub time_minus: RectDip,
    pub time_plus: RectDip,
    pub time_presets: [RectDip; 4],
}

impl Default for TodayRects {
    fn default() -> Self {
        Self {
            body: RectDip::default(),
            tabs: [RectDip::default(); 2],
            add: RectDip::default(),
            empty_add: RectDip::default(),
            refresh: RectDip::default(),
            join: RectDip::default(),
            calendar: RectDip::default(),
            list: RectDip::default(),
            status: RectDip::default(),
            edit_events: [RectDip::default(); 3],
            edit_tasks: [RectDip::default(); 4],
            composer_open: false,
            composer_fields: [RectDip::default(); 5],
            composer_save: RectDip::default(),
            composer_cancel: RectDip::default(),
            composer_delete: RectDip::default(),
            due_today: RectDip::default(),
            due_tomorrow: RectDip::default(),
            due_clear: RectDip::default(),
            picker_toggles: [RectDip::default(); 6],
            cal_prev: RectDip::default(),
            cal_next: RectDip::default(),
            cal_days: [RectDip::default(); 42],
            time_minus: RectDip::default(),
            time_plus: RectDip::default(),
            time_presets: [RectDip::default(); 4],
        }
    }
}

impl TodayRects {
    fn controls(&self) -> impl Iterator<Item = (HitZone, RectDip)> + '_ {
        [
            (HitZone::TodayAgenda, self.tabs[0]),
            (HitZone::TodayTasks, self.tabs[1]),
            (HitZone::TodayRefresh, self.refresh),
            (HitZone::TodayAdd, self.add),
            (HitZone::TodayCalendar, self.calendar),
            (HitZone::TodayEmptyAdd, self.empty_add),
            (HitZone::TodayJoin, self.join),
            (HitZone::TodayComposerDelete, self.composer_delete),
            (HitZone::TodayComposerCancel, self.composer_cancel),
            (HitZone::TodayComposerSave, self.composer_save),
            (HitZone::TodayDueToday, self.due_today),
            (HitZone::TodayDueTomorrow, self.due_tomorrow),
            (HitZone::TodayDueClear, self.due_clear),
            (HitZone::TodayCalPrevMonth, self.cal_prev),
            (HitZone::TodayCalNextMonth, self.cal_next),
            (HitZone::TodayTimeStep(-1), self.time_minus),
            (HitZone::TodayTimeStep(1), self.time_plus),
        ]
        .into_iter()
        .chain(
            self.picker_toggles
                .iter()
                .copied()
                .enumerate()
                .map(|(i, rect)| (HitZone::TodayPickerToggle(i as u8), rect)),
        )
        .chain(
            self.cal_days
                .iter()
                .copied()
                .enumerate()
                .map(|(i, rect)| (HitZone::TodayCalDay(i as u8), rect)),
        )
        .chain(
            self.time_presets
                .iter()
                .copied()
                .enumerate()
                .map(|(i, rect)| (HitZone::TodayTimePreset(i as u8), rect)),
        )
        .chain(
            self.edit_events
                .iter()
                .chain(&self.edit_tasks)
                .copied()
                .enumerate()
                .map(|(i, rect)| (HitZone::TodayEdit(i as u8), rect)),
        )
        .chain(
            self.composer_fields
                .iter()
                .copied()
                .enumerate()
                .map(|(i, rect)| (HitZone::TodayComposerField(i as u8), rect)),
        )
        .filter(|(_, rect)| rect.width > 0.)
    }
}

pub fn tasks_panel_height_dip(total_count: usize, _all_done: bool) -> f32 {
    if total_count == 0 {
        TASKS_EMPTY_HEIGHT_DIP
    } else {
        let rows = total_count.min(super::tasks::VISIBLE_TASK_ROWS) as f32;
        (TASKS_BASE_HEIGHT_DIP + rows * TASKS_ROW_HEIGHT_DIP).min(TASKS_ACTIVE_HEIGHT_DIP)
    }
}

pub fn today_panel_height_dip(state: &AppState) -> f32 {
    if state.today_composer.is_task() {
        if state.today_composer.is_picker_open() {
            TODAY_TASK_PICKER_HEIGHT_DIP
        } else {
            TODAY_TASK_COMPOSER_HEIGHT_DIP
        }
    } else if state.today_composer.is_event() {
        if state.today_composer.is_picker_open() {
            TODAY_EVENT_PICKER_HEIGHT_DIP
        } else {
            TODAY_EVENT_COMPOSER_HEIGHT_DIP
        }
    } else if state.today_tab == super::today::TodayTab::Tasks {
        tasks_panel_height_dip(state.tasks.total_count(), state.tasks.all_done())
    } else if state.agenda.is_empty() {
        192.
    } else {
        218. + (state.agenda.len().min(AGENDA_VISIBLE_ROWS) - 1) as f32 * TASKS_ROW_HEIGHT_DIP
    }
}

pub fn notes_panel_height_dip(state: &super::notes::NotesState, text_height: f32) -> f32 {
    if state.tab == super::notes::NotesTab::Note {
        (NOTE_CHROME_HEIGHT_DIP + text_height).clamp(NOTE_MIN_HEIGHT_DIP, NOTES_HEIGHT_DIP)
    } else if !state.history.enabled {
        214.
    } else {
        match state.history.visible().count() {
            0 => 156.,
            rows => {
                NOTES_HEIGHT_DIP
                    - (super::notes::VISIBLE_CLIPBOARD_ROWS - rows) as f32
                        * CLIPBOARD_ROW_HEIGHT_DIP
            }
        }
    }
}

pub fn expanded_metrics_dip(
    shape: OverlayShape,
    variant: PanelLayoutVariant,
    scale: PanelScale,
) -> StateMetricsDip {
    let f = scale.factor();
    let (w, h) = match variant {
        PanelLayoutVariant::General => (EXPANDED_WIDTH_DIP, GENERAL_PANEL_HEIGHT_DIP),
        PanelLayoutVariant::Music => (EXPANDED_WIDTH_DIP, MUSIC_PANEL_HEIGHT_DIP),
        PanelLayoutVariant::MusicWideLyrics => (WIDE_LYRICS_WIDTH_DIP, MUSIC_LYRICS_HEIGHT_DIP),
        PanelLayoutVariant::Grid | PanelLayoutVariant::GridWide => (412., GRID_PANEL_HEIGHT_DIP),
    };
    StateMetricsDip {
        width: w * f,
        height: h * f,
        corner_radius: EXPANDED_RADIUS_DIP * f,
        shoulder: if shape == OverlayShape::Notch {
            NOTCH_EXPANDED_SHOULDER_DIP * f
        } else {
            0.0
        },
        top_gap: if shape == OverlayShape::Notch {
            0.0
        } else {
            CAPSULE_TOP_GAP_DIP
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn base_metrics_dip(
    shape: OverlayShape,
    state: VisualState,
    scale: PanelScale,
    lyrics_open: bool,
    active_tab: PanelTab,
    has_media: bool,
    mode_grid_open: bool,
    visible_grid_count: i32,
    compact_width_override_dip: f32,
) -> StateMetricsDip {
    if state == VisualState::Hidden {
        return StateMetricsDip::default();
    }
    let f = scale.factor();
    if state == VisualState::Expanded {
        let is_wide = active_tab == PanelTab::Music && has_media && lyrics_open;
        let variant = if mode_grid_open {
            if is_wide {
                PanelLayoutVariant::GridWide
            } else {
                PanelLayoutVariant::Grid
            }
        } else if active_tab == PanelTab::Music {
            if lyrics_open && has_media {
                PanelLayoutVariant::MusicWideLyrics
            } else {
                PanelLayoutVariant::Music
            }
        } else {
            PanelLayoutVariant::General
        };
        let mut metrics = expanded_metrics_dip(shape, variant, scale);
        if mode_grid_open && visible_grid_count <= 4 {
            metrics.height = GRID_SHORT_HEIGHT_DIP * f;
            metrics.corner_radius = 32. * f;
        }
        if mode_grid_open && visible_grid_count == 3 {
            metrics.width = EXPANDED_WIDTH_DIP * f;
        }
        if !mode_grid_open {
            match active_tab {
                PanelTab::Music if !has_media => metrics.height = MUSIC_EMPTY_HEIGHT_DIP * f,
                PanelTab::Music => {}
                PanelTab::Time => {
                    metrics.width = TIMER_WIDTH_DIP * f;
                    metrics.height = TIMER_HEIGHT_DIP * f;
                    metrics.corner_radius = 30. * f
                }
                PanelTab::Device => {
                    metrics.width = 456. * f;
                    metrics.height = 198. * f
                }
                PanelTab::Notes => {
                    metrics.width = NOTES_WIDTH_DIP * f;
                    metrics.height = NOTES_HEIGHT_DIP * f;
                    metrics.corner_radius = 28. * f;
                }
                PanelTab::ControlCenter => {
                    metrics.width = CONTROL_CENTER_WIDTH_DIP * f;
                    metrics.height = CONTROL_CENTER_HEIGHT_DIP * f;
                    metrics.corner_radius = 30. * f;
                }
                PanelTab::Tasks => {
                    metrics.width = TASKS_WIDTH_DIP * f;
                    metrics.height = TASKS_EMPTY_HEIGHT_DIP * f;
                }
            }
        }
        return metrics;
    }

    let (w, h, r) = match state {
        VisualState::Idle => (IDLE_WIDTH_DIP, COMPACT_HEIGHT_DIP, 18.),
        VisualState::CompactMusic => (COMPACT_MUSIC_WIDTH_DIP, COMPACT_HEIGHT_DIP, 18.),
        VisualState::Hud => (HUD_WIDTH_DIP, HUD_HEIGHT_DIP, 22.),
        VisualState::SmartPeek => {
            return StateMetricsDip {
                width: SMART_PEEK_HANDLE_WIDTH_DIP,
                height: SMART_PEEK_HANDLE_HEIGHT_DIP,
                corner_radius: SMART_PEEK_HANDLE_HEIGHT_DIP * 0.5,
                shoulder: 0.0,
                top_gap: SMART_PEEK_HANDLE_TOP_GAP_DIP,
            };
        }
        VisualState::Expanded | VisualState::Hidden => (0.0, 0.0, 0.0),
    };

    let w_scaled = if state == VisualState::CompactMusic && compact_width_override_dip > 0.0 {
        clamp_f32(
            compact_width_override_dip,
            COMPACT_LYRICS_MIN_WIDTH_DIP * f,
            COMPACT_LYRICS_MAX_WIDTH_DIP * f,
        )
    } else {
        w * f
    };

    if shape == OverlayShape::Notch {
        StateMetricsDip {
            width: w_scaled,
            height: h * f,
            corner_radius: r * f,
            shoulder: NOTCH_SHOULDER_DIP * f,
            top_gap: 0.0,
        }
    } else {
        StateMetricsDip {
            width: w_scaled,
            height: h * f,
            corner_radius: r * f,
            shoulder: 0.0,
            top_gap: CAPSULE_TOP_GAP_DIP,
        }
    }
}

fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if hi < lo {
        lo
    } else {
        v.max(lo).min(hi)
    }
}

/// Compute the fixed maximum canvas bounds for the current scale and work area.
/// The canvas always fits the largest expanded panel (MusicWideLyrics), its Notch
/// shoulders and a 28 DIP shadow pad without being resized per frame.
pub fn max_surface_bounds_dip(
    _shape: OverlayShape,
    scale: PanelScale,
    work_area: WorkAreaDip,
) -> RectDip {
    let wide_notch = expanded_metrics_dip(
        OverlayShape::Notch,
        PanelLayoutVariant::MusicWideLyrics,
        scale,
    );
    let wide_caps = expanded_metrics_dip(
        OverlayShape::Capsule,
        PanelLayoutVariant::MusicWideLyrics,
        scale,
    );
    let pad = SHADOW_PADDING_DIP;
    let max_w = (wide_notch.width + wide_notch.shoulder * 2.).min(700.);
    let max_h = TODAY_EVENT_PICKER_HEIGHT_DIP.max(302.) * scale.factor() + wide_caps.top_gap;
    let total_w = (max_w + pad * 2.0).min(work_area.width.max(160.0));
    let total_h = (max_h + pad).min(work_area.height.max(64.0));
    let max_x = work_area.x + work_area.width - total_w;
    let x = if max_x < work_area.x {
        work_area.x
    } else {
        clamp_f32(work_area.center_x() - total_w * 0.5, work_area.x, max_x)
    };
    RectDip {
        x,
        y: work_area.y,
        width: total_w,
        height: total_h,
    }
}

pub fn dip_to_px_rect(r: RectDip, dpi_scale: f32) -> RectPx {
    let x0 = (r.x * dpi_scale).round() as i32;
    let y0 = (r.y * dpi_scale).round() as i32;
    let x1 = (r.right() * dpi_scale).round() as i32;
    let y1 = (r.bottom() * dpi_scale).round() as i32;
    RectPx {
        x: x0,
        y: y0,
        width: (x1 - x0).max(0),
        height: (y1 - y0).max(0),
    }
}

/// Compute layout geometry for the current logical state.
#[allow(clippy::too_many_arguments)]
pub fn compute_geometry(
    shape: OverlayShape,
    state: VisualState,
    scale: PanelScale,
    work_area: WorkAreaDip,
    dpi_scale: f32,
    lyrics_open: bool,
    active_tab: PanelTab,
    has_media: bool,
) -> OverlayGeometry {
    compute_geometry_ext(
        shape,
        state,
        scale,
        work_area,
        dpi_scale,
        lyrics_open,
        active_tab,
        has_media,
        false,
        false,
        2,
        0.0,
        false,
        false,
    )
}

/// Extended geometry entry point exposing mode-grid and multi-session state.
#[allow(clippy::too_many_arguments)]
pub fn compute_geometry_ext(
    shape: OverlayShape,
    state: VisualState,
    scale: PanelScale,
    work_area: WorkAreaDip,
    dpi_scale: f32,
    lyrics_open: bool,
    active_tab: PanelTab,
    has_media: bool,
    mode_grid_open: bool,
    has_multi_sessions: bool,
    visible_grid_count: i32,
    compact_width_override_dip: f32,
    music_volume_open: bool,
    time_subtab_stopwatch: bool,
) -> OverlayGeometry {
    geometry_with_status(
        shape,
        state,
        scale,
        work_area,
        dpi_scale,
        lyrics_open,
        active_tab,
        has_media,
        mode_grid_open,
        has_multi_sessions,
        visible_grid_count,
        compact_width_override_dip,
        music_volume_open,
        time_subtab_stopwatch,
        false,
        None,
        true,
        |_| None,
    )
}
#[allow(clippy::too_many_arguments)]
fn geometry_with_status(
    shape: OverlayShape,
    state: VisualState,
    scale: PanelScale,
    work_area: WorkAreaDip,
    dpi_scale: f32,
    lyrics_open: bool,
    active_tab: PanelTab,
    has_media: bool,
    mode_grid_open: bool,
    has_multi_sessions: bool,
    visible_grid_count: i32,
    compact_width_override_dip: f32,
    music_volume_open: bool,
    time_subtab_stopwatch: bool,
    missing_lyrics: bool,
    hud: Option<super::model::HudKind>,
    bt_empty: bool,
    expanded_height: impl FnOnce(f32) -> Option<f32>,
) -> OverlayGeometry {
    let mut g = OverlayGeometry {
        shape,
        state,
        dpi_scale,
        mode_grid_open,
        has_multi_sessions,
        has_media,
        music_volume_open,
        time_stopwatch_selected: time_subtab_stopwatch,
        visible_grid_count: visible_grid_count.clamp(0, 8),
        ..Default::default()
    };
    g.ui_scale = scale.factor();
    g.surface_dip = max_surface_bounds_dip(shape, scale, work_area);
    g.surface_px = dip_to_px_rect(g.surface_dip, dpi_scale);

    if state == VisualState::Hidden {
        g.visible = false;
        return g;
    }

    g.visible = true;
    let mut m = base_metrics_dip(
        shape,
        state,
        scale,
        lyrics_open,
        active_tab,
        has_media,
        mode_grid_open,
        visible_grid_count,
        compact_width_override_dip,
    );
    let f = scale.factor();
    let lyrics_open = lyrics_open
        && active_tab == PanelTab::Music
        && has_media
        && !mode_grid_open
        && state == VisualState::Expanded;
    let wide = lyrics_open && work_area.width >= 650.;
    if wide {
        m.corner_radius = 30. * f;
    } else if lyrics_open {
        m.width = 412. * f;
        m.height = if missing_lyrics { 248. } else { 302. } * f;
    }
    use super::model::HudKind::*;
    let done = hud == Some(PomodoroDone);
    if state == VisualState::Hud {
        let (w, h) = match hud {
            Some(PomodoroDone) => (284., 94.),
            Some(IncomingCall) => (280., 66.),
            Some(ConnectedCall) => (188., 46.),
            Some(CallEnded) => (178., 42.),
            Some(PowerSaver | BatteryWarning | LowBattery) => (206., 44.),
            Some(MicMute) => (144., 40.),
            Some(CapsLock) => (144., 38.),
            Some(Charging) => (216., 44.),
            Some(BluetoothConnected) => (216., 54.),
            _ => (HUD_WIDTH_DIP, HUD_HEIGHT_DIP),
        };
        m.width = if compact_width_override_dip > 0. {
            compact_width_override_dip
        } else {
            w * f
        };
        m.height = h * f;
        m.corner_radius = (h / 2.).min(27.) * f;
    }
    let max_body_w =
        ((work_area.width - SCREEN_MARGIN_DIP * 2.0).min(700.) - m.shoulder * 2.0).max(96.0);
    let body_w = m.width.min(max_body_w);
    if state == VisualState::Expanded && !mode_grid_open {
        if let Some(height) = expanded_height(body_w / f) {
            m.height = height * f;
        }
    }
    g.metrics = m;
    let body_h = m
        .height
        .min((work_area.height - SCREEN_MARGIN_DIP - m.top_gap).max(22.0));
    g.metrics.width = body_w;
    g.metrics.height = body_h;
    if body_h < m.height {
        g.metrics.corner_radius = m.corner_radius.min(body_h * 0.5);
    }

    let body_min_x = work_area.x + SCREEN_MARGIN_DIP;
    let body_max_x = work_area.x + work_area.width - SCREEN_MARGIN_DIP - body_w;
    let body_x = if body_max_x < body_min_x {
        body_min_x
    } else {
        clamp_f32(work_area.center_x() - body_w * 0.5, body_min_x, body_max_x)
    };
    let body_y = work_area.y + m.top_gap;

    g.body_dip = RectDip {
        x: body_x,
        y: body_y,
        width: body_w,
        height: body_h,
    };
    g.body_px = dip_to_px_rect(g.body_dip, dpi_scale);

    let lx = body_x - g.surface_dip.x;
    let ly = body_y - g.surface_dip.y;
    g.local_body = RectDip {
        x: lx,
        y: ly,
        width: body_w,
        height: body_h,
    };

    let f = scale.factor();

    if hud == Some(IncomingCall) && state == VisualState::Hud {
        g.incoming_call = true;
        g.done_actions = std::array::from_fn(|i| RectDip {
            x: lx + body_w - (104. - i as f32 * 46.) * f,
            y: ly + 15. * f,
            width: 36. * f,
            height: 36. * f,
        });
    }
    if done && state == VisualState::Hud {
        let pad = 20. * f;
        let gap = 7. * f;
        let btn_h = 28. * f;
        let btn_y = ly + body_h - btn_h - 10. * f;
        let skip_w = 68. * f;
        let primary_w = (body_w - pad * 2. - skip_w - gap).max(96. * f);
        g.done_actions = [
            RectDip {
                x: lx + pad,
                y: btn_y,
                width: skip_w,
                height: btn_h,
            },
            RectDip {
                x: lx + pad + skip_w + gap,
                y: btn_y,
                width: primary_w,
                height: btn_h,
            },
        ];
    }
    if state == VisualState::CompactMusic || state == VisualState::Idle {
        g.cover_size = COVER_COMPACT_DIP * f;
        // 80px cover scaled to 20px (0.25x): 18px radius -> 4.5px.
        g.cover_radius = 4.5 * f;
        g.cover_x = lx + 26. * f - g.cover_size / 2.;
        g.compact_wave_x = lx + body_w - 24. * f - 7. * f;
        g.cover_y = ly + (body_h - g.cover_size) / 2.;
        g.title_x = lx + 44. * f;
        g.title_w = body_w - 88. * f;
        g.title_h = 20. * f;
        g.title_y = ly + (body_h - g.title_h) / 2.;
        g.wave_x = g.compact_wave_x;
        g.wave_y = ly + body_h * 0.5 - 7.0;
    }

    if state == VisualState::Expanded {
        let head_pad = if mode_grid_open { 14. } else { 16. } * f;
        let pad_h = if work_area.width <= 400. { 16. } else { 24. } * f;

        let cx = g.local_body.center_x();

        // Laguna Activity-First header: Pin left, Date·Time center (click opens Picker), Settings right.
        let hdr_cy = ly + 19. * f;
        let hdr_h = 30. * f;
        let hdr_y = hdr_cy - hdr_h * 0.5;
        let hdr_btn_w = 30. * f;
        g.header_pin_hit = RectDip {
            x: lx + head_pad,
            y: hdr_y,
            width: hdr_btn_w,
            height: hdr_h,
        };
        let choose_w = 128. * f;
        g.header_mode_hit = RectDip {
            x: cx - choose_w * 0.5,
            y: hdr_y,
            width: choose_w,
            height: hdr_h,
        };
        g.header_settings_hit = RectDip {
            x: lx + body_w - head_pad - hdr_btn_w,
            y: hdr_y,
            width: hdr_btn_w,
            height: hdr_h,
        };

        let eyes_w = 22.0 * f;
        g.header_eyes_rect = RectDip {
            x: cx - eyes_w * 0.5,
            y: hdr_cy - 9.0 * f,
            width: eyes_w,
            height: 18.0 * f,
        };

        let clk_w = choose_w;
        g.header_clock_rect = RectDip {
            x: cx - clk_w * 0.5,
            y: hdr_cy - 8.5 * f,
            width: clk_w,
            height: 17.0 * f,
        };

        // Keep legacy tab rects non-overlapping in case external callers inspect them
        g.tab_music = g.header_mode_hit;
        g.tab_time = g.header_pin_hit;
        g.tab_device = g.header_settings_hit;

        // Activity picker cards share the same hit and display geometry.
        let count = visible_grid_count.clamp(0, 8);
        let rows = if count > 4 { 2 } else { 1 };
        let gap = if count <= 3 { 10. } else { 8. } * f;
        let cols_first = count.clamp(1, 4);
        let cell_w = (if count <= 3 { 118. } else { 86. } * f)
            .min((body_w - head_pad * 2.0 + gap) / cols_first as f32 - gap);
        let cell_h = (if count <= 3 { 93. } else { 84. } * f)
            .min((body_h - 48.0 * f - gap * (rows - 1) as f32) / rows as f32);
        let grid_y0 = ly + 48. * f;
        for i in 0..count {
            let row = i / 4;
            let columns = (count - row * 4).min(4);
            let offset = ((i % 4) as f32 - (columns - 1) as f32 * 0.5) * (cell_w + gap);
            g.grid_cells[i as usize] = RectDip {
                x: cx + offset - cell_w * 0.5,
                y: grid_y0 + row as f32 * (cell_h + gap),
                width: cell_w,
                height: cell_h,
            };
        }

        // Activity-First scales 80 DIP artwork to 66 DIP below 400 DIP width.
        let narrow = work_area.width <= 400.;
        let music_empty = active_tab == PanelTab::Music && !has_media && !mode_grid_open;
        let music_top = ly
            + if music_empty {
                43.
            } else if narrow {
                54.
            } else {
                47.
            } * f;
        let cover_scale = if narrow { 0.825 } else { 1. };
        g.cover_size = if music_empty {
            60.
        } else {
            COVER_EXPANDED_DIP * cover_scale
        } * f;
        g.cover_radius = 18. * cover_scale * f;
        g.cover_y = music_top;

        let _ = has_multi_sessions;
        g.session_prev_hit = RectDip::default();
        g.session_next_hit = RectDip::default();
        let panel_w = if wide { 344. * f } else { body_w - 2. * pad_h };
        let panel_cx = if wide { cx - 116. * f } else { cx };
        g.cover_x = (panel_cx - panel_w * 0.5).max(lx + head_pad);
        g.badge_rect = RectDip::default();
        let right_edge = (g.cover_x + panel_w).min(lx + body_w - head_pad);
        let music_cx = (g.cover_x + right_edge) * 0.5;

        g.music_wave_scale = 1.0;
        g.music_wave_x = right_edge;
        g.music_wave_y = g.cover_y;
        g.wave_x = g.music_wave_x;
        g.wave_y = g.music_wave_y;
        g.title_x = g.cover_x
            + if music_empty {
                78.
            } else if narrow {
                84.
            } else {
                97.
            } * f;
        g.title_y = music_top + if music_empty { 6. * f } else { 0. };
        g.title_h = if music_empty { 24. } else { 22. } * f;
        g.title_w = (right_edge - g.title_x).max(60. * f);
        if music_empty {
            return g;
        }
        g.wide_music_left_col = RectDip {
            x: g.cover_x,
            y: music_top,
            width: right_edge - g.cover_x,
            height: g.cover_size,
        };
        g.wide_music_right_col = RectDip::default();
        g.lyric_divider = RectDip::default();

        if lyrics_open {
            let x = if wide {
                (cx + 187. * f - 100. * f).max(right_edge + 18. * f)
            } else {
                g.cover_x
            };
            g.lyric_rect = RectDip {
                x,
                y: ly
                    + if wide {
                        44.
                    } else if missing_lyrics {
                        181.
                    } else {
                        197.
                    } * f,
                width: if wide {
                    (200. * f).min((lx + body_w - head_pad - x).max(80. * f))
                } else {
                    right_edge - g.cover_x
                },
                height: if wide {
                    138.
                } else if missing_lyrics {
                    52.
                } else {
                    84.
                } * f,
            };
        } else {
            g.lyric_rect = RectDip::default();
        }

        // Scrubber & inline volume inside #details right below Artist
        let seek_cy = ly + 101. * f;
        let track_w = (right_edge - g.title_x).max(60. * f);
        let time_w = 44. * f;
        g.time_elapsed_x = g.title_x;
        g.time_duration_x = right_edge - time_w;
        g.time_y = ly + 109. * f;

        g.seek_track = RectDip {
            x: g.title_x,
            y: seek_cy - 1.5 * f,
            width: track_w,
            height: 3.0 * f,
        };
        g.seek_hit = RectDip {
            x: g.seek_track.x - 4.0 * f,
            y: seek_cy - 12.0 * f,
            width: track_w + 8.0 * f,
            height: 24.0 * f,
        };

        g.music_vol_mute_hit = RectDip::default();
        g.music_vol_track = g.seek_track;
        g.music_vol_track_hit = g.seek_hit;

        // Controls row (top: 145px, height: 46px -> center 168px): Lyrics left, Prev/Play/Next center, Volume right
        let pp_w = (48.0 * f).max(MIN_BUTTON_TARGET_DIP);
        let pp_h = (46.0 * f).max(MIN_BUTTON_TARGET_DIP);
        let side = (38.0 * f).max(MIN_BUTTON_TARGET_DIP);
        let btn_cy = ly + 168. * f;
        let tr_gap = 12. * f;

        g.lyric_hit = RectDip {
            x: g.cover_x,
            y: btn_cy - side * 0.5,
            width: side,
            height: side,
        };
        g.play_hit = RectDip {
            x: music_cx - pp_w * 0.5,
            y: btn_cy - pp_h * 0.5,
            width: pp_w,
            height: pp_h,
        };
        g.prev_hit = RectDip {
            x: g.play_hit.x - tr_gap - side,
            y: btn_cy - side * 0.5,
            width: side,
            height: side,
        };
        g.next_hit = RectDip {
            x: g.play_hit.right() + tr_gap,
            y: btn_cy - side * 0.5,
            width: side,
            height: side,
        };
        g.music_vol_hit = RectDip {
            x: right_edge - side,
            y: btn_cy - side * 0.5,
            width: side,
            height: side,
        };
        g.session_hit = g.session_next_hit;

        let control = |x: f32, y: f32, w: f32, h: f32| RectDip {
            x: lx + x * f,
            y: ly + y * f,
            width: w * f,
            height: h * f,
        };
        g.device_mute_hit = control(16., 96., 36., 36.);
        g.device_vol_track = control(16., 96., 206., 36.);
        g.device_vol_hit = control(16., 96., 206., 36.);
        g.brightness_track = control(234., 96., 206., 36.);
        g.brightness_hit = control(234., 96., 206., 36.);
        if bt_empty {
            g.connect = control(330., 46., 102., 32.);
        }
        g.quick = std::array::from_fn(|i| control(16. + 108. * i as f32, 144., 100., 32.));

        // Pomodoro right column (centered at B/2 + min(60, B*0.16))
        let width = body_w / f;
        let fx = (width * 0.16).min(60.);
        let mid = width * 0.5 + fx;
        g.timer_display_rect = control(mid - 70., 46., 140., 48.);
        let preset_w = 44.;
        let preset_gap = 5.;
        let preset_pitch = preset_w + preset_gap;
        g.presets = std::array::from_fn(|i| {
            control(
                mid + (i as f32 - 1.5) * preset_pitch + preset_gap * 0.5,
                100.,
                preset_w,
                26.,
            )
        });
        g.timer_toggle = control(mid - 19.5, 133., 39., 39.);
        g.pomodoro_modes = [
            control(mid - 19.5 - 5. - 68., 136.5, 68., 32.),
            control(mid + 19.5 + 5., 136.5, 76., 32.),
        ];
        g.timer_reset = control(mid + 19.5 + 5., 136.5, 36., 32.);
    }
    g
}

/// Build geometry directly from the complete application state. This is the
/// convenience entry point the app controller should prefer because it derives
/// lyrics-open, multi-session, grid, inline volume and time-subtab flags.
pub fn compute_geometry_for_state(
    state: &AppState,
    work_area: WorkAreaDip,
    dpi_scale: f32,
) -> OverlayGeometry {
    compute_geometry_for_state_with_width(state, work_area, dpi_scale, 0.0)
}

/// Variant of `compute_geometry_for_state` that honors a dynamic measured
/// width for compact lyrics or the current notification, excluding shoulders.
pub fn compute_geometry_for_state_with_width(
    state: &AppState,
    work_area: WorkAreaDip,
    dpi_scale: f32,
    compact_width_override_dip: f32,
) -> OverlayGeometry {
    compute_geometry_with_note_measurement(
        state,
        work_area,
        dpi_scale,
        compact_width_override_dip,
        |_| super::notes::note_unwrapped_height(&state.notes.text),
    )
}

pub(crate) fn compute_geometry_with_note_measurement(
    state: &AppState,
    work_area: WorkAreaDip,
    dpi_scale: f32,
    compact_width_override_dip: f32,
    measure_note: impl FnOnce(f32) -> f32,
) -> OverlayGeometry {
    let f = state.config.scale.factor();
    let compact_width_override_dip = match state.visual_state {
        VisualState::CompactMusic if state.compact_today().is_some() => {
            state.compact_today().unwrap().width() * f
        }
        VisualState::CompactMusic => match state.signal() {
            super::model::Signal::Pause => PAUSED_WIDTH_DIP * f,
            super::model::Signal::Timer => COMPACT_MUSIC_WIDTH_DIP * f,
            _ => compact_width_override_dip,
        },
        _ => compact_width_override_dip,
    };
    let lyrics_open = state.lyrics_panel_open();
    let multi = count_controllable_sessions(&state.sessions) > 1;
    let mut g = geometry_with_status(
        state.config.shape,
        state.visual_state,
        state.config.scale,
        work_area,
        dpi_scale,
        lyrics_open,
        state.active_tab,
        state.media.is_some(),
        state.mode_grid_open,
        multi,
        state.grid_modes.len() as i32,
        compact_width_override_dip,
        state.inline_volume(),
        state.time_subtab_stopwatch,
        !state.has_synced_lyrics(),
        state.hud.as_ref().map(|h| h.kind),
        state.device.peripherals.is_empty(),
        |width| match state.active_tab {
            PanelTab::Tasks => Some(today_panel_height_dip(state)),
            PanelTab::ControlCenter => Some(state.control_center_height_dip),
            PanelTab::Notes => {
                let text_height = if state.notes.tab == super::notes::NotesTab::Note {
                    measure_note((width - 2. * NOTE_HORIZONTAL_INSET_DIP).max(1.))
                } else {
                    0.
                };
                Some(notes_panel_height_dip(&state.notes, text_height))
            }
            _ => None,
        },
    );
    let timer_running = state.timer.running;
    let timer_elapsed = state.timer.remaining_ms < state.timer.configured_sec as u64 * 1000;
    if timer_running {
        g.presets = [RectDip::default(); 3];
        g.pomodoro_modes[0] = RectDip::default();
        g.pomodoro_modes[1] = RectDip::default();
    } else if timer_elapsed {
        g.pomodoro_modes[1] = RectDip::default();
    } else {
        g.timer_reset = RectDip::default();
    }
    if state.notes_visible() {
        use super::notes::NotesTab;

        let f = g.ui_scale;
        let body = g.local_body;
        let width = body.width / f;
        let rect = |x, y, w, h| RectDip {
            x: body.x + x * f,
            y: body.y + y * f,
            width: w * f,
            height: h * f,
        };
        let content = (width - 44.).max(1.);
        let action_w = (content * 0.42).min(104.);
        let enable_w = content.min(130.);
        let clipboard = state.notes.tab == NotesTab::Clipboard;
        let history_enabled = state.notes.history.enabled;
        let visible_rows = state.notes.history.visible().count();
        let height = body.height / f;
        let footer_y = height - 39.;
        let mut notes = NotesRects {
            tabs: [rect(20., 40., 68., 32.), rect(88., 40., 84., 32.)],
            action: rect(width - 22. - action_w, 44., action_w, 32.),
            card: rect(
                22.,
                88.,
                content,
                if clipboard {
                    (CLIPBOARD_ROW_HEIGHT_DIP * visible_rows as f32).max(26.)
                } else {
                    (height - 130.).max(1.)
                },
            ),
            text: rect(
                NOTE_HORIZONTAL_INSET_DIP,
                100.,
                (width - 2. * NOTE_HORIZONTAL_INSET_DIP).max(1.),
                (height - NOTE_CHROME_HEIGHT_DIP).max(1.),
            ),
            status: rect(22., footer_y, (content - action_w - 8.).max(1.), 28.),
            footer: rect(width - 22. - action_w, footer_y, action_w, 28.),
            enable: rect(
                (width - enable_w) * 0.5,
                if state.notes.clipboard_error {
                    150.
                } else {
                    161.
                },
                enable_w,
                34.,
            ),
            clipboard,
            history_enabled,
            has_action: if clipboard {
                visible_rows > 0
            } else {
                state.notes.editing || !state.notes.text.is_empty()
            },
            has_note_text: !state.notes.text.is_empty(),
            ..Default::default()
        };
        if clipboard && history_enabled {
            for i in 0..visible_rows {
                let y = 88. + i as f32 * CLIPBOARD_ROW_HEIGHT_DIP;
                notes.rows[i] = rect(22., y, content, 40.);
                notes.deletes[i] = rect(width - 81., y + 4., 28., 32.);
            }
        }
        g.notes = notes;
    }
    if state.visual_state == VisualState::Expanded
        && state.active_tab == PanelTab::Tasks
        && !state.mode_grid_open
    {
        use super::today::TodayTab;
        let f = g.ui_scale;
        let body = g.local_body;
        let fx = if state.today_composer.is_open() {
            f
        } else {
            body.width / TASKS_WIDTH_DIP
        };
        let rect = |x, y, w, h| RectDip {
            x: body.x + x * fx,
            y: body.y + y * f,
            width: w * fx,
            height: h * f,
        };
        g.today.body = body;
        if state.today_composer.is_open() {
            g.today.composer_open = true;
            let picker_open = state.today_composer.is_picker_open();
            let place_picker = |today: &mut TodayRects, cal_y: f32, time_y: f32| {
                today.cal_prev = rect(22. + 10., cal_y + 4., 26., 24.);
                today.cal_next = rect(22. + 332., cal_y + 4., 26., 24.);
                for row in 0..6 {
                    for col in 0..7 {
                        today.cal_days[row * 7 + col] = rect(
                            22. + 16. + col as f32 * 48.,
                            cal_y + 46. + row as f32 * 20.,
                            44.,
                            20.,
                        );
                    }
                }
                today.time_minus = rect(22. + 8., time_y + 7., 24., 24.);
                today.time_plus = rect(22. + 88., time_y + 7., 24., 24.);
                for (i, slot) in today.time_presets.iter_mut().enumerate() {
                    *slot = rect(22. + 148. + i as f32 * 54., time_y + 7., 48., 24.);
                }
            };
            if state.today_composer.is_task() {
                let has_due = !state
                    .today_composer
                    .field(1)
                    .unwrap_or_default()
                    .trim()
                    .is_empty();
                if picker_open {
                    g.today.composer_fields[0] = rect(22., 66., 368., 30.);
                    g.today.picker_toggles[0] = rect(22., 106., 136., 28.);
                    g.today.picker_toggles[1] = rect(164., 106., 68., 28.);
                    g.today.due_clear = rect(310., 106., 80., 28.);
                    place_picker(&mut g.today, 144., 320.);
                    if state.today_composer.is_editing() {
                        g.today.composer_delete = rect(22., 388., 72., 30.);
                    }
                    g.today.composer_cancel = rect(236., 388., 70., 30.);
                    g.today.composer_save = rect(314., 388., 76., 30.);
                } else {
                    g.today.composer_fields[0] = rect(22., 82., 368., 32.);
                    g.today.due_today = rect(22., 138., 58., 30.);
                    g.today.due_tomorrow = rect(86., 138., 76., 30.);
                    g.today.picker_toggles[0] = rect(168., 138., 116., 30.);
                    g.today.picker_toggles[1] = rect(290., 138., 74., 30.);
                    if has_due {
                        g.today.due_clear = rect(366., 138., 26., 30.);
                    }
                    if state.today_composer.is_editing() {
                        g.today.composer_delete = rect(22., 196., 72., 30.);
                    }
                    g.today.composer_cancel = rect(236., 196., 70., 30.);
                    g.today.composer_save = rect(314., 196., 76., 30.);
                }
            } else if picker_open {
                g.today.composer_fields[0] = rect(22., 66., 368., 30.);
                g.today.picker_toggles[2] = rect(168., 104., 130., 28.);
                g.today.picker_toggles[3] = rect(304., 104., 86., 28.);
                g.today.picker_toggles[4] = rect(168., 138., 130., 28.);
                g.today.picker_toggles[5] = rect(304., 138., 86., 28.);
                place_picker(&mut g.today, 174., 350.);
                if state.today_composer.is_editing() {
                    g.today.composer_delete = rect(22., 418., 72., 30.);
                }
                g.today.composer_cancel = rect(236., 418., 70., 30.);
                g.today.composer_save = rect(314., 418., 76., 30.);
            } else {
                g.today.composer_fields[0] = rect(22., 82., 368., 30.);
                g.today.picker_toggles[2] = rect(168., 122., 130., 30.);
                g.today.picker_toggles[3] = rect(304., 122., 86., 30.);
                g.today.picker_toggles[4] = rect(168., 160., 130., 30.);
                g.today.picker_toggles[5] = rect(304., 160., 86., 30.);
                g.today.composer_fields[3] = rect(22., 215., 368., 30.);
                g.today.composer_fields[4] = rect(22., 267., 368., 30.);
                if state.today_composer.is_editing() {
                    g.today.composer_delete = rect(22., 326., 72., 30.);
                }
                g.today.composer_cancel = rect(236., 326., 70., 30.);
                g.today.composer_save = rect(314., 326., 76., 30.);
            }
        } else {
            g.today.tabs = [rect(20., 40., 66., 32.), rect(86., 40., 60., 32.)];
            g.today.add = rect(356., 44., 34., 30.);
            if state.today_tab == TodayTab::Agenda {
                let events = state.visible_agenda();
                if !state.calendar_syncing && !events.is_empty() {
                    g.today.refresh = rect(316., 44., 34., 30.);
                }
                if let Some(event) = events.first() {
                    g.today.list = rect(
                        22.,
                        88.,
                        378.,
                        84. + (events.len() - 1) as f32 * TASKS_ROW_HEIGHT_DIP,
                    );
                    g.today.status = rect(
                        25.,
                        176. + (events.len() - 1) as f32 * TASKS_ROW_HEIGHT_DIP,
                        362.,
                        28.,
                    );
                    if event.can_join(state.agenda_now) {
                        g.today.join = rect(291., 120., 87., 30.);
                    }
                    for (i, event) in events.iter().enumerate() {
                        if event.editable {
                            g.today.edit_events[i] = if i == 0 {
                                rect(
                                    22.,
                                    88.,
                                    if g.today.join.width > 0. { 269. } else { 368. },
                                    84.,
                                )
                            } else {
                                rect(
                                    22.,
                                    172. + (i - 1) as f32 * TASKS_ROW_HEIGHT_DIP,
                                    368.,
                                    TASKS_ROW_HEIGHT_DIP,
                                )
                            };
                        }
                    }
                } else {
                    g.today.calendar = rect(58., 140., 140., 34.);
                    g.today.empty_add = rect(214., 140., 140., 34.);
                }
            } else if state.tasks.items.is_empty() {
                g.today.empty_add = rect(136., 126., 140., 34.);
            } else {
                let rows = state
                    .tasks
                    .total_count()
                    .min(super::tasks::VISIBLE_TASK_ROWS);
                g.today.list = rect(22., 84., 378., rows as f32 * TASKS_ROW_HEIGHT_DIP);
                let footer_y = 84. + rows as f32 * TASKS_ROW_HEIGHT_DIP;
                g.today.status = rect(25., footer_y, 195., 28.);
                for i in 0..rows {
                    let y = 84. + i as f32 * TASKS_ROW_HEIGHT_DIP;
                    g.task_rows[i] = rect(22., y, 32., TASKS_ROW_HEIGHT_DIP);
                    g.today.edit_tasks[i] = rect(54., y, 336., TASKS_ROW_HEIGHT_DIP);
                }
                if state.tasks.completed_count() > 0 {
                    g.task_clear_done = rect(220., footer_y, 170., 28.);
                }
            }
        }
    }
    g
}

pub fn point_in_rounded_rect(px: f32, py: f32, r: RectDip, radius: f32) -> bool {
    if !r.contains(px, py) {
        return false;
    }
    let rad = clamp_f32(radius, 0.0, r.width.min(r.height) * 0.5);
    if rad <= 0.0 {
        return true;
    }
    let ix0 = r.x + rad;
    let ix1 = r.right() - rad;
    let iy0 = r.y + rad;
    let iy1 = r.bottom() - rad;
    if (px >= ix0 && px <= ix1) || (py >= iy0 && py <= iy1) {
        return true;
    }
    let cx = if px < ix0 { ix0 } else { ix1 };
    let cy = if py < iy0 { iy0 } else { iy1 };
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy <= rad * rad
}

/// Surface-local DIP hit zone for Smart Peek at the top-center edge (`240 x 24 DIP`).
pub fn smart_peek_trigger_rect_dip(g: &OverlayGeometry) -> RectDip {
    let w = SMART_PEEK_TRIGGER_WIDTH_DIP.min(g.surface_dip.width.max(1.0));
    let x = clamp_f32(
        g.local_body.center_x() - w * 0.5,
        0.0,
        (g.surface_dip.width - w).max(0.0),
    );
    RectDip {
        x,
        y: 0.0,
        width: w,
        height: SMART_PEEK_TRIGGER_HEIGHT_DIP,
    }
}

/// Contour hit-test that optionally keeps the top-center Smart Peek trigger zone
/// active as a hover bridge while a suppressed window is peeked open. This avoids
/// bounce/flicker during the `48x3.5 -> Idle/Compact` morph, on the outer edges of
/// the `240x24` trigger, and across Capsule's `12 DIP` top gap.
pub fn point_in_surface_contour_with_peek_bridge(
    g: &OverlayGeometry,
    px: f32,
    py: f32,
    peek_bridge: bool,
) -> bool {
    if !g.visible {
        return false;
    }
    if g.state == VisualState::SmartPeek {
        return smart_peek_trigger_rect_dip(g).contains(px, py);
    }
    point_in_surface_contour(g, px, py)
        || (peek_bridge && smart_peek_trigger_rect_dip(g).contains(px, py))
}

pub fn point_in_surface_contour(g: &OverlayGeometry, px: f32, py: f32) -> bool {
    if !g.visible {
        return false;
    }
    if g.state == VisualState::SmartPeek {
        return smart_peek_trigger_rect_dip(g).contains(px, py);
    }
    if g.shape == OverlayShape::Capsule {
        return point_in_rounded_rect(px, py, g.local_body, g.metrics.corner_radius);
    }
    if py < g.local_body.y || py > g.local_body.bottom() {
        return false;
    }
    let b = g.local_body;
    let x = (px - b.center_x()).abs() - b.width / 2.;
    let y = py - b.y;
    let e = g.metrics.shoulder.min(b.height * 0.42);
    if x > 0. {
        return e > 0. && x <= e && y <= e * shoulder_y(1. - x / e);
    }
    let r = (g.metrics.corner_radius * 1.35)
        .min(b.width / 2.)
        .min(b.height - e);
    if r <= 0. {
        return true;
    }
    let y_from_bottom = b.height - y;
    let inset = if y_from_bottom < r {
        r * corner_y(1. - y_from_bottom / r)
    } else {
        0.
    };
    -x >= inset
}

pub const CORNER: [[(f32, f32); 3]; 2] = [
    [(0.29, 0.), (0.54, 0.), (0.77, 0.23)],
    [(1., 0.46), (1., 0.71), (1., 1.)],
];
/// Normalized concave shoulder curve matching Laguna's mockup clipPath:
/// reversed `C a u+a*.45 a*.55 u 0 u`, from `(0,0)` (top-outer) to `(1,1)` (body edge).
/// Its control polygon is symmetric about the anti-diagonal, so `shoulder_y(1 - t)` also
/// gives the wing width fraction at normalized top depth `t`.
pub const SHOULDER_CURVE: [(f32, f32); 3] = [(0.55, 0.0), (1.0, 0.45), (1.0, 1.0)];

pub fn shoulder_y(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    if x <= 0. {
        return 0.;
    }
    if x >= 1. {
        return 1.;
    }
    let [a, b, c] = SHOULDER_CURVE;
    let point = |t: f32| {
        let u = 1. - t;
        let axis = |p: f32, q: f32, r: f32| 3. * u * u * t * p + 3. * u * t * t * q + t * t * t * r;
        (axis(a.0, b.0, c.0), axis(a.1, b.1, c.1))
    };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..16 {
        let m = (lo + hi) / 2.;
        if point(m).0 < x {
            lo = m
        } else {
            hi = m
        }
    }
    point(hi).1
}

pub fn corner_y(x: f32) -> f32 {
    let i = usize::from(x > 0.77);
    let start = if i == 0 { (0., 0.) } else { CORNER[0][2] };
    let [a, b, c] = CORNER[i];
    let point = |t: f32| {
        let u = 1. - t;
        let axis = |v: f32, p: f32, q: f32, r: f32| {
            u * u * u * v + 3. * u * u * t * p + 3. * u * t * t * q + t * t * t * r
        };
        (axis(start.0, a.0, b.0, c.0), axis(start.1, a.1, b.1, c.1))
    };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..16 {
        let m = (lo + hi) / 2.;
        if point(m).0 < x {
            lo = m
        } else {
            hi = m
        }
    }
    point(hi).1
}

/// Simple hit test using geometry-embedded flags (visible contour = target).
pub fn hit_test_local_dip(g: &OverlayGeometry, px: f32, py: f32, active_tab: PanelTab) -> HitZone {
    hit_test_local_dip_with(
        g,
        px,
        py,
        active_tab,
        g.has_multi_sessions,
        g.music_volume_open,
        None,
        true,
        g.mode_grid_open,
        g.visible_grid_count,
        g.has_media,
    )
}

/// Full hit test matching the C++ signature semantics: optionally test against
/// a live animated contour and gate controls while the panel is still morphing.
#[allow(clippy::too_many_arguments)]
pub fn hit_test_local_dip_with(
    g: &OverlayGeometry,
    px: f32,
    py: f32,
    active_tab: PanelTab,
    has_multi_sessions: bool,
    music_volume_open: bool,
    visible_contour: Option<&OverlayGeometry>,
    controls_clickable: bool,
    mode_grid_open: bool,
    visible_grid_count: i32,
    has_media: bool,
) -> HitZone {
    let contour = visible_contour.unwrap_or(g);
    if !point_in_surface_contour(contour, px, py) {
        return HitZone::Outside;
    }
    if g.state == VisualState::Hud
        && (contour.metrics.height - g.metrics.height).abs() < 5.
        && (contour.metrics.width - g.metrics.width).abs() < 5.
    {
        for (zone, r) in done_controls(g) {
            if r.width > 0. && r.contains(px, py) {
                return zone;
            }
        }
    }
    if g.state == VisualState::Expanded && controls_clickable {
        if g.header_mode_hit.contains(px, py) {
            return HitZone::HeaderMode;
        }
        if g.header_pin_hit.contains(px, py) {
            return HitZone::HeaderPin;
        }
        if g.header_settings_hit.contains(px, py) {
            return HitZone::HeaderSettings;
        }

        if mode_grid_open {
            let n = visible_grid_count.clamp(0, 8);
            for i in 0..n {
                if point_in_rounded_rect(px, py, g.grid_cells[i as usize], 18. * g.ui_scale) {
                    return grid_zone_for_index(i);
                }
            }
            return HitZone::Body;
        }

        match active_tab {
            PanelTab::Music if has_media => {
                if g.lyric_rect.height > 0. && g.lyric_rect.contains(px, py) {
                    return HitZone::LyricLine(
                        (((py - g.lyric_rect.y) * 3. / g.lyric_rect.height) as i32).min(2) - 1,
                    );
                }

                if has_multi_sessions {
                    if g.session_prev_hit.contains(px, py) {
                        return HitZone::SessionPrev;
                    }
                    if g.session_next_hit.contains(px, py) {
                        return HitZone::SessionNext;
                    }
                }
                if g.lyric_hit.contains(px, py) {
                    return HitZone::MusicLyric;
                }
                if g.music_vol_hit.contains(px, py) {
                    return HitZone::MusicVolume;
                }
                if g.play_hit.contains(px, py) {
                    return HitZone::PlayPause;
                }
                if g.prev_hit.contains(px, py) {
                    return HitZone::Prev;
                }
                if g.next_hit.contains(px, py) {
                    return HitZone::Next;
                }
                if music_volume_open {
                    if g.music_vol_mute_hit.contains(px, py) {
                        return HitZone::DeviceMute;
                    }
                    if g.music_vol_track_hit.contains(px, py) {
                        return HitZone::MusicVolumeTrack;
                    }
                } else if g.seek_hit.contains(px, py) {
                    return HitZone::SeekBar;
                }
            }
            PanelTab::Device => {
                for (z, r) in device_controls(g) {
                    if r.contains(px, py) {
                        return z;
                    }
                }
            }
            PanelTab::Time => {
                for (zone, r) in pomodoro_controls(g) {
                    if r.contains(px, py) {
                        return zone;
                    }
                }
            }
            PanelTab::Notes => return g.notes.hit_test(px, py),
            PanelTab::Tasks => {
                if let Some((zone, _)) = g.today.controls().find(|(_, rect)| rect.contains(px, py))
                {
                    return zone;
                }
                if g.task_submit.contains(px, py) {
                    return HitZone::TaskSubmit;
                }
                if g.task_input.contains(px, py) {
                    return HitZone::TaskInput;
                }
                if g.task_clear_done.contains(px, py) {
                    return HitZone::TaskClearDone;
                }
                for i in 0..super::tasks::VISIBLE_TASK_ROWS {
                    if g.task_deletes[i].contains(px, py) {
                        return HitZone::TaskDelete(i as u8);
                    }
                    if g.task_rows[i].contains(px, py) {
                        return HitZone::TaskRow(i as u8);
                    }
                }
            }
            _ => {}
        }
        if (py - g.local_body.bottom() + 12. * g.ui_scale).abs() <= 10. * g.ui_scale
            && (px - g.local_body.center_x()).abs() <= 28. * g.ui_scale
        {
            return HitZone::Footer(usize::from(px >= g.local_body.center_x()));
        }
    }
    HitZone::Body
}

/// Single source of truth for ordered interactive / keyboard-focusable controls
/// and their surface-local DIP bounds in the expanded overlay.
pub fn interactive_controls(g: &OverlayGeometry, state: &AppState) -> Vec<(HitZone, RectDip)> {
    let mut out = Vec::new();
    if g.state == VisualState::Hud && g.done_actions[0].width > 0. {
        out.extend(done_controls(g));
    }
    if g.state != VisualState::Expanded {
        return out;
    }

    out.push((HitZone::HeaderMode, g.header_mode_hit));
    out.push((HitZone::HeaderPin, g.header_pin_hit));
    out.push((HitZone::HeaderSettings, g.header_settings_hit));

    if state.mode_grid_open {
        let n = (state.grid_modes.len() as i32).clamp(0, 8);
        for i in 0..n {
            out.push((grid_zone_for_index(i), g.grid_cells[i as usize]));
        }
        return out;
    }

    match state.active_tab {
        PanelTab::Music if state.media.is_some() => {
            if count_controllable_sessions(&state.sessions) > 1 {
                out.push((HitZone::SessionPrev, g.session_prev_hit));
                out.push((HitZone::SessionNext, g.session_next_hit));
            }
            if state.inline_volume() {
                out.push((HitZone::DeviceMute, g.music_vol_mute_hit));
                out.push((HitZone::MusicVolumeTrack, g.music_vol_track_hit));
            } else {
                out.push((HitZone::SeekBar, g.seek_hit));
            }
            out.push((HitZone::MusicVolume, g.music_vol_hit));
            out.push((HitZone::Prev, g.prev_hit));
            out.push((HitZone::PlayPause, g.play_hit));
            out.push((HitZone::Next, g.next_hit));
            out.push((HitZone::MusicLyric, g.lyric_hit));
        }
        PanelTab::Device => {
            out.extend(device_controls(g));
        }
        PanelTab::Time => out.extend(
            pomodoro_controls(g)
                .into_iter()
                .filter(|(_, r)| r.width > 0.),
        ),
        PanelTab::Notes => out.extend(g.notes.controls()),
        PanelTab::Tasks => {
            out.extend(
                g.today
                    .controls()
                    .filter(|(zone, _)| !matches!(zone, HitZone::TodayEdit(3..))),
            );
            if g.task_input.width > 0. {
                out.push((HitZone::TaskInput, g.task_input));
            }
            if !state.tasks.draft.is_empty() && g.task_submit.width > 0. {
                out.push((HitZone::TaskSubmit, g.task_submit));
            }
            for i in 0..super::tasks::VISIBLE_TASK_ROWS {
                if g.task_rows[i].width > 0. {
                    out.push((HitZone::TaskRow(i as u8), g.task_rows[i]));
                }
                if g.today.edit_tasks[i].width > 0. {
                    out.push((HitZone::TodayEdit(i as u8 + 3), g.today.edit_tasks[i]));
                }
                if g.task_deletes[i].width > 0. {
                    out.push((HitZone::TaskDelete(i as u8), g.task_deletes[i]));
                }
            }
            if g.task_clear_done.width > 0. {
                out.push((HitZone::TaskClearDone, g.task_clear_done));
            }
        }
        _ => {}
    }

    out
}

fn pomodoro_controls(g: &OverlayGeometry) -> [(HitZone, RectDip); 8] {
    [
        (HitZone::TimerReset, g.timer_reset),
        (HitZone::TogglePresets, g.timer_display_rect),
        (HitZone::FocusPreset(0), g.presets[0]),
        (HitZone::FocusPreset(1), g.presets[1]),
        (HitZone::FocusPreset(2), g.presets[2]),
        (HitZone::FocusMode, g.pomodoro_modes[0]),
        (HitZone::TimerToggle, g.timer_toggle),
        (HitZone::BreakMode, g.pomodoro_modes[1]),
    ]
}
fn device_controls(g: &OverlayGeometry) -> impl Iterator<Item = (HitZone, RectDip)> {
    use super::model::DeviceAction::*;
    [
        (HitZone::Device(Bluetooth), g.connect),
        (HitZone::Device(Output), g.device_mute_hit),
        (HitZone::DeviceVolumeBar, g.device_vol_hit),
        (HitZone::DeviceBrightness, g.brightness_hit),
    ]
    .into_iter()
    .filter(|(_, r)| r.width > 0.)
    .chain(
        [Wifi, Bluetooth, Dnd, Mic]
            .map(HitZone::Device)
            .into_iter()
            .zip(g.quick),
    )
}
fn done_controls(g: &OverlayGeometry) -> [(HitZone, RectDip); 2] {
    if g.incoming_call {
        return [
            (HitZone::Call(false), g.done_actions[0]),
            (HitZone::Call(true), g.done_actions[1]),
        ];
    }
    [
        (HitZone::PomodoroDismiss, g.done_actions[0]),
        (HitZone::PomodoroContinue, g.done_actions[1]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concentric_cover_radius_and_dynamic_no_media_height() {
        let wa = WorkAreaDip::default();

        let compact = compute_geometry(
            OverlayShape::Notch,
            VisualState::CompactMusic,
            PanelScale::Standard,
            wa,
            1.0,
            false,
            PanelTab::Music,
            true,
        );
        assert!((compact.cover_radius - 4.5).abs() < 1e-3);

        let music = compute_geometry(
            OverlayShape::Notch,
            VisualState::Expanded,
            PanelScale::Standard,
            wa,
            1.0,
            false,
            PanelTab::Music,
            true,
        );
        let pad_h = music.cover_x - music.local_body.x;
        assert!((pad_h - 24.0).abs() < 1e-3);
        assert!((music.cover_radius - 18.0).abs() < 1e-3);
        assert!((music.metrics.height - MUSIC_PANEL_HEIGHT_DIP).abs() < 1e-3);

        let wide = compute_geometry(
            OverlayShape::Notch,
            VisualState::Expanded,
            PanelScale::Standard,
            wa,
            1.0,
            true,
            PanelTab::Music,
            true,
        );
        assert!((wide.cover_radius - 18.0).abs() < 1e-3);

        let no_media = compute_geometry(
            OverlayShape::Notch,
            VisualState::Expanded,
            PanelScale::Standard,
            wa,
            1.0,
            false,
            PanelTab::Music,
            false,
        );
        assert_eq!(no_media.metrics.height, MUSIC_EMPTY_HEIGHT_DIP);
        assert_eq!(no_media.cover_size, 60.);
        assert_eq!(no_media.cover_y - no_media.local_body.y, 43.);
        assert_eq!(no_media.play_hit, RectDip::default());
        assert_eq!(no_media.music_vol_hit, RectDip::default());
        assert_eq!(no_media.lyric_hit, RectDip::default());
        assert_eq!(no_media.seek_hit, RectDip::default());
    }

    #[test]
    fn narrow_music_cover_and_passive_compact_waveform() {
        let wa = WorkAreaDip {
            width: 320.,
            monitor_width: 320.,
            ..WorkAreaDip::default()
        };
        let music = compute_geometry(
            OverlayShape::Notch,
            VisualState::Expanded,
            PanelScale::Standard,
            wa,
            1.0,
            false,
            PanelTab::Music,
            true,
        );
        assert_eq!(music.cover_size, 66.);
        assert!((music.cover_y - 54.).abs() < 1e-3);
        assert!((music.cover_radius - 14.85).abs() < 1e-3);

        let compact = compute_geometry(
            OverlayShape::Notch,
            VisualState::CompactMusic,
            PanelScale::Standard,
            wa,
            1.0,
            false,
            PanelTab::Music,
            true,
        );
        assert_eq!(
            hit_test_local_dip(
                &compact,
                compact.local_body.right() - 26.,
                compact.local_body.center_y(),
                PanelTab::Music
            ),
            HitZone::Body
        );
    }

    #[test]
    fn notch_bottom_corner_contour_includes_bottom_task_checkbox_and_excludes_outer_corner() {
        let mut state = AppState {
            panel_open: true,
            visual_state: VisualState::Expanded,
            active_tab: PanelTab::Tasks,
            active_mode: super::super::model::PanelMode::Today,
            today_tab: super::super::today::TodayTab::Tasks,
            ..Default::default()
        };
        state.config.shape = OverlayShape::Notch;
        state.config.scale = PanelScale::Standard;
        for i in 1..=4 {
            assert!(state.tasks.add_task(&format!("Task {i}")));
        }

        let g = compute_geometry_for_state(&state, WorkAreaDip::default(), 1.0);
        assert!((g.local_body.width - 412.0).abs() < 1e-3);
        assert!((g.local_body.height - TASKS_ACTIVE_HEIGHT_DIP).abs() < 1e-3);

        let bottom_row = g.task_rows[3];
        assert!(point_in_surface_contour(
            &g,
            bottom_row.center_x(),
            bottom_row.center_y()
        ));
        assert!(!point_in_surface_contour(
            &g,
            g.local_body.x + 1.0,
            g.local_body.bottom() - 1.0
        ));
    }

    #[test]
    fn compact_today_widths_are_not_silently_clamped() {
        use super::super::today::CompactToday::*;
        for activity in [
            TimerAgenda,
            Join,
            Agenda,
            AgendaMusic,
            AgendaBattery,
            Due,
            Tasks,
            TasksMusic,
            Done,
        ] {
            let w = activity.width();
            assert!(
                (COMPACT_LYRICS_MIN_WIDTH_DIP..=COMPACT_LYRICS_MAX_WIDTH_DIP).contains(&w),
                "{activity:?} width {w} outside [{COMPACT_LYRICS_MIN_WIDTH_DIP}, {COMPACT_LYRICS_MAX_WIDTH_DIP}]"
            );
        }
    }

    #[test]
    fn today_controls_switch_with_the_selected_segment() {
        use super::super::today::TodayTab;
        let mut state = AppState {
            panel_open: true,
            visual_state: VisualState::Expanded,
            active_tab: PanelTab::Tasks,
            ..Default::default()
        };
        assert!(state.tasks.add_task("Buy milk"));
        let g = compute_geometry_for_state(&state, WorkAreaDip::default(), 1.);
        assert!(g.today.calendar.width > 0.);
        assert_eq!(g.task_rows[0].width, 0.);
        state.today_tab = TodayTab::Tasks;
        let g = compute_geometry_for_state(&state, WorkAreaDip::default(), 1.);
        assert_eq!(g.today.calendar.width, 0.);
        let row = g.task_rows[0];
        assert_eq!(
            hit_test_local_dip(&g, row.center_x(), row.center_y(), PanelTab::Tasks),
            HitZone::TaskRow(0)
        );
        let edit = g.today.edit_tasks[0];
        assert_eq!(
            hit_test_local_dip(&g, edit.center_x(), edit.center_y(), PanelTab::Tasks),
            HitZone::TodayEdit(3)
        );
        assert!(interactive_controls(&g, &state).contains(&(HitZone::TodayTasks, g.today.tabs[1])));
        assert!((g.today.tabs[0].height - 32. * g.ui_scale).abs() < 0.001);
        assert!((g.today.tabs[1].height - 32. * g.ui_scale).abs() < 0.001);
        assert!((g.today.tabs[0].right() - g.today.tabs[1].x).abs() < 0.001);
    }

    #[test]
    fn today_lists_follow_visible_rows_and_keep_the_top_edge_fixed() {
        use super::super::today::{Occurrence, TodayTab};

        for shape in [OverlayShape::Notch, OverlayShape::Capsule] {
            for scale in PanelScale::ALL {
                let mut state = AppState {
                    panel_open: true,
                    visual_state: VisualState::Expanded,
                    active_tab: PanelTab::Tasks,
                    today_tab: TodayTab::Tasks,
                    ..Default::default()
                };
                state.config.shape = shape;
                state.config.scale = scale;
                let area = WorkAreaDip::default();
                let dpi = 1.75;
                let anchor = compute_geometry_for_state(&state, area, dpi).local_body.y;
                let assert_geometry = |state: &AppState, height: f32| {
                    let g = compute_geometry_for_state(state, area, dpi);
                    assert_eq!(g.local_body.y, anchor);
                    assert!((g.local_body.height - height * scale.factor()).abs() < 0.01);
                    for (zone, rect) in interactive_controls(&g, state) {
                        assert!(rect.bottom() <= g.local_body.bottom());
                        assert_eq!(
                            hit_test_local_dip(
                                &g,
                                rect.center_x(),
                                rect.center_y(),
                                PanelTab::Tasks
                            ),
                            zone
                        );
                    }
                    g
                };

                for (count, height) in [184., 160., 197., 234., 271., 271.].into_iter().enumerate()
                {
                    if count > 0 {
                        assert!(state.tasks.add_task(&format!("Task {count}")));
                    }
                    assert_geometry(&state, height);
                }
                assert!(state.tasks.scroll_by(1));
                let mut visible_ids = state
                    .tasks
                    .visible_ordered()
                    .map(|task| task.id)
                    .collect::<Vec<_>>();
                for id in visible_ids.drain(..) {
                    state.tasks.toggle_task(id);
                }
                assert_geometry(&state, 271.);
                state.today_tab = TodayTab::Agenda;
                for (count, height) in [192., 218., 255., 292., 292.].into_iter().enumerate() {
                    if count > 0 {
                        state.agenda.push(Occurrence {
                            uid: count.to_string(),
                            title: format!("Event {count}"),
                            location: String::new(),
                            link: None,
                            start: count as i64 * 3600,
                            end: count as i64 * 3600 + 1800,
                            all_day: false,
                            editable: count % 2 == 0,
                        });
                    }
                    assert_geometry(&state, height);
                }
                state.agenda_scroll = usize::MAX;
                assert_eq!(state.visible_agenda()[0].uid, "2");
                let g = assert_geometry(&state, 292.);
                assert!(g.today.edit_events[0].width > 0.);
                assert_eq!(g.today.edit_events[1].width, 0.);
                assert!(g.today.edit_events[2].width > 0.);
                state.agenda.truncate(1);
                assert_eq!(state.visible_agenda()[0].uid, "1");
                assert_geometry(&state, 218.);
            }
        }
    }

    #[test]
    fn clipboard_geometry_tracks_consent_empty_and_visible_history() {
        use super::super::notes::NotesTab;

        let mut state = AppState {
            panel_open: true,
            visual_state: VisualState::Expanded,
            active_tab: PanelTab::Notes,
            ..Default::default()
        };
        state.config.scale = PanelScale::Standard;
        state.notes.tab = NotesTab::Clipboard;
        let geometry =
            |state: &AppState| compute_geometry_for_state(state, WorkAreaDip::default(), 2.);
        let consent = geometry(&state);
        assert_eq!(consent.local_body.height, 214.);
        assert_eq!(
            consent.notes.hit_test(
                consent.notes.enable.center_x(),
                consent.notes.enable.center_y()
            ),
            HitZone::ClipboardEnable
        );
        state.notes.history.enabled = true;
        for (rows, height) in [156., 168., 210., 252., 252.].into_iter().enumerate() {
            if rows > 0 {
                assert!(state
                    .notes
                    .history
                    .record(format!("Entry {rows}"), rows as u64));
            }
            let g = geometry(&state);
            assert_eq!(g.local_body.y, consent.local_body.y);
            assert_eq!(g.local_body.height, height);
            assert_eq!(
                g.notes.rows.iter().filter(|r| r.height > 0.).count(),
                rows.min(3)
            );
            for (i, row) in g.notes.rows.iter().filter(|r| r.height > 0.).enumerate() {
                assert_eq!(
                    g.notes.hit_test(row.center_x(), row.center_y()),
                    HitZone::ClipboardRow(i as u8)
                );
                let delete = g.notes.deletes[i];
                assert_eq!(
                    g.notes.hit_test(delete.center_x(), delete.center_y()),
                    HitZone::ClipboardDelete(i as u8)
                );
                assert!(row.bottom() <= g.notes.footer.y);
            }
        }
        state.notes.history.scroll_by(1);
        state.notes.history.clear();
        assert_eq!(geometry(&state).local_body.height, 156.);
    }

    #[test]
    fn today_inline_composer_hits_and_bounds_across_scales() {
        use super::super::today::TodayComposer;
        for scale in PanelScale::ALL {
            let f = scale.factor();
            let mut state = AppState {
                panel_open: true,
                visual_state: VisualState::Expanded,
                active_tab: PanelTab::Tasks,
                ..Default::default()
            };
            state.config.scale = scale;

            // New task composer (title field + quick chips + date/time toggles)
            state.today_composer = TodayComposer::open_task(None, String::new(), None);
            let g = compute_geometry_for_state(&state, WorkAreaDip::default(), 1.0);
            assert!((g.local_body.height - TODAY_TASK_COMPOSER_HEIGHT_DIP * f).abs() < 0.01);
            assert!(g.surface_dip.height >= g.local_body.bottom() + SHADOW_PADDING_DIP - 0.01);
            assert_eq!(g.today.composer_delete.width, 0.);
            let r = g.today.composer_fields[0];
            assert_eq!(
                hit_test_local_dip(&g, r.center_x(), r.center_y(), PanelTab::Tasks),
                HitZone::TodayComposerField(0)
            );
            assert_eq!(
                hit_test_local_dip(
                    &g,
                    g.today.due_today.center_x(),
                    g.today.due_today.center_y(),
                    PanelTab::Tasks
                ),
                HitZone::TodayDueToday
            );
            assert_eq!(
                hit_test_local_dip(
                    &g,
                    g.today.picker_toggles[0].center_x(),
                    g.today.picker_toggles[0].center_y(),
                    PanelTab::Tasks
                ),
                HitZone::TodayPickerToggle(0)
            );
            assert_eq!(
                hit_test_local_dip(
                    &g,
                    g.today.composer_cancel.center_x(),
                    g.today.composer_cancel.center_y(),
                    PanelTab::Tasks
                ),
                HitZone::TodayComposerCancel
            );
            assert_eq!(
                hit_test_local_dip(
                    &g,
                    g.today.composer_save.center_x(),
                    g.today.composer_save.center_y(),
                    PanelTab::Tasks
                ),
                HitZone::TodayComposerSave
            );
            assert_eq!(g.today.tabs[0].width, 0.);

            // Task composer with inline calendar & time picker open
            state
                .today_composer
                .toggle_picker(crate::core::today::TodayPickerTarget::TaskDue);
            let g = compute_geometry_for_state(&state, WorkAreaDip::default(), 1.0);
            assert!((g.local_body.height - TODAY_TASK_PICKER_HEIGHT_DIP * f).abs() < 0.01);
            assert!(g.surface_dip.height >= g.local_body.bottom() + SHADOW_PADDING_DIP - 0.01);
            assert_eq!(
                hit_test_local_dip(
                    &g,
                    g.today.cal_days[10].center_x(),
                    g.today.cal_days[10].center_y(),
                    PanelTab::Tasks
                ),
                HitZone::TodayCalDay(10)
            );
            assert_eq!(
                hit_test_local_dip(
                    &g,
                    g.today.time_presets[1].center_x(),
                    g.today.time_presets[1].center_y(),
                    PanelTab::Tasks
                ),
                HitZone::TodayTimePreset(1)
            );

            // Edit event composer (text fields 0, 3, 4 + Start/End chips + Delete)
            state.today_composer = TodayComposer::Event {
                uid: "manual:1".into(),
                editing: true,
                title: "Sync".into(),
                start: "2026-12-21 09:00".into(),
                end: "2026-12-21 09:30".into(),
                location: String::new(),
                link: String::new(),
                active_field: 0,
                caret: 4,
                all_selected: false,
                error: None,
                picker: None,
            };
            let g = compute_geometry_for_state(&state, WorkAreaDip::default(), 1.0);
            assert!((g.local_body.height - TODAY_EVENT_COMPOSER_HEIGHT_DIP * f).abs() < 0.01);
            assert!(g.surface_dip.height >= g.local_body.bottom() + SHADOW_PADDING_DIP - 0.01);
            for i in [0usize, 3, 4] {
                let r = g.today.composer_fields[i];
                assert!(r.right() <= g.local_body.right());
                assert_eq!(
                    hit_test_local_dip(&g, r.center_x(), r.center_y(), PanelTab::Tasks),
                    HitZone::TodayComposerField(i as u8)
                );
            }
            for i in 2..=5 {
                let r = g.today.picker_toggles[i];
                assert_eq!(
                    hit_test_local_dip(&g, r.center_x(), r.center_y(), PanelTab::Tasks),
                    HitZone::TodayPickerToggle(i as u8)
                );
            }
            assert_eq!(
                hit_test_local_dip(
                    &g,
                    g.today.composer_delete.center_x(),
                    g.today.composer_delete.center_y(),
                    PanelTab::Tasks
                ),
                HitZone::TodayComposerDelete
            );
            assert!(g.today.composer_save.bottom() <= g.local_body.bottom());
        }
    }

    #[test]
    fn picker_matches_figcraft_geometry_and_hit_targets_at_each_scale() {
        for scale in PanelScale::ALL {
            let mut state = AppState {
                visual_state: VisualState::Expanded,
                mode_grid_open: true,
                ..Default::default()
            };
            state.config.scale = scale;
            let f = scale.factor();
            for dpi in [1., 1.25, 1.75] {
                let g = compute_geometry_for_state(&state, WorkAreaDip::default(), dpi);
                assert!((g.local_body.width - 412. * f).abs() < 0.01);
                assert!((g.local_body.height - 154. * f).abs() < 0.01);
                for (i, cell) in g.grid_cells[..4].iter().enumerate() {
                    assert!((cell.x - g.local_body.x - (22. + 94. * i as f32) * f).abs() < 0.01);
                    assert!((cell.y - g.local_body.y - 48. * f).abs() < 0.01);
                    assert!((cell.width - 86. * f).abs() < 0.01);
                    assert!((cell.height - 84. * f).abs() < 0.01);
                    assert_eq!(
                        hit_test_local_dip(&g, cell.center_x(), cell.center_y(), PanelTab::Music),
                        grid_zone_for_index(i as i32)
                    );
                    assert_eq!(
                        hit_test_local_dip(&g, cell.x + f, cell.y + f, PanelTab::Music),
                        HitZone::Body
                    );
                }
            }
        }
    }
}
