//! Retained shared-element content layer manager for Sprint R04.1 (`--renderer compositor`).
//!
//! Scoped strictly to the R04.1 experiment surface:
//! - Idle Notch & Idle Capsule (Laguna mascot eyes / compact clock + battery)
//! - Compact Music (artwork, title/compact lyric, solid-brush visualizer bars)
//! - Expanded Music (header, shared artwork, title/artist, session arrows, solid-brush
//!   seek bar, elapsed/duration readouts, playback controls, lyrics lines)
//! - Safe minimal fallback for non-ported views (Time, Device, Mode Grid, HUD, No Media)
//!   so `--click-test`, `--perf-audit`, and `--motion-benchmark` never fail or crash.
//!
//! Solid elements use pure `CompositionColorBrush` (zero D2D `BeginDraw`/`EndDraw`).
//! Text, glyphs, and artwork use cached `CompositionDrawingSurface`s repainted only on
//! content/size/DPI change, with a 4-entry LRU `CompositionSurfaceBrush` cache for covers.

use super::counters::CounterBank;
use crate::ui::{
    format_media_time, format_remaining_time,
    view_model::{lyric_status, visual_state},
    CoverImage, UiRect, UiState,
};
use std::collections::HashMap;
use windows::{
    core::{w, Interface, Result, HSTRING},
    Foundation::Size,
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Win32::{
        Foundation::POINT,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::*,
        },
        System::WinRT::Composition::ICompositionDrawingSurfaceInterop,
    },
    UI::{Color, Composition::*},
};
use windows_numerics::{Vector2, Vector3};

const TICKS_PER_MS: i64 = 10_000;

type Rgba = (u8, u8, u8, u8);

const WHITE: Rgba = (255, 255, 255, 255);
const FG_SECONDARY: Rgba = (184, 182, 194, 255);
const FG_DIM: Rgba = (138, 137, 146, 255);
const CTRL_BG: Rgba = (255, 255, 255, 26);
const CTRL_BG_HC: Rgba = (20, 20, 20, 255);
const TRACK_BG: Rgba = (255, 255, 255, 36);
const TRACK_BG_HC: Rgba = (64, 64, 64, 255);
const FOCUS_BLUE: Rgba = (57, 188, 255, 255);
const HUD_CYAN: Rgba = (5, 206, 236, 255);
const FOCUS_AMBER: Rgba = (255, 172, 66, 255);
const DARK_GLYPH: Rgba = (6, 18, 26, 255);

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ElementId {
    Cover,
    TrackTitle,
    TrackArtist,
    MascotEye(u8),
    CompactClock,
    CompactBatteryTrack,
    CompactBatteryFill,
    VisualizerBar(u8),
    HeaderModePill,
    HeaderModeText,
    HeaderClock,
    HeaderPinBg,
    HeaderPinIcon,
    HeaderSettingsIcon,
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
    PlaybackBtnBg(u8),
    PlaybackBtnIcon(u8),
    FallbackTitle,
    FallbackDetail,
    FallbackBarTrack,
    FallbackBarFill,
    FocusRing,
}

impl ElementId {
    fn is_shared(self) -> bool {
        matches!(
            self,
            Self::Cover
                | Self::TrackTitle
                | Self::TrackArtist
                | Self::MascotEye(_)
                | Self::HeaderModePill
                | Self::HeaderModeText
                | Self::HeaderClock
                | Self::HeaderPinBg
                | Self::HeaderPinIcon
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

    fn animates_size(self) -> bool {
        matches!(self, Self::Cover)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GlyphKind {
    Prev,
    Play,
    Pause,
    Next,
    Lyrics,
    Pin,
    Settings,
    ChevronLeft,
    ChevronRight,
}

#[derive(Clone, PartialEq)]
enum Ink {
    Solid(Rgba),
    Pill {
        fill: Rgba,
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
    Cover(Option<CoverImage>, (u8, u8, u8)),
    Glyph(GlyphKind, Rgba),
}

struct SceneItem {
    id: ElementId,
    rect: UiRect,
    ink: Ink,
    opacity: f32,
}

struct RetainedLayer {
    id: ElementId,
    sprite: SpriteVisual,
    surface: Option<CompositionDrawingSurface>,
    surface_size: (i32, i32),
    color_brush: Option<CompositionColorBrush>,
    ink: Ink,
    dpi: f32,
    offset: Vector3,
    size: Vector2,
    opacity: f32,
}

pub(super) struct ContentScene {
    layers: Vec<RetainedLayer>,
    cover_lru: Vec<(u64, CompositionSurfaceBrush)>,
    text_formats: HashMap<TextFormatKey, IDWriteTextFormat>,
}

impl ContentScene {
    pub(super) fn new() -> Self {
        Self {
            layers: Vec::with_capacity(28),
            cover_lru: Vec::with_capacity(4),
            text_formats: HashMap::with_capacity(16),
        }
    }

    pub(super) fn clear(&mut self, container: &ContainerVisual) -> Result<()> {
        container.Children()?.RemoveAll()?;
        self.layers.clear();
        self.cover_lru.clear();
        Ok(())
    }

    pub(super) fn layer_count(&self) -> usize {
        self.layers.len()
    }

    fn text_format(
        &mut self,
        write: &IDWriteFactory,
        size_px: f32,
        weight: u16,
        align: TextAlign,
        wrap: bool,
    ) -> Result<IDWriteTextFormat> {
        let key = TextFormatKey {
            size_tenths: (size_px.clamp(4.0, 120.0) * 10.0).round() as u16,
            weight,
            align,
            wrap,
        };
        if let Some(fmt) = self.text_formats.get(&key) {
            return Ok(fmt.clone());
        }
        if self.text_formats.len() >= 48 {
            self.text_formats.clear();
        }
        let dw_weight = match weight {
            700.. => DWRITE_FONT_WEIGHT_BOLD,
            600..=699 => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            500..=599 => DWRITE_FONT_WEIGHT_MEDIUM,
            _ => DWRITE_FONT_WEIGHT_NORMAL,
        };
        // SAFETY: `write` is owned by `Device` for the lifetime of the call.
        let fmt = unsafe {
            let f = write.CreateTextFormat(
                w!("Segoe UI"),
                None,
                dw_weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                key.size_tenths as f32 * 0.1,
                w!("en-us"),
            )?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            f.SetTextAlignment(match align {
                TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            let sign = write.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &sign,
            )?;
            f
        };
        self.text_formats.insert(key, fmt.clone());
        Ok(fmt)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn sync(
        &mut self,
        c: &Compositor,
        container: &ContainerVisual,
        graphics: &CompositionGraphicsDevice,
        d2d_factory: &ID2D1Factory1,
        write: &IDWriteFactory,
        ui: &UiState,
        dpi: f32,
        animate_ms: u64,
        counters: &CounterBank,
    ) -> Result<bool> {
        CounterBank::inc(&counters.layer_sync_calls);
        let items = build_scene(ui);

        let mut old_by_id: HashMap<ElementId, RetainedLayer> =
            HashMap::with_capacity(self.layers.len());
        for layer in self.layers.drain(..) {
            old_by_id.insert(layer.id, layer);
        }

        let easing = if animate_ms > 0 {
            Some(c.CreateCubicBezierEasingFunction(
                Vector2 { x: 0.22, y: 1.0 },
                Vector2 { x: 0.36, y: 1.0 },
            )?)
        } else {
            None
        };
        let span_ticks = (animate_ms.max(1) as i64) * TICKS_PER_MS;

        let children = container.Children()?;
        let mut new_layers = Vec::with_capacity(items.len());
        let mut any_changed = false;

        for item in items {
            let ox = (ui.body_x + item.rect.x) * dpi;
            let oy = (ui.body_y + item.rect.y) * dpi;
            let w_px = (item.rect.w * dpi).max(1.0);
            let h_px = (item.rect.h * dpi).max(1.0);
            let target_off = Vector3 {
                x: ox,
                y: oy,
                z: 0.0,
            };
            let target_sz = Vector2 { x: w_px, y: h_px };
            let px_dim = (w_px.round() as i32, h_px.round() as i32);

            if let Some(mut existing) = old_by_id.remove(&item.id) {
                let ink_changed = existing.ink != item.ink || (existing.dpi - dpi).abs() > 0.01;
                let needs_repaint = ink_changed
                    || (!item.id.animates_size()
                        && !matches!(item.ink, Ink::Solid(_))
                        && existing.surface_size != px_dim);

                if needs_repaint {
                    self.apply_ink(
                        c,
                        graphics,
                        d2d_factory,
                        write,
                        &mut existing,
                        &item.ink,
                        px_dim,
                        dpi,
                        counters,
                    )?;
                    existing.ink = item.ink;
                    existing.dpi = dpi;
                    any_changed = true;
                }

                let moved = (existing.offset.x - target_off.x).abs() > 0.25
                    || (existing.offset.y - target_off.y).abs() > 0.25;
                if moved {
                    if let Some(ref ease) = easing {
                        if item.id.is_shared() {
                            let anim = c.CreateVector3KeyFrameAnimation()?;
                            anim.InsertKeyFrame(0.0, existing.offset)?;
                            anim.InsertKeyFrameWithEasingFunction(1.0, target_off, ease)?;
                            let mut dur = anim.Duration()?;
                            dur.duration = span_ticks;
                            anim.SetDuration(dur)?;
                            existing.sprite.SetOffset(target_off)?;
                            existing
                                .sprite
                                .StartAnimation(&HSTRING::from("Offset"), &anim)?;
                            CounterBank::inc(&counters.animation_creations);
                        } else {
                            let _ = existing.sprite.StopAnimation(&HSTRING::from("Offset"));
                            existing.sprite.SetOffset(target_off)?;
                        }
                    } else {
                        let _ = existing.sprite.StopAnimation(&HSTRING::from("Offset"));
                        existing.sprite.SetOffset(target_off)?;
                    }
                    existing.offset = target_off;
                    any_changed = true;
                }

                let resized = (existing.size.x - target_sz.x).abs() > 0.25
                    || (existing.size.y - target_sz.y).abs() > 0.25;
                if resized {
                    if let Some(ref ease) = easing {
                        if item.id.animates_size() {
                            let anim = c.CreateVector2KeyFrameAnimation()?;
                            anim.InsertKeyFrame(0.0, existing.size)?;
                            anim.InsertKeyFrameWithEasingFunction(1.0, target_sz, ease)?;
                            let mut dur = anim.Duration()?;
                            dur.duration = span_ticks;
                            anim.SetDuration(dur)?;
                            existing.sprite.SetSize(target_sz)?;
                            existing
                                .sprite
                                .StartAnimation(&HSTRING::from("Size"), &anim)?;
                            CounterBank::inc(&counters.animation_creations);
                        } else {
                            let _ = existing.sprite.StopAnimation(&HSTRING::from("Size"));
                            existing.sprite.SetSize(target_sz)?;
                        }
                    } else {
                        let _ = existing.sprite.StopAnimation(&HSTRING::from("Size"));
                        existing.sprite.SetSize(target_sz)?;
                    }
                    existing.size = target_sz;
                    any_changed = true;
                }

                if (existing.opacity - item.opacity).abs() > 0.01 {
                    let _ = existing.sprite.StopAnimation(&HSTRING::from("Opacity"));
                    existing.sprite.SetOpacity(item.opacity)?;
                    existing.opacity = item.opacity;
                    any_changed = true;
                }

                new_layers.push(existing);
            } else {
                let sprite = c.CreateSpriteVisual()?;
                sprite.SetOffset(target_off)?;
                sprite.SetSize(target_sz)?;
                let mut layer = RetainedLayer {
                    id: item.id,
                    sprite,
                    surface: None,
                    surface_size: (0, 0),
                    color_brush: None,
                    ink: item.ink.clone(),
                    dpi,
                    offset: target_off,
                    size: target_sz,
                    opacity: item.opacity,
                };
                self.apply_ink(
                    c,
                    graphics,
                    d2d_factory,
                    write,
                    &mut layer,
                    &item.ink,
                    px_dim,
                    dpi,
                    counters,
                )?;
                children.InsertAtTop(&layer.sprite)?;
                if let Some(ref ease) = easing {
                    let anim = c.CreateScalarKeyFrameAnimation()?;
                    anim.InsertKeyFrame(0.0, 0.0)?;
                    anim.InsertKeyFrameWithEasingFunction(1.0, item.opacity, ease)?;
                    let mut dur = anim.Duration()?;
                    dur.duration = (animate_ms.clamp(1, 180) as i64) * TICKS_PER_MS;
                    anim.SetDuration(dur)?;
                    layer.sprite.SetOpacity(item.opacity)?;
                    layer
                        .sprite
                        .StartAnimation(&HSTRING::from("Opacity"), &anim)?;
                    CounterBank::inc(&counters.animation_creations);
                } else {
                    layer.sprite.SetOpacity(item.opacity)?;
                }
                any_changed = true;
                new_layers.push(layer);
            }
        }

        // Remove obsolete visuals that are no longer in the active scene.
        for (_, obsolete) in old_by_id {
            let _ = children.Remove(&obsolete.sprite);
            any_changed = true;
        }

        self.layers = new_layers;
        Ok(any_changed)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_ink(
        &mut self,
        c: &Compositor,
        graphics: &CompositionGraphicsDevice,
        d2d_factory: &ID2D1Factory1,
        write: &IDWriteFactory,
        layer: &mut RetainedLayer,
        ink: &Ink,
        px_dim: (i32, i32),
        dpi: f32,
        counters: &CounterBank,
    ) -> Result<()> {
        match ink {
            Ink::Solid(rgba) => {
                let col = Color {
                    A: rgba.3,
                    R: rgba.0,
                    G: rgba.1,
                    B: rgba.2,
                };
                if let Some(ref brush) = layer.color_brush {
                    brush.SetColor(col)?;
                } else {
                    let brush = c.CreateColorBrushWithColor(col)?;
                    layer.sprite.SetBrush(&brush)?;
                    layer.color_brush = Some(brush);
                }
                layer.surface = None;
                layer.surface_size = (0, 0);
                Ok(())
            }
            Ink::Cover(cover_opt, accent) => {
                if let Some(cov) = cover_opt.as_ref().filter(|cv| cv.is_valid()) {
                    if let Some(pos) = self.cover_lru.iter().position(|(h, _)| *h == cov.hash) {
                        let entry = self.cover_lru.remove(pos);
                        layer.sprite.SetBrush(&entry.1)?;
                        self.cover_lru.push(entry);
                        CounterBank::inc(&counters.surface_reuses);
                        crate::runtime::metrics::record_artwork_cache_hit();
                        return Ok(());
                    }
                    let surface = graphics.CreateDrawingSurface(
                        Size {
                            Width: cov.w as f32,
                            Height: cov.h as f32,
                        },
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        DirectXAlphaMode::Premultiplied,
                    )?;
                    CounterBank::inc(&counters.surface_creations);
                    upload_rgba_cover(&surface, cov, counters)?;
                    let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
                    brush.SetStretch(CompositionStretch::UniformToFill)?;
                    brush.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
                    layer.sprite.SetBrush(&brush)?;
                    if self.cover_lru.len() >= 4 {
                        self.cover_lru.remove(0);
                    }
                    self.cover_lru.push((cov.hash, brush));
                    crate::runtime::metrics::record_artwork_conversion();
                    return Ok(());
                }
                // Placeholder cover when no bitmap is present.
                let col = Color {
                    A: 255,
                    R: accent.0,
                    G: accent.1,
                    B: accent.2,
                };
                if let Some(ref brush) = layer.color_brush {
                    brush.SetColor(col)?;
                } else {
                    let brush = c.CreateColorBrushWithColor(col)?;
                    layer.sprite.SetBrush(&brush)?;
                    layer.color_brush = Some(brush);
                }
                Ok(())
            }
            Ink::Pill {
                fill,
                radius,
                border,
            } => {
                let surface = ensure_layer_surface(c, graphics, layer, px_dim, counters)?;
                paint_pill_surface(
                    &surface,
                    px_dim,
                    *fill,
                    *radius * dpi,
                    *border,
                    dpi,
                    counters,
                )
            }
            Ink::Text {
                text,
                size,
                weight,
                color,
                align,
                wrap,
            } => {
                let fmt = self.text_format(write, *size * dpi, *weight, *align, *wrap)?;
                let surface = ensure_layer_surface(c, graphics, layer, px_dim, counters)?;
                paint_text_surface(&surface, px_dim, text, &fmt, *color, counters)
            }
            Ink::Glyph(kind, color) => {
                let surface = ensure_layer_surface(c, graphics, layer, px_dim, counters)?;
                paint_glyph_surface(&surface, d2d_factory, px_dim, *kind, *color, dpi, counters)
            }
        }
    }
}

fn ensure_layer_surface(
    c: &Compositor,
    graphics: &CompositionGraphicsDevice,
    layer: &mut RetainedLayer,
    px_dim: (i32, i32),
    counters: &CounterBank,
) -> Result<CompositionDrawingSurface> {
    let w = px_dim.0.max(1);
    let h = px_dim.1.max(1);
    if let Some(ref surf) = layer.surface {
        if layer.surface_size == (w, h) {
            CounterBank::inc(&counters.surface_reuses);
            return Ok(surf.clone());
        }
    }
    let surf = graphics.CreateDrawingSurface(
        Size {
            Width: w as f32,
            Height: h as f32,
        },
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        DirectXAlphaMode::Premultiplied,
    )?;
    CounterBank::inc(&counters.surface_creations);
    let brush = c.CreateSurfaceBrushWithSurface(&surf)?;
    brush.SetStretch(CompositionStretch::Fill)?;
    brush.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
    layer.sprite.SetBrush(&brush)?;
    layer.color_brush = None;
    layer.surface = Some(surf.clone());
    layer.surface_size = (w, h);
    Ok(surf)
}

fn d2d_color(rgba: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgba.0 as f32 / 255.0,
        g: rgba.1 as f32 / 255.0,
        b: rgba.2 as f32 / 255.0,
        a: rgba.3 as f32 / 255.0,
    }
}

fn upload_rgba_cover(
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
    let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
    let mut pt = POINT::default();
    let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut pt)? };
    CounterBank::inc(&counters.d2d_begin_draw_calls);
    let res = unsafe {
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
            left: pt.x as f32,
            top: pt.y as f32,
            right: pt.x as f32 + cov.w as f32,
            bottom: pt.y as f32 + cov.h as f32,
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
    };
    drop(dc);
    unsafe {
        interop.EndDraw()?;
    }
    CounterBank::inc(&counters.d2d_end_draw_calls);
    CounterBank::inc(&counters.surface_uploads);
    res
}

fn paint_pill_surface(
    surface: &CompositionDrawingSurface,
    px_dim: (i32, i32),
    fill: Rgba,
    radius: f32,
    border: Option<Rgba>,
    dpi: f32,
    counters: &CounterBank,
) -> Result<()> {
    let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
    let mut pt = POINT::default();
    let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut pt)? };
    CounterBank::inc(&counters.d2d_begin_draw_calls);
    let res = unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.Clear(None);
        let ox = pt.x as f32;
        let oy = pt.y as f32;
        let w = px_dim.0.max(1) as f32;
        let h = px_dim.1.max(1) as f32;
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
        if fill.3 > 0 {
            let brush = dc.CreateSolidColorBrush(&d2d_color(fill), None)?;
            dc.FillRoundedRectangle(&rr, &brush);
        }
        if let Some(bc) = border {
            let brush = dc.CreateSolidColorBrush(&d2d_color(bc), None)?;
            dc.DrawRoundedRectangle(&rr, &brush, 1.5 * dpi, None);
        }
        Ok(())
    };
    drop(dc);
    unsafe {
        interop.EndDraw()?;
    }
    CounterBank::inc(&counters.d2d_end_draw_calls);
    CounterBank::inc(&counters.surface_uploads);
    res
}

fn paint_text_surface(
    surface: &CompositionDrawingSurface,
    px_dim: (i32, i32),
    text: &str,
    fmt: &IDWriteTextFormat,
    color: Rgba,
    counters: &CounterBank,
) -> Result<()> {
    let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
    let mut pt = POINT::default();
    let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut pt)? };
    CounterBank::inc(&counters.d2d_begin_draw_calls);
    let res = unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.Clear(None);
        let brush = dc.CreateSolidColorBrush(&d2d_color(color), None)?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        let rect = D2D_RECT_F {
            left: pt.x as f32,
            top: pt.y as f32,
            right: pt.x as f32 + px_dim.0.max(1) as f32,
            bottom: pt.y as f32 + px_dim.1.max(1) as f32,
        };
        dc.DrawText(
            &wide,
            fmt,
            &rect,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        Ok(())
    };
    drop(dc);
    unsafe {
        interop.EndDraw()?;
    }
    CounterBank::inc(&counters.d2d_end_draw_calls);
    CounterBank::inc(&counters.surface_uploads);
    res
}

fn paint_glyph_surface(
    surface: &CompositionDrawingSurface,
    factory: &ID2D1Factory1,
    px_dim: (i32, i32),
    kind: GlyphKind,
    color: Rgba,
    dpi: f32,
    counters: &CounterBank,
) -> Result<()> {
    let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
    let mut pt = POINT::default();
    let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut pt)? };
    CounterBank::inc(&counters.d2d_begin_draw_calls);
    let res = unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.Clear(None);
        let brush = dc.CreateSolidColorBrush(&d2d_color(color), None)?;
        let cx = pt.x as f32 + px_dim.0 as f32 * 0.5;
        let cy = pt.y as f32 + px_dim.1 as f32 * 0.5;
        let s = (px_dim.0.min(px_dim.1) as f32 * 0.34).max(3.0);
        let stroke = (1.6 * dpi).max(1.2);
        match kind {
            GlyphKind::Play => {
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(
                    Vector2 {
                        x: cx - s * 0.65,
                        y: cy - s,
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddLine(Vector2 {
                    x: cx + s * 0.95,
                    y: cy,
                });
                sink.AddLine(Vector2 {
                    x: cx - s * 0.65,
                    y: cy + s,
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&path, &brush, None);
            }
            GlyphKind::Pause => {
                let bw = (s * 0.52).max(2.0);
                let gap = (s * 0.32).max(1.5);
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: cx - gap - bw,
                        top: cy - s,
                        right: cx - gap,
                        bottom: cy + s,
                    },
                    &brush,
                );
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: cx + gap,
                        top: cy - s,
                        right: cx + gap + bw,
                        bottom: cy + s,
                    },
                    &brush,
                );
            }
            GlyphKind::Prev | GlyphKind::Next => {
                let dir = if matches!(kind, GlyphKind::Next) {
                    1.0
                } else {
                    -1.0
                };
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(
                    Vector2 {
                        x: cx - dir * s * 0.8,
                        y: cy - s * 0.85,
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddLine(Vector2 {
                    x: cx + dir * s * 0.45,
                    y: cy,
                });
                sink.AddLine(Vector2 {
                    x: cx - dir * s * 0.8,
                    y: cy + s * 0.85,
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&path, &brush, None);
                let bar_x = cx + dir * s * 0.7;
                dc.DrawLine(
                    Vector2 {
                        x: bar_x,
                        y: cy - s * 0.85,
                    },
                    Vector2 {
                        x: bar_x,
                        y: cy + s * 0.85,
                    },
                    &brush,
                    stroke,
                    None,
                );
            }
            GlyphKind::ChevronLeft | GlyphKind::ChevronRight => {
                let dir = if matches!(kind, GlyphKind::ChevronRight) {
                    1.0
                } else {
                    -1.0
                };
                dc.DrawLine(
                    Vector2 {
                        x: cx - dir * s * 0.4,
                        y: cy - s * 0.7,
                    },
                    Vector2 {
                        x: cx + dir * s * 0.4,
                        y: cy,
                    },
                    &brush,
                    stroke,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx + dir * s * 0.4,
                        y: cy,
                    },
                    Vector2 {
                        x: cx - dir * s * 0.4,
                        y: cy + s * 0.7,
                    },
                    &brush,
                    stroke,
                    None,
                );
            }
            GlyphKind::Lyrics => {
                for dy in [-s * 0.6, 0.0, s * 0.6] {
                    dc.DrawLine(
                        Vector2 {
                            x: cx - s * 0.85,
                            y: cy + dy,
                        },
                        Vector2 {
                            x: cx + s * 0.85,
                            y: cy + dy,
                        },
                        &brush,
                        stroke,
                        None,
                    );
                }
            }
            GlyphKind::Pin => {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            x: cx,
                            y: cy - s * 0.25,
                        },
                        radiusX: s * 0.45,
                        radiusY: s * 0.45,
                    },
                    &brush,
                );
                dc.DrawLine(
                    Vector2 {
                        x: cx,
                        y: cy + s * 0.15,
                    },
                    Vector2 {
                        x: cx,
                        y: cy + s * 0.9,
                    },
                    &brush,
                    stroke,
                    None,
                );
            }
            GlyphKind::Settings => {
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { x: cx, y: cy },
                        radiusX: s * 0.72,
                        radiusY: s * 0.72,
                    },
                    &brush,
                    stroke,
                    None,
                );
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { x: cx, y: cy },
                        radiusX: s * 0.25,
                        radiusY: s * 0.25,
                    },
                    &brush,
                );
            }
        }
        Ok(())
    };
    drop(dc);
    unsafe {
        interop.EndDraw()?;
    }
    CounterBank::inc(&counters.d2d_end_draw_calls);
    CounterBank::inc(&counters.surface_uploads);
    res
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> UiRect {
    UiRect { x, y, w, h }
}

fn build_scene(u: &UiState) -> Vec<SceneItem> {
    let mut items = Vec::with_capacity(24);
    if !u.visible || u.visual_state == visual_state::HIDDEN {
        return items;
    }
    let l = &u.layout;
    let f = l.ui_scale.max(0.5);
    let ctrl_bg = if u.high_contrast { CTRL_BG_HC } else { CTRL_BG };
    let track_bg = if u.high_contrast {
        TRACK_BG_HC
    } else {
        TRACK_BG
    };

    match u.visual_state {
        visual_state::IDLE => {
            if u.show_mascot {
                let eye_w = 5.0 * f;
                let eye_h = 8.0 * f;
                let gap = 8.0 * f;
                let cx = u.body_w * 0.5;
                let cy = (u.body_h - eye_h) * 0.5;
                items.push(SceneItem {
                    id: ElementId::MascotEye(0),
                    rect: rect(cx - gap * 0.5 - eye_w, cy, eye_w, eye_h),
                    ink: Ink::Solid(WHITE),
                    opacity: 0.95,
                });
                items.push(SceneItem {
                    id: ElementId::MascotEye(1),
                    rect: rect(cx + gap * 0.5, cy, eye_w, eye_h),
                    ink: Ink::Solid(WHITE),
                    opacity: 0.95,
                });
            } else {
                items.push(SceneItem {
                    id: ElementId::CompactClock,
                    rect: rect(12.0 * f, 0.0, (u.body_w - 24.0 * f).max(20.0), u.body_h),
                    ink: Ink::Text {
                        text: u.clock_text.clone(),
                        size: 11.5 * f,
                        weight: 600,
                        color: WHITE,
                        align: TextAlign::Center,
                        wrap: false,
                    },
                    opacity: 1.0,
                });
            }
            if u.has_battery && u.body_w >= 110.0 * f {
                let bw = 14.0 * f;
                let bh = 7.0 * f;
                let bx = u.body_w - bw - 10.0 * f;
                let by = (u.body_h - bh) * 0.5;
                let pct = (u.battery_pct.clamp(0, 100) as f32) / 100.0;
                items.push(SceneItem {
                    id: ElementId::CompactBatteryTrack,
                    rect: rect(bx, by, bw, bh),
                    ink: Ink::Solid(track_bg),
                    opacity: 1.0,
                });
                items.push(SceneItem {
                    id: ElementId::CompactBatteryFill,
                    rect: rect(bx + 1.0, by + 1.0, ((bw - 2.0) * pct).max(1.0), bh - 2.0),
                    ink: Ink::Solid(if u.charging {
                        (37, 223, 113, 255)
                    } else {
                        WHITE
                    }),
                    opacity: 1.0,
                });
            }
        }
        visual_state::COMPACT_MUSIC => {
            items.push(SceneItem {
                id: ElementId::Cover,
                rect: l.cover,
                ink: Ink::Cover(u.cover.clone(), u.accent),
                opacity: 1.0,
            });
            let compact_text = if u.lyrics_enabled
                && u.lyrics_status == lyric_status::SYNCED
                && !u.lyrics_line.is_empty()
            {
                u.lyrics_line.clone()
            } else {
                u.title.clone()
            };
            items.push(SceneItem {
                id: ElementId::TrackTitle,
                rect: l.title,
                ink: Ink::Text {
                    text: compact_text,
                    size: 11.5 * f,
                    weight: 600,
                    color: WHITE,
                    align: TextAlign::Left,
                    wrap: false,
                },
                opacity: 1.0,
            });
            // Pure solid-brush visualizer bars on the right side of the compact pill.
            let bar_w = 2.5 * f;
            let bar_gap = 2.0 * f;
            let right_edge = u.body_w - 10.0 * f;
            let heights = if u.playing {
                [8.0, 13.0, 10.0, 6.0]
            } else {
                [4.0, 4.0, 4.0, 4.0]
            };
            for (i, bh) in heights.iter().enumerate() {
                let h = bh * f;
                let x = right_edge - (4 - i) as f32 * (bar_w + bar_gap);
                items.push(SceneItem {
                    id: ElementId::VisualizerBar(i as u8),
                    rect: rect(x, (u.body_h - h) * 0.5, bar_w, h),
                    ink: Ink::Solid((u.accent.0, u.accent.1, u.accent.2, 230)),
                    opacity: 1.0,
                });
            }
        }
        visual_state::EXPANDED => {
            // Shared header across expanded modes.
            items.push(SceneItem {
                id: ElementId::HeaderModePill,
                rect: l.header_mode,
                ink: Ink::Pill {
                    fill: ctrl_bg,
                    radius: l.header_mode.h * 0.5,
                    border: None,
                },
                opacity: 1.0,
            });
            items.push(SceneItem {
                id: ElementId::HeaderModeText,
                rect: rect(
                    l.header_mode.x + 8.0 * f,
                    l.header_mode.y,
                    (l.header_mode.w - 16.0 * f).max(12.0),
                    l.header_mode.h,
                ),
                ink: Ink::Text {
                    text: u.active_mode_name.clone(),
                    size: 11.0 * f,
                    weight: 600,
                    color: WHITE,
                    align: TextAlign::Center,
                    wrap: false,
                },
                opacity: 1.0,
            });
            items.push(SceneItem {
                id: ElementId::HeaderClock,
                rect: l.header_clock,
                ink: Ink::Text {
                    text: u.clock_text.clone(),
                    size: 11.5 * f,
                    weight: 600,
                    color: FG_SECONDARY,
                    align: TextAlign::Center,
                    wrap: false,
                },
                opacity: 1.0,
            });
            items.push(SceneItem {
                id: ElementId::HeaderPinBg,
                rect: l.header_pin,
                ink: Ink::Pill {
                    fill: if u.pinned {
                        (u.accent.0, u.accent.1, u.accent.2, 70)
                    } else {
                        ctrl_bg
                    },
                    radius: l.header_pin.h * 0.5,
                    border: None,
                },
                opacity: 1.0,
            });
            items.push(SceneItem {
                id: ElementId::HeaderPinIcon,
                rect: l.header_pin,
                ink: Ink::Glyph(
                    GlyphKind::Pin,
                    if u.pinned {
                        (u.accent.0, u.accent.1, u.accent.2, 255)
                    } else {
                        FG_SECONDARY
                    },
                ),
                opacity: 1.0,
            });
            items.push(SceneItem {
                id: ElementId::HeaderSettingsIcon,
                rect: l.header_settings,
                ink: Ink::Glyph(GlyphKind::Settings, FG_SECONDARY),
                opacity: 1.0,
            });

            if u.mode_grid_open {
                items.push(SceneItem {
                    id: ElementId::FallbackTitle,
                    rect: rect(
                        18.0 * f,
                        54.0 * f,
                        (u.body_w - 36.0 * f).max(40.0),
                        22.0 * f,
                    ),
                    ink: Ink::Text {
                        text: u.labels.all_modes_title.clone(),
                        size: 13.0 * f,
                        weight: 600,
                        color: WHITE,
                        align: TextAlign::Center,
                        wrap: false,
                    },
                    opacity: 1.0,
                });
            } else if u.active_tab == 0 && u.has_media {
                // Full R04.1 Expanded Music surface with retained shared elements.
                items.push(SceneItem {
                    id: ElementId::Cover,
                    rect: l.cover,
                    ink: Ink::Cover(u.cover.clone(), u.accent),
                    opacity: 1.0,
                });
                items.push(SceneItem {
                    id: ElementId::TrackTitle,
                    rect: l.title,
                    ink: Ink::Text {
                        text: u.title.clone(),
                        size: 14.0 * f,
                        weight: 600,
                        color: WHITE,
                        align: TextAlign::Left,
                        wrap: false,
                    },
                    opacity: 1.0,
                });
                items.push(SceneItem {
                    id: ElementId::TrackArtist,
                    rect: rect(l.title.x, l.subtitle_y, l.title.w, 18.0 * f),
                    ink: Ink::Text {
                        text: u.artist.clone(),
                        size: 12.0 * f,
                        weight: 400,
                        color: FG_SECONDARY,
                        align: TextAlign::Left,
                        wrap: false,
                    },
                    opacity: 1.0,
                });
                if u.multi_session {
                    items.push(SceneItem {
                        id: ElementId::SessionPrevBg,
                        rect: l.session_prev,
                        ink: Ink::Pill {
                            fill: ctrl_bg,
                            radius: l.session_prev.h * 0.5,
                            border: None,
                        },
                        opacity: 1.0,
                    });
                    items.push(SceneItem {
                        id: ElementId::SessionPrevIcon,
                        rect: l.session_prev,
                        ink: Ink::Glyph(GlyphKind::ChevronLeft, WHITE),
                        opacity: 1.0,
                    });
                    items.push(SceneItem {
                        id: ElementId::SessionNextBg,
                        rect: l.session_next,
                        ink: Ink::Pill {
                            fill: ctrl_bg,
                            radius: l.session_next.h * 0.5,
                            border: None,
                        },
                        opacity: 1.0,
                    });
                    items.push(SceneItem {
                        id: ElementId::SessionNextIcon,
                        rect: l.session_next,
                        ink: Ink::Glyph(GlyphKind::ChevronRight, WHITE),
                        opacity: 1.0,
                    });
                }
                if u.is_music_lyrics_open() {
                    let lh = (l.lyric_box.h / 3.0).max(14.0 * f);
                    items.push(SceneItem {
                        id: ElementId::LyricsPrev,
                        rect: rect(l.lyric_box.x, l.lyric_box.y, l.lyric_box.w, lh),
                        ink: Ink::Text {
                            text: u.lyrics_prev_line.clone(),
                            size: 11.0 * f,
                            weight: 400,
                            color: FG_DIM,
                            align: TextAlign::Center,
                            wrap: false,
                        },
                        opacity: 1.0,
                    });
                    items.push(SceneItem {
                        id: ElementId::LyricsActive,
                        rect: rect(l.lyric_box.x, l.lyric_box.y + lh, l.lyric_box.w, lh),
                        ink: Ink::Text {
                            text: u.lyrics_line.clone(),
                            size: 12.5 * f,
                            weight: 600,
                            color: WHITE,
                            align: TextAlign::Center,
                            wrap: false,
                        },
                        opacity: 1.0,
                    });
                    items.push(SceneItem {
                        id: ElementId::LyricsNext,
                        rect: rect(l.lyric_box.x, l.lyric_box.y + lh * 2.0, l.lyric_box.w, lh),
                        ink: Ink::Text {
                            text: u.lyrics_next_line.clone(),
                            size: 11.0 * f,
                            weight: 400,
                            color: FG_DIM,
                            align: TextAlign::Center,
                            wrap: false,
                        },
                        opacity: 1.0,
                    });
                }
                // Solid-brush seek bar: zero D2D draws on playback position tick!
                let progress = if u.duration_sec > 0 {
                    (u.position_sec as f32 / u.duration_sec as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                items.push(SceneItem {
                    id: ElementId::SeekTrack,
                    rect: l.seek_track,
                    ink: Ink::Solid(track_bg),
                    opacity: 1.0,
                });
                let fill_w = (l.seek_track.w * progress).max(2.0 * f);
                items.push(SceneItem {
                    id: ElementId::SeekFill,
                    rect: rect(l.seek_track.x, l.seek_track.y, fill_w, l.seek_track.h),
                    ink: Ink::Solid((u.accent.0, u.accent.1, u.accent.2, 255)),
                    opacity: 1.0,
                });
                let thumb = (l.seek_track.h + 4.0 * f).max(6.0 * f);
                items.push(SceneItem {
                    id: ElementId::SeekThumb,
                    rect: rect(
                        (l.seek_track.x + fill_w - thumb * 0.5)
                            .clamp(l.seek_track.x, l.seek_track.x + l.seek_track.w - thumb),
                        l.seek_track.y + (l.seek_track.h - thumb) * 0.5,
                        thumb,
                        thumb,
                    ),
                    ink: Ink::Solid(WHITE),
                    opacity: 1.0,
                });
                items.push(SceneItem {
                    id: ElementId::TimeElapsed,
                    rect: rect(l.time_elapsed_x, l.time_y, l.time_w, 16.0 * f),
                    ink: Ink::Text {
                        text: format_media_time(u.position_sec),
                        size: 10.5 * f,
                        weight: 500,
                        color: FG_DIM,
                        align: TextAlign::Left,
                        wrap: false,
                    },
                    opacity: 1.0,
                });
                items.push(SceneItem {
                    id: ElementId::TimeDuration,
                    rect: rect(l.time_duration_x, l.time_y, l.time_w, 16.0 * f),
                    ink: Ink::Text {
                        text: format_remaining_time(u.position_sec, u.duration_sec),
                        size: 10.5 * f,
                        weight: 500,
                        color: FG_DIM,
                        align: TextAlign::Right,
                        wrap: false,
                    },
                    opacity: 1.0,
                });

                // Playback controls: Prev, Play/Pause, Next, Lyrics.
                let buttons = [
                    (0u8, l.prev_btn, GlyphKind::Prev, false),
                    (
                        1u8,
                        l.play_btn,
                        if u.playing {
                            GlyphKind::Pause
                        } else {
                            GlyphKind::Play
                        },
                        true,
                    ),
                    (2u8, l.next_btn, GlyphKind::Next, false),
                    (3u8, l.lyric_btn, GlyphKind::Lyrics, false),
                ];
                for (idx, r, kind, primary) in buttons {
                    items.push(SceneItem {
                        id: ElementId::PlaybackBtnBg(idx),
                        rect: r,
                        ink: Ink::Pill {
                            fill: if primary { WHITE } else { ctrl_bg },
                            radius: r.h * 0.5,
                            border: None,
                        },
                        opacity: 1.0,
                    });
                    items.push(SceneItem {
                        id: ElementId::PlaybackBtnIcon(idx),
                        rect: r,
                        ink: Ink::Glyph(kind, if primary { DARK_GLYPH } else { WHITE }),
                        opacity: 1.0,
                    });
                }
            } else {
                // Minimal safe fallback for non-ported modes (Time, Device, NoMedia).
                let (headline, detail, pct) = if u.active_tab == 1 {
                    let t = if u.time_show_stopwatch {
                        u.stopwatch_text.clone()
                    } else {
                        u.timer_text.clone()
                    };
                    (u.labels.tab_time.clone(), t, None)
                } else if u.active_tab == 2 {
                    (
                        u.output_name.clone(),
                        format!("{}%", u.volume_pct),
                        Some((u.volume_pct.clamp(0, 100) as f32) / 100.0),
                    )
                } else {
                    (u.labels.no_media_prompt.clone(), String::new(), None)
                };
                items.push(SceneItem {
                    id: ElementId::FallbackTitle,
                    rect: rect(
                        18.0 * f,
                        58.0 * f,
                        (u.body_w - 36.0 * f).max(40.0),
                        22.0 * f,
                    ),
                    ink: Ink::Text {
                        text: headline,
                        size: 13.0 * f,
                        weight: 600,
                        color: WHITE,
                        align: TextAlign::Center,
                        wrap: false,
                    },
                    opacity: 1.0,
                });
                if !detail.is_empty() {
                    items.push(SceneItem {
                        id: ElementId::FallbackDetail,
                        rect: rect(
                            18.0 * f,
                            86.0 * f,
                            (u.body_w - 36.0 * f).max(40.0),
                            24.0 * f,
                        ),
                        ink: Ink::Text {
                            text: detail,
                            size: 16.0 * f,
                            weight: 700,
                            color: FOCUS_AMBER,
                            align: TextAlign::Center,
                            wrap: false,
                        },
                        opacity: 1.0,
                    });
                }
                if let Some(p) = pct {
                    let bw = (u.body_w - 48.0 * f).max(40.0);
                    items.push(SceneItem {
                        id: ElementId::FallbackBarTrack,
                        rect: rect(24.0 * f, 122.0 * f, bw, 6.0 * f),
                        ink: Ink::Solid(track_bg),
                        opacity: 1.0,
                    });
                    items.push(SceneItem {
                        id: ElementId::FallbackBarFill,
                        rect: rect(24.0 * f, 122.0 * f, (bw * p).max(2.0), 6.0 * f),
                        ink: Ink::Solid(HUD_CYAN),
                        opacity: 1.0,
                    });
                }
            }
        }
        visual_state::HUD => {
            let pct = (u
                .hud
                .as_ref()
                .map(|h| h.value_pct)
                .unwrap_or(0)
                .clamp(0, 100) as f32)
                / 100.0;
            let bw = (u.body_w - 36.0 * f).max(24.0);
            items.push(SceneItem {
                id: ElementId::FallbackBarTrack,
                rect: rect(18.0 * f, (u.body_h - 6.0 * f) * 0.5, bw, 6.0 * f),
                ink: Ink::Solid(track_bg),
                opacity: 1.0,
            });
            items.push(SceneItem {
                id: ElementId::FallbackBarFill,
                rect: rect(
                    18.0 * f,
                    (u.body_h - 6.0 * f) * 0.5,
                    (bw * pct).max(2.0),
                    6.0 * f,
                ),
                ink: Ink::Solid(HUD_CYAN),
                opacity: 1.0,
            });
        }
        _ => {}
    }

    if u.focus.width > 0.0 && u.focus.height > 0.0 {
        items.push(SceneItem {
            id: ElementId::FocusRing,
            rect: rect(u.focus.x, u.focus.y, u.focus.width, u.focus.height),
            ink: Ink::Pill {
                fill: (0, 0, 0, 0),
                radius: 8.0 * f,
                border: Some(FOCUS_BLUE),
            },
            opacity: 1.0,
        });
    }

    items
}
