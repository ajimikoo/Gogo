//! Modular, reusable compositor UI primitives for Sprint R04.2.
//!
//! Designed so adding future widgets (Calendar, Weather, Clipboard, Notes, etc.)
//! requires only declarative `SceneBuilder` calls without touching Win32, Direct2D,
//! DirectWrite, or `Windows.UI.Composition` boilerplate.

use super::counters::CounterBank;
use super::d2d::{d2d_color, with_surface_dc, Rgba, TextAlign};
use crate::ui::{CoverImage, UiRect};
use std::hash::{Hash, Hasher};
use windows::{
    core::Result,
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
        Dxgi::Common::*,
    },
    UI::Composition::CompositionDrawingSurface,
};
use windows_numerics::Vector2;

// Palette constants matching `rust/src/render/native/paint.rs` and `rust/ui/island.slint`.
pub(super) const WHITE: Rgba = (255, 255, 255, 255);
pub(super) const FG_SECONDARY: Rgba = (184, 182, 194, 255);
pub(super) const FG_DIM: Rgba = (138, 137, 146, 255);
pub(super) const CTRL_BG: Rgba = (255, 255, 255, 26);

pub(super) const CTRL_BG_HC: Rgba = (24, 24, 24, 255);

pub(super) const CARD_BG_HC: Rgba = (18, 18, 18, 255);
pub(super) const TRACK_BG: Rgba = (255, 255, 255, 36);
pub(super) const TRACK_BG_HC: Rgba = (64, 64, 64, 255);
pub(super) const FOCUS_BLUE: Rgba = (57, 188, 255, 255);
pub(super) const HUD_CYAN: Rgba = (5, 206, 236, 255);
pub(super) const FOCUS_AMBER: Rgba = (255, 172, 66, 255);
pub(super) const BATTERY_GREEN: Rgba = (76, 217, 100, 255);
pub(super) const BATTERY_LOW: Rgba = (255, 82, 82, 255);
pub(super) const DARK_GLYPH: Rgba = (6, 18, 26, 255);

pub(super) const BORDER_HC: Rgba = (255, 255, 255, 220);

/// Coordinated reveal choreography group for newly appearing elements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RevealGroup {
    /// Shared element that glides continuously across states (artwork, title, artist, eyes).
    Shared,
    /// Chrome/header elements (0 ms delay).
    Chrome,
    /// Primary content (lyrics, readouts, cards — 12 ms coordinated lead).
    Primary,
    /// Controls & secondary affordances (22 ms coordinated settle).
    Controls,
}

impl RevealGroup {
    pub(super) fn delay_ms(self) -> u64 {
        match self {
            Self::Shared | Self::Chrome => 0,
            Self::Primary => 12,
            Self::Controls => 22,
        }
    }
}

/// Stable, copyable layer identity for pooled reuse and shared-element transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ElementId {
    // Shared & Idle
    MascotEye(u8),
    CompactClock,
    CompactBatteryBody,
    CompactBatteryTip,
    CompactBatteryFill,
    VisualizerBar(u8),

    // Shared Music
    Cover,
    SourceBadgeBg,
    SourceBadgeIcon,
    TrackTitle,
    TrackArtist,

    // Expanded Header
    HeaderModePill,
    HeaderModeDot(u8),
    HeaderModeText,
    HeaderModeChevron,
    HeaderClock,
    HeaderPinBg,
    HeaderPinIcon,
    HeaderSettingsBg,
    HeaderSettingsIcon,

    // Multi-session arrows
    SessionPrevBg,
    SessionPrevIcon,
    SessionNextBg,
    SessionNextIcon,

    // Lyrics
    LyricsBoxBg,
    LyricsPrev,
    LyricsActive,
    LyricsNext,

    // Seek / Music Volume
    SeekTrack,
    SeekFill,
    SeekThumb,
    TimeElapsed,
    TimeDuration,
    MusicVolMuteBg,
    MusicVolMuteIcon,
    MusicVolTrack,
    MusicVolFill,
    MusicVolThumb,
    MusicVolPct,

    // Playback Controls (5 buttons: Lyrics, Prev, Play/Pause, Next, Volume)
    PlaybackBtnBg(u8),
    PlaybackBtnIcon(u8),

    // No Media
    NoMediaTile,

    NoMediaTitle,

    // Time / Focus (Timer + Stopwatch)
    TimeCard,
    TimeSubtabTimerBg,
    TimeSubtabTimerText,
    TimeSubtabStopwatchBg,
    TimeSubtabStopwatchText,
    TimeMainDisplay,
    TimeStatusBadge,
    TimeBtnBg(u8),
    TimeBtnLabel(u8),

    // Device
    DeviceCard,
    DeviceOutputName,
    DeviceMeta,
    DeviceVolMuteIcon,

    DeviceVolPct,
    DeviceVolTrack,
    DeviceVolFill,

    // Mode Grid (supports up to 8 modes cleanly)
    ModeGridCardBg(u8),
    ModeGridTile(u8),
    ModeGridIcon(u8),
    ModeGridLabel(u8),

    ModeGridCheckIcon(u8),

    // HUD (Volume / Mute / Brightness)
    HudIcon,

    HudValue,
    HudTrack,
    HudFill,

    // Keyboard Focus Ring (always on top)
    FocusRing,
}

impl ElementId {
    pub(super) fn is_shared(self) -> bool {
        matches!(
            self,
            Self::Cover
                | Self::TrackTitle
                | Self::TrackArtist
                | Self::MascotEye(_)
                | Self::HeaderModePill
                | Self::HeaderModeDot(_)
                | Self::HeaderModeText
                | Self::HeaderClock
                | Self::HeaderPinBg
                | Self::HeaderPinIcon
                | Self::HeaderSettingsBg
                | Self::HeaderSettingsIcon
                | Self::SeekTrack
                | Self::SeekFill
                | Self::SeekThumb
                | Self::TimeElapsed
                | Self::TimeDuration
                | Self::PlaybackBtnBg(_)
                | Self::PlaybackBtnIcon(_)
        )
    }

    pub(super) fn animates_size(self) -> bool {
        matches!(
            self,
            Self::Cover | Self::SeekFill | Self::HudFill | Self::DeviceVolFill | Self::MusicVolFill
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum GlyphKind {
    Prev,
    Play,
    Pause,
    Next,
    Lyrics,
    Pin,
    Settings,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    Speaker,
    SpeakerMuted,
    Sun,

    MusicNote,
    Spotify,
    Video,
    Clock,
    Device,
    Check,
    Minus,
    Plus,
    Reset,
}

#[derive(Clone, PartialEq)]
pub(super) enum Ink {
    Solid(Rgba),
    Pill {
        fill: Rgba,
        radius: f32,
        border: Option<Rgba>,
        border_width: f32,
    },
    GradientTile {
        top: Rgba,
        bottom: Rgba,
        radius: f32,
        border: Option<Rgba>,
    },
    Text {
        text: String,
        size: f32,
        weight: u16,
        color: Rgba,
        align: TextAlign,
        wrap: bool,
    },
    Cover {
        image: Option<CoverImage>,
        accent: (u8, u8, u8),
        seed: u32,
        radius: f32,
    },
    Glyph(GlyphKind, Rgba),
}

impl Ink {
    /// Returns a deterministic 64-bit cache key for `SurfaceCache` when this `Ink`
    /// is eligible for shared cross-layer / cross-transition surface caching.
    pub(super) fn surface_cache_key(&self, px_dim: (i32, i32), dpi: f32) -> Option<u64> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        px_dim.hash(&mut h);
        ((dpi * 100.0).round() as u32).hash(&mut h);
        match self {
            Self::Solid(_) => return None,
            Self::Cover {
                accent,
                seed,
                radius,
                ..
            } => {
                5u8.hash(&mut h);
                accent.hash(&mut h);
                seed.hash(&mut h);
                radius.to_bits().hash(&mut h);
            }
            Self::Pill {
                fill,
                radius,
                border,
                border_width,
            } => {
                1u8.hash(&mut h);
                fill.hash(&mut h);
                (radius * 10.0).round().to_bits().hash(&mut h);
                border.hash(&mut h);
                (border_width * 10.0).round().to_bits().hash(&mut h);
            }
            Self::GradientTile {
                top,
                bottom,
                radius,
                border,
            } => {
                2u8.hash(&mut h);
                top.hash(&mut h);
                bottom.hash(&mut h);
                (radius * 10.0).round().to_bits().hash(&mut h);
                border.hash(&mut h);
            }
            Self::Text {
                text,
                size,
                weight,
                color,
                align,
                wrap,
            } => {
                3u8.hash(&mut h);
                text.hash(&mut h);
                (size * 10.0).round().to_bits().hash(&mut h);
                weight.hash(&mut h);
                color.hash(&mut h);
                align.hash(&mut h);
                wrap.hash(&mut h);
            }
            Self::Glyph(kind, color) => {
                4u8.hash(&mut h);
                kind.hash(&mut h);
                color.hash(&mut h);
            }
        }
        Some(h.finish())
    }
}

pub(super) struct SceneItem {
    pub id: ElementId,
    pub rect: UiRect,
    pub ink: Ink,
    pub opacity: f32,
    pub reveal: RevealGroup,
}

/// Ergonomic declarative builder for widget UI scenes.
pub(super) struct SceneBuilder {
    items: Vec<SceneItem>,
}

impl SceneBuilder {
    pub(super) fn with_capacity(cap: usize) -> Self {
        Self {
            items: Vec::with_capacity(cap),
        }
    }

    pub(super) fn finish(self) -> Vec<SceneItem> {
        self.items
    }

    pub(super) fn push(
        &mut self,
        id: ElementId,
        rect: UiRect,
        ink: Ink,
        opacity: f32,
        reveal: RevealGroup,
    ) {
        if rect.w <= 0.1 || rect.h <= 0.1 || opacity <= 0.005 {
            return;
        }
        self.items.push(SceneItem {
            id,
            rect,
            ink,
            opacity: opacity.clamp(0.0, 1.0),
            reveal,
        });
    }

    pub(super) fn solid(&mut self, id: ElementId, rect: UiRect, color: Rgba, reveal: RevealGroup) {
        self.push(id, rect, Ink::Solid(color), 1.0, reveal);
    }

    pub(super) fn pill(
        &mut self,
        id: ElementId,
        rect: UiRect,
        fill: Rgba,
        radius: f32,
        border: Option<Rgba>,
        reveal: RevealGroup,
    ) {
        self.push(
            id,
            rect,
            Ink::Pill {
                fill,
                radius,
                border,
                border_width: 1.5,
            },
            1.0,
            reveal,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn gradient_tile(
        &mut self,
        id: ElementId,
        rect: UiRect,
        top: Rgba,
        bottom: Rgba,
        radius: f32,
        border: Option<Rgba>,
        reveal: RevealGroup,
    ) {
        self.push(
            id,
            rect,
            Ink::GradientTile {
                top,
                bottom,
                radius,
                border,
            },
            1.0,
            reveal,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn text(
        &mut self,
        id: ElementId,
        rect: UiRect,
        text: impl Into<String>,
        size: f32,
        weight: u16,
        color: Rgba,
        align: TextAlign,
        wrap: bool,
        reveal: RevealGroup,
    ) {
        let s = text.into();
        if s.is_empty() {
            return;
        }
        self.push(
            id,
            rect,
            Ink::Text {
                text: s,
                size,
                weight,
                color,
                align,
                wrap,
            },
            1.0,
            reveal,
        );
    }

    pub(super) fn glyph(
        &mut self,
        id: ElementId,
        rect: UiRect,
        kind: GlyphKind,
        color: Rgba,
        reveal: RevealGroup,
    ) {
        self.push(id, rect, Ink::Glyph(kind, color), 1.0, reveal);
    }

    pub(super) fn cover(
        &mut self,
        id: ElementId,
        rect: UiRect,
        image: Option<CoverImage>,
        accent: (u8, u8, u8),
        seed: u32,
        radius: f32,
    ) {
        self.push(
            id,
            rect,
            Ink::Cover {
                image,
                accent,
                seed,
                radius,
            },
            1.0,
            RevealGroup::Shared,
        );
    }
}

// =============================================================================
// Direct2D Painting Primitives (shared between retained surfaces & offscreen capture)
// =============================================================================

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_pill_dc(
    dc: &ID2D1DeviceContext,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    fill: Rgba,
    radius: f32,
    border: Option<Rgba>,
    border_width: f32,
    dpi: f32,
) -> Result<()> {
    // SAFETY: valid D2D DeviceContext inside BeginDraw/EndDraw transaction.
    unsafe {
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        let bw = border_width * dpi;
        let inset = if border.is_some() { bw * 0.5 } else { 0.0 };
        let r = radius.min(w * 0.5).min(h * 0.5);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: ox + inset,
                top: oy + inset,
                right: ox + w - inset,
                bottom: oy + h - inset,
            },
            radiusX: r,
            radiusY: r,
        };
        if fill.3 > 0 {
            let brush = dc.CreateSolidColorBrush(&d2d_color(fill), None)?;
            dc.FillRoundedRectangle(&rr, &brush);
        }
        if let Some(bc) = border {
            let brush = dc.CreateSolidColorBrush(&d2d_color(bc), None)?;
            dc.DrawRoundedRectangle(&rr, &brush, bw, None);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_gradient_tile_dc(
    dc: &ID2D1DeviceContext,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    top: Rgba,
    bottom: Rgba,
    radius: f32,
    border: Option<Rgba>,
    dpi: f32,
) -> Result<()> {
    // SAFETY: valid D2D DeviceContext inside BeginDraw/EndDraw transaction.
    unsafe {
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: d2d_color(top),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: d2d_color(bottom),
            },
        ];
        let stop_col = ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        let brush = dc.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { x: ox, y: oy },
                endPoint: Vector2 {
                    x: ox + w * 0.35,
                    y: oy + h,
                },
            },
            None,
            &stop_col,
        )?;
        let r = radius.min(w * 0.5).min(h * 0.5);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: ox,
                top: oy,
                right: ox + w,
                bottom: oy + h,
            },
            radiusX: r,
            radiusY: r,
        };
        dc.FillRoundedRectangle(&rr, &brush);
        if let Some(bc) = border {
            let b = dc.CreateSolidColorBrush(&d2d_color(bc), None)?;
            dc.DrawRoundedRectangle(&rr, &b, 1.5 * dpi, None);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_text_dc(
    dc: &ID2D1DeviceContext,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    text: &str,
    fmt: &IDWriteTextFormat,
    color: Rgba,
) -> Result<()> {
    // SAFETY: valid D2D DeviceContext inside BeginDraw/EndDraw transaction.
    unsafe {
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let brush = dc.CreateSolidColorBrush(&d2d_color(color), None)?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        let rect = D2D_RECT_F {
            left: ox,
            top: oy,
            right: ox + w,
            bottom: oy + h,
        };
        dc.DrawText(
            &wide,
            fmt,
            &rect,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_glyph_dc(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    kind: GlyphKind,
    color: Rgba,
    dpi: f32,
) -> Result<()> {
    // SAFETY: valid D2D DeviceContext + Factory inside BeginDraw/EndDraw transaction.
    unsafe {
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        let brush = dc.CreateSolidColorBrush(&d2d_color(color), None)?;
        let cx = ox + w * 0.5;
        let cy = oy + h * 0.5;
        let s = w.min(h);
        let sw = (1.6 * dpi).max(1.2);

        let fill_tri = |p0: (f32, f32), p1: (f32, f32), p2: (f32, f32)| -> Result<()> {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(Vector2 { x: p0.0, y: p0.1 }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(Vector2 { x: p1.0, y: p1.1 });
            sink.AddLine(Vector2 { x: p2.0, y: p2.1 });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            dc.FillGeometry(&path, &brush, None);
            Ok(())
        };

        match kind {
            GlyphKind::Play => {
                fill_tri(
                    (cx - s * 0.20, cy - s * 0.28),
                    (cx + s * 0.28, cy),
                    (cx - s * 0.20, cy + s * 0.28),
                )?;
            }
            GlyphKind::Pause => {
                let bw = (s * 0.16).max(2.0);
                let bh = s * 0.54;
                let gap = s * 0.14;
                for dx in [-gap - bw, gap] {
                    dc.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: cx + dx,
                                top: cy - bh * 0.5,
                                right: cx + dx + bw,
                                bottom: cy + bh * 0.5,
                            },
                            radiusX: bw * 0.35,
                            radiusY: bw * 0.35,
                        },
                        &brush,
                    );
                }
            }
            GlyphKind::Prev | GlyphKind::Next => {
                let dir = if kind == GlyphKind::Next { 1. } else { -1. };
                for offset in [-0.15, 0.15] {
                    let x = cx + offset * s;
                    fill_tri(
                        (x - dir * s * 0.16, cy - s * 0.21),
                        (x + dir * s * 0.16, cy),
                        (x - dir * s * 0.16, cy + s * 0.21),
                    )?;
                }
            }
            GlyphKind::Lyrics => {
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx - s * 0.36,
                            top: cy - s * 0.30,
                            right: cx + s * 0.36,
                            bottom: cy + s * 0.22,
                        },
                        radiusX: sw,
                        radiusY: sw,
                    },
                    &brush,
                    sw,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx - s * 0.04,
                        y: cy + s * 0.22,
                    },
                    Vector2 {
                        x: cx - s * 0.20,
                        y: cy + s * 0.37,
                    },
                    &brush,
                    sw,
                    None,
                );
                for (i, frac) in [(0, 0.45f32), (1, 0.30)] {
                    let y = cy + (i as f32 - 0.8) * s * 0.14;
                    dc.DrawLine(
                        Vector2 {
                            x: cx - s * 0.27,
                            y,
                        },
                        Vector2 {
                            x: cx - s * 0.27 + s * frac,
                            y,
                        },
                        &brush,
                        sw,
                        None,
                    );
                }
            }
            GlyphKind::Pin => {
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            x: cx,
                            y: cy - s * 0.10,
                        },
                        radiusX: s * 0.18,
                        radiusY: s * 0.18,
                    },
                    &brush,
                    sw,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx,
                        y: cy + s * 0.08,
                    },
                    Vector2 {
                        x: cx,
                        y: cy + s * 0.30,
                    },
                    &brush,
                    sw,
                    None,
                );
            }
            GlyphKind::Settings => {
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { x: cx, y: cy },
                        radiusX: s * 0.22,
                        radiusY: s * 0.22,
                    },
                    &brush,
                    sw,
                    None,
                );
                for k in 0..6 {
                    let a = (k as f32) * std::f32::consts::PI / 3.0;
                    let (sa, ca) = a.sin_cos();
                    dc.DrawLine(
                        Vector2 {
                            x: cx + ca * s * 0.23,
                            y: cy + sa * s * 0.23,
                        },
                        Vector2 {
                            x: cx + ca * s * 0.34,
                            y: cy + sa * s * 0.34,
                        },
                        &brush,
                        sw,
                        None,
                    );
                }
            }
            GlyphKind::ChevronLeft => {
                let d = s * 0.22;
                dc.DrawLine(
                    Vector2 {
                        x: cx + d * 0.5,
                        y: cy - d,
                    },
                    Vector2 {
                        x: cx - d * 0.5,
                        y: cy,
                    },
                    &brush,
                    sw,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx - d * 0.5,
                        y: cy,
                    },
                    Vector2 {
                        x: cx + d * 0.5,
                        y: cy + d,
                    },
                    &brush,
                    sw,
                    None,
                );
            }
            GlyphKind::ChevronRight => {
                let d = s * 0.22;
                dc.DrawLine(
                    Vector2 {
                        x: cx - d * 0.5,
                        y: cy - d,
                    },
                    Vector2 {
                        x: cx + d * 0.5,
                        y: cy,
                    },
                    &brush,
                    sw,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx + d * 0.5,
                        y: cy,
                    },
                    Vector2 {
                        x: cx - d * 0.5,
                        y: cy + d,
                    },
                    &brush,
                    sw,
                    None,
                );
            }
            GlyphKind::ChevronDown => {
                let d = s * 0.18;
                dc.DrawLine(
                    Vector2 {
                        x: cx - d,
                        y: cy - d * 0.4,
                    },
                    Vector2 {
                        x: cx,
                        y: cy + d * 0.5,
                    },
                    &brush,
                    sw,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx,
                        y: cy + d * 0.5,
                    },
                    Vector2 {
                        x: cx + d,
                        y: cy - d * 0.4,
                    },
                    &brush,
                    sw,
                    None,
                );
            }
            GlyphKind::Speaker | GlyphKind::SpeakerMuted => {
                // Speaker cone + body
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: cx - s * 0.28,
                        top: cy - s * 0.12,
                        right: cx - s * 0.12,
                        bottom: cy + s * 0.12,
                    },
                    &brush,
                );
                fill_tri(
                    (cx - s * 0.14, cy),
                    (cx + s * 0.06, cy - s * 0.24),
                    (cx + s * 0.06, cy + s * 0.24),
                )?;
                if kind == GlyphKind::Speaker {
                    dc.DrawLine(
                        Vector2 {
                            x: cx + s * 0.16,
                            y: cy - s * 0.12,
                        },
                        Vector2 {
                            x: cx + s * 0.20,
                            y: cy + s * 0.12,
                        },
                        &brush,
                        sw * 0.9,
                        None,
                    );
                    dc.DrawLine(
                        Vector2 {
                            x: cx + s * 0.26,
                            y: cy - s * 0.20,
                        },
                        Vector2 {
                            x: cx + s * 0.26,
                            y: cy + s * 0.20,
                        },
                        &brush,
                        sw * 0.9,
                        None,
                    );
                } else {
                    dc.DrawLine(
                        Vector2 {
                            x: cx + s * 0.14,
                            y: cy - s * 0.14,
                        },
                        Vector2 {
                            x: cx + s * 0.30,
                            y: cy + s * 0.14,
                        },
                        &brush,
                        sw,
                        None,
                    );
                    dc.DrawLine(
                        Vector2 {
                            x: cx + s * 0.30,
                            y: cy - s * 0.14,
                        },
                        Vector2 {
                            x: cx + s * 0.14,
                            y: cy + s * 0.14,
                        },
                        &brush,
                        sw,
                        None,
                    );
                }
            }
            GlyphKind::Sun => {
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { x: cx, y: cy },
                        radiusX: s * 0.18,
                        radiusY: s * 0.18,
                    },
                    &brush,
                    sw,
                    None,
                );
                for k in 0..8 {
                    let a = (k as f32) * std::f32::consts::FRAC_PI_4;
                    let (sa, ca) = a.sin_cos();
                    dc.DrawLine(
                        Vector2 {
                            x: cx + ca * s * 0.26,
                            y: cy + sa * s * 0.26,
                        },
                        Vector2 {
                            x: cx + ca * s * 0.36,
                            y: cy + sa * s * 0.36,
                        },
                        &brush,
                        sw * 0.85,
                        None,
                    );
                }
            }
            GlyphKind::MusicNote => {
                let r = s * 0.12;
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            x: cx - s * 0.12,
                            y: cy + s * 0.20,
                        },
                        radiusX: r,
                        radiusY: r * 0.85,
                    },
                    &brush,
                );
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            x: cx + s * 0.16,
                            y: cy + s * 0.14,
                        },
                        radiusX: r,
                        radiusY: r * 0.85,
                    },
                    &brush,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx - s * 0.02,
                        y: cy + s * 0.18,
                    },
                    Vector2 {
                        x: cx - s * 0.02,
                        y: cy - s * 0.24,
                    },
                    &brush,
                    sw,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx + s * 0.26,
                        y: cy + s * 0.12,
                    },
                    Vector2 {
                        x: cx + s * 0.26,
                        y: cy - s * 0.28,
                    },
                    &brush,
                    sw,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx - s * 0.02,
                        y: cy - s * 0.24,
                    },
                    Vector2 {
                        x: cx + s * 0.26,
                        y: cy - s * 0.28,
                    },
                    &brush,
                    sw * 1.3,
                    None,
                );
            }
            GlyphKind::Spotify => {
                for (i, dy) in [-0.14f32, 0.0, 0.14f32].iter().enumerate() {
                    let half = s * (0.26 - i as f32 * 0.04);
                    dc.DrawLine(
                        Vector2 {
                            x: cx - half,
                            y: cy + s * dy,
                        },
                        Vector2 {
                            x: cx + half,
                            y: cy + s * dy + s * 0.04,
                        },
                        &brush,
                        sw,
                        None,
                    );
                }
            }
            GlyphKind::Video => {
                fill_tri(
                    (cx - s * 0.16, cy - s * 0.22),
                    (cx + s * 0.24, cy),
                    (cx - s * 0.16, cy + s * 0.22),
                )?;
            }
            GlyphKind::Clock => {
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { x: cx, y: cy },
                        radiusX: s * 0.30,
                        radiusY: s * 0.30,
                    },
                    &brush,
                    sw,
                    None,
                );
                dc.DrawLine(
                    Vector2 { x: cx, y: cy },
                    Vector2 {
                        x: cx,
                        y: cy - s * 0.18,
                    },
                    &brush,
                    sw,
                    None,
                );
                dc.DrawLine(
                    Vector2 { x: cx, y: cy },
                    Vector2 {
                        x: cx + s * 0.14,
                        y: cy + s * 0.06,
                    },
                    &brush,
                    sw,
                    None,
                );
            }
            GlyphKind::Device => {
                let rw = s * 0.54;
                let rh = s * 0.38;
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx - rw * 0.5,
                            top: cy - rh * 0.5 - s * 0.05,
                            right: cx + rw * 0.5,
                            bottom: cy + rh * 0.5 - s * 0.05,
                        },
                        radiusX: 2.0 * dpi,
                        radiusY: 2.0 * dpi,
                    },
                    &brush,
                    sw,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx - s * 0.18,
                        y: cy + rh * 0.5 + s * 0.08,
                    },
                    Vector2 {
                        x: cx + s * 0.18,
                        y: cy + rh * 0.5 + s * 0.08,
                    },
                    &brush,
                    sw,
                    None,
                );
            }
            GlyphKind::Check => {
                dc.DrawLine(
                    Vector2 {
                        x: cx - s * 0.22,
                        y: cy + s * 0.02,
                    },
                    Vector2 {
                        x: cx - s * 0.04,
                        y: cy + s * 0.20,
                    },
                    &brush,
                    sw * 1.15,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx - s * 0.04,
                        y: cy + s * 0.20,
                    },
                    Vector2 {
                        x: cx + s * 0.24,
                        y: cy - s * 0.18,
                    },
                    &brush,
                    sw * 1.15,
                    None,
                );
            }
            GlyphKind::Minus => {
                dc.DrawLine(
                    Vector2 {
                        x: cx - s * 0.24,
                        y: cy,
                    },
                    Vector2 {
                        x: cx + s * 0.24,
                        y: cy,
                    },
                    &brush,
                    sw * 1.15,
                    None,
                );
            }
            GlyphKind::Plus => {
                dc.DrawLine(
                    Vector2 {
                        x: cx - s * 0.24,
                        y: cy,
                    },
                    Vector2 {
                        x: cx + s * 0.24,
                        y: cy,
                    },
                    &brush,
                    sw * 1.15,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx,
                        y: cy - s * 0.24,
                    },
                    Vector2 {
                        x: cx,
                        y: cy + s * 0.24,
                    },
                    &brush,
                    sw * 1.15,
                    None,
                );
            }
            GlyphKind::Reset => {
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { x: cx, y: cy },
                        radiusX: s * 0.24,
                        radiusY: s * 0.24,
                    },
                    &brush,
                    sw,
                    None,
                );
                fill_tri(
                    (cx + s * 0.14, cy - s * 0.28),
                    (cx + s * 0.30, cy - s * 0.12),
                    (cx + s * 0.08, cy - s * 0.10),
                )?;
            }
        }
    }
    Ok(())
}

/// Uploads a decoded RGBA8 album cover into a `CompositionDrawingSurface` with
/// rounded corners via `D2dDrawGuard`.
pub(super) fn upload_rgba_cover_surface(
    surface: &CompositionDrawingSurface,
    cov: &CoverImage,
    counters: &CounterBank,
) -> Result<()> {
    let mut bgra = Vec::with_capacity(cov.rgba8.len());
    for px in cov.rgba8.as_chunks::<4>().0 {
        let a = px[3] as u32;
        bgra.push(((px[2] as u32 * a) / 255) as u8);
        bgra.push(((px[1] as u32 * a) / 255) as u8);
        bgra.push(((px[0] as u32 * a) / 255) as u8);
        bgra.push(px[3]);
    }
    with_surface_dc(surface, counters, |dc, ox, oy| unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.Clear(None);
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let bmp = dc.CreateBitmap(
            D2D_SIZE_U {
                width: cov.w,
                height: cov.h,
            },
            Some(bgra.as_ptr() as *const _),
            cov.w * 4,
            &props,
        )?;
        let dst = D2D_RECT_F {
            left: ox,
            top: oy,
            right: ox + cov.w as f32,
            bottom: oy + cov.h as f32,
        };
        dc.DrawBitmap(
            &bmp,
            Some(&dst),
            1.0,
            D2D1_INTERPOLATION_MODE_LINEAR,
            None,
            None,
        );
        Ok(())
    })
}

/// Render the Slint cover.slint sunset at a fixed source resolution on cache misses.
pub(super) fn procedural_cover(seed: u32, accent: (u8, u8, u8)) -> CoverImage {
    const N: u32 = 108;
    let (sky, horizon) = if seed % 2 == 1 {
        ([46., 20., 61.], [173., 66., 71.])
    } else {
        ([13., 36., 77.], [28., 107., 158.])
    };
    let base = [accent.0 as f32, accent.1 as f32, accent.2 as f32];
    let mut bytes = Vec::with_capacity((N * N * 4) as usize);
    for row in 0..N {
        let y = (row as f32 + 0.5) / N as f32;
        let (a, b, t) = if y < 0.52 {
            (sky, horizon, y / 0.52)
        } else {
            (horizon, base, (y - 0.52) / 0.48)
        };
        for col in 0..N {
            let x = (col as f32 + 0.5) / N as f32;
            let moon = (x - 0.60).hypot(y - 0.48) < 0.24;
            let hill = (x - x.clamp(-0.09, 0.79)).hypot(y - 0.95) < 0.38;
            for i in 0..3 {
                let mut v = a[i] + (b[i] - a[i]) * t;
                if moon {
                    v += ([255., 245., 214.][i] - v) * (224. / 255.);
                }
                if hill {
                    v += ([20., 15., 36.][i] - v) * (173. / 255.);
                }
                bytes.push(v.round() as u8);
            }
            bytes.push(255)
        }
    }
    CoverImage {
        w: N,
        h: N,
        hash: 0,
        rgba8: bytes.into(),
    }
}
pub(super) fn canvas_rect(u: &crate::ui::UiState, rect: UiRect, dpi: f32) -> (f32, f32, f32, f32) {
    (
        (u.body_x + rect.x) * dpi,
        (u.body_y + rect.y) * dpi,
        (rect.w * dpi).max(1.0),
        (rect.h * dpi).max(1.0),
    )
}
#[test]
fn body_relative_placement_across_modes() {
    for (state, shape, tab, lyrics, grid) in [
        (2, 0, 0, false, false),
        (2, 1, 0, false, false),
        (3, 0, 0, false, false),
        (3, 0, 0, true, false),
        (3, 0, 2, false, false),
        (3, 0, 1, false, false),
        (3, 0, 1, false, true),
    ] {
        let u = crate::ui::UiState {
            visible: true,
            visual_state: state,
            shape,
            active_tab: tab,
            lyrics_panel_open: lyrics,
            mode_grid_open: grid,
            body_x: 43.,
            body_y: 7.,
            body_w: 392.,
            body_h: 182.,
            ..Default::default()
        };
        let items = super::widgets::build_full_scene(&u);
        assert!(!items.is_empty());
        for item in items {
            for dpi in [1., 1.25, 1.5, 2.] {
                let (x, y, _, _) = canvas_rect(&u, item.rect, dpi);
                assert!((x / dpi - item.rect.x - 43.).abs() < 0.001);
                assert!((y / dpi - item.rect.y - 7.).abs() < 0.001);
            }
        }
    }
}
