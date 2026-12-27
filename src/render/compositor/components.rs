//! Modular, reusable compositor UI primitives for Sprint R04.2.
//!
//! Designed so adding future widgets (Calendar, Weather, Clipboard, Notes, etc.)
//! requires only declarative `SceneBuilder` calls without touching Win32, Direct2D,
//! DirectWrite, or `Windows.UI.Composition` boilerplate.
#![allow(dead_code)]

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
use windows_numerics::{Matrix3x2, Vector2};

// Laguna Obsidian Dark v2 palette tokens for the retained compositor scene.
pub(super) const SHELL_BLACK: Rgba = (0, 0, 0, 255);
pub(super) const SURFACE_CONTROL: Rgba = (24, 28, 38, 255); // #181C26
pub(super) const HOVER_SUBTLE: Rgba = (255, 255, 255, 18); // #FFFFFF12
pub(super) const HOVER_SUBTLE_LIGHT: Rgba = (15, 23, 42, 16);
pub(super) const FOOTER_PILL_ACTIVE: Rgba = (255, 255, 255, 26); // #FFFFFF1A
pub(super) const FOOTER_PILL_ACTIVE_LIGHT: Rgba = (15, 23, 42, 20);
pub(super) const DIVIDER_SUBTLE: Rgba = (255, 255, 255, 31); // #FFFFFF1F
pub(super) const RING_TRACK: Rgba = (255, 255, 255, 26); // #FFFFFF1A
pub(super) const RING_TRACK_LIGHT: Rgba = (15, 23, 42, 26);
pub(super) const INK_DARK: Rgba = (15, 23, 42, 255); // #0F172A

pub(super) const WHITE: Rgba = (255, 255, 255, 255);
pub(super) const FG_SECONDARY: Rgba = (148, 163, 184, 255); // #94A3B8
pub(super) const FG_MUTED: Rgba = (203, 213, 225, 255); // #CBD5E1
pub(super) const FG_DIM: Rgba = (100, 116, 139, 255); // #64748B
pub(super) const SLIDER_TRACK: Rgba = (255, 255, 255, 34); // #FFFFFF22
pub(super) const RIM_DARK: Rgba = (255, 255, 255, 28);

pub(super) const LAGUNA_BLUE: Rgba = (29, 85, 255, 255); // #1D55FF
pub(super) const LAGUNA_CYAN: Rgba = (5, 206, 236, 255); // #05CEEC
pub(super) const ICE_CYAN: Rgba = (164, 246, 255, 255); // #A4F6FF
pub(super) const ICE_CYAN_LIGHT: Rgba = (2, 132, 199, 255); // readable cyan on light skins
pub(super) const EMERALD_BREAK: Rgba = (52, 211, 153, 255); // #34D399
pub(super) const EMERALD_TAG_DARK: Rgba = (110, 231, 183, 255); // #6EE7B7
pub(super) const EMERALD_TEXT_LIGHT: Rgba = (5, 150, 105, 255);
pub(super) const SLATE_BLUE_PAUSED: Rgba = (100, 130, 180, 190);
pub(super) const SLATE_PAUSED_BAR: Rgba = (71, 85, 105, 255); // #475569
pub(super) const PIP_UPCOMING: Rgba = (255, 255, 255, 36); // #FFFFFF24
pub(super) const PIP_UPCOMING_LIGHT: Rgba = (15, 23, 42, 32);

pub(super) const CARD_BG_HC: Rgba = (18, 18, 18, 255);
pub(super) const TRACK_BG: Rgba = (136, 136, 136, 102);
pub(super) const TRACK_BG_HC: Rgba = (64, 64, 64, 255);
pub(super) const FOCUS_BLUE: Rgba = LAGUNA_CYAN;
pub(super) const HUD_CYAN: Rgba = LAGUNA_CYAN;
pub(super) const FOCUS_AMBER: Rgba = (255, 173, 54, 255);
pub(super) const POMO_AMBER: Rgba = LAGUNA_BLUE;
pub(super) const POMO_GREEN: Rgba = EMERALD_BREAK;
pub(super) const BATTERY_GREEN: Rgba = (57, 207, 128, 255);
pub(super) const BATTERY_LOW: Rgba = (255, 96, 86, 255);

pub(super) const BORDER_HC: Rgba = (255, 255, 255, 220);

/// Coordinated reveal choreography group for newly appearing elements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RevealGroup {
    /// Shared element that glides continuously across states (artwork, title, artist, eyes).
    Shared,
    /// Chrome/header elements (0 ms delay).
    Chrome,
    /// Primary content (lyrics, readouts, cards).
    Primary,
    /// Controls & secondary affordances.
    Controls,
}

impl RevealGroup {
    pub(super) fn delay_ms(self) -> u64 {
        match self {
            Self::Shared | Self::Chrome => 0,
            Self::Primary => 16,
            Self::Controls => 48,
        }
    }
}

/// Stable, copyable layer identity for pooled reuse and shared-element transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ElementId {
    // Shared & Idle
    GogoMascot,
    MascotEye(u8),
    ClockDigits(bool),
    CompactLyric,
    CompactColon,
    CompactTag,
    DualDivider,
    MiniRing,
    VisualizerBar(u8),

    // Shared Music
    Cover,
    TrackTitle,
    TrackArtist,
    SessionPill,
    SessionPrev,
    SessionNext,
    SessionLabel,

    // Expanded Header & Footer Switcher
    HeaderModeIcon,
    HeaderModeDot(u8),
    HeaderDate,
    HeaderClock,
    HeaderPinIcon,
    HeaderSettingsIcon,
    FooterPill,
    FooterIcon(u8),
    FooterLiveDot,
    ControlCenter(u8, u8),

    // Lyrics
    LyricsBoxBg,
    LyricsDivider,
    LyricsPrev,
    LyricsActive,
    LyricsNext,
    LyricsEmptyTitle,
    LyricsEmptyHint,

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
    MusicVolClose,

    // Playback Controls (5 buttons: Lyrics, Prev, Play/Pause, Next, Volume)
    PlaybackBtnIcon(u8),

    // No Media
    NoMediaNote,

    PickerHint,
    PickerMark,
    NoMediaHint,
    PendingDot,
    CallIcon,
    NoMediaTitle,

    TimeMainDisplay,
    TimeRing,
    TimeProgressTrack,
    TimeProgressFill,
    TimeDivider,
    TimeStatusDot,
    TimeSessionPip(u8),
    TimeMetaLeft,
    TimeMetaRight,
    TimeSymbol,
    TimeSessionTag,
    TimeDailyTag,
    TimeStatusText,
    TimePreset(u8),
    TimePresetText(u8),
    TimePresetUnderline,
    TimeExtend,
    TimeStepMinus,
    TimeStepPlus,
    BreakSkip,
    ResetIcon,
    TimeModePill(u8),
    TimeToggleBg,
    TimeToggleIcon,
    TimeBtnLabel(u8),
    DoneAction(u8),
    DoneLabel(u8),

    BatteryRing(u8),
    HudDetail,
    HudStatus,
    // Mode Grid (supports up to 8 modes cleanly)
    ModeGridTile(u8),
    ModeGridIcon(u8),
    ModeGridLabel(u8),

    // Quick Tasks (Revision 2 — Zero Glow, Apple HIG)
    TodayLabel(u8),
    TodayPlate(u8),
    TodayTabSelected,
    TodayIcon(u8),
    TodayComposerValue(u8),
    TaskRowCheck(u8),
    NotesTabSelected,
    NotesTabLabel(u8),
    NotesAction,
    NotesCard,
    NotesText,
    NotesPlaceholder,
    NotesStatus,
    NotesFooter,
    NotesEnable,
    NotesEnableLabel,
    NotesConsentTitle,
    NotesConsentDetail,
    NotesScroll,
    ClipboardRowBg(u8),
    ClipboardDivider(u8),
    ClipboardPreview(u8),
    ClipboardAge(u8),
    ClipboardCopy(u8),
    ClipboardDelete(u8),

    // HUD (Volume / Mute / Brightness)
    HudAvatar,
    HudAvatarContent,
    HudIcon,
    Indicator(GlyphKind),

    HudValue,
    HudTrack,
    HudFill,
    HudPct,

    // Per-button hover pill (#FFFFFF12)
    HoverPill(u8),

    // Keyboard Focus Ring (always on top)
    FocusRing,
}

impl ElementId {
    pub(super) fn is_shared(self) -> bool {
        matches!(
            self,
            Self::Cover
                | Self::HudAvatar
                | Self::HudAvatarContent
                | Self::Indicator(_)
                | Self::CallIcon
                | Self::HudStatus
                | Self::HudValue
                | Self::HudDetail
                | Self::BatteryRing(_)
                | Self::TimeRing
                | Self::TimeMainDisplay
                | Self::CompactLyric
                | Self::CompactColon
                | Self::ClockDigits(_)
                | Self::MusicVolThumb
                | Self::MusicVolTrack
                | Self::MusicVolFill
                | Self::TrackTitle
                | Self::TrackArtist
                | Self::GogoMascot
                | Self::MascotEye(_)
                | Self::ModeGridIcon(_)
                | Self::ModeGridLabel(_)
                | Self::ModeGridTile(_)
                | Self::HeaderModeIcon
                | Self::HeaderModeDot(_)
                | Self::HeaderDate
                | Self::HeaderClock
                | Self::HeaderPinIcon
                | Self::HeaderSettingsIcon
                | Self::FooterPill
                | Self::FooterIcon(_)
                | Self::FooterLiveDot
                | Self::TodayTabSelected
                | Self::NotesTabSelected
                | Self::TimePresetUnderline
                | Self::SeekTrack
                | Self::SeekFill
                | Self::SeekThumb
                | Self::TimeElapsed
                | Self::TimeDuration
                | Self::PlaybackBtnIcon(_)
                | Self::VisualizerBar(_)
        )
    }

    pub(super) fn animates_size(self) -> bool {
        matches!(
            self,
            Self::Cover
                | Self::TimeRing
                | Self::SeekFill
                | Self::HudFill
                | Self::MusicVolFill
                | Self::ControlCenter(_, 2)
        )
    }

    /// Ticking/changing numeric or clock labels that should repaint in-place on a
    /// dedicated layer surface rather than polluting the shared `SurfaceCache`.
    pub(super) fn contains_note_content(self) -> bool {
        matches!(self, Self::NotesText | Self::ClipboardPreview(_))
    }

    pub(super) fn is_volatile_text(self) -> bool {
        matches!(
            self,
            Self::TimeMainDisplay
                | Self::TimeElapsed
                | Self::TimeDuration
                | Self::ClockDigits(_)
                | Self::CompactLyric
                | Self::LyricsActive
                | Self::LyricsPrev
                | Self::LyricsNext
                | Self::HeaderDate
                | Self::HeaderClock
                | Self::HudValue
                | Self::HudPct
                | Self::MusicVolPct
                | Self::ClipboardPreview(_)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum GlyphKind {
    GogoMascot,
    Prev,
    Play,
    Pause,
    Next,
    Lyrics,
    Lock(bool),
    Eye(bool),
    Ring(u8),
    RingLaguna(u8),
    Settings,
    Speaker,
    SpeakerMuted,
    Sun,

    MusicNote,
    Close,
    Handset,
    Grid,
    Reset,
    Clock,
    Cell(u8, bool),
    ClosingRing(u8),
    Decline,
    Battery,
    Mic(bool),
    Caps,
    Device,
    Check,
    Break,
    Calendar,
    PickerMusic,
    PickerFocus,
    PickerNotes,
    PickerControlCenter,
    Wifi,
    Bluetooth,
    ChevronBack,
    ChevronLeft,
    ChevronRight,
    Headphones,
    PowerBolt,
    Gear,
    MeetingCamera,
    Flag,
    Notes,
    Copy,
    Plus,
    Minus,
    ReturnArrow,
    CheckCircle,
    TaskRing { pct: u8, track_alpha: u8 },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ComposerField {
    pub text: String,
    pub placeholder: String,
    pub active: bool,
    pub caret: usize,
    pub selected: bool,
    pub size: f32,
    pub scale: f32,
    pub placeholder_color: Rgba,
    pub accent: Rgba,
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
        tracking: f32,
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
    NoteText(crate::ui::note_layout::NoteText, Rgba),
    ComposerField(ComposerField, Rgba),
}

impl Ink {
    pub(super) fn retained_id(&self, id: ElementId) -> ElementId {
        use GlyphKind::*;
        match (id, self) {
            (ElementId::HudIcon, Self::Glyph(kind, _)) => ElementId::Indicator(match kind {
                Mic(_) => Mic(false),
                Cell(..) => Battery,
                Play | Pause => Play,
                SpeakerMuted => Speaker,
                other => *other,
            }),
            _ => id,
        }
    }
    /// Returns a deterministic 64-bit cache key for `SurfaceCache` when this `Ink`
    /// is eligible for shared cross-layer / cross-transition surface caching.
    pub(super) fn surface_cache_key(&self, px_dim: (i32, i32), dpi: f32) -> Option<u64> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        px_dim.hash(&mut h);
        ((dpi * 100.0).round() as u32).hash(&mut h);
        match self {
            Self::Solid(_) | Self::NoteText(..) | Self::ComposerField(..) => return None,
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
                tracking,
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
                tracking.to_bits().hash(&mut h);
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
    pub(super) fn pill_bw(
        &mut self,
        id: ElementId,
        rect: UiRect,
        fill: Rgba,
        radius: f32,
        border: Option<Rgba>,
        border_width: f32,
        reveal: RevealGroup,
    ) {
        self.push(
            id,
            rect,
            Ink::Pill {
                fill,
                radius,
                border,
                border_width,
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
                tracking: 0.,
                color,
                align,
                wrap,
            },
            1.0,
            reveal,
        );
    }

    pub(super) fn track_last(&mut self, tracking: f32) {
        if let Some(SceneItem {
            ink: Ink::Text {
                tracking: value, ..
            },
            ..
        }) = self.items.last_mut()
        {
            *value = tracking;
        }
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
                startPoint: Vector2 {
                    x: ox + w * 0.1006,
                    y: oy - h * 0.0704,
                },
                endPoint: Vector2 {
                    x: ox + w * 0.8994,
                    y: oy + h * 1.0704,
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
    tracking: f32,
    color: Rgba,
) -> Result<()> {
    // SAFETY: valid D2D DeviceContext inside BeginDraw/EndDraw transaction.
    unsafe {
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let brush = dc.CreateSolidColorBrush(&d2d_color(color), None)?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        let digits = text.bytes().any(|v| v.is_ascii_digit());
        if digits || tracking != 0. {
            let layout = write.CreateTextLayout(&wide, fmt, w, h)?;
            crate::shell::geometry::apply_text_features(
                write,
                &layout,
                text,
                tracking,
                fmt.GetFontSize(),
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
pub(super) fn paint_composer_field_dc(
    write: &IDWriteFactory,
    dc: &ID2D1DeviceContext,
    ox: f32,
    oy: f32,
    dim: (i32, i32),
    field: &ComposerField,
    color: Rgba,
    dpi: f32,
) -> Result<()> {
    let scale = (field.scale * dpi).max(0.01);
    let view_w = (dim.0 as f32 / scale).max(1.);
    let view_h = (dim.1 as f32 / scale).max(1.);
    let font_size = (field.size / field.scale.max(0.01)).max(8.);
    let caret_w = 1.25;
    let caret_pad = 1.5;
    let inset_x = 2.0;
    let inner_w = (view_w - inset_x).max(1.);
    let rect = |left, top, right, bottom| D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    };
    unsafe {
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.SetTransform(&(Matrix3x2::scale(scale, scale) * Matrix3x2::translation(ox, oy)));
        dc.PushAxisAlignedClip(&rect(0., 0., view_w, view_h), D2D1_ANTIALIAS_MODE_ALIASED);
        let fmt = write.CreateTextFormat(
            windows::core::w!("Segoe UI Variable"),
            None,
            DWRITE_FONT_WEIGHT_REGULAR,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            font_size,
            windows::core::w!(""),
        )?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        let caret_x = if field.text.is_empty() {
            if !field.placeholder.is_empty() {
                let ph_x = if field.active {
                    inset_x + caret_w + 2.0
                } else {
                    inset_x
                };
                let wide: Vec<u16> = field.placeholder.encode_utf16().collect();
                let brush = dc.CreateSolidColorBrush(&d2d_color(field.placeholder_color), None)?;
                dc.DrawText(
                    &wide,
                    &fmt,
                    &rect(ph_x, 0., view_w, view_h),
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            inset_x
        } else {
            let wide: Vec<u16> = field.text.encode_utf16().collect();
            let layout = write.CreateTextLayout(&wide, &fmt, 65536., view_h)?;
            let mut text_metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut text_metrics)?;
            let text_w = text_metrics.widthIncludingTrailingWhitespace.max(0.);
            let caret_byte = field.caret.min(field.text.len());
            let mut safe_byte = caret_byte;
            while safe_byte > 0 && !field.text.is_char_boundary(safe_byte) {
                safe_byte -= 1;
            }
            let caret_utf16 = field.text[..safe_byte].encode_utf16().count() as u32;
            let mut pt_x = 0.0;
            let mut pt_y = 0.0;
            let mut hit = DWRITE_HIT_TEST_METRICS::default();
            layout.HitTestTextPosition(caret_utf16, false, &mut pt_x, &mut pt_y, &mut hit)?;
            let raw_caret_x = if safe_byte >= field.text.len() {
                text_w
            } else {
                pt_x.max(0.)
            };
            let max_visible = (inner_w - caret_w - caret_pad).max(1.);
            let scroll_x = if field.active {
                (raw_caret_x - max_visible).max(0.)
            } else {
                0.0
            };
            if field.active && field.selected {
                let sel_h = (font_size * 1.35).min((view_h - 4.).max(4.));
                let sel_top = (view_h - sel_h) * 0.5;
                let sel_brush = dc.CreateSolidColorBrush(
                    &d2d_color((field.accent.0, field.accent.1, field.accent.2, 64)),
                    None,
                )?;
                let sel_left = (inset_x - scroll_x).max(0.);
                let sel_right = (inset_x + text_w - scroll_x).clamp(sel_left, view_w);
                dc.FillRectangle(
                    &rect(sel_left, sel_top, sel_right, sel_top + sel_h),
                    &sel_brush,
                );
            }
            let brush = dc.CreateSolidColorBrush(&d2d_color(color), None)?;
            dc.DrawTextLayout(
                Vector2 {
                    x: inset_x - scroll_x,
                    y: 0.,
                },
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
            (inset_x + raw_caret_x - scroll_x).clamp(inset_x, view_w - caret_w)
        };
        if field.active {
            let caret_h = (font_size * 1.25).min((view_h - 6.).max(4.));
            let top = (view_h - caret_h) * 0.5;
            let cursor = dc.CreateSolidColorBrush(&d2d_color(field.accent), None)?;
            dc.FillRectangle(
                &rect(caret_x, top, caret_x + caret_w, top + caret_h),
                &cursor,
            );
        }
        dc.PopAxisAlignedClip();
        dc.SetTransform(&Matrix3x2::identity());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_note_dc(
    write: &IDWriteFactory,
    dc: &ID2D1DeviceContext,
    ox: f32,
    oy: f32,
    dim: (i32, i32),
    note: &crate::ui::note_layout::NoteText,
    color: Rgba,
    dpi: f32,
) -> Result<()> {
    use crate::ui::note_layout::{NoteLayout, LINE_HEIGHT};
    let scale = (note.scale * dpi).max(0.01);
    let view_h = dim.1 as f32 / scale;
    let view_w = dim.0 as f32 / scale;
    let layout = NoteLayout::new(write, &note.text, note.width)?;
    let max_scroll = layout.max_scroll(view_h);
    let scroll = note.scroll.clamp(0., max_scroll);
    let rect = |left, top, right, bottom| D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    };
    let selection = layout.selection_rects(note.selection.clone());
    let caret = note.caret.map(|byte| layout.caret_point(byte));
    unsafe {
        let text = dc.CreateSolidColorBrush(&d2d_color(color), None)?;
        let highlight = dc.CreateSolidColorBrush(&d2d_color((10, 132, 255, 88)), None)?;
        let cursor = dc.CreateSolidColorBrush(&d2d_color((10, 132, 255, 255)), None)?;
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.SetTransform(&(Matrix3x2::scale(scale, scale) * Matrix3x2::translation(ox, oy)));
        dc.PushAxisAlignedClip(&rect(0., 0., view_w, view_h), D2D1_ANTIALIAS_MODE_ALIASED);
        for area in selection {
            let top = area.top - scroll;
            dc.FillRectangle(
                &rect(
                    area.left,
                    top,
                    area.left + area.width.max(2.),
                    top + area.height,
                ),
                &highlight,
            );
        }
        dc.DrawTextLayout(
            Vector2 { x: 0., y: -scroll },
            &layout.native,
            &text,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
        );
        if let Some((x, y)) = caret {
            let x = x.clamp(0., (view_w - 1.3).max(0.));
            let y = y - scroll;
            dc.FillRectangle(&rect(x, y + 3., x + 1.3, y + LINE_HEIGHT - 3.), &cursor);
        }
        if max_scroll > 0. {
            let thumb_h = (view_h * view_h / (view_h + max_scroll))
                .max(10.)
                .min(view_h);
            let y = (view_h - thumb_h) * scroll / max_scroll;
            dc.FillRectangle(&rect(view_w - 1.5, y, view_w, y + thumb_h), &highlight);
        }
        dc.PopAxisAlignedClip();
        dc.SetTransform(&Matrix3x2::identity());
    }
    Ok(())
}

/// Shared ring sizing metrics for both D2D `GlyphKind::Ring` and compositor `ProgressRing`.
/// Returns `(large, stroke_thickness, centerline_radius)`.
pub(super) fn ring_metrics(size: f32, dpi: f32) -> (bool, f32, f32) {
    let large = size >= 60. * dpi;
    let stroke = if large { 0.075 } else { 0.125 } * size;
    let radius = 0.452 * size - stroke * 0.5;
    (large, stroke, radius)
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
        let u = s / 24.0;
        let x0 = cx - s * 0.5;
        let y0 = cy - s * 0.5;
        let p24 = |x: f32, y: f32| {
            if kind == GlyphKind::Decline {
                let k = u * std::f32::consts::FRAC_1_SQRT_2;
                Vector2 {
                    x: cx + (24. - x - y) * k,
                    y: cy + (x - y) * k,
                }
            } else {
                Vector2 {
                    x: x0 + x * u,
                    y: y0 + y * u,
                }
            }
        };
        let sw24 = (1.8 * u).max(1.25 * dpi);
        let round_props = D2D1_STROKE_STYLE_PROPERTIES1 {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            ..Default::default()
        };
        let round = factory.CreateStrokeStyle(&round_props, None)?;

        let stroke24 = |pts: &[(f32, f32)], closed: bool, width: f32| -> Result<()> {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(p24(pts[0].0, pts[0].1), D2D1_FIGURE_BEGIN_HOLLOW);
            for &(x, y) in &pts[1..] {
                sink.AddLine(p24(x, y));
            }
            sink.EndFigure(if closed {
                D2D1_FIGURE_END_CLOSED
            } else {
                D2D1_FIGURE_END_OPEN
            });
            sink.Close()?;
            dc.DrawGeometry(&path, &brush, width, &round);
            Ok(())
        };
        let arc24 = |cx24: f32,
                     cy24: f32,
                     r24: f32,
                     from_deg: f32,
                     to_deg: f32,
                     width: f32|
         -> Result<()> {
            let pts: [(f32, f32); 29] = std::array::from_fn(|i| {
                let a = (from_deg + (to_deg - from_deg) * i as f32 / 28.0).to_radians();
                (cx24 + r24 * a.cos(), cy24 + r24 * a.sin())
            });
            stroke24(&pts, false, width)
        };
        let quad24 = |p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), width: f32| -> Result<()> {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(p24(p0.0, p0.1), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: p24(p1.0, p1.1),
                point2: p24(p2.0, p2.1),
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            dc.DrawGeometry(&path, &brush, width, &round);
            Ok(())
        };
        match kind {
            GlyphKind::GogoMascot => {
                // Faithful vector port of assets/logo.svg (viewBox 256x256):
                // Organic droplet body with curved top tuft, #05CEEC -> #1D55FF gradient,
                // two bright white oval eyes with #A4F6FF lower water-ripple tint.
                let k = s / 256.0;
                let pm = |x: f32, y: f32| Vector2 {
                    x: x0 + x * k,
                    y: y0 + y * k,
                };
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: d2d_color(LAGUNA_CYAN),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: d2d_color(LAGUNA_BLUE),
                    },
                ];
                let stop_col = ID2D1RenderTarget::CreateGradientStopCollection(
                    dc,
                    &stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )?;
                let grad = dc.CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: pm(256.0 * 0.28, 0.0),
                        endPoint: pm(256.0 * 0.70, 256.0),
                    },
                    None,
                    &stop_col,
                )?;
                let body = factory.CreatePathGeometry()?;
                let sink = body.Open()?;
                sink.BeginFigure(pm(128.0, 230.0), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pm(61.0, 230.0),
                    point2: pm(13.0, 218.0),
                    point3: pm(13.0, 157.0),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pm(13.0, 113.0),
                    point2: pm(40.0, 80.0),
                    point3: pm(79.0, 65.0),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pm(89.0, 61.0),
                    point2: pm(94.0, 52.0),
                    point3: pm(106.0, 43.0),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pm(130.0, 23.0),
                    point2: pm(164.0, 18.0),
                    point3: pm(190.0, 28.0),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pm(196.0, 30.0),
                    point2: pm(196.0, 36.0),
                    point3: pm(189.0, 38.0),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pm(171.0, 43.0),
                    point2: pm(158.0, 53.0),
                    point3: pm(156.0, 64.0),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pm(203.0, 71.0),
                    point2: pm(243.0, 106.0),
                    point3: pm(243.0, 157.0),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pm(243.0, 218.0),
                    point2: pm(195.0, 230.0),
                    point3: pm(128.0, 230.0),
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&body, &grad, None);

                let white_brush = dc.CreateSolidColorBrush(&d2d_color(WHITE), None)?;
                let ripple_brush = dc.CreateSolidColorBrush(&d2d_color(ICE_CYAN), None)?;
                for ex in [89.0f32, 167.0] {
                    let ey = 148.0f32;
                    let pe = |dx: f32, dy: f32| pm(ex + dx, ey + dy);
                    let eye = factory.CreatePathGeometry()?;
                    let es = eye.Open()?;
                    es.BeginFigure(pe(-16.0, 0.0), D2D1_FIGURE_BEGIN_FILLED);
                    es.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pe(-16.0, -22.0),
                        point2: pe(-11.0, -33.0),
                        point3: pe(0.0, -33.0),
                    });
                    es.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pe(11.0, -33.0),
                        point2: pe(16.0, -22.0),
                        point3: pe(16.0, 0.0),
                    });
                    es.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pe(16.0, 22.0),
                        point2: pe(11.0, 33.0),
                        point3: pe(0.0, 33.0),
                    });
                    es.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pe(-11.0, 33.0),
                        point2: pe(-16.0, 22.0),
                        point3: pe(-16.0, 0.0),
                    });
                    es.EndFigure(D2D1_FIGURE_END_CLOSED);
                    es.Close()?;
                    dc.FillGeometry(&eye, &white_brush, None);

                    // Lower water-ripple tint (#A4F6FF)
                    let ripple = factory.CreatePathGeometry()?;
                    let rs = ripple.Open()?;
                    rs.BeginFigure(pe(-15.8, 5.0), D2D1_FIGURE_BEGIN_FILLED);
                    rs.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: pe(-8.8, 11.0),
                        point2: pe(1.0, 5.0),
                    });
                    rs.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: pe(10.8, -1.0),
                        point2: pe(15.9, 4.0),
                    });
                    rs.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pe(15.5, 23.0),
                        point2: pe(10.0, 33.0),
                        point3: pe(0.0, 33.0),
                    });
                    rs.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pe(-10.0, 33.0),
                        point2: pe(-15.5, 22.0),
                        point3: pe(-15.8, 5.0),
                    });
                    rs.EndFigure(D2D1_FIGURE_END_CLOSED);
                    rs.Close()?;
                    dc.FillGeometry(&ripple, &ripple_brush, None);
                }
            }
            GlyphKind::ClosingRing(lit) => {
                // Focus Section 03 closing ring: 4 outer curved arcs (arcInner = 0.80 -> stroke = 0.10 * s,
                // centerline radius = 0.45 * s) starting at -84°, 6°, 96°, 186° with 78° sweep (12° gaps),
                // plus centered 12×11 checkmark (stroke 2.4 scaled by s / 38).
                let ring_sw = 0.10 * s;
                let r = 0.45 * s;
                let flat_props = D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_FLAT,
                    endCap: D2D1_CAP_STYLE_FLAT,
                    dashCap: D2D1_CAP_STYLE_FLAT,
                    lineJoin: D2D1_LINE_JOIN_MITER,
                    ..Default::default()
                };
                let flat = factory.CreateStrokeStyle(&flat_props, None)?;
                let lum = 0.2126 * (color.0 as f32 / 255.)
                    + 0.7152 * (color.1 as f32 / 255.)
                    + 0.0722 * (color.2 as f32 / 255.);
                let unlit_rgba: Rgba = if lum > 0.45 {
                    (255, 255, 255, 36)
                } else {
                    (0, 0, 0, 31)
                };
                let unlit_brush = dc.CreateSolidColorBrush(&d2d_color(unlit_rgba), None)?;
                let lit_count = lit.min(4);
                let steps = 20usize;
                for (seg, start_deg) in [-84.0f32, 6.0, 96.0, 186.0].into_iter().enumerate() {
                    let path = factory.CreatePathGeometry()?;
                    let sink = path.Open()?;
                    for i in 0..=steps {
                        let a = (start_deg + 78.0 * i as f32 / steps as f32).to_radians();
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
                    let seg_brush = if (seg as u8) < lit_count {
                        &brush
                    } else {
                        &unlit_brush
                    };
                    dc.DrawGeometry(&path, seg_brush, ring_sw, &flat);
                }
                let k = s / 38.0;
                let ox_chk = cx - 6.0 * k;
                let oy_chk = cy - 5.5 * k;
                let chk_path = factory.CreatePathGeometry()?;
                let sink = chk_path.Open()?;
                sink.BeginFigure(
                    Vector2 {
                        x: ox_chk + 1.2 * k,
                        y: oy_chk + 5.8 * k,
                    },
                    D2D1_FIGURE_BEGIN_HOLLOW,
                );
                sink.AddLine(Vector2 {
                    x: ox_chk + 4.5 * k,
                    y: oy_chk + 9.2 * k,
                });
                sink.AddLine(Vector2 {
                    x: ox_chk + 10.8 * k,
                    y: oy_chk + 1.8 * k,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                sink.Close()?;
                dc.DrawGeometry(&chk_path, &brush, 2.4 * k, &round);
            }
            GlyphKind::Battery => {
                // M2 6H20V18H2ZM23 10V14M5 9V15
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x0 + 2.0 * u,
                            top: y0 + 6.0 * u,
                            right: x0 + 20.0 * u,
                            bottom: y0 + 18.0 * u,
                        },
                        radiusX: 2.2 * u,
                        radiusY: 2.2 * u,
                    },
                    &brush,
                    sw24,
                    &round,
                );
                stroke24(&[(23.0, 10.0), (23.0, 14.0)], false, sw24)?;
                stroke24(&[(5.5, 9.0), (5.5, 15.0)], false, sw24)?;
            }
            GlyphKind::Cell(pct, charging) => {
                let k = (w / 28.).min(h / 18.);
                let at = |x: f32, y: f32| Vector2 {
                    x: cx + (x - 14.) * k,
                    y: cy + (y - 9.) * k,
                };
                let rr = |x: f32, y: f32, width: f32, height: f32, r: f32| {
                    let a = at(x, y);
                    let b = at(x + width, y + height);
                    D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: a.x,
                            top: a.y,
                            right: b.x,
                            bottom: b.y,
                        },
                        radiusX: r * k,
                        radiusY: r * k,
                    }
                };
                brush.SetOpacity(0.65);
                dc.DrawRoundedRectangle(&rr(1., 2., 23., 14., 4.), &brush, 1.5 * k, None);
                brush.SetOpacity(1.);
                dc.DrawLine(at(26., 7.), at(26., 11.), &brush, 2. * k, &round);
                let tint = if charging {
                    (57, 207, 128, 255)
                } else if pct <= 20 {
                    (255, 96, 86, 255)
                } else {
                    color
                };
                brush.SetColor(&d2d_color(tint));
                dc.FillRoundedRectangle(
                    &rr(3., 4., (19. * pct as f32 / 100.).max(2.), 10., 2.),
                    &brush,
                );
                if !charging {
                    return Ok(());
                }
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(at(14., 1.), D2D1_FIGURE_BEGIN_FILLED);
                for (x, y) in [(8., 10.), (12., 10.), (11., 17.), (17., 7.), (13., 7.)] {
                    sink.AddLine(at(x, y));
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                brush.SetColor(&d2d_color((84, 239, 150, 255)));
                dc.FillGeometry(&path, &brush, None);
                brush.SetColor(&d2d_color((19, 44, 32, 255)));
                dc.DrawGeometry(&path, &brush, k, None);
            }
            GlyphKind::Mic(muted) => {
                let sw24 = 1.9 * u;
                // M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0ZM5 10a7 7 0 0 0 14 0M12 17V22
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x0 + 9.0 * u,
                            top: y0 + 2.0 * u,
                            right: x0 + 15.0 * u,
                            bottom: y0 + 14.0 * u,
                        },
                        radiusX: 3.0 * u,
                        radiusY: 3.0 * u,
                    },
                    &brush,
                    sw24,
                    &round,
                );
                arc24(12.0, 10.0, 7.0, 0.0, 180.0, sw24)?;
                stroke24(&[(12.0, 17.0), (12.0, 22.0)], false, sw24)?;
                if muted {
                    stroke24(&[(3.0, 3.0), (21.0, 21.0)], false, sw24)?;
                }
            }
            GlyphKind::Caps => {
                // M12 3L2 14H8V17H16V14H22ZM8 21H16
                stroke24(
                    &[
                        (12.0, 3.0),
                        (2.0, 14.0),
                        (8.0, 14.0),
                        (8.0, 17.0),
                        (16.0, 17.0),
                        (16.0, 14.0),
                        (22.0, 14.0),
                    ],
                    true,
                    sw24,
                )?;
                stroke24(&[(8.0, 21.0), (16.0, 21.0)], false, sw24)?;
            }
            GlyphKind::Play => {
                // M6 3Q5 2 5 5V19Q5 22 7 21L21 13Q23 12 21 11Z
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(p24(6.0, 3.0), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: p24(5.0, 2.0),
                    point2: p24(5.0, 5.0),
                });
                sink.AddLine(p24(5.0, 19.0));
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: p24(5.0, 22.0),
                    point2: p24(7.0, 21.0),
                });
                sink.AddLine(p24(21.0, 13.0));
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: p24(23.0, 12.0),
                    point2: p24(21.0, 11.0),
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&path, &brush, None);
                dc.DrawGeometry(&path, &brush, 0.6 * u, &round);
            }
            GlyphKind::Pause => {
                // M5.5 5..9.7 & 14.3..18.5, y 3.8..20.2, r 1.2
                for (l, r) in [(5.5, 9.7), (14.3, 18.5)] {
                    dc.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: x0 + l * u,
                                top: y0 + 3.8 * u,
                                right: x0 + r * u,
                                bottom: y0 + 20.2 * u,
                            },
                            radiusX: 1.2 * u,
                            radiusY: 1.2 * u,
                        },
                        &brush,
                    );
                }
            }
            GlyphKind::Prev | GlyphKind::Next => {
                // M2 6Q2 4.5 3.4 5.4L12 10.8V6Q12 4.5 13.4 5.4L22.4 11.1Q23.8 12 22.4 12.9L13.4 18.6Q12 19.5 12 18V13.2L3.4 18.6Q2 19.5 2 18Z
                let m = |x: f32, y: f32| {
                    let mx = if kind == GlyphKind::Prev { 24.0 - x } else { x };
                    p24(mx, y)
                };
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(m(2.0, 6.0), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: m(2.0, 4.5),
                    point2: m(3.4, 5.4),
                });
                sink.AddLine(m(12.0, 10.8));
                sink.AddLine(m(12.0, 6.0));
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: m(12.0, 4.5),
                    point2: m(13.4, 5.4),
                });
                sink.AddLine(m(22.4, 11.1));
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: m(23.8, 12.0),
                    point2: m(22.4, 12.9),
                });
                sink.AddLine(m(13.4, 18.6));
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: m(12.0, 19.5),
                    point2: m(12.0, 18.0),
                });
                sink.AddLine(m(12.0, 13.2));
                sink.AddLine(m(3.4, 18.6));
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: m(2.0, 19.5),
                    point2: m(2.0, 18.0),
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&path, &brush, None);
                dc.DrawGeometry(&path, &brush, 0.6 * u, &round);
            }
            GlyphKind::Lyrics => {
                // M3 4H21V17H11L6 21V17H3Z M7 9H17M7 13H13
                stroke24(
                    &[
                        (3.0, 4.0),
                        (21.0, 4.0),
                        (21.0, 17.0),
                        (11.0, 17.0),
                        (6.0, 21.0),
                        (6.0, 17.0),
                        (3.0, 17.0),
                    ],
                    true,
                    sw24,
                )?;
                stroke24(&[(7.0, 9.0), (17.0, 9.0)], false, sw24)?;
                stroke24(&[(7.0, 13.0), (13.0, 13.0)], false, sw24)?;
            }
            GlyphKind::Close => {
                stroke24(&[(5.0, 5.0), (19.0, 19.0)], false, sw24)?;
                stroke24(&[(5.0, 19.0), (19.0, 5.0)], false, sw24)?;
            }
            GlyphKind::Ring(pct) | GlyphKind::RingLaguna(pct) => {
                let (large, ring_sw, r) = ring_metrics(s, dpi);
                let is_laguna = matches!(kind, GlyphKind::RingLaguna(_));
                let track_rgba = (255, 255, 255, 26);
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
                let stroke_brush: ID2D1Brush = if is_laguna {
                    let stops = [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: d2d_color(LAGUNA_BLUE),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: d2d_color(LAGUNA_CYAN),
                        },
                    ];
                    let stop_col = ID2D1RenderTarget::CreateGradientStopCollection(
                        dc,
                        &stops,
                        D2D1_GAMMA_2_2,
                        D2D1_EXTEND_MODE_CLAMP,
                    )?;
                    dc.CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: Vector2 { x: cx, y: cy - r },
                            endPoint: Vector2 {
                                x: cx + r,
                                y: cy + r,
                            },
                        },
                        None,
                        &stop_col,
                    )?
                    .into()
                } else {
                    brush.clone().into()
                };
                if pct >= 100 {
                    dc.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 { x: cx, y: cy },
                            radiusX: r,
                            radiusY: r,
                        },
                        &stroke_brush,
                        ring_sw,
                        None,
                    );
                } else if pct > 0 {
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
                    dc.DrawGeometry(&path, &stroke_brush, ring_sw, &round);
                }
            }
            GlyphKind::Eye(_) => {}
            GlyphKind::Lock(locked) => {
                // pin: M6 10H18V21H6Z M8 10V7A4 4 0 0 1 16 7V10M12 14V17
                // free: same without V10 on right leg
                stroke24(
                    &[(6.0, 10.0), (18.0, 10.0), (18.0, 21.0), (6.0, 21.0)],
                    true,
                    sw24,
                )?;
                stroke24(&[(8.0, 10.0), (8.0, 7.0)], false, sw24)?;
                arc24(12.0, 7.0, 4.0, 180.0, 360.0, sw24)?;
                if locked {
                    stroke24(&[(16.0, 7.0), (16.0, 10.0)], false, sw24)?;
                }
                stroke24(&[(12.0, 14.0), (12.0, 17.0)], false, sw24)?;
            }
            GlyphKind::Settings => {
                // M3 7H7M13 7H21M3 17H11M17 17H21 + circles (10,7) r=3 and (14,17) r=3
                stroke24(&[(3.0, 7.0), (7.0, 7.0)], false, sw24)?;
                stroke24(&[(13.0, 7.0), (21.0, 7.0)], false, sw24)?;
                stroke24(&[(3.0, 17.0), (11.0, 17.0)], false, sw24)?;
                stroke24(&[(17.0, 17.0), (21.0, 17.0)], false, sw24)?;
                for (cx24, cy24) in [(10.0, 7.0), (14.0, 17.0)] {
                    dc.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: p24(cx24, cy24),
                            radiusX: 3.0 * u,
                            radiusY: 3.0 * u,
                        },
                        &brush,
                        sw24,
                        &round,
                    );
                }
            }
            GlyphKind::Speaker | GlyphKind::SpeakerMuted => {
                // M3 9H7L12 5V19L7 15H3Z M16 8Q20 12 16 16M19 5Q26 12 19 19
                stroke24(
                    &[
                        (3.0, 9.0),
                        (7.0, 9.0),
                        (12.0, 5.0),
                        (12.0, 19.0),
                        (7.0, 15.0),
                        (3.0, 15.0),
                    ],
                    true,
                    sw24,
                )?;
                if kind == GlyphKind::Speaker {
                    quad24((16.0, 8.0), (20.0, 12.0), (16.0, 16.0), sw24)?;
                    quad24((19.0, 5.0), (26.0, 12.0), (19.0, 19.0), sw24)?;
                } else {
                    stroke24(&[(16.0, 9.0), (21.5, 15.0)], false, sw24)?;
                    stroke24(&[(21.5, 9.0), (16.0, 15.0)], false, sw24)?;
                }
            }
            GlyphKind::Sun => {
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: p24(12.0, 12.0),
                        radiusX: 4.5 * u,
                        radiusY: 4.5 * u,
                    },
                    &brush,
                    sw24,
                    &round,
                );
                for k in 0..8 {
                    let a = (k as f32) * std::f32::consts::FRAC_PI_4;
                    let (sa, ca) = a.sin_cos();
                    stroke24(
                        &[
                            (12.0 + ca * 7.2, 12.0 + sa * 7.2),
                            (12.0 + ca * 9.8, 12.0 + sa * 9.8),
                        ],
                        false,
                        sw24,
                    )?;
                }
            }
            GlyphKind::MusicNote => {
                // M10 17V6L20 4V15 + ellipses (6.5,17) and (16.5,15) rx=3.5 ry=2.8
                stroke24(
                    &[(10.0, 17.0), (10.0, 6.0), (20.0, 4.0), (20.0, 15.0)],
                    false,
                    sw24,
                )?;
                for (cx24, cy24) in [(6.5, 17.0), (16.5, 15.0)] {
                    dc.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: p24(cx24, cy24),
                            radiusX: 3.5 * u,
                            radiusY: 2.8 * u,
                        },
                        &brush,
                        sw24,
                        &round,
                    );
                }
            }
            GlyphKind::Grid => {
                for (gx, gy) in [(3.0, 3.0), (13.0, 3.0), (3.0, 13.0), (13.0, 13.0)] {
                    dc.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: x0 + gx * u,
                                top: y0 + gy * u,
                                right: x0 + (gx + 8.0) * u,
                                bottom: y0 + (gy + 8.0) * u,
                            },
                            radiusX: 2.0 * u,
                            radiusY: 2.0 * u,
                        },
                        &brush,
                        sw24,
                        &round,
                    );
                }
            }
            GlyphKind::Handset | GlyphKind::Decline => {
                // M3 4L7 3L10 8L8 10Q9 14 14 16L16 14L21 17L20 21Q5 20 3 4Z
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(p24(3.0, 4.0), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLine(p24(7.0, 3.0));
                sink.AddLine(p24(10.0, 8.0));
                sink.AddLine(p24(8.0, 10.0));
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: p24(9.0, 14.0),
                    point2: p24(14.0, 16.0),
                });
                sink.AddLine(p24(16.0, 14.0));
                sink.AddLine(p24(21.0, 17.0));
                sink.AddLine(p24(20.0, 21.0));
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: p24(5.0, 20.0),
                    point2: p24(3.0, 4.0),
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.DrawGeometry(&path, &brush, sw24, &round);
            }
            GlyphKind::Reset => {
                // M4 10a8 8 0 1 1 1 7M4 4V10H10
                arc24(11.8, 11.7, 8.0, 192.0, 498.0, sw24)?;
                stroke24(&[(4.0, 4.0), (4.0, 10.0), (10.0, 10.0)], false, sw24)?;
            }
            GlyphKind::Clock => {
                // M12 5a8 8 0 1 0 .01 0M10 2H14M12 9V13L15 15
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: p24(12.0, 13.0),
                        radiusX: 8.0 * u,
                        radiusY: 8.0 * u,
                    },
                    &brush,
                    sw24,
                    &round,
                );
                stroke24(&[(10.0, 2.0), (14.0, 2.0)], false, sw24)?;
                stroke24(&[(12.0, 9.0), (12.0, 13.0), (15.0, 15.0)], false, sw24)?;
            }
            GlyphKind::Device => {
                // Bluetooth: M5 6L17 17L11 22V2L17 7L5 18
                stroke24(
                    &[
                        (5.0, 6.0),
                        (17.0, 17.0),
                        (11.0, 22.0),
                        (11.0, 2.0),
                        (17.0, 7.0),
                        (5.0, 18.0),
                    ],
                    false,
                    sw24,
                )?;
            }
            GlyphKind::Check => {
                // M4 12L10 18L20 6
                stroke24(&[(4.0, 12.0), (10.0, 18.0), (20.0, 6.0)], false, sw24)?;
            }
            GlyphKind::Break => {
                // M3 10H17V15Q17 20 11 20H9Q3 20 3 15ZM17 11H19a3 3 0 0 1 0 6H17M7 3Q5 5 7 7M12 3Q10 5 12 7
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(p24(3.0, 10.0), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLine(p24(17.0, 10.0));
                sink.AddLine(p24(17.0, 15.0));
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: p24(17.0, 20.0),
                    point2: p24(11.0, 20.0),
                });
                sink.AddLine(p24(9.0, 20.0));
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: p24(3.0, 20.0),
                    point2: p24(3.0, 15.0),
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.DrawGeometry(&path, &brush, sw24, &round);
                stroke24(&[(17.0, 11.0), (19.0, 11.0)], false, sw24)?;
                arc24(19.0, 14.0, 3.0, -90.0, 90.0, sw24)?;
                stroke24(&[(19.0, 17.0), (17.0, 17.0)], false, sw24)?;
                quad24((7.0, 3.0), (5.0, 5.0), (7.0, 7.0), sw24)?;
                quad24((12.0, 3.0), (10.0, 5.0), (12.0, 7.0), sw24)?;
            }
            GlyphKind::Notes => {
                let outline = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: p24(4., 4.).x,
                        top: p24(4., 4.).y,
                        right: p24(20., 20.).x,
                        bottom: p24(20., 20.).y,
                    },
                    radiusX: 3. * u,
                    radiusY: 3. * u,
                };
                dc.DrawRoundedRectangle(&outline, &brush, sw24, None);
                stroke24(&[(8., 10.), (16., 10.)], false, sw24)?;
                stroke24(&[(8., 14.), (13., 14.)], false, sw24)?;
            }
            GlyphKind::Copy => {
                let copy = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: p24(8., 8.).x,
                        top: p24(8., 8.).y,
                        right: p24(21., 21.).x,
                        bottom: p24(21., 21.).y,
                    },
                    radiusX: 2.5 * u,
                    radiusY: 2.5 * u,
                };
                dc.DrawRoundedRectangle(&copy, &brush, sw24, None);
                stroke24(
                    &[
                        (4., 16.),
                        (3., 14.),
                        (3., 5.),
                        (5., 3.),
                        (14., 3.),
                        (16., 4.),
                    ],
                    false,
                    sw24,
                )?;
            }
            GlyphKind::PickerMusic => {
                let sw = 1.45 * u;
                for (x, y) in [(7.5, 18.), (15., 16.)] {
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: p24(x, y),
                            radiusX: 2.3 * u,
                            radiusY: 1.7 * u,
                        },
                        &brush,
                    );
                }
                stroke24(&[(9., 18.), (9., 8.), (17., 5.8), (17., 16.)], false, sw)?;
                stroke24(&[(9., 10.7), (17., 8.5)], false, sw)?;
            }
            GlyphKind::PickerFocus => {
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: p24(12., 12.),
                        radiusX: 8.25 * u,
                        radiusY: 8.25 * u,
                    },
                    &brush,
                    1.45 * u,
                    None,
                );
                stroke24(&[(12., 4.), (12., 12.), (20., 12.)], false, 1.45 * u)?;
            }
            GlyphKind::PickerNotes => {
                let sw = u;
                stroke24(
                    &[(2.5, 2.5), (21.5, 2.5), (21.5, 21.5), (2.5, 21.5)],
                    true,
                    sw,
                )?;
                for y in [7.25, 12., 16.75] {
                    stroke24(&[(2.5, y), (21.5, y)], false, sw)?;
                }
            }
            GlyphKind::PickerControlCenter => {
                for (y, knob) in [(7., 9.), (17., 15.)] {
                    stroke24(&[(3., y), (knob - 2.5, y)], false, 1.45 * u)?;
                    stroke24(&[(knob + 2.5, y), (21., y)], false, 1.45 * u)?;
                    dc.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: p24(knob, y),
                            radiusX: 2.5 * u,
                            radiusY: 2.5 * u,
                        },
                        &brush,
                        1.45 * u,
                        None,
                    );
                }
            }
            GlyphKind::Wifi => {
                for radius in [7., 11., 15.] {
                    arc24(12., 20., radius, 230., 310., 1.4 * u)?;
                }
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: p24(12., 18.),
                        radiusX: 1.6 * u,
                        radiusY: 1.6 * u,
                    },
                    &brush,
                );
            }
            GlyphKind::Bluetooth => {
                stroke24(&[(12., 2.), (17., 7.), (6., 17.)], false, 1.5 * u)?;
                stroke24(
                    &[(6., 7.), (17., 17.), (12., 22.), (12., 2.)],
                    false,
                    1.5 * u,
                )?;
            }
            GlyphKind::ChevronBack | GlyphKind::ChevronLeft => {
                stroke24(&[(15., 5.), (8., 12.), (15., 19.)], false, 1.8 * u)?;
            }
            GlyphKind::ChevronRight => {
                stroke24(&[(9., 5.), (16., 12.), (9., 19.)], false, 1.8 * u)?;
            }
            GlyphKind::Minus => {
                let sw = (1.9 * u).max(1.25 * dpi);
                stroke24(&[(5.5, 12.0), (18.5, 12.0)], false, sw)?;
            }
            GlyphKind::Headphones => {
                arc24(12., 12., 7.5, 180., 360., 1.5 * u)?;
                for x in [4.5, 19.5] {
                    let inner = if x < 12. { x + 3. } else { x - 3. };
                    stroke24(
                        &[(x, 12.), (x, 19.), (inner, 19.), (inner, 13.), (x, 13.)],
                        false,
                        1.5 * u,
                    )?;
                }
            }
            GlyphKind::PowerBolt => {
                stroke24(
                    &[
                        (12., 2.),
                        (6., 13.),
                        (11., 13.),
                        (8., 22.),
                        (19., 10.),
                        (13., 10.),
                        (17., 2.),
                    ],
                    true,
                    1.35 * u,
                )?;
            }
            GlyphKind::Gear => {
                let points: Vec<_> = (0..32)
                    .map(|i| {
                        let angle = (i as f32 - 0.5) * std::f32::consts::TAU / 32.;
                        let radius = if i % 4 < 2 { 10. } else { 7.3 };
                        (12. + radius * angle.cos(), 12. + radius * angle.sin())
                    })
                    .collect();
                stroke24(&points, true, 1.5 * u)?;
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: p24(12., 12.),
                        radiusX: 3.3 * u,
                        radiusY: 3.3 * u,
                    },
                    &brush,
                    1.5 * u,
                    None,
                );
            }
            GlyphKind::MeetingCamera => {
                let rect = |left, top, right, bottom| D2D_RECT_F {
                    left: p24(left, top).x,
                    top: p24(left, top).y,
                    right: p24(right, bottom).x,
                    bottom: p24(right, bottom).y,
                };
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: rect(2., 5., 16., 19.),
                        radiusX: 2. * u,
                        radiusY: 2. * u,
                    },
                    &brush,
                );
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                use windows::Win32::Graphics::Direct2D::Common::{
                    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
                };
                sink.BeginFigure(p24(17., 9.), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLine(p24(23., 6.));
                sink.AddLine(p24(23., 18.));
                sink.AddLine(p24(17., 15.));
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&path, &brush, None);
            }
            GlyphKind::Flag => {
                stroke24(&[(5., 21.), (5., 3.)], false, 1.6 * u)?;
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: p24(5., 3.).x,
                            top: p24(5., 3.).y,
                            right: p24(20., 13.).x,
                            bottom: p24(20., 13.).y,
                        },
                        radiusX: 1.7 * u,
                        radiusY: 1.7 * u,
                    },
                    &brush,
                );
            }
            GlyphKind::Calendar => {
                let sw = u.max(dpi);
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: p24(2., 4.).x,
                            top: p24(2., 4.).y,
                            right: p24(22., 22.).x,
                            bottom: p24(22., 22.).y,
                        },
                        radiusX: 4. * u,
                        radiusY: 4. * u,
                    },
                    &brush,
                    sw,
                    None,
                );
                stroke24(&[(2., 10.), (22., 10.)], false, sw)?;
                stroke24(&[(7., 2.), (7., 6.)], false, 1.5 * sw)?;
                stroke24(&[(17., 2.), (17., 6.)], false, 1.5 * sw)?;
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: p24(7., 13.).x,
                        top: p24(7., 13.).y,
                        right: p24(11., 17.).x,
                        bottom: p24(11., 17.).y,
                    },
                    &brush,
                );
            }
            GlyphKind::Plus => {
                let sw = (1.9 * u).max(1.25 * dpi);
                stroke24(&[(12.0, 5.0), (12.0, 19.0)], false, sw)?;
                stroke24(&[(5.0, 12.0), (19.0, 12.0)], false, sw)?;
            }
            GlyphKind::ReturnArrow => {
                let sw = (1.9 * u).max(1.2 * dpi);
                stroke24(&[(18.5, 6.0), (18.5, 14.0), (5.5, 14.0)], false, sw)?;
                stroke24(&[(9.5, 10.0), (5.5, 14.0), (9.5, 18.0)], false, sw)?;
            }
            GlyphKind::CheckCircle => {
                // Solid green circle with crisp white checkmark — ZERO outer halo glow.
                let r = s * 0.5;
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { x: cx, y: cy },
                        radiusX: r,
                        radiusY: r,
                    },
                    &brush,
                );
                let lum = 0.2126 * (color.0 as f32 / 255.)
                    + 0.7152 * (color.1 as f32 / 255.)
                    + 0.0722 * (color.2 as f32 / 255.);
                let check_rgba = if lum > 0.45 { (12, 12, 14, 255) } else { WHITE };
                let white_brush = dc.CreateSolidColorBrush(&d2d_color(check_rgba), None)?;
                let check_sw = (2.15 * u).max(1.35 * dpi);
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(p24(7.2, 12.3), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLine(p24(10.5, 15.6));
                sink.AddLine(p24(16.9, 8.8));
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                sink.Close()?;
                dc.DrawGeometry(&path, &white_brush, check_sw, &round);
            }
            GlyphKind::TaskRing { pct, track_alpha } => {
                // Monochrome circular progress ring (21 DIP outer, 2.5 DIP stroke).
                let ring_sw = (2.5 / 21.0) * s;
                let r = (s * 0.5 - ring_sw * 0.5).max(1.0);
                let track_rgba = (color.0, color.1, color.2, track_alpha);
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
                    let steps = 40usize;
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
