//! Retained semantic scene builder and Direct2D/DirectWrite painter for the native renderer.
//!
//! Each visual element carries a stable `ElementId` so shared elements (album artwork,
//! track title, header, playback controls) retain their `SpriteVisual` and cached GPU
//! brushes across transitions without disappearing or triggering blanket container fades.

use super::*;
use crate::ui::{format_media_time, format_remaining_time, CoverImage, UiRect as Rect};
use std::collections::HashMap;
use windows::{
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Win32::Graphics::{Direct2D::Common::*, Dxgi::Common::*},
};
use windows_numerics::{Vector2, Vector3};

/// RGBA8 color tuple (0..=255 per channel).
type Rgba = (u8, u8, u8, u8);

const WHITE: Rgba = (255, 255, 255, 255);
const FG_SECONDARY: Rgba = (184, 182, 194, 255); // #B8B6C2
const FG_DIM: Rgba = (138, 137, 146, 255); // #8A8992
const CTRL_BG: Rgba = (255, 255, 255, 26); // rgba(255, 255, 255, 0.10)
const CTRL_BG_HC: Rgba = (20, 20, 20, 255); // #141414
const TRACK_BG: Rgba = (255, 255, 255, 36); // rgba(255, 255, 255, 0.14)
const TRACK_BG_HC: Rgba = (64, 64, 64, 255); // #404040
const SURFACE_BG: Rgba = (3, 3, 5, 255); // #030305
const FOCUS_AMBER: Rgba = (255, 172, 66, 255); // #FFAC42
const SPOTIFY_GREEN: Rgba = (37, 223, 113, 255); // #25DF71
const DARK_GLYPH: Rgba = (6, 18, 26, 255); // #06121A
const FOCUS_BLUE: Rgba = (57, 188, 255, 255); // #39BCFF
const HUD_CYAN: Rgba = (5, 206, 236, 255); // #05CEEC

fn rgb((r, g, b): (u8, u8, u8)) -> Rgba {
    (r, g, b, 255)
}

fn with_alpha((r, g, b): (u8, u8, u8), a: u8) -> Rgba {
    (r, g, b, a)
}

/// Stable semantic identity for retained visual layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ElementId {
    // Shared identity across Compact <-> Expanded Music & Music <-> Lyrics
    Cover,
    TrackTitle,
    TrackArtist,
    MascotEye(u8),
    // Compact / Idle
    CompactClock,
    CompactBatteryTrack,
    CompactBatteryFill,
    VisualizerBar(u8),
    // Expanded Header (shared across all expanded widgets & Mode Grid)
    HeaderModePill,
    HeaderModeIcon,
    HeaderModeText,
    HeaderModeChevron,
    HeaderClock,
    HeaderPinBg,
    HeaderPinIcon,
    HeaderSettingsIcon,
    // Expanded Music & Lyrics
    SourceBadgeRing,
    SourceBadgeBg,
    SourceBadgeIcon,
    SessionPrevBg,
    SessionPrevIcon,
    SessionNextBg,
    SessionNextIcon,
    LyricsPrev,
    LyricsActive,
    LyricsNext,
    SeekTrack,
    SeekFill,
    SeekThumb,
    TimeElapsed,
    TimeDuration,
    MusicVolMute,
    MusicVolTrack,
    MusicVolFill,
    PlaybackBtnBg(u8),
    PlaybackBtnIcon(u8),
    NoMediaText,
    // Expanded Time (Focus)
    TimeSubtabBg(u8),
    TimeSubtabText(u8),
    TimeDurationBadge,
    TimeCardBg,
    TimeReadout,
    TimeMinusBg,
    TimeMinusText,
    TimePlusBg,
    TimePlusText,
    TimeToggleBg,
    TimeToggleIcon,
    TimeResetIcon,
    // Expanded Device
    DeviceCardBg,
    DeviceOutputName,
    DeviceMetaLine,
    DeviceMuteIcon,
    DeviceVolTrack,
    DeviceVolFill,
    DeviceVolPct,
    // Mode Grid
    GridTileBg(u8),
    GridTileCheck(u8),
    GridTileIconBg(u8),
    GridTileIcon(u8),
    GridTileLabel(u8),
    // HUD
    HudIcon,
    HudTrack,
    HudFill,
    HudPct,
    // Keyboard Focus Ring
    FocusRing,
}

impl ElementId {
    /// Elements that should glide smoothly when moving between layouts rather than fading out.
    pub(super) fn is_shared_motion(self) -> bool {
        matches!(
            self,
            Self::Cover
                | Self::TrackTitle
                | Self::TrackArtist
                | Self::MascotEye(_)
                | Self::HeaderModePill
                | Self::HeaderModeIcon
                | Self::HeaderModeText
                | Self::HeaderModeChevron
                | Self::HeaderClock
                | Self::HeaderPinBg
                | Self::HeaderPinIcon
                | Self::HeaderSettingsIcon
                | Self::SourceBadgeRing
                | Self::SourceBadgeBg
                | Self::SourceBadgeIcon
                | Self::SeekTrack
                | Self::SeekFill
                | Self::SeekThumb
                | Self::TimeElapsed
                | Self::TimeDuration
                | Self::PlaybackBtnBg(_)
                | Self::PlaybackBtnIcon(_)
        )
    }

    /// True if uniform `Size` animation is appropriate (artwork scales uniformly; text never scales).
    pub(super) fn animates_size(self) -> bool {
        matches!(self, Self::Cover)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct TextFormatKey {
    pub size_tenths: u16,
    pub weight: u16,
    pub align: TextAlign,
    pub wrap: bool,
}

#[derive(Clone, PartialEq)]
enum Ink {
    Text {
        text: String,
        size: f32,
        weight: u16,
        color: Rgba,
        align: TextAlign,
        wrap: bool,
    },
    Round {
        fill: Rgba,
        radius: f32,
        border_color: Option<Rgba>,
        border_width: f32,
    },
    GradientTile {
        accent: (u8, u8, u8),
        radius: f32,
    },
    Image(CoverImage, f32),
    Sunset(bool, (u8, u8, u8), f32),
    Icon(Icon, Rgba),
    Eye,
}

struct Item {
    id: ElementId,
    rect: Rect,
    ink: Ink,
    opacity: f32,
}

pub(super) struct Layer {
    pub id: ElementId,
    pub sprite: SpriteVisual,
    pub surface: Option<CompositionDrawingSurface>,
    pub offset: Option<Vector3>,
    pub visual_size: Option<Vector2>,
    pub pos_track: Option<animation::Track3>,
    pub size_track: Option<animation::Track2>,
    ink: Ink,
    surface_size: (i32, i32),
    dpi: f32,
    opacity: f32,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RevealMask {
    pub header: bool,
    pub artist: bool,
    pub controls: bool,
    pub lyrics: bool,
}

impl RevealMask {
    /// Geometry-aware visibility gates derived from actual live shell dimensions
    /// vs. target layout bounds so expanded elements never clip or leak during morphs.
    pub(super) fn from_ui(u: &UiState) -> Self {
        let l = &u.layout;
        let f = l.ui_scale.max(0.5);
        let lw = u.body_w;
        let lh = u.body_h;
        let header_right = l.header_settings.x + l.header_settings.w + 6.0 * f;
        let header = lw >= header_right.max(l.target_body_w * 0.82) && lh >= 68.0 * f;
        let artist = lw >= l.target_body_w * 0.68 && lh >= 64.0 * f;
        let controls_bottom = (l.play_btn.y + l.play_btn.h + 4.0 * f)
            .max(l.time_y + 16.0 * f + 4.0 * f)
            .max(l.target_body_h * 0.80);
        let controls = lw >= l.target_body_w * 0.80 && lh >= controls_bottom;
        let lyrics_fit = (l.seek_track.y - 6.0 * f) - l.lyric_box.y >= 46.0 * f;
        let lyrics = controls && lyrics_fit && lh >= l.target_body_h * 0.88;
        Self {
            header,
            artist,
            controls,
            lyrics,
        }
    }
}

#[derive(Default)]
struct Scene(Vec<Item>);

impl Scene {
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        id: ElementId,
        r: Rect,
        s: &str,
        size: f32,
        weight: u16,
        color: Rgba,
        align: TextAlign,
        wrap: bool,
    ) {
        if !s.is_empty() {
            self.0.push(Item {
                id,
                rect: r,
                ink: Ink::Text {
                    text: s.into(),
                    size,
                    weight,
                    color,
                    align,
                    wrap,
                },
                opacity: 1.0,
            });
        }
    }

    fn round(&mut self, id: ElementId, r: Rect, fill: Rgba, radius: f32) {
        self.0.push(Item {
            id,
            rect: r,
            ink: Ink::Round {
                fill,
                radius,
                border_color: None,
                border_width: 0.0,
            },
            opacity: 1.0,
        });
    }

    fn round_bordered(
        &mut self,
        id: ElementId,
        r: Rect,
        fill: Rgba,
        radius: f32,
        border_color: Rgba,
        border_width: f32,
    ) {
        self.0.push(Item {
            id,
            rect: r,
            ink: Ink::Round {
                fill,
                radius,
                border_color: Some(border_color),
                border_width,
            },
            opacity: 1.0,
        });
    }

    fn icon(&mut self, id: ElementId, r: Rect, icon: Icon, c: Rgba) {
        self.0.push(Item {
            id,
            rect: r,
            ink: Ink::Icon(icon, c),
            opacity: 1.0,
        });
    }

    fn eyes(&mut self, x: f32, y: f32, f: f32) {
        for (idx, dx) in [-6.0f32, 2.0f32].into_iter().enumerate() {
            self.0.push(Item {
                id: ElementId::MascotEye(idx as u8),
                rect: rect(x + dx * f, y - 4.5 * f, 4.0 * f, 9.0 * f),
                ink: Ink::Eye,
                opacity: 1.0,
            });
        }
    }

    fn cover(&mut self, r: Rect, radius: f32, u: &UiState) {
        if let Some(image) = u.cover.as_ref().filter(|c| c.is_valid()) {
            self.0.push(Item {
                id: ElementId::Cover,
                rect: r,
                ink: Ink::Image(image.clone(), radius),
                opacity: 1.0,
            });
        } else {
            self.0.push(Item {
                id: ElementId::Cover,
                rect: r,
                ink: Ink::Sunset(u.cover_seed % 2 == 1, u.accent, radius),
                opacity: 1.0,
            });
        }
    }

    fn build(u: &UiState) -> Self {
        let mut a = Self::default();
        let l = &u.layout;
        let f = l.ui_scale;
        let w = l.target_body_w;
        let h = l.target_body_h;
        let reveal = RevealMask::from_ui(u);
        let label = &u.labels;
        let accent = rgb(u.active_mode_accent);
        let media_accent = rgb(u.accent);
        let sec_col = if u.high_contrast {
            (229, 229, 229, 255)
        } else {
            FG_SECONDARY
        };
        let dim_col = if u.high_contrast {
            (196, 196, 196, 255)
        } else {
            FG_DIM
        };
        let ctrl_bg = if u.high_contrast { CTRL_BG_HC } else { CTRL_BG };
        let track_bg = if u.high_contrast {
            TRACK_BG_HC
        } else {
            TRACK_BG
        };
        let volume = Icon::Volume(u.muted);

        match u.visual_state {
            // Idle
            1 => {
                if u.show_mascot {
                    a.eyes(w * 0.5, h * 0.5, f);
                } else {
                    a.text(
                        ElementId::CompactClock,
                        rect(0.0, 0.0, w, h),
                        &u.clock_text,
                        12.0 * f,
                        600,
                        WHITE,
                        TextAlign::Center,
                        false,
                    );
                }
                if u.show_battery && u.has_battery {
                    let tr = rect(w - 29.0 * f, h * 0.5 - 4.0 * f, 18.0 * f, 8.0 * f);
                    a.round(ElementId::CompactBatteryTrack, tr, track_bg, tr.h * 0.5);
                    let pct = (u.battery_pct as f32 / 100.0).clamp(0.0, 1.0);
                    if pct > 0.01 {
                        a.round(
                            ElementId::CompactBatteryFill,
                            Rect {
                                w: tr.w * pct,
                                ..tr
                            },
                            WHITE,
                            tr.h * 0.5,
                        );
                    }
                }
            }
            // Compact Music / Compact Lyrics
            2 => {
                a.cover(
                    rect(9.0 * f, h * 0.5 - 11.0 * f, 22.0 * f, 22.0 * f),
                    5.5 * f,
                    u,
                );
                let compact_text = if u.lyrics_enabled && !u.lyrics_line.is_empty() {
                    &u.lyrics_line
                } else {
                    &u.title
                };
                a.text(
                    ElementId::TrackTitle,
                    rect(39.0 * f, 0.0, (w - 74.0 * f).max(1.0), h),
                    compact_text,
                    12.0 * f,
                    600,
                    WHITE,
                    TextAlign::Left,
                    false,
                );
                for (i, n) in [6.0f32, 12.0, 17.0, 10.0, 6.0].into_iter().enumerate() {
                    let height = if u.playing { n * f } else { 3.0 * f };
                    a.round(
                        ElementId::VisualizerBar(i as u8),
                        rect(
                            w - (28.0 - i as f32 * 4.0) * f,
                            (h - height) * 0.5,
                            2.5 * f,
                            height,
                        ),
                        media_accent,
                        1.2 * f,
                    );
                }
            }
            // Expanded
            3 => {
                // Header: reveal only once live shell geometry fits mode pill + right settings icon.
                if reveal.header {
                    let pill_h = 24.0 * f;
                    let pill_y = l.header_mode.y + (l.header_mode.h - pill_h) * 0.5;
                    if u.mode_grid_open || u.high_contrast {
                        a.round(
                            ElementId::HeaderModePill,
                            rect(l.header_mode.x, pill_y, l.header_mode.w, pill_h),
                            ctrl_bg,
                            pill_h * 0.5,
                        );
                    }
                    if u.mode_grid_open {
                        a.icon(
                            ElementId::HeaderModeIcon,
                            rect(
                                l.header_mode.x + 5.0 * f,
                                pill_y + (pill_h - 14.0 * f) * 0.5,
                                14.0 * f,
                                14.0 * f,
                            ),
                            Icon::ChevronLeft,
                            accent,
                        );
                        a.text(
                            ElementId::HeaderModeText,
                            rect(
                                l.header_mode.x + 19.5 * f,
                                pill_y,
                                (l.header_mode.w - 24.0 * f).max(1.0),
                                pill_h,
                            ),
                            &label.all_modes_title,
                            12.2 * f,
                            700,
                            WHITE,
                            TextAlign::Left,
                            false,
                        );
                    } else {
                        a.icon(
                            ElementId::HeaderModeIcon,
                            rect(
                                l.header_mode.x + 4.0 * f,
                                pill_y + (pill_h - 14.0 * f) * 0.5,
                                14.0 * f,
                                14.0 * f,
                            ),
                            Icon::Grid,
                            accent,
                        );
                        a.text(
                            ElementId::HeaderModeText,
                            rect(
                                l.header_mode.x + 20.0 * f,
                                pill_y,
                                (l.header_mode.w - 37.0 * f).max(1.0),
                                pill_h,
                            ),
                            &u.active_mode_name,
                            12.2 * f,
                            700,
                            WHITE,
                            TextAlign::Left,
                            false,
                        );
                        a.icon(
                            ElementId::HeaderModeChevron,
                            rect(
                                l.header_mode.x + l.header_mode.w - 15.0 * f,
                                pill_y + (pill_h - 12.0 * f) * 0.5,
                                12.0 * f,
                                12.0 * f,
                            ),
                            Icon::ChevronDown,
                            sec_col,
                        );
                    }

                    // Header: Center Laguna eyes
                    a.eyes(
                        l.header_eyes.x + l.header_eyes.w * 0.5,
                        l.header_eyes.y + l.header_eyes.h * 0.5,
                        f,
                    );

                    // Header: Right clock, pin, settings
                    a.text(
                        ElementId::HeaderClock,
                        l.header_clock,
                        &u.clock_text,
                        11.8 * f,
                        600,
                        sec_col,
                        TextAlign::Right,
                        false,
                    );
                    if u.pinned {
                        let pr = 24.0 * f;
                        a.round(
                            ElementId::HeaderPinBg,
                            rect(
                                l.header_pin.x + (l.header_pin.w - pr) * 0.5,
                                l.header_pin.y + (l.header_pin.h - pr) * 0.5,
                                pr,
                                pr,
                            ),
                            ctrl_bg,
                            pr * 0.5,
                        );
                    }
                    a.icon(
                        ElementId::HeaderPinIcon,
                        l.header_pin,
                        Icon::Pin,
                        if u.pinned { WHITE } else { sec_col },
                    );
                    a.icon(
                        ElementId::HeaderSettingsIcon,
                        l.header_settings,
                        Icon::Settings,
                        sec_col,
                    );
                }

                if u.mode_grid_open {
                    // Mode Grid (parity with shell/mode_grid.slint)
                    for (idx, tile) in u.grid_items.iter().enumerate() {
                        let i = idx as u8;
                        let r = tile.rect;
                        if tile.selected || tile.focused {
                            let fill = if tile.selected { ctrl_bg } else { (0, 0, 0, 0) };
                            let (border_col, border_w) = if tile.focused {
                                (FOCUS_BLUE, 1.8 * f)
                            } else {
                                (with_alpha(tile.accent, 97), 1.0 * f)
                            };
                            a.round_bordered(
                                ElementId::GridTileBg(i),
                                r,
                                fill,
                                15.0 * f,
                                border_col,
                                border_w,
                            );
                        }
                        if tile.selected {
                            a.icon(
                                ElementId::GridTileCheck(i),
                                rect(r.x + r.w - 17.5 * f, r.y + 6.5 * f, 12.0 * f, 12.0 * f),
                                Icon::Checkmark,
                                rgb(tile.accent),
                            );
                        }
                        let icon_y = r.y + ((r.h - 52.0 * f) * 0.5).max(7.0 * f);
                        let icon_rect =
                            rect(r.x + (r.w - 32.0 * f) * 0.5, icon_y, 32.0 * f, 32.0 * f);
                        a.0.push(Item {
                            id: ElementId::GridTileIconBg(i),
                            rect: icon_rect,
                            ink: Ink::GradientTile {
                                accent: tile.accent,
                                radius: 9.5 * f,
                            },
                            opacity: 1.0,
                        });
                        a.icon(
                            ElementId::GridTileIcon(i),
                            icon_rect,
                            match tile.kind {
                                0 => Icon::Note,
                                1 => Icon::Clock,
                                6 => Icon::Headphones,
                                _ => Icon::Volume(false),
                            },
                            WHITE,
                        );
                        a.text(
                            ElementId::GridTileLabel(i),
                            rect(
                                r.x + 4.0 * f,
                                icon_y + 37.5 * f,
                                (r.w - 8.0 * f).max(1.0),
                                16.0 * f,
                            ),
                            &tile.name,
                            11.8 * f,
                            if tile.selected { 700 } else { 500 },
                            if tile.selected { WHITE } else { sec_col },
                            TextAlign::Center,
                            false,
                        );
                    }
                } else if u.active_tab == 0 {
                    // Expanded Music & Lyrics (parity with widgets/music/expanded.slint)
                    if u.has_media {
                        if u.multi_session {
                            let d = 24.0 * f;
                            for (bg_id, ic_id, r, ic) in [
                                (
                                    ElementId::SessionPrevBg,
                                    ElementId::SessionPrevIcon,
                                    l.session_prev,
                                    Icon::ChevronLeft,
                                ),
                                (
                                    ElementId::SessionNextBg,
                                    ElementId::SessionNextIcon,
                                    l.session_next,
                                    Icon::ChevronRight,
                                ),
                            ] {
                                let circ = rect(r.x + (r.w - d) * 0.5, r.y + (r.h - d) * 0.5, d, d);
                                a.round(bg_id, circ, ctrl_bg, d * 0.5);
                                a.icon(ic_id, circ, ic, WHITE);
                            }
                        }

                        a.cover(l.cover, 12.0 * f, u);

                        // Source badge with dark cutout ring matching cover.slint
                        let ring_pad = 1.5 * f;
                        a.round(
                            ElementId::SourceBadgeRing,
                            rect(
                                l.badge.x - ring_pad,
                                l.badge.y - ring_pad,
                                l.badge.w + ring_pad * 2.0,
                                l.badge.h + ring_pad * 2.0,
                            ),
                            SURFACE_BG,
                            (l.badge.w + ring_pad * 2.0) * 0.5,
                        );
                        a.round(
                            ElementId::SourceBadgeBg,
                            l.badge,
                            if u.source_badge_kind == 1 {
                                SPOTIFY_GREEN
                            } else {
                                (42, 42, 48, 255)
                            },
                            l.badge.w * 0.5,
                        );
                        a.icon(
                            ElementId::SourceBadgeIcon,
                            l.badge,
                            if u.source_badge_kind == 2 {
                                Icon::Play(false)
                            } else {
                                Icon::Note
                            },
                            WHITE,
                        );

                        a.text(
                            ElementId::TrackTitle,
                            l.title,
                            &u.title,
                            15.0 * f,
                            700,
                            WHITE,
                            TextAlign::Left,
                            false,
                        );
                        if reveal.artist {
                            a.text(
                                ElementId::TrackArtist,
                                rect(l.title.x, l.subtitle_y, l.title.w, 17.0 * f),
                                &u.artist,
                                12.5 * f,
                                500,
                                sec_col,
                                TextAlign::Left,
                                false,
                            );
                        }

                        if u.lyrics_panel_open && reveal.lyrics {
                            let b = l.lyric_box;
                            // Clamp lyrics strictly above the seek track so they never overlap progress/timestamps.
                            let max_bottom = (l.seek_track.y - 6.0 * f).min(b.y + b.h);
                            let avail_h = (max_bottom - b.y).max(0.0);
                            if avail_h >= 20.0 * f {
                                let has_context = (!u.lyrics_prev_line.is_empty()
                                    || !u.lyrics_next_line.is_empty())
                                    && avail_h >= 46.0 * f;
                                if has_context {
                                    a.text(
                                        ElementId::LyricsPrev,
                                        rect(b.x, b.y, b.w, 14.5 * f),
                                        &u.lyrics_prev_line,
                                        11.2 * f,
                                        500,
                                        dim_col,
                                        TextAlign::Center,
                                        false,
                                    );
                                }
                                let active_text = if u.lyrics_line.is_empty() {
                                    match u.lyrics_status {
                                        1 => &label.lyrics_loading,
                                        3 => &label.lyrics_unsynced,
                                        6 => &label.lyrics_local_only,
                                        7 => &label.lyrics_offline,
                                        _ => &label.lyrics_not_found,
                                    }
                                } else {
                                    &u.lyrics_line
                                };
                                let active_y = b.y + if has_context { 15.0 * f } else { 4.0 * f };
                                let active_h = if has_context {
                                    (20.5 * f).min((max_bottom - active_y).max(1.0))
                                } else {
                                    (34.0 * f).min((max_bottom - active_y).max(1.0))
                                };
                                a.text(
                                    ElementId::LyricsActive,
                                    rect(b.x, active_y, b.w, active_h),
                                    active_text,
                                    13.6 * f,
                                    700,
                                    WHITE,
                                    TextAlign::Center,
                                    true,
                                );
                                let next_y = active_y + active_h + 1.0 * f;
                                if has_context && next_y + 13.5 * f <= max_bottom {
                                    a.text(
                                        ElementId::LyricsNext,
                                        rect(b.x, next_y, b.w, (max_bottom - next_y).min(14.5 * f)),
                                        &u.lyrics_next_line,
                                        11.2 * f,
                                        500,
                                        dim_col,
                                        TextAlign::Center,
                                        false,
                                    );
                                }
                            }
                        }

                        if reveal.controls {
                            if u.music_volume_open {
                                a.icon(
                                    ElementId::MusicVolMute,
                                    l.music_vol_mute,
                                    volume,
                                    if u.muted { FOCUS_AMBER } else { WHITE },
                                );
                                let tr = l.music_vol_track;
                                a.round(ElementId::MusicVolTrack, tr, track_bg, tr.h * 0.5);
                                let ratio = if u.audio_available && !u.muted {
                                    (u.volume_pct as f32 / 100.0).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                if ratio > 0.01 {
                                    a.round(
                                        ElementId::MusicVolFill,
                                        Rect {
                                            w: tr.w * ratio,
                                            ..tr
                                        },
                                        media_accent,
                                        tr.h * 0.5,
                                    );
                                }
                            } else {
                                let ratio = (u.position_sec as f32 / u.duration_sec.max(1) as f32)
                                    .clamp(0.0, 1.0);
                                let tr = l.seek_track;
                                a.round(ElementId::SeekTrack, tr, track_bg, tr.h * 0.5);
                                if ratio > 0.005 {
                                    a.round(
                                        ElementId::SeekFill,
                                        Rect {
                                            w: tr.w * ratio,
                                            ..tr
                                        },
                                        media_accent,
                                        tr.h * 0.5,
                                    );
                                }
                                a.round(
                                    ElementId::SeekThumb,
                                    rect(
                                        tr.x + tr.w * ratio - 3.5 * f,
                                        tr.y + tr.h * 0.5 - 3.5 * f,
                                        7.0 * f,
                                        7.0 * f,
                                    ),
                                    WHITE,
                                    3.5 * f,
                                );
                                a.text(
                                    ElementId::TimeElapsed,
                                    rect(l.time_elapsed_x, l.time_y, l.time_w, 16.0 * f),
                                    &format_media_time(u.position_sec),
                                    10.5 * f,
                                    500,
                                    sec_col,
                                    TextAlign::Left,
                                    false,
                                );
                                a.text(
                                    ElementId::TimeDuration,
                                    rect(l.time_duration_x, l.time_y, l.time_w, 16.0 * f),
                                    &format_remaining_time(u.position_sec, u.duration_sec),
                                    10.5 * f,
                                    500,
                                    sec_col,
                                    TextAlign::Right,
                                    false,
                                );
                            }

                            // Playback transport buttons (with active circular pill on Lyrics & Volume)
                            let btns = [
                                (0u8, l.lyric_btn, Icon::Lyrics, u.lyrics_enabled),
                                (1u8, l.prev_btn, Icon::Skip(false), false),
                                (2u8, l.play_btn, Icon::Play(u.playing), false),
                                (3u8, l.next_btn, Icon::Skip(true), false),
                                (4u8, l.music_vol_btn, volume, u.music_volume_open),
                            ];
                            for (idx, r, ic, selected) in btns {
                                if selected {
                                    let d = 28.0 * f;
                                    a.round(
                                        ElementId::PlaybackBtnBg(idx),
                                        rect(r.x + (r.w - d) * 0.5, r.y + (r.h - d) * 0.5, d, d),
                                        ctrl_bg,
                                        d * 0.5,
                                    );
                                }
                                a.icon(
                                    ElementId::PlaybackBtnIcon(idx),
                                    r,
                                    ic,
                                    if selected { media_accent } else { WHITE },
                                );
                            }
                        }
                    } else {
                        a.text(
                            ElementId::NoMediaText,
                            rect(18.0 * f, 40.0 * f, w - 36.0 * f, h - 48.0 * f),
                            &label.no_media_prompt,
                            14.0 * f,
                            500,
                            sec_col,
                            TextAlign::Center,
                            true,
                        );
                    }
                } else if u.active_tab == 1 {
                    // Expanded Time / Focus (parity with widgets/time/expanded.slint)
                    let sw = u.time_show_stopwatch;
                    for (idx, r, text, active) in [
                        (0u8, l.time_subtab_timer, &label.time_subtab_timer, !sw),
                        (
                            1u8,
                            l.time_subtab_stopwatch,
                            &label.time_subtab_stopwatch,
                            sw,
                        ),
                    ] {
                        if active {
                            a.round_bordered(
                                ElementId::TimeSubtabBg(idx),
                                r,
                                ctrl_bg,
                                r.h * 0.5,
                                with_alpha(u.active_mode_accent, 140),
                                1.0 * f,
                            );
                        }
                        a.text(
                            ElementId::TimeSubtabText(idx),
                            r,
                            text,
                            11.5 * f,
                            if active { 600 } else { 500 },
                            if active { WHITE } else { sec_col },
                            TextAlign::Center,
                            false,
                        );
                    }

                    // Top-right preset duration badge / Time's up
                    if !sw {
                        let badge_text = if u.timer_finished {
                            label.timer_finished.clone()
                        } else {
                            format!("{} {}", u.timer_minutes, label.timer_minutes_unit)
                        };
                        a.text(
                            ElementId::TimeDurationBadge,
                            rect(
                                w - 96.0 * f,
                                l.time_subtab_timer.y,
                                80.0 * f,
                                l.time_subtab_timer.h,
                            ),
                            &badge_text,
                            11.0 * f,
                            if u.timer_finished { 600 } else { 500 },
                            if u.timer_finished { accent } else { sec_col },
                            TextAlign::Right,
                            false,
                        );
                    }

                    // Lower inset surface card
                    a.round(
                        ElementId::TimeCardBg,
                        rect(
                            16.0 * f,
                            l.timer_toggle.y - 4.0 * f,
                            w - 32.0 * f,
                            l.timer_toggle.h + 8.0 * f,
                        ),
                        ctrl_bg,
                        15.0 * f,
                    );

                    // Tabular clock readout
                    let readout_w = (l.timer_minus.x - 32.0 * f).max(60.0 * f);
                    let readout_text = if sw {
                        u.stopwatch_text.as_str()
                    } else if u.timer_finished {
                        "00:00"
                    } else {
                        u.timer_text.as_str()
                    };
                    a.text(
                        ElementId::TimeReadout,
                        rect(28.0 * f, l.timer_toggle.y, readout_w, l.timer_toggle.h),
                        readout_text,
                        21.0 * f,
                        700,
                        if u.timer_finished && !sw {
                            accent
                        } else {
                            WHITE
                        },
                        TextAlign::Left,
                        false,
                    );

                    if !sw {
                        // Timer controls: circular − and +, solid amber toggle, reset
                        if !u.timer_finished {
                            let d = 28.0 * f;
                            let alpha = if u.timer_running { 0.35 } else { 1.0 };
                            for (bg_id, txt_id, r, sym) in [
                                (
                                    ElementId::TimeMinusBg,
                                    ElementId::TimeMinusText,
                                    l.timer_minus,
                                    "−",
                                ),
                                (
                                    ElementId::TimePlusBg,
                                    ElementId::TimePlusText,
                                    l.timer_plus,
                                    "+",
                                ),
                            ] {
                                let circ = rect(r.x + (r.w - d) * 0.5, r.y + (r.h - d) * 0.5, d, d);
                                a.0.push(Item {
                                    id: bg_id,
                                    rect: circ,
                                    ink: Ink::Round {
                                        fill: ctrl_bg,
                                        radius: d * 0.5,
                                        border_color: None,
                                        border_width: 0.0,
                                    },
                                    opacity: alpha,
                                });
                                a.0.push(Item {
                                    id: txt_id,
                                    rect: circ,
                                    ink: Ink::Text {
                                        text: sym.into(),
                                        size: 16.0 * f,
                                        weight: 600,
                                        color: WHITE,
                                        align: TextAlign::Center,
                                        wrap: false,
                                    },
                                    opacity: alpha,
                                });
                            }
                        }
                        let td = 32.0 * f;
                        let toggle_circ = rect(
                            l.timer_toggle.x + (l.timer_toggle.w - td) * 0.5,
                            l.timer_toggle.y + (l.timer_toggle.h - td) * 0.5,
                            td,
                            td,
                        );
                        a.round(ElementId::TimeToggleBg, toggle_circ, accent, td * 0.5);
                        a.icon(
                            ElementId::TimeToggleIcon,
                            toggle_circ,
                            Icon::Play(u.timer_running && !u.timer_finished),
                            DARK_GLYPH,
                        );
                        a.icon(
                            ElementId::TimeResetIcon,
                            l.timer_reset,
                            Icon::Reset,
                            sec_col,
                        );
                    } else {
                        // Stopwatch controls: amber-ringed ctrl_bg circle + white play/pause + reset
                        let td = 32.0 * f;
                        let toggle_circ = rect(
                            l.stopwatch_toggle.x + (l.stopwatch_toggle.w - td) * 0.5,
                            l.stopwatch_toggle.y + (l.stopwatch_toggle.h - td) * 0.5,
                            td,
                            td,
                        );
                        a.round_bordered(
                            ElementId::TimeToggleBg,
                            toggle_circ,
                            ctrl_bg,
                            td * 0.5,
                            accent,
                            1.5 * f,
                        );
                        a.icon(
                            ElementId::TimeToggleIcon,
                            toggle_circ,
                            Icon::Play(u.stopwatch_running),
                            WHITE,
                        );
                        a.icon(
                            ElementId::TimeResetIcon,
                            l.stopwatch_reset,
                            Icon::Reset,
                            sec_col,
                        );
                    }
                } else {
                    // Expanded Device (parity with widgets/device/expanded.slint)
                    a.round(
                        ElementId::DeviceCardBg,
                        rect(16.0 * f, 40.0 * f, w - 32.0 * f, 80.0 * f),
                        ctrl_bg,
                        16.0 * f,
                    );

                    let mut meta_parts = Vec::new();
                    if u.show_battery && u.has_battery {
                        if u.brightness_supported {
                            meta_parts.push(format!(
                                "{} {}%{}",
                                label.device_battery,
                                u.battery_pct,
                                if u.charging { " ↑" } else { "" }
                            ));
                        } else {
                            meta_parts.push(format!(
                                "{}: {}%{}",
                                label.device_battery,
                                u.battery_pct,
                                if u.charging {
                                    format!(" · {}", label.device_charging)
                                } else {
                                    String::new()
                                }
                            ));
                        }
                    }
                    if u.brightness_supported {
                        meta_parts
                            .push(format!("{} {}%", label.device_brightness, u.brightness_pct));
                    }
                    let meta_line = meta_parts.join(" · ");

                    let name_w =
                        (w - 60.0 * f - if meta_line.is_empty() { 0.0 } else { 168.0 * f })
                            .max(40.0 * f);
                    let output_title = if !u.output_name.is_empty() {
                        u.output_name.as_str()
                    } else {
                        label.device_volume.as_str()
                    };
                    a.text(
                        ElementId::DeviceOutputName,
                        rect(30.0 * f, 49.0 * f, name_w, 20.0 * f),
                        output_title,
                        13.8 * f,
                        700,
                        WHITE,
                        TextAlign::Left,
                        false,
                    );
                    if !meta_line.is_empty() {
                        a.text(
                            ElementId::DeviceMetaLine,
                            rect(w - 194.0 * f, 50.0 * f, 164.0 * f, 18.0 * f),
                            &meta_line,
                            10.5 * f,
                            500,
                            sec_col,
                            TextAlign::Right,
                            false,
                        );
                    }

                    let mute_tint = if u.audio_available {
                        if u.muted {
                            FOCUS_AMBER
                        } else {
                            WHITE
                        }
                    } else {
                        sec_col
                    };
                    a.icon(ElementId::DeviceMuteIcon, l.device_mute, volume, mute_tint);

                    if u.audio_available {
                        let tr = l.device_vol_track;
                        a.round(ElementId::DeviceVolTrack, tr, track_bg, tr.h * 0.5);
                        let ratio = if !u.muted {
                            (u.volume_pct as f32 / 100.0).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        if ratio > 0.01 {
                            a.round(
                                ElementId::DeviceVolFill,
                                Rect {
                                    w: tr.w * ratio,
                                    ..tr
                                },
                                accent,
                                tr.h * 0.5,
                            );
                        }
                    }

                    let vol_label = if u.audio_available {
                        format!("{}%", u.volume_pct)
                    } else {
                        label.device_unavailable.clone()
                    };
                    a.text(
                        ElementId::DeviceVolPct,
                        rect(
                            w - 78.0 * f,
                            l.device_mute.y + (l.device_mute.h - 18.0 * f) * 0.5,
                            48.0 * f,
                            18.0 * f,
                        ),
                        &vol_label,
                        11.8 * f,
                        600,
                        sec_col,
                        TextAlign::Right,
                        false,
                    );
                }

                if u.focus.width > 0.0 && u.focus.height > 0.0 {
                    a.round_bordered(
                        ElementId::FocusRing,
                        rect(u.focus.x, u.focus.y, u.focus.width, u.focus.height),
                        (0, 0, 0, 0),
                        10.0 * f,
                        FOCUS_BLUE,
                        1.5 * f,
                    );
                }
            }
            // HUD (Volume / Brightness)
            4 => {
                if let Some(hud) = &u.hud {
                    a.icon(
                        ElementId::HudIcon,
                        rect(12.0 * f, 0.0, 28.0 * f, h),
                        volume,
                        if u.muted { FOCUS_AMBER } else { WHITE },
                    );
                    let tr = rect(46.0 * f, h * 0.5 - 2.0 * f, w - 98.0 * f, 4.0 * f);
                    a.round(ElementId::HudTrack, tr, track_bg, tr.h * 0.5);
                    let ratio = (hud.value_pct as f32 / 100.0).clamp(0.0, 1.0);
                    if ratio > 0.01 {
                        a.round(
                            ElementId::HudFill,
                            Rect {
                                w: tr.w * ratio,
                                ..tr
                            },
                            HUD_CYAN,
                            tr.h * 0.5,
                        );
                    }
                    a.text(
                        ElementId::HudPct,
                        rect(w - 50.0 * f, 0.0, 45.0 * f, h),
                        &format!("{}%", hud.value_pct),
                        11.5 * f,
                        600,
                        WHITE,
                        TextAlign::Center,
                        false,
                    );
                }
            }
            _ => {}
        }
        a
    }
}

impl Host {
    pub(super) fn sync_layers(&mut self, u: &UiState) -> Result<bool> {
        let mut changed = false;
        let t_scene = profile::start();
        let scene = Scene::build(u);
        profile::finish(Op::SceneBuild, t_scene);
        let origin = (u.canvas_w - u.layout.target_body_w) * 0.5;
        let animate_transitions = !u.reduced_motion && !self.layers.is_empty();
        let mode_changed = self.mode_just_changed;

        // Index existing retained layers by semantic ElementId for O(1) continuity lookup.
        let mut existing: HashMap<ElementId, Layer> =
            self.layers.drain(..).map(|l| (l.id, l)).collect();

        let children = self.content.Children()?;
        let mut next_layers = Vec::with_capacity(scene.0.len());
        let mut prev_sprite: Option<SpriteVisual> = None;

        for item in scene.0 {
            let r = item.rect;
            if r.w <= 0.0 || r.h <= 0.0 {
                continue;
            }
            let px_w = (r.w * self.dpi).ceil().max(1.0) as i32;
            let px_h = (r.h * self.dpi).ceil().max(1.0) as i32;
            let visual_size = Vector2 {
                x: px_w as f32,
                y: px_h as f32,
            };
            let target_pos = Vector3 {
                x: ((origin + r.x) * self.dpi).round(),
                y: (r.y * self.dpi).round(),
                z: 0.0,
            };

            let (mut layer, is_new) = match existing.remove(&item.id) {
                Some(layer) => (layer, false),
                None => {
                    let sprite = self.c.CreateSpriteVisual()?;
                    if let Some(prev) = &prev_sprite {
                        children.InsertAbove(&sprite, prev)?;
                    } else {
                        children.InsertAtBottom(&sprite)?;
                    }
                    changed = true;
                    (
                        Layer {
                            id: item.id,
                            sprite,
                            surface: None,
                            offset: None,
                            visual_size: None,
                            pos_track: None,
                            size_track: None,
                            ink: item.ink.clone(),
                            surface_size: (0, 0),
                            dpi: 0.0,
                            opacity: item.opacity,
                        },
                        true,
                    )
                }
            };

            // Determine if surface bitmap needs repainting.
            // Artwork images always render into a cached 128x128 brush and scale via SpriteVisual::Size
            // so Compact <-> Expanded transitions NEVER re-decode or re-upload artwork!
            let image_key = match &item.ink {
                Ink::Image(img, _) if img.hash != 0 => Some(img.hash),
                _ => None,
            };
            let desired_surface_size = if image_key.is_some() {
                (128, 128)
            } else {
                (px_w, px_h)
            };
            let ink_changed = match (&layer.ink, &item.ink) {
                // Same cover hash across compact/expanded sizes reuses the cached brush!
                (Ink::Image(a, _), Ink::Image(b, _)) if a.hash != 0 && a.hash == b.hash => false,
                (a, b) => a != b,
            };
            let needs_paint = is_new
                || ink_changed
                || layer.surface_size != desired_surface_size
                || (layer.dpi - self.dpi).abs() > 0.001;

            if needs_paint {
                changed = true;
                let cached =
                    image_key.and_then(|key| self.covers.iter().find(|(id, _)| *id == key));
                if let Some((_, brush)) = cached {
                    crate::runtime::metrics::record_artwork_cache_hit();
                    layer.sprite.SetBrush(brush)?;
                    layer.surface = None;
                } else {
                    let reuse_surface = !is_new
                        && image_key.is_none()
                        && layer.surface.is_some()
                        && layer.surface_size == desired_surface_size;
                    let surface = if reuse_surface {
                        layer.surface.as_ref().unwrap().clone()
                    } else {
                        let t_surf = profile::start();
                        let s = self.device.graphics.CreateDrawingSurface(
                            windows::Foundation::Size {
                                Width: desired_surface_size.0 as f32,
                                Height: desired_surface_size.1 as f32,
                            },
                            DirectXPixelFormat::B8G8R8A8UIntNormalized,
                            DirectXAlphaMode::Premultiplied,
                        )?;
                        profile::finish(Op::SurfaceCreate, t_surf);
                        s
                    };
                    let t_draw = profile::start();
                    let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
                    let mut p = POINT::default();
                    // SAFETY: one outstanding draw per device, always ended even on paint errors.
                    let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut p)? };
                    let result = paint(
                        &dc,
                        &mut self.device,
                        p,
                        desired_surface_size,
                        self.dpi,
                        &item.ink,
                    );
                    drop(dc);
                    // SAFETY: pairs the successful BeginDraw above.
                    unsafe {
                        interop.EndDraw()?;
                    }
                    result?;
                    if !reuse_surface {
                        let brush = self.c.CreateSurfaceBrushWithSurface(&surface)?;
                        layer.sprite.SetBrush(&brush)?;
                        if let Some(key) = image_key {
                            if self.covers.len() >= 4 {
                                self.covers.remove(0);
                            }
                            self.covers.push((key, brush));
                            layer.surface = None;
                        } else {
                            layer.surface = Some(surface);
                        }
                    }
                    profile::finish(Op::LayerDraw, t_draw);
                }
                layer.ink = item.ink;
                layer.surface_size = desired_surface_size;
                layer.dpi = self.dpi;
            }

            // Apply transforms & element-aware motion continuity:
            let anim_now = Instant::now();
            if is_new {
                layer.sprite.SetSize(visual_size)?;
                layer.visual_size = Some(visual_size);
                layer.offset = Some(target_pos);
                layer.opacity = item.opacity;
                layer.pos_track = None;
                layer.size_track = None;
                if animate_transitions && mode_changed && !item.id.is_shared_motion() {
                    // Newly entering secondary layer reveals cleanly without fading shared content.
                    let slide_y = 4.0 * self.dpi;
                    let t_anim = profile::start();
                    animation::animate_reveal_in(&self.c, &layer.sprite, target_pos, slide_y, 160)?;
                    profile::finish(Op::AnimCreate, t_anim);
                    layer.pos_track = Some(animation::Track3 {
                        from: Vector3 {
                            y: target_pos.y + slide_y,
                            ..target_pos
                        },
                        to: target_pos,
                        start: anim_now,
                        duration_ms: 160,
                        gen: self.motion_gen,
                    });
                } else {
                    animation::snap_layer(&layer.sprite, target_pos, visual_size, item.opacity)?;
                }
            } else {
                // Retained layer! Sample actual in-flight position/size on rapid reversal
                // instead of restarting from the previous target.
                let prev_target_pos = layer.offset.unwrap_or(target_pos);
                let prev_target_sz = layer.visual_size.unwrap_or(visual_size);
                let pos_changed = (prev_target_pos.x - target_pos.x).abs() >= 0.25
                    || (prev_target_pos.y - target_pos.y).abs() >= 0.25;
                let sz_changed = (prev_target_sz.x - visual_size.x).abs() >= 0.25
                    || (prev_target_sz.y - visual_size.y).abs() >= 0.25;

                if pos_changed {
                    changed = true;
                    let cur_pos = layer
                        .pos_track
                        .as_ref()
                        .filter(|tr| tr.gen <= self.motion_gen)
                        .map(|tr| tr.current(anim_now))
                        .unwrap_or(prev_target_pos);
                    if animate_transitions && item.id.is_shared_motion() {
                        let t_anim = profile::start();
                        animation::animate_offset(
                            &self.c,
                            &layer.sprite,
                            cur_pos,
                            target_pos,
                            220,
                        )?;
                        profile::finish(Op::AnimCreate, t_anim);
                        layer.pos_track = Some(animation::Track3 {
                            from: cur_pos,
                            to: target_pos,
                            start: anim_now,
                            duration_ms: 220,
                            gen: self.motion_gen,
                        });
                    } else {
                        let _ = layer.sprite.StopAnimation(&HSTRING::from("Offset"));
                        layer.sprite.SetOffset(target_pos)?;
                        layer.pos_track = None;
                    }
                    layer.offset = Some(target_pos);
                }

                if sz_changed {
                    changed = true;
                    let cur_sz = layer
                        .size_track
                        .as_ref()
                        .filter(|tr| tr.gen <= self.motion_gen)
                        .map(|tr| tr.current(anim_now))
                        .unwrap_or(prev_target_sz);
                    if animate_transitions && item.id.animates_size() {
                        animation::animate_size(&self.c, &layer.sprite, cur_sz, visual_size, 220)?;
                        layer.size_track = Some(animation::Track2 {
                            from: cur_sz,
                            to: visual_size,
                            start: anim_now,
                            duration_ms: 220,
                            gen: self.motion_gen,
                        });
                    } else {
                        let _ = layer.sprite.StopAnimation(&HSTRING::from("Size"));
                        layer.sprite.SetSize(visual_size)?;
                        layer.size_track = None;
                    }
                    layer.visual_size = Some(visual_size);
                }

                if (layer.opacity - item.opacity).abs() > 0.005 {
                    changed = true;
                    let _ = layer.sprite.StopAnimation(&HSTRING::from("Opacity"));
                    layer.sprite.SetOpacity(item.opacity)?;
                    layer.opacity = item.opacity;
                }
            }

            prev_sprite = Some(layer.sprite.clone());
            next_layers.push(layer);
        }

        // Detach any layers no longer present in the active scene.
        for (_, old_layer) in existing {
            changed = true;
            children.Remove(&old_layer.sprite)?;
        }

        self.layers = next_layers;
        Ok(changed)
    }
}

fn color_f((r, g, b, a): Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    }
}

fn paint(
    dc: &ID2D1DeviceContext,
    device: &mut Device,
    p: POINT,
    (w, h): (i32, i32),
    dpi: f32,
    ink: &Ink,
) -> Result<()> {
    let bounds = D2D_RECT_F {
        left: p.x as f32,
        top: p.y as f32,
        right: (p.x + w) as f32,
        bottom: (p.y + h) as f32,
    };
    // SAFETY: the context is inside BeginDraw. Buffers and COM references live through each synchronous call.
    unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.Clear(None);
        let brush = |c: Rgba| dc.CreateSolidColorBrush(&color_f(c), None);

        match ink {
            Ink::Round {
                fill,
                radius,
                border_color,
                border_width,
            } => {
                let inset = if border_color.is_some() {
                    (*border_width * 0.5).max(0.5)
                } else {
                    0.0
                };
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bounds.left + inset,
                        top: bounds.top + inset,
                        right: bounds.right - inset,
                        bottom: bounds.bottom - inset,
                    },
                    radiusX: (radius * dpi - inset).max(0.0),
                    radiusY: (radius * dpi - inset).max(0.0),
                };
                if fill.3 > 0 {
                    dc.FillRoundedRectangle(&rr, &brush(*fill)?);
                }
                if let Some(bc) = border_color {
                    if *border_width > 0.0 && bc.3 > 0 {
                        dc.DrawRoundedRectangle(&rr, &brush(*bc)?, *border_width, None);
                    }
                }
            }
            Ink::GradientTile { accent, radius } => {
                let brighten = |v: u8| ((v as f32 * 1.18).min(255.0)) as u8;
                let darken = |v: u8| ((v as f32 * 0.72).max(0.0)) as u8;
                let top = (
                    brighten(accent.0),
                    brighten(accent.1),
                    brighten(accent.2),
                    255,
                );
                let bot = (darken(accent.0), darken(accent.1), darken(accent.2), 255);
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: color_f(top),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: color_f(bot),
                    },
                ];
                let target: &ID2D1RenderTarget = dc;
                let collection = target.CreateGradientStopCollection(
                    &stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )?;
                let fill = dc.CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: Vector2 {
                            x: bounds.left,
                            y: bounds.top,
                        },
                        endPoint: Vector2 {
                            x: bounds.right,
                            y: bounds.bottom,
                        },
                    },
                    None,
                    &collection,
                )?;
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: bounds,
                        radiusX: radius * dpi,
                        radiusY: radius * dpi,
                    },
                    &fill,
                );
            }
            Ink::Text {
                text,
                size,
                weight,
                color,
                align,
                wrap,
            } => {
                let format =
                    device.get_or_create_text_format(*size * dpi, *weight, *align, *wrap)?;
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                let utf16: Vec<u16> = text.encode_utf16().collect();
                dc.DrawText(
                    &utf16,
                    &format,
                    &bounds,
                    &brush(*color)?,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            Ink::Icon(icon, c) => draw_icon(
                dc,
                &device.d2d_factory,
                &device.round_stroke,
                bounds,
                *icon,
                &brush(*c)?,
                dpi,
            )?,
            Ink::Eye | Ink::Sunset(..) => gradient(dc, bounds, ink, dpi)?,
            Ink::Image(img, _radius) => {
                crate::runtime::metrics::record_artwork_conversion();
                let mut pixels = img.rgba8.to_vec();
                for px in pixels.as_chunks_mut::<4>().0 {
                    let alpha = px[3] as u16;
                    px.swap(0, 2);
                    for v in &mut px[..3] {
                        *v = (*v as u16 * alpha / 255) as u8;
                    }
                }
                let bitmap = dc.CreateBitmap(
                    D2D_SIZE_U {
                        width: img.w,
                        height: img.h,
                    },
                    Some(pixels.as_ptr().cast()),
                    img.w * 4,
                    &D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.0,
                        dpiY: 96.0,
                        ..Default::default()
                    },
                )?;
                let side = img.w.min(img.h) as f32;
                let left = (img.w as f32 - side) * 0.5;
                let top = (img.h as f32 - side) * 0.5;
                let crop = D2D_RECT_F {
                    left,
                    top,
                    right: left + side,
                    bottom: top + side,
                };
                // Clip artwork to a clean rounded square (22% corner ratio matches 12/54 DIP and 5.5/22 DIP).
                let corner_r = (bounds.right - bounds.left) * 0.22;
                let clip_geom =
                    device
                        .d2d_factory
                        .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                            rect: bounds,
                            radiusX: corner_r,
                            radiusY: corner_r,
                        })?;
                let layer_params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: bounds,
                    geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.cast()?)),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: windows_numerics::Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                dc.PushLayer(&layer_params, None);
                dc.DrawBitmap(
                    &bitmap,
                    Some(&bounds),
                    1.0,
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    Some(&crop),
                    None,
                );
                dc.PopLayer();
                drop(std::mem::ManuallyDrop::into_inner(
                    layer_params.geometricMask,
                ));
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Icon {
    Volume(bool),
    Pin,
    Grid,
    Settings,
    Play(bool),
    Skip(bool),
    Note,
    Clock,
    Headphones,
    Lyrics,
    Reset,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    Checkmark,
}

fn fill_triangle(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    stroke: &ID2D1StrokeStyle,
    brush: &ID2D1SolidColorBrush,
    pts: [Vector2; 3],
    corner_stroke: f32,
) -> Result<()> {
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(pts[1]);
        sink.AddLine(pts[2]);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        dc.FillGeometry(&path, brush, None);
        if corner_stroke > 0.1 {
            dc.DrawGeometry(&path, brush, corner_stroke, stroke);
        }
    }
    Ok(())
}

fn draw_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    stroke: &ID2D1StrokeStyle,
    b: D2D_RECT_F,
    icon: Icon,
    brush: &ID2D1SolidColorBrush,
    dpi: f32,
) -> Result<()> {
    let k = ((b.right - b.left).min(b.bottom - b.top) / 24.0).min(dpi);
    let pt = |x: f32, y: f32| Vector2 {
        x: (b.left + b.right) * 0.5 + x * k,
        y: (b.top + b.bottom) * 0.5 + y * k,
    };
    // SAFETY: references are valid throughout the active surface transaction.
    unsafe {
        let line = |x1, y1, x2, y2, width: f32| {
            dc.DrawLine(pt(x1, y1), pt(x2, y2), brush, width * k, stroke)
        };
        let circle = |x, y, r: f32, sw: f32| {
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: pt(x, y),
                    radiusX: r * k,
                    radiusY: r * k,
                },
                brush,
                sw * k,
                stroke,
            )
        };
        match icon {
            Icon::Play(true) => {
                for x in [-3.8f32, 3.8f32] {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: pt(x - 1.9, -7.2).x,
                            top: pt(x - 1.9, -7.2).y,
                            right: pt(x + 1.9, 7.2).x,
                            bottom: pt(x + 1.9, 7.2).y,
                        },
                        radiusX: 1.4 * k,
                        radiusY: 1.4 * k,
                    };
                    dc.FillRoundedRectangle(&rr, brush);
                }
            }
            Icon::Play(false) => {
                fill_triangle(
                    dc,
                    factory,
                    stroke,
                    brush,
                    [pt(-4.5, -6.8), pt(6.8, 0.0), pt(-4.5, 6.8)],
                    1.6 * k,
                )?;
            }
            Icon::Skip(next) => {
                let d = if next { 1.0 } else { -1.0 };
                fill_triangle(
                    dc,
                    factory,
                    stroke,
                    brush,
                    [pt(-7.2 * d, -5.2), pt(-0.2 * d, 0.0), pt(-7.2 * d, 5.2)],
                    1.3 * k,
                )?;
                fill_triangle(
                    dc,
                    factory,
                    stroke,
                    brush,
                    [pt(0.2 * d, -5.2), pt(7.2 * d, 0.0), pt(0.2 * d, 5.2)],
                    1.3 * k,
                )?;
            }
            Icon::Volume(muted) => {
                // Rounded speaker body + cone
                let body = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: pt(-8.0, -3.0).x,
                        top: pt(-8.0, -3.0).y,
                        right: pt(-4.2, 3.0).x,
                        bottom: pt(-4.2, 3.0).y,
                    },
                    radiusX: 1.0 * k,
                    radiusY: 1.0 * k,
                };
                dc.FillRoundedRectangle(&body, brush);
                fill_triangle(
                    dc,
                    factory,
                    stroke,
                    brush,
                    [pt(-5.0, 0.0), pt(0.5, -6.0), pt(0.5, 6.0)],
                    1.2 * k,
                )?;
                if muted {
                    line(3.2, -3.0, 8.2, 3.0, 1.7);
                    line(8.2, -3.0, 3.2, 3.0, 1.7);
                } else {
                    for r in [3.4f32, 6.2f32] {
                        let path = factory.CreatePathGeometry()?;
                        let sink = path.Open()?;
                        sink.BeginFigure(pt(2.4 + r * 0.45, -r * 0.65), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: pt(2.4 + r * 0.45, r * 0.65),
                            size: D2D_SIZE_F {
                                width: r * k,
                                height: r * k,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        sink.Close()?;
                        dc.DrawGeometry(&path, brush, 1.55 * k, stroke);
                    }
                }
            }
            Icon::Grid => {
                for x in [-4.2f32, 1.2f32] {
                    for y in [-4.2f32, 1.2f32] {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: pt(x, y).x,
                                top: pt(x, y).y,
                                right: pt(x + 3.6, y + 3.6).x,
                                bottom: pt(x + 3.6, y + 3.6).y,
                            },
                            radiusX: 1.1 * k,
                            radiusY: 1.1 * k,
                        };
                        dc.FillRoundedRectangle(&rr, brush);
                    }
                }
            }
            Icon::Pin => {
                line(-4.0, -6.0, 4.0, -6.0, 1.7);
                line(-5.0, 2.0, 5.0, 2.0, 1.7);
                line(-2.2, -6.0, -3.8, 2.0, 1.7);
                line(2.2, -6.0, 3.8, 2.0, 1.7);
                line(0.0, 2.0, 0.0, 7.2, 1.7);
            }
            Icon::Settings => {
                circle(0.0, 0.0, 4.8, 1.8);
                circle(0.0, 0.0, 1.4, 1.4);
                for i in 0..8 {
                    let (sx, sy) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    line(sx * 5.0, sy * 5.0, sx * 7.2, sy * 7.2, 1.9);
                }
            }
            Icon::Clock => {
                circle(0.0, 0.0, 6.8, 1.7);
                line(0.0, 0.0, 0.0, -4.4, 1.6);
                line(0.0, 0.0, 3.4, 2.0, 1.6);
            }
            Icon::Headphones => {
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(pt(-5.6, 1.0), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: pt(5.6, 1.0),
                    size: D2D_SIZE_F {
                        width: 5.6 * k,
                        height: 5.6 * k,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                sink.Close()?;
                dc.DrawGeometry(&path, brush, 1.8 * k, stroke);
                for x in [-6.8f32, 3.4f32] {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: pt(x, 0.4).x,
                            top: pt(x, 0.4).y,
                            right: pt(x + 3.4, 6.6).x,
                            bottom: pt(x + 3.4, 6.6).y,
                        },
                        radiusX: 1.5 * k,
                        radiusY: 1.5 * k,
                    };
                    dc.FillRoundedRectangle(&rr, brush);
                }
            }
            Icon::Note => {
                line(-2.2, 4.0, -2.2, -5.0, 1.7);
                line(5.0, 2.5, 5.0, -6.5, 1.7);
                line(-2.2, -5.0, 5.0, -6.5, 2.0);
                for (cx, cy) in [(-4.2f32, 4.4f32), (3.0f32, 2.9f32)] {
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(cx, cy),
                            radiusX: 2.3 * k,
                            radiusY: 1.9 * k,
                        },
                        brush,
                    );
                }
            }
            Icon::Lyrics => {
                for (y, x2) in [(-4.8f32, 6.5f32), (0.0f32, 6.5f32), (4.8f32, 2.5f32)] {
                    line(-6.5, y, x2, y, 1.75);
                }
            }
            Icon::Reset => {
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(pt(-4.2, -4.0), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: pt(4.6, 3.4),
                    size: D2D_SIZE_F {
                        width: 5.8 * k,
                        height: 5.8 * k,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_LARGE,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                sink.Close()?;
                dc.DrawGeometry(&path, brush, 1.7 * k, stroke);
                line(-7.0, -3.5, -4.2, -4.0, 1.6);
                line(-4.2, -4.0, -3.8, -6.8, 1.6);
            }
            Icon::ChevronLeft => {
                line(2.5, -5.2, -2.8, 0.0, 1.9);
                line(-2.8, 0.0, 2.5, 5.2, 1.9);
            }
            Icon::ChevronRight => {
                line(-2.5, -5.2, 2.8, 0.0, 1.9);
                line(2.8, 0.0, -2.5, 5.2, 1.9);
            }
            Icon::ChevronDown => {
                line(-4.8, -2.2, 0.0, 2.6, 1.8);
                line(0.0, 2.6, 4.8, -2.2, 1.8);
            }
            Icon::Checkmark => {
                line(-5.0, 0.5, -1.5, 4.2, 2.0);
                line(-1.5, 4.2, 5.2, -3.8, 2.0);
            }
        }
    }
    Ok(())
}

fn gradient(dc: &ID2D1DeviceContext, b: D2D_RECT_F, ink: &Ink, dpi: f32) -> Result<()> {
    let colors = match ink {
        Ink::Sunset(true, c, _) => [(46, 20, 61), (173, 66, 71), *c],
        Ink::Sunset(false, c, _) => [(13, 36, 77), (28, 107, 158), *c],
        _ => [(5, 206, 236), (15, 142, 247), (33, 77, 255)],
    };
    let stops = [0, 1, 2].map(|i| D2D1_GRADIENT_STOP {
        position: i as f32 / 2.0,
        color: color_f(rgb(colors[i])),
    });
    let width = b.right - b.left;
    let radius = match ink {
        Ink::Eye => width * 0.5,
        Ink::Sunset(_, _, r) => (*r * dpi).min(width * 0.5),
        _ => width * 0.22,
    };
    // SAFETY: all temporary points and stops are copied by D2D in the active draw.
    unsafe {
        let target: &ID2D1RenderTarget = dc;
        let collection =
            target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let fill = dc.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 {
                    x: b.left,
                    y: b.top,
                },
                endPoint: Vector2 {
                    x: b.left,
                    y: b.bottom,
                },
            },
            None,
            &collection,
        )?;
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: b,
                radiusX: radius,
                radiusY: radius,
            },
            &fill,
        );
    }
    Ok(())
}

#[cfg(test)]
mod reveal_tests {
    use super::*;
    use crate::ui::UiState;

    fn sample_expanded_lyrics_ui(live_w: f32, live_h: f32) -> UiState {
        let mut u = UiState {
            visual_state: 3,
            active_tab: 0,
            has_media: true,
            title: "Laguna Night".into(),
            artist: "Gogo Band".into(),
            lyrics_enabled: true,
            lyrics_panel_open: true,
            lyrics_prev_line: "Previous line".into(),
            lyrics_line: "Active line of lyrics".into(),
            lyrics_next_line: "Next line".into(),
            duration_sec: 200,
            position_sec: 60,
            body_w: live_w,
            body_h: live_h,
            ..Default::default()
        };
        u.layout.ui_scale = 1.0;
        u.layout.target_body_w = 392.0;
        u.layout.target_body_h = 224.0;
        u.layout.header_mode = rect(14.0, 8.0, 108.0, 24.0);
        u.layout.header_eyes = rect(180.0, 8.0, 32.0, 24.0);
        u.layout.header_clock = rect(274.0, 8.0, 52.0, 24.0);
        u.layout.header_pin = rect(330.0, 8.0, 24.0, 24.0);
        u.layout.header_settings = rect(356.0, 8.0, 24.0, 24.0);
        u.layout.cover = rect(18.0, 44.0, 56.0, 56.0);
        u.layout.title = rect(86.0, 48.0, 286.0, 20.0);
        u.layout.subtitle_y = 70.0;
        u.layout.lyric_box = rect(18.0, 106.0, 356.0, 56.0);
        u.layout.seek_track = rect(58.0, 168.0, 276.0, 4.0);
        u.layout.time_elapsed_x = 18.0;
        u.layout.time_duration_x = 340.0;
        u.layout.time_y = 162.0;
        u.layout.time_w = 34.0;
        u.layout.play_btn = rect(180.0, 184.0, 32.0, 32.0);
        u.body_w = live_w;
        u.body_h = live_h;
        u
    }

    #[test]
    fn compact_mid_morph_suppresses_expanded_header_and_controls_while_retaining_cover_and_title() {
        let u = sample_expanded_lyrics_ui(220.0, 44.0);
        let mask = RevealMask::from_ui(&u);
        assert!(!mask.header);
        assert!(!mask.artist);
        assert!(!mask.controls);
        assert!(!mask.lyrics);

        let scene = Scene::build(&u);
        assert!(scene.0.iter().any(|it| it.id == ElementId::Cover));
        assert!(scene.0.iter().any(|it| it.id == ElementId::TrackTitle));
        assert!(!scene
            .0
            .iter()
            .any(|it| it.id == ElementId::HeaderSettingsIcon));
        assert!(!scene.0.iter().any(|it| it.id == ElementId::SeekTrack));
        assert!(!scene.0.iter().any(|it| it.id == ElementId::LyricsActive));
    }

    #[test]
    fn settled_expanded_lyrics_never_overlap_seek_track() {
        let u = sample_expanded_lyrics_ui(392.0, 224.0);
        let mask = RevealMask::from_ui(&u);
        assert!(mask.header && mask.artist && mask.controls && mask.lyrics);

        let scene = Scene::build(&u);
        let seek_y = u.layout.seek_track.y;
        let lyric_items: Vec<&Item> = scene
            .0
            .iter()
            .filter(|it| {
                matches!(
                    it.id,
                    ElementId::LyricsPrev | ElementId::LyricsActive | ElementId::LyricsNext
                )
            })
            .collect();
        assert!(!lyric_items.is_empty());
        for it in lyric_items {
            assert!(
                it.rect.y + it.rect.h <= seek_y - 5.5,
                "lyric {:?} bottom ({}) collided with seek_track.y ({})",
                it.id,
                it.rect.y + it.rect.h,
                seek_y
            );
        }
    }
}
