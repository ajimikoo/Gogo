//! DIP layout metrics and hit testing for the overlay.
//!
//! Pure geometry ported from `src/core/layout.cpp` plus the Waktu (Timer /
//! Stopwatch) panel hit targets. All rectangles exposed on `OverlayGeometry`
//! are surface-local DIP coordinates (origin at the top-left of the fixed
//! overlay canvas) so the UI and hit tester can share them directly.

use super::model::{
    count_controllable_sessions, AppState, OverlayShape, PanelScale, PanelTab, VisualState,
};

pub const SCREEN_MARGIN_DIP: f32 = 12.0;
pub const CAPSULE_TOP_GAP_DIP: f32 = 10.0;

// Five bars at 4.2 DIP pitch, ending with a 2.2 DIP bar.
pub const WAVE_BAR_WIDTH_DIP: f32 = 2.2;
pub const WAVE_PITCH_DIP: f32 = 4.2;
pub const WAVE_WIDTH_DIP: f32 = 4.0 * WAVE_PITCH_DIP + WAVE_BAR_WIDTH_DIP;
pub const WAVE_HEIGHT_DIP: f32 = 14.0;
pub const NOTCH_SHOULDER_DIP: f32 = 10.0;
pub const NOTCH_EXPANDED_SHOULDER_DIP: f32 = 16.0;
pub const COMPACT_LYRICS_MIN_WIDTH_DIP: f32 = 156.0;
pub const COMPACT_LYRICS_MAX_WIDTH_DIP: f32 = 392.0;
pub const MIN_BUTTON_TARGET_DIP: f32 = 32.0;

pub const SHADOW_PADDING_DIP: f32 = 28.0;
pub const EXPANDED_WIDTH_DIP: f32 = 392.0;
pub const GENERAL_PANEL_HEIGHT_DIP: f32 = 132.0;
pub const MUSIC_PANEL_HEIGHT_DIP: f32 = 182.0;
pub const MUSIC_LYRICS_HEIGHT_DIP: f32 = 244.0;
pub const GRID_PANEL_HEIGHT_DIP: f32 = 204.0;
pub const GRID_SHORT_HEIGHT_DIP: f32 = 124.0;
pub const EXPANDED_RADIUS_DIP: f32 = 28.0;
pub const IDLE_WIDTH_DIP: f32 = 120.0;
pub const COMPACT_MUSIC_WIDTH_DIP: f32 = 192.0;
pub const COMPACT_HEIGHT_DIP: f32 = 30.0;
pub const HUD_WIDTH_DIP: f32 = 244.0;
pub const HUD_HEIGHT_DIP: f32 = 48.0;
pub const COVER_COMPACT_DIP: f32 = 22.0;
pub const COVER_EXPANDED_DIP: f32 = 54.0;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelLayoutVariant {
    /// 392 x 132 DIP (Time / Device / no-media panel).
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

impl Default for PanelLayoutVariant {
    fn default() -> Self {
        PanelLayoutVariant::General
    }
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
    TimerToggle,
    TimerReset,
    TimerMinus,
    TimerPlus,
    StopwatchToggle,
    StopwatchReset,
    TimeSubtabTimer,
    TimeSubtabStopwatch,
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
        !matches!(self, HitZone::Outside | HitZone::Body)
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
    pub device_mute_hit: RectDip,
    pub device_vol_track: RectDip,
    pub device_vol_hit: RectDip,
    // Waktu (Timer / Stopwatch) controls.
    pub timer_toggle: RectDip,
    pub timer_reset: RectDip,
    pub timer_minus: RectDip,
    pub timer_plus: RectDip,
    pub stopwatch_toggle: RectDip,
    pub stopwatch_reset: RectDip,
    pub time_subtab_timer: RectDip,
    pub time_subtab_stopwatch: RectDip,
    pub timer_display_rect: RectDip,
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
    pub grid_cells: [RectDip; 8],
}

// VisualState is kept non-defaulting in model.rs; layout needs a default for OverlayGeometry.
impl Default for VisualState {
    fn default() -> Self {
        VisualState::Idle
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
        PanelLayoutVariant::MusicWideLyrics => (EXPANDED_WIDTH_DIP, MUSIC_LYRICS_HEIGHT_DIP),
        PanelLayoutVariant::Grid | PanelLayoutVariant::GridWide => {
            (EXPANDED_WIDTH_DIP, GRID_PANEL_HEIGHT_DIP)
        }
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
        } else if active_tab == PanelTab::Music && has_media {
            if lyrics_open {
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
        }
        return metrics;
    }

    let (w, h, r) = match state {
        VisualState::Idle => (
            IDLE_WIDTH_DIP,
            COMPACT_HEIGHT_DIP,
            if shape == OverlayShape::Notch {
                11.0
            } else {
                COMPACT_HEIGHT_DIP * 0.5
            },
        ),
        VisualState::CompactMusic => (
            COMPACT_MUSIC_WIDTH_DIP,
            COMPACT_HEIGHT_DIP,
            if shape == OverlayShape::Notch {
                11.0
            } else {
                COMPACT_HEIGHT_DIP * 0.5
            },
        ),
        VisualState::Hud => (
            HUD_WIDTH_DIP,
            HUD_HEIGHT_DIP,
            if shape == OverlayShape::Notch {
                20.0
            } else {
                24.0
            },
        ),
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
    let max_w = (wide_notch.width + wide_notch.shoulder * 2.0).max(wide_caps.width);
    let max_h = (wide_notch.height + wide_notch.top_gap).max(wide_caps.height + wide_caps.top_gap);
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
    g.surface_dip = max_surface_bounds_dip(shape, scale, work_area);
    g.surface_px = dip_to_px_rect(g.surface_dip, dpi_scale);

    if state == VisualState::Hidden {
        g.visible = false;
        return g;
    }

    g.visible = true;
    let m = base_metrics_dip(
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
    g.metrics = m;

    let max_body_w = (work_area.width - SCREEN_MARGIN_DIP * 2.0 - m.shoulder * 2.0).max(96.0);
    let body_w = m.width.min(max_body_w);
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

    if state == VisualState::CompactMusic || state == VisualState::Idle {
        g.cover_size = COVER_COMPACT_DIP * f;
        let capsule = shape == OverlayShape::Capsule;
        let inset = (if capsule { 10.0 } else { 9.0 }) * f;
        g.cover_radius = (if capsule { 9.0 } else { 6.0 }) * f;
        g.cover_x = lx + inset;
        g.compact_wave_x = lx + body_w - inset - WAVE_WIDTH_DIP;
        g.cover_y = ly + (body_h - g.cover_size) * 0.5;

        g.title_x = g.cover_x + g.cover_size + 8.0 * f;
        g.title_h = 20.0 * f;
        g.title_y = ly + (body_h - g.title_h) * 0.5;
        g.title_w = ((g.compact_wave_x - 8.0 * f) - g.title_x).max(24.0);

        g.wave_x = g.compact_wave_x;
        g.wave_y = ly + body_h * 0.5 - 7.0;
    }

    if state == VisualState::Expanded {
        let pad_h = (16.0 * f).min((body_w * 0.042).max(10.0));
        let pad_top = 4.0 * f;
        let pad_bot = 8.0 * f;
        let cx = g.local_body.center_x();

        // Compact Apple-style header: Left mode opener, Center Laguna eyes, Right clock + Pin + Settings
        let hdr_cy = ly + 20.0 * f;
        let hdr_h = (32.0 * f).max(MIN_BUTTON_TARGET_DIP);
        let hdr_y = (ly + pad_top).max(hdr_cy - hdr_h * 0.5);
        let mode_w = clamp_f32(104.0 * f, 82.0, body_w * 0.34);
        g.header_mode_hit = RectDip {
            x: lx + pad_h - 4.0 * f,
            y: hdr_y,
            width: mode_w,
            height: hdr_h,
        };

        let eyes_w = 22.0 * f;
        g.header_eyes_rect = RectDip {
            x: cx - eyes_w * 0.5,
            y: hdr_cy - 9.0 * f,
            width: eyes_w,
            height: 18.0 * f,
        };

        let hdr_btn_w = (32.0 * f).max(MIN_BUTTON_TARGET_DIP);
        let hdr_gap = 2.0 * f;
        g.header_settings_hit = RectDip {
            x: lx + body_w - pad_h + 6.0 * f - hdr_btn_w,
            y: hdr_y,
            width: hdr_btn_w,
            height: hdr_h,
        };
        g.header_pin_hit = RectDip {
            x: g.header_settings_hit.x - hdr_gap - hdr_btn_w,
            y: hdr_y,
            width: hdr_btn_w,
            height: hdr_h,
        };
        let clk_w = 42.0 * f;
        g.header_clock_rect = RectDip {
            x: g.header_pin_hit.x - 4.0 * f - clk_w,
            y: hdr_cy - 8.5 * f,
            width: clk_w,
            height: 17.0 * f,
        };

        // Keep legacy tab rects non-overlapping in case external callers inspect them
        g.tab_music = g.header_mode_hit;
        g.tab_time = g.header_pin_hit;
        g.tab_device = g.header_settings_hit;

        // Center each populated row independently (compact icon + name tiles without subtitles)
        let count = visible_grid_count.clamp(0, 8);
        let rows = if count > 4 { 2 } else { 1 };
        let gap = 8.0 * f;
        let cols_first = count.min(4).max(1);
        let cell_w = (88.0 * f).min((body_w - pad_h * 2.0 + gap) / cols_first as f32 - gap);
        let cell_h = (72.0 * f).min((body_h - 48.0 * f - gap * (rows - 1) as f32) / rows as f32);
        let grid_y0 = (g.header_mode_hit.bottom() + 4.0 * f).max(ly + 40.0 * f);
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

        // Apple-aligned Music Expanded (392x182) & Vertical Flush Lyrics (392x244)
        let music_top = (g.header_mode_hit.bottom() + 2.0 * f).max(ly + 38.0 * f);
        g.cover_size = COVER_EXPANDED_DIP * f;
        g.cover_radius = 12.0 * f;
        g.cover_y = music_top;

        let sess_w = (32.0 * f).max(MIN_BUTTON_TARGET_DIP);
        let sess_h = (44.0 * f).max(MIN_BUTTON_TARGET_DIP);
        let sess_y = g.cover_y + (g.cover_size - sess_h) * 0.5;
        if has_multi_sessions {
            g.session_prev_hit = RectDip {
                x: lx + 4.0 * f,
                y: sess_y,
                width: sess_w,
                height: sess_h,
            };
            g.session_next_hit = RectDip {
                x: lx + body_w - 4.0 * f - sess_w,
                y: sess_y,
                width: sess_w,
                height: sess_h,
            };
            g.cover_x = g.session_prev_hit.right() + 4.0 * f;
        } else {
            g.session_prev_hit = RectDip::default();
            g.session_next_hit = RectDip::default();
            g.cover_x = lx + pad_h;
        }
        let badge_s = 17.0 * f;
        g.badge_rect = RectDip {
            x: g.cover_x + g.cover_size - badge_s + 3.0 * f,
            y: g.cover_y + g.cover_size - badge_s + 2.0 * f,
            width: badge_s,
            height: badge_s,
        };

        let right_edge = if has_multi_sessions {
            g.session_next_hit.x - 4.0 * f
        } else {
            lx + body_w - pad_h
        };

        g.music_wave_scale = 1.0;
        g.music_wave_x = right_edge;
        g.music_wave_y = g.cover_y;
        g.wave_x = g.music_wave_x;
        g.wave_y = g.music_wave_y;
        g.title_x = g.cover_x + g.cover_size + 12.0 * f;
        g.title_y = g.cover_y + 7.0 * f;
        g.title_h = 21.0 * f;
        g.title_w = (right_edge - g.title_x).max(60.0);
        g.wide_music_left_col = RectDip {
            x: g.cover_x,
            y: music_top,
            width: right_edge - g.cover_x,
            height: g.cover_size,
        };
        g.wide_music_right_col = RectDip::default();
        g.lyric_divider = RectDip::default();

        if lyrics_open {
            let lyr_y = (g.cover_y + g.cover_size).max(g.badge_rect.bottom()) + 6.0 * f;
            g.lyric_rect = RectDip {
                x: lx + pad_h,
                y: lyr_y,
                width: (body_w - pad_h * 2.0).max(80.0),
                height: 58.0 * f,
            };
        } else {
            g.lyric_rect = RectDip::default();
        }

        // Bottom transport row (Apple glyph buttons with >= 32x32 DIP interactive targets)
        let pp = (34.0 * f).max(MIN_BUTTON_TARGET_DIP);
        let side = (34.0 * f).max(MIN_BUTTON_TARGET_DIP);
        let btn_cy = ly + body_h - pad_bot - pp * 0.5;
        let max_tr_gap = ((body_w - pad_h * 2.0 - side * 4.0 - pp - 8.0) * 0.5).max(6.0);
        let tr_gap = (16.0 * f).min(max_tr_gap);

        g.lyric_hit = RectDip {
            x: lx + pad_h,
            y: btn_cy - side * 0.5,
            width: side,
            height: side,
        };
        g.play_hit = RectDip {
            x: cx - pp * 0.5,
            y: btn_cy - pp * 0.5,
            width: pp,
            height: pp,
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
            x: lx + body_w - pad_h - side,
            y: btn_cy - side * 0.5,
            width: side,
            height: side,
        };
        g.session_hit = g.session_next_hit;

        // Seekbar / Inline Volume row (strictly non-overlapping above transport & below cover/lyrics)
        let seek_bottom_limit = g.play_hit.y.min(g.prev_hit.y) - 2.0 * f;
        let seek_cy = seek_bottom_limit - MIN_BUTTON_TARGET_DIP * 0.5;
        let time_w = 38.0 * f;
        let time_gap = 8.0 * f;
        g.time_elapsed_x = lx + pad_h;
        g.time_duration_x = lx + body_w - pad_h - time_w;
        g.time_y = seek_cy - 8.0;

        let seek_x = g.time_elapsed_x + time_w + time_gap;
        let seek_r = g.time_duration_x - time_gap;
        let track_w = (seek_r - seek_x).max(60.0);
        g.seek_track = RectDip {
            x: seek_x,
            y: seek_cy - 1.5 * f,
            width: track_w,
            height: 3.0 * f,
        };
        g.seek_hit = RectDip {
            x: g.seek_track.x - 4.0 * f,
            y: seek_cy - MIN_BUTTON_TARGET_DIP * 0.5,
            width: track_w + 8.0 * f,
            height: MIN_BUTTON_TARGET_DIP,
        };

        g.music_vol_mute_hit = RectDip {
            x: lx + pad_h,
            y: seek_cy - MIN_BUTTON_TARGET_DIP * 0.5,
            width: side,
            height: MIN_BUTTON_TARGET_DIP,
        };
        let mv_tr_x = g.music_vol_mute_hit.right() + 8.0 * f;
        let mv_tr_right = lx + body_w - pad_h - 40.0 * f;
        let mv_tr_w = (mv_tr_right - mv_tr_x).max(60.0);
        g.music_vol_track = RectDip {
            x: mv_tr_x,
            y: seek_cy - 2.0 * f,
            width: mv_tr_w,
            height: 4.0 * f,
        };
        g.music_vol_track_hit = RectDip {
            x: g.music_vol_track.x - 4.0 * f,
            y: seek_cy - MIN_BUTTON_TARGET_DIP * 0.5,
            width: mv_tr_w + 8.0 * f,
            height: MIN_BUTTON_TARGET_DIP,
        };

        // Device mode interactive targets (compact pulled-up card directly below header)
        let card_x = lx + pad_h;
        let card_y = (g.header_mode_hit.bottom() + 4.0 * f).max(ly + 40.0 * f);
        let card_w = body_w - pad_h * 2.0;
        g.device_mute_hit = RectDip {
            x: card_x + 10.0 * f,
            y: card_y + 38.0 * f,
            width: side,
            height: side.max(MIN_BUTTON_TARGET_DIP),
        };
        let dv_x = g.device_mute_hit.right() + 8.0 * f;
        let dv_w = ((card_x + card_w - 50.0 * f) - dv_x).max(60.0);
        g.device_vol_track = RectDip {
            x: dv_x,
            y: g.device_mute_hit.center_y() - 2.5 * f,
            width: dv_w,
            height: 5.0 * f,
        };
        g.device_vol_hit = RectDip {
            x: dv_x - 4.0 * f,
            y: g.device_mute_hit.center_y() - MIN_BUTTON_TARGET_DIP * 0.5,
            width: dv_w + 8.0 * f,
            height: MIN_BUTTON_TARGET_DIP,
        };

        // Waktu (Focus) panel: Timer / Stopwatch segmented subtabs and controls.
        let time_top = (g.header_mode_hit.bottom() + 2.0 * f).max(ly + 38.0 * f);
        let sub_h = (30.0 * f).max(MIN_BUTTON_TARGET_DIP);
        let sub_w = 104.0 * f;
        let sub_gap = 6.0 * f;
        let content_x = lx + pad_h;
        let content_right = lx + body_w - pad_h;
        g.time_subtab_timer = RectDip {
            x: content_x,
            y: time_top,
            width: sub_w.min((content_right - content_x - sub_gap).max(32.0) * 0.5),
            height: sub_h,
        };
        g.time_subtab_stopwatch = RectDip {
            x: g.time_subtab_timer.right() + sub_gap,
            y: time_top,
            width: g.time_subtab_timer.width,
            height: sub_h,
        };

        let btn = (36.0 * f).max(MIN_BUTTON_TARGET_DIP);
        let btn_gap = 8.0 * f;
        let btn_cy_time = ly + body_h - pad_bot - btn * 0.5;
        let btn_y = btn_cy_time - btn * 0.5;
        g.timer_toggle = RectDip {
            x: cx - btn * 0.5,
            y: btn_y,
            width: btn,
            height: btn,
        };
        g.timer_minus = RectDip {
            x: g.timer_toggle.x - btn_gap - btn,
            y: btn_y,
            width: btn,
            height: btn,
        };
        g.timer_plus = RectDip {
            x: g.timer_toggle.right() + btn_gap,
            y: btn_y,
            width: btn,
            height: btn,
        };
        g.timer_reset = RectDip {
            x: content_right - btn,
            y: btn_y,
            width: btn,
            height: btn,
        };
        g.stopwatch_toggle = g.timer_toggle;
        g.stopwatch_reset = RectDip {
            x: g.stopwatch_toggle.right() + btn_gap,
            y: btn_y,
            width: btn,
            height: btn,
        };
        let display_top = g.time_subtab_timer.bottom() + 2.0 * f;
        let display_bottom = (btn_y - 2.0 * f).max(display_top);
        g.timer_display_rect = RectDip {
            x: content_x,
            y: display_top,
            width: (content_right - content_x).max(0.0),
            height: (display_bottom - display_top).max(0.0),
        };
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
/// compact width (for example compact lyrics in 156..392 DIP).
pub fn compute_geometry_for_state_with_width(
    state: &AppState,
    work_area: WorkAreaDip,
    dpi_scale: f32,
    compact_width_override_dip: f32,
) -> OverlayGeometry {
    let lyrics_open = state.lyrics_panel_open();
    let multi = count_controllable_sessions(&state.sessions) > 1;
    compute_geometry_ext(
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
        state.music_volume_open,
        state.time_subtab_stopwatch,
    )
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

pub fn point_in_surface_contour(g: &OverlayGeometry, px: f32, py: f32) -> bool {
    if !g.visible {
        return false;
    }
    if g.shape == OverlayShape::Capsule {
        return point_in_rounded_rect(px, py, g.local_body, g.metrics.corner_radius);
    }
    if py < g.local_body.y || py > g.local_body.bottom() {
        return false;
    }
    if px >= g.local_body.x && px <= g.local_body.right() {
        if py <= g.local_body.bottom() - g.metrics.corner_radius {
            return true;
        }
        return point_in_rounded_rect(px, py, g.local_body, g.metrics.corner_radius);
    }
    let sh = g.metrics.shoulder;
    if sh > 0.0 && py <= g.local_body.y + sh {
        if px >= g.local_body.x - sh && px < g.local_body.x {
            let cx = g.local_body.x - sh;
            let cy = g.local_body.y + sh;
            let dx = px - cx;
            let dy = py - cy;
            return dx * dx + dy * dy >= sh * sh;
        }
        if px > g.local_body.right() && px <= g.local_body.right() + sh {
            let cx = g.local_body.right() + sh;
            let cy = g.local_body.y + sh;
            let dx = px - cx;
            let dy = py - cy;
            return dx * dx + dy * dy >= sh * sh;
        }
    }
    false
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
                if g.grid_cells[i as usize].contains(px, py) {
                    return grid_zone_for_index(i);
                }
            }
            return HitZone::Body;
        }

        match active_tab {
            PanelTab::Music if has_media => {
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
                if g.device_mute_hit.contains(px, py) {
                    return HitZone::DeviceMute;
                }
                if g.device_vol_hit.contains(px, py) {
                    return HitZone::DeviceVolumeBar;
                }
            }
            PanelTab::Time => {
                if g.time_subtab_timer.contains(px, py) {
                    return HitZone::TimeSubtabTimer;
                }
                if g.time_subtab_stopwatch.contains(px, py) {
                    return HitZone::TimeSubtabStopwatch;
                }
                if g.time_stopwatch_selected {
                    if g.stopwatch_toggle.contains(px, py) {
                        return HitZone::StopwatchToggle;
                    }
                    if g.stopwatch_reset.contains(px, py) {
                        return HitZone::StopwatchReset;
                    }
                } else {
                    if g.timer_toggle.contains(px, py) {
                        return HitZone::TimerToggle;
                    }
                    if g.timer_reset.contains(px, py) {
                        return HitZone::TimerReset;
                    }
                    if g.timer_minus.contains(px, py) {
                        return HitZone::TimerMinus;
                    }
                    if g.timer_plus.contains(px, py) {
                        return HitZone::TimerPlus;
                    }
                }
            }
            _ => {}
        }
    }
    HitZone::Body
}

/// Single source of truth for ordered interactive / keyboard-focusable controls
/// and their surface-local DIP bounds in the expanded overlay.
pub fn interactive_controls(g: &OverlayGeometry, state: &AppState) -> Vec<(HitZone, RectDip)> {
    let mut out = Vec::new();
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
            if state.music_volume_open {
                out.push((HitZone::DeviceMute, g.music_vol_mute_hit));
                out.push((HitZone::MusicVolumeTrack, g.music_vol_track_hit));
            } else {
                out.push((HitZone::SeekBar, g.seek_hit));
            }
            out.push((HitZone::MusicLyric, g.lyric_hit));
            out.push((HitZone::Prev, g.prev_hit));
            out.push((HitZone::PlayPause, g.play_hit));
            out.push((HitZone::Next, g.next_hit));
            out.push((HitZone::MusicVolume, g.music_vol_hit));
        }
        PanelTab::Device => {
            out.push((HitZone::DeviceMute, g.device_mute_hit));
            out.push((HitZone::DeviceVolumeBar, g.device_vol_hit));
        }
        PanelTab::Time => {
            out.push((HitZone::TimeSubtabTimer, g.time_subtab_timer));
            out.push((HitZone::TimeSubtabStopwatch, g.time_subtab_stopwatch));
            if state.time_subtab_stopwatch {
                out.push((HitZone::StopwatchToggle, g.stopwatch_toggle));
                out.push((HitZone::StopwatchReset, g.stopwatch_reset));
            } else {
                out.push((HitZone::TimerMinus, g.timer_minus));
                out.push((HitZone::TimerToggle, g.timer_toggle));
                out.push((HitZone::TimerPlus, g.timer_plus));
                out.push((HitZone::TimerReset, g.timer_reset));
            }
        }
        _ => {}
    }

    out
}
