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
    },
    UI::Composition::CompositionDrawingSurface,
};
use windows_numerics::Vector2;

// Laguna palette constants for the retained compositor scene.
pub(super) const WHITE: Rgba = (255, 255, 255, 255);
pub(super) const FG_SECONDARY: Rgba = (184, 182, 194, 255);
pub(super) const FG_DIM: Rgba = (138, 137, 146, 255);
pub(super) const CTRL_BG: Rgba = (255, 255, 255, 26);

pub(super) const CARD_BG_HC: Rgba = (18, 18, 18, 255);
pub(super) const TRACK_BG: Rgba = (255, 255, 255, 36);
pub(super) const TRACK_BG_HC: Rgba = (64, 64, 64, 255);
pub(super) const FOCUS_BLUE: Rgba = (10, 132, 255, 255);
pub(super) const HUD_CYAN: Rgba = FOCUS_BLUE;
pub(super) const FOCUS_AMBER: Rgba = (255, 159, 10, 255);
pub(super) const BATTERY_GREEN: Rgba = (48, 209, 88, 255);
pub(super) const BATTERY_LOW: Rgba = (255, 69, 58, 255);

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
    ClockDigits(bool),
    CompactClock,
    MiniRing,
    VisualizerBar(u8),

    // Shared Music
    Cover,
    TrackTitle,
    TrackArtist,

    // Expanded Header
    HeaderModePill,
    HeaderModeIcon,
    HeaderModeLabel,
    HeaderModeDot(u8),
    HeaderClock,
    HeaderPinIcon,
    HeaderSettingsIcon,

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
    MusicVolMuteIcon,
    MusicVolTrack,
    MusicVolFill,
    MusicVolThumb,
    MusicVolPct,

    // Playback Controls (5 buttons: Lyrics, Prev, Play/Pause, Next, Volume)
    PlaybackBtnIcon(u8),

    // No Media
    NoMediaNote,

    NoMediaTitle,

    TimeMainDisplay,
    TimeRing,
    TimeSymbol,
    TimeSessionTag,
    TimeStatusText,
    TimePreset(u8),
    TimePresetText(u8),
    SessionDot(u8),
    TimeModePill(u8),
    TimeToggleBg,
    TimeBtnLabel(u8),
    DoneAction(u8),
    DoneLabel(u8),

    // Device
    DeviceStripBg,
    BatteryRing(u8),
    BatteryIcon(u8),
    BatteryName(u8),
    BatteryValue(u8),
    ChargingBolt,
    QuickBg(u8),
    QuickIcon(u8),
    QuickLabel(u8),
    ConnectButton,
    ConnectLabel,
    BrightIcon,
    BrightTrack,
    BrightPct,
    HudDetail,
    HudBadge,
    HudStatus,
    DeviceMeta,
    DeviceVolMuteIcon,

    DeviceVolPct,
    DeviceVolTrack,

    // Mode Grid (supports up to 8 modes cleanly)
    ModeGridTile(u8),
    ModeGridIcon(u8),
    ModeGridLabel(u8),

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
                | Self::ModeGridIcon(_)
                | Self::ModeGridLabel(_)
                | Self::ModeGridTile(_)
                | Self::HeaderModePill
                | Self::HeaderModeIcon
                | Self::HeaderModeLabel
                | Self::HeaderModeDot(_)
                | Self::HeaderClock
                | Self::HeaderPinIcon
                | Self::HeaderSettingsIcon
                | Self::SeekTrack
                | Self::SeekFill
                | Self::SeekThumb
                | Self::TimeElapsed
                | Self::TimeDuration
                | Self::PlaybackBtnIcon(_)
        )
    }

    pub(super) fn animates_size(self) -> bool {
        matches!(
            self,
            Self::Cover | Self::SeekFill | Self::HudFill | Self::MusicVolFill
        )
    }

    /// Ticking/changing numeric or clock labels that should repaint in-place on a
    /// dedicated layer surface rather than polluting the shared `SurfaceCache`.
    pub(super) fn is_volatile_text(self) -> bool {
        matches!(
            self,
            Self::TimeMainDisplay
                | Self::TimeElapsed
                | Self::TimeDuration
                | Self::ClockDigits(_)
                | Self::CompactClock
                | Self::HeaderClock
                | Self::HudValue
                | Self::MusicVolPct
                | Self::DeviceVolPct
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
    Lock(bool),
    Eye(bool),
    Ring(u8),
    Settings,
    Speaker,
    SpeakerMuted,
    Sun,

    MusicNote,
    Clock,
    Bolt,
    Laptop,
    Mouse,
    Battery,
    Mic(bool),
    Caps,
    Wifi,
    Bluetooth,
    Moon,
    Device,
    Check,
    Break,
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
    SliderPill {
        track: Rgba,
        fill: Rgba,
        frac: f32,
        radius: f32,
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
            Self::SliderPill {
                track,
                fill,
                frac,
                radius,
            } => {
                6u8.hash(&mut h);
                track.hash(&mut h);
                fill.hash(&mut h);
                (frac * 1000.0).round().to_bits().hash(&mut h);
                (radius * 10.0).round().to_bits().hash(&mut h);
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
    pub(super) fn slider_pill(
        &mut self,
        id: ElementId,
        rect: UiRect,
        track: Rgba,
        fill: Rgba,
        frac: f32,
        radius: f32,
        reveal: RevealGroup,
    ) {
        self.push(
            id,
            rect,
            Ink::SliderPill {
                track,
                fill,
                frac: frac.clamp(0.0, 1.0),
                radius,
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
pub(super) fn paint_slider_pill_dc(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    track: Rgba,
    fill: Rgba,
    frac: f32,
    radius: f32,
) -> Result<()> {
    // SAFETY: valid D2D DeviceContext + Factory inside BeginDraw/EndDraw transaction.
    unsafe {
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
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
        let track_brush = dc.CreateSolidColorBrush(&d2d_color(track), None)?;
        dc.FillRoundedRectangle(&rr, &track_brush);
        let clamped = frac.clamp(0.0, 1.0);
        if clamped > 0.001 && fill.3 > 0 {
            let fill_w = (w * clamped).max(h).min(w);
            let track_geom = factory.CreateRoundedRectangleGeometry(&rr)?;
            let fill_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: ox,
                    top: oy,
                    right: ox + fill_w,
                    bottom: oy + h,
                },
                radiusX: r,
                radiusY: r,
            };
            let fill_geom = factory.CreateRoundedRectangleGeometry(&fill_rr)?;
            let clipped = factory.CreatePathGeometry()?;
            let sink = clipped.Open()?;
            track_geom.CombineWithGeometry(
                &fill_geom,
                D2D1_COMBINE_MODE_INTERSECT,
                None,
                0.25,
                &sink,
            )?;
            sink.Close()?;
            let fill_brush = dc.CreateSolidColorBrush(&d2d_color(fill), None)?;
            dc.FillGeometry(&clipped, &fill_brush, None);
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
    write: &IDWriteFactory,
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
        if text.bytes().any(|v| v.is_ascii_digit()) {
            let layout = write.CreateTextLayout(&wide, fmt, w, h)?;
            let typography = write.CreateTypography()?;
            typography.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            })?;
            layout.SetTypography(
                &typography,
                DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: wide.len() as u32,
                },
            )?;
            dc.DrawTextLayout(
                Vector2 { x: ox, y: oy },
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            return Ok(());
        }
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

        // Coordinates are centered on the source glyph's canonical vector view box.
        let point = |x: f32, y: f32| Vector2 {
            x: cx + x * s,
            y: cy + y * s,
        };
        let stroke = |points: &[(f32, f32)], width: f32| -> Result<()> {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(point(points[0].0, points[0].1), D2D1_FIGURE_BEGIN_HOLLOW);
            for &(x, y) in &points[1..] {
                sink.AddLine(point(x, y));
            }
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            dc.DrawGeometry(&path, &brush, width, None);
            Ok(())
        };
        let arc = |origin: (f32, f32), r: f32, from: f32, to: f32, width: f32| -> Result<()> {
            let points: [(f32, f32); 21] = std::array::from_fn(|i| {
                let a = (from + (to - from) * i as f32 / 20.).to_radians();
                (origin.0 + r * a.cos(), origin.1 + r * a.sin())
            });
            stroke(&points, width)
        };
        let block = |x: f32, y: f32, w: f32, h: f32, r: f32| {
            dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx + s * x,
                        top: cy + s * y,
                        right: cx + s * (x + w),
                        bottom: cy + s * (y + h),
                    },
                    radiusX: r * s,
                    radiusY: r * s,
                },
                &brush,
            );
        };
        match kind {
            GlyphKind::Laptop => {
                block(-0.37, -0.32, 0.74, 0.54, 0.07);
                block(-0.46, 0.27, 0.92, 0.1, 0.05);
            }
            GlyphKind::Mouse => {
                block(-0.29, -0.42, 0.25, 0.29, 0.12);
                block(0.04, -0.42, 0.25, 0.29, 0.12);
                block(-0.29, -0.08, 0.58, 0.52, 0.19);
            }
            GlyphKind::Battery => {
                block(-0.46, -0.24, 0.78, 0.48, 0.07);
                block(0.36, -0.12, 0.09, 0.24, 0.04);
            }
            GlyphKind::Bolt => {
                fill_tri(
                    (cx + s * 0.13, cy - s * 0.48),
                    (cx - s * 0.32, cy + s * 0.06),
                    (cx + s * 0.04, cy + s * 0.06),
                )?;
                fill_tri(
                    (cx - s * 0.13, cy + s * 0.48),
                    (cx + s * 0.32, cy - s * 0.06),
                    (cx - s * 0.04, cy - s * 0.06),
                )?;
            }
            GlyphKind::Mic(muted) => {
                block(-0.15, -0.44, 0.3, 0.54, 0.15);
                arc((0., -0.06), 0.27, 0., 180., s * 0.08)?;
                block(-0.05, 0.2, 0.1, 0.2, 0.03);
                block(-0.19, 0.36, 0.38, 0.08, 0.04);
                if muted {
                    stroke(&[(-0.41, -0.4), (0.41, 0.4)], s * 0.12)?;
                }
            }
            GlyphKind::Caps => {
                fill_tri(
                    (cx, cy - s * 0.43),
                    (cx - s * 0.44, cy),
                    (cx + s * 0.44, cy),
                )?;
                block(-0.23, -0.03, 0.46, 0.24, 0.02);
                block(-0.23, 0.28, 0.46, 0.11, 0.02);
            }
            GlyphKind::Wifi => {
                for r in [0.18, 0.4, 0.62] {
                    arc((0., 0.34), r, 226., 314., s * 0.14)?;
                }
            }
            GlyphKind::Bluetooth => stroke(
                &[
                    (-0.28, -0.24),
                    (0.26, 0.2),
                    (0., 0.41),
                    (0., -0.41),
                    (0.26, -0.2),
                    (-0.28, 0.24),
                ],
                s * 0.095,
            )?,
            GlyphKind::Moon => {
                let outer = factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
                    point: Vector2 { x: cx, y: cy },
                    radiusX: 0.40 * s,
                    radiusY: 0.40 * s,
                })?;
                let cut = factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
                    point: Vector2 {
                        x: cx + 0.19 * s,
                        y: cy - 0.12 * s,
                    },
                    radiusX: 0.35 * s,
                    radiusY: 0.35 * s,
                })?;
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                outer.CombineWithGeometry(&cut, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink)?;
                sink.Close()?;
                dc.FillGeometry(&path, &brush, None);
            }
            GlyphKind::Play => {
                fill_tri(
                    (cx - s * 0.20, cy - s * 0.28),
                    (cx + s * 0.28, cy),
                    (cx - s * 0.20, cy + s * 0.28),
                )?;
            }
            GlyphKind::Pause => {
                let bw = (s * 0.16).max(2.0);
                let bh = s * 0.58;
                let gap = s * 0.075;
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
            GlyphKind::Ring(pct) => {
                let large = s >= 60. * dpi;
                let ring_sw = if large {
                    6.0 * dpi
                } else {
                    (s * 0.095).clamp(2.0 * dpi, 3.0 * dpi)
                };
                let r = if large { 0.43 * s } else { 0.41 * s };
                let track_rgba = if color.0 == 28 && color.1 == 28 && color.2 == 30 {
                    (0, 0, 0, 26)
                } else {
                    (255, 255, 255, 26)
                };
                let track_brush = dc.CreateSolidColorBrush(&d2d_color(track_rgba), None)?;
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { x: cx, y: cy },
                        radiusX: r,
                        radiusY: r,
                    },
                    &track_brush,
                    ring_sw,
                    None,
                );
                if pct >= 100 {
                    dc.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 { x: cx, y: cy },
                            radiusX: r,
                            radiusY: r,
                        },
                        &brush,
                        ring_sw,
                        None,
                    );
                } else if pct > 0 {
                    let round_props = D2D1_STROKE_STYLE_PROPERTIES1 {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        dashCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        ..Default::default()
                    };
                    let round = factory.CreateStrokeStyle(&round_props, None)?;
                    let steps = if large { 64usize } else { 32usize };
                    let sweep = 3.6 * pct as f32;
                    let path = factory.CreatePathGeometry()?;
                    let sink = path.Open()?;
                    for i in 0..=steps {
                        let a = (-90.0 + sweep * i as f32 / steps as f32).to_radians();
                        let pt = Vector2 {
                            x: cx + r * a.cos(),
                            y: cy + r * a.sin(),
                        };
                        if i == 0 {
                            sink.BeginFigure(pt, D2D1_FIGURE_BEGIN_HOLLOW);
                        } else {
                            sink.AddLine(pt);
                        }
                    }
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    sink.Close()?;
                    dc.DrawGeometry(&path, &brush, ring_sw, &round);
                }
            }
            GlyphKind::Eye(light) => {
                let p = |x: f32, y: f32| Vector2 {
                    x: cx + x * w / 32.,
                    y: cy + y * h / 66.,
                };
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(p(-16., 0.), D2D1_FIGURE_BEGIN_FILLED);
                for (a, b, c) in [
                    (p(-16., -22.), p(-11., -33.), p(0., -33.)),
                    (p(11., -33.), p(16., -22.), p(16., 0.)),
                    (p(16., 22.), p(11., 33.), p(0., 33.)),
                    (p(-11., 33.), p(-16., 22.), p(-16., 0.)),
                ] {
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: a,
                        point2: b,
                        point3: c,
                    });
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&path, &brush, None);
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(p(-15.8, 5.), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: p(-8.8, 11.),
                    point2: p(1., 5.),
                });
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: p(10.8, -1.),
                    point2: p(15.9, 4.),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: p(15.5, 23.),
                    point2: p(10., 33.),
                    point3: p(0., 33.),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: p(-10., 33.),
                    point2: p(-15.5, 22.),
                    point3: p(-15.8, 5.),
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                let wave_rgba = if color.0 == 255 && color.1 == 159 && color.2 == 10 {
                    (255, 213, 128, color.3)
                } else if color.0 == 48 && color.1 == 209 && color.2 == 88 {
                    (167, 243, 208, color.3)
                } else if light {
                    (56, 189, 248, color.3)
                } else {
                    (164, 246, 255, color.3)
                };
                brush.SetColor(&d2d_color(wave_rgba));
                dc.FillGeometry(&path, &brush, None);
            }
            GlyphKind::Lock(locked) => {
                let lsw = (s * 0.11).max(1.5 * dpi);
                arc((0., -0.08), 0.22, 180., 360., lsw)?;
                let body = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx - s * 0.33,
                        right: cx + s * 0.33,
                        top: cy - s * 0.08,
                        bottom: cy + s * 0.40,
                    },
                    radiusX: s * 0.09,
                    radiusY: s * 0.09,
                };
                if locked {
                    dc.FillRoundedRectangle(&body, &brush)
                } else {
                    dc.DrawRoundedRectangle(&body, &brush, lsw, None)
                }
            }
            GlyphKind::Settings => {
                // An eight-tooth silhouette with a punched-out hub.
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                for (count, inner) in [(32, false), (32, true)] {
                    for i in 0..count {
                        let theta = i as f32 * std::f32::consts::TAU / count as f32;
                        let radius = if inner {
                            0.145
                        } else if i % 4 < 2 {
                            0.44
                        } else {
                            0.33
                        };
                        let pt = point(theta.cos() * radius, theta.sin() * radius);
                        if i == 0 {
                            sink.BeginFigure(pt, D2D1_FIGURE_BEGIN_FILLED);
                        } else {
                            sink.AddLine(pt);
                        }
                    }
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                }
                sink.Close()?;
                dc.FillGeometry(&path, &brush, None);
            }
            GlyphKind::Speaker | GlyphKind::SpeakerMuted => {
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(point(-0.36, -0.125), D2D1_FIGURE_BEGIN_FILLED);
                for (x, y) in [
                    (-0.21, -0.125),
                    (0.01, -0.295),
                    (0.01, 0.295),
                    (-0.21, 0.125),
                    (-0.36, 0.125),
                ] {
                    sink.AddLine(point(x, y));
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&path, &brush, None);
                if kind == GlyphKind::Speaker {
                    arc((-0.04, 0.), 0.20, -36., 36., sw * 0.86)?;
                    arc((-0.10, 0.), 0.39, -31., 31., sw * 0.86)?;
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
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: point(0., 0.),
                        radiusX: s * 0.18,
                        radiusY: s * 0.18,
                    },
                    &brush,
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
            GlyphKind::Clock => {
                let r_sw = (s * 0.095).max(1.4 * dpi);
                let round_props = D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                };
                let round = factory.CreateStrokeStyle(&round_props, None)?;
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { x: cx, y: cy },
                        radiusX: 0.39 * s,
                        radiusY: 0.39 * s,
                    },
                    &brush,
                    r_sw,
                    None,
                );
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(point(0.0, -0.21), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLine(point(0.0, 0.02));
                sink.AddLine(point(0.17, 0.11));
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                sink.Close()?;
                dc.DrawGeometry(&path, &brush, r_sw, &round);
            }
            GlyphKind::Device => {
                let band_w = (s * 0.11).max(1.8 * dpi);
                arc((0., 0.02), 0.31, 180., 360., band_w)?;
                for dx in [-0.30, 0.30] {
                    dc.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: cx + s * (dx - 0.085),
                                right: cx + s * (dx + 0.085),
                                top: cy - s * 0.02,
                                bottom: cy + s * 0.34,
                            },
                            radiusX: 0.075 * s,
                            radiusY: 0.075 * s,
                        },
                        &brush,
                    );
                }
            }
            GlyphKind::Check => {
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(point(-0.4, 0.), D2D1_FIGURE_BEGIN_FILLED);
                for (x, y) in [
                    (-0.29, -0.11),
                    (-0.1, 0.08),
                    (0.3, -0.34),
                    (0.41, -0.23),
                    (-0.1, 0.31),
                ] {
                    sink.AddLine(point(x, y));
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&path, &brush, None);
            }
            GlyphKind::Break => {
                arc((0.19, -0.02), 0.135, -90., 90., s * 0.065)?;
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx - s * 0.31,
                            right: cx + s * 0.2,
                            top: cy - s * 0.18,
                            bottom: cy + s * 0.21,
                        },
                        radiusX: s * 0.08,
                        radiusY: s * 0.08,
                    },
                    &brush,
                );
                stroke(&[(-0.35, 0.28), (0.32, 0.28)], s * 0.055)?;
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
    factory: &ID2D1Factory1,
    side: f32,
    radius: f32,
    counters: &CounterBank,
) -> Result<()> {
    with_surface_dc(surface, counters, |dc, ox, oy| {
        unsafe {
            dc.SetDpi(96., 96.);
            dc.Clear(None);
        }
        #[cfg(test)]
        super::recovery_tests::fail_once("upload")?;
        super::capture::paint_cover_bitmap_dc(dc, factory, ox, oy, side, side, cov, radius)
    })
}

/// Render the default Laguna sunset cover placeholder at a fixed source resolution on cache misses.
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
        let state_model = crate::core::model::AppState {
            visual_state: crate::core::model::VisualState::Expanded,
            ..Default::default()
        };
        let geometry =
            crate::core::layout::compute_geometry_for_state(&state_model, Default::default(), 1.);
        let u = crate::ui::UiState {
            layout: crate::ui::UiLayout::from_geometry(&geometry, 1.),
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
