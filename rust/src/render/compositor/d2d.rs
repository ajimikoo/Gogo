//! Centralized Direct3D/Direct2D device management, RAII `BeginDraw`/`EndDraw`
//! transaction guard, and bounded resource caches (`BrushCache`, `TextFormatCache`,
//! `SurfaceCache`) for Sprint R04.2.
//!
//! Guarantees:
//! - Every `ICompositionDrawingSurfaceInterop::BeginDraw` is strictly paired with
//!   `EndDraw` via `D2dDrawGuard::drop`, releasing `ID2D1DeviceContext` BEFORE `EndDraw`
//!   even when painting returns `Err(...)` or unwinds.
//! - All GPU/DWrite caches are strictly bounded with deterministic eviction so
//!   1,000+ expand/collapse and artwork-switch stress cycles maintain flat memory.

use super::counters::CounterBank;
use std::collections::HashMap;
use std::time::Instant;
use windows::{
    core::{w, Interface, Result},
    Foundation::Size,
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Win32::{
        Foundation::{HMODULE, POINT},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            DirectWrite::*,
            Dxgi::IDXGIDevice,
        },
        System::WinRT::Composition::{ICompositionDrawingSurfaceInterop, ICompositorInterop},
    },
    UI::{Color, Composition::*},
};

pub(super) type Rgba = (u8, u8, u8, u8);

pub(super) const MAX_BRUSH_CACHE: usize = 64;
pub(super) const MAX_TEXT_FORMAT_CACHE: usize = 64;
pub(super) const MAX_SURFACE_CACHE: usize = 72;
pub(super) const MAX_COVER_LRU: usize = 4;

pub(super) struct Device {
    pub(super) graphics: CompositionGraphicsDevice,
    pub(super) d3d: ID3D11Device,
    pub(super) d2d_device: ID2D1Device,
    pub(super) d2d_factory: ID2D1Factory1,
    pub(super) write: IDWriteFactory,
}

impl Device {
    pub(super) fn new(c: &Compositor) -> Result<Self> {
        // SAFETY: typed COM locals; D2D device retains DXGI device.
        unsafe {
            #[cfg(test)]
            super::recovery_tests::fail_once("init")?;
            let mut d = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d),
                None,
                None,
            )?;
            let d3d = d.ok_or_else(windows::core::Error::from_thread)?;
            let dx: IDXGIDevice = d3d.cast()?;
            let d2d_device = D2D1CreateDevice(&dx, None)?;
            let d2d_factory: ID2D1Factory1 = d2d_device.GetFactory()?.cast()?;
            let graphics = c
                .cast::<ICompositorInterop>()?
                .CreateGraphicsDevice(&d2d_device)?;
            let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                graphics,
                d3d,
                d2d_device,
                d2d_factory,
                write,
            })
        }
    }
}

/// RAII transaction guard guaranteeing `ID2D1DeviceContext` is dropped strictly before
/// `ICompositionDrawingSurfaceInterop::EndDraw()`, including on early-return error paths.
pub(super) struct D2dDrawGuard<'a> {
    interop: ICompositionDrawingSurfaceInterop,
    dc: Option<ID2D1DeviceContext>,
    offset: POINT,
    counters: &'a CounterBank,
    started: Instant,
    ended: bool,
}

impl<'a> D2dDrawGuard<'a> {
    pub(super) fn begin(
        surface: &CompositionDrawingSurface,
        counters: &'a CounterBank,
    ) -> Result<Self> {
        let started = Instant::now();
        let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
        let mut offset = POINT::default();
        // SAFETY: single UI-thread BeginDraw transaction; paired in finish()/Drop.
        let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut offset)? };
        CounterBank::inc(&counters.d2d_begin_draw_calls);
        Ok(Self {
            interop,
            dc: Some(dc),
            offset,
            counters,
            started,
            ended: false,
        })
    }

    #[inline]
    pub(super) fn dc(&self) -> &ID2D1DeviceContext {
        self.dc.as_ref().expect("D2dDrawGuard used after finish")
    }

    #[inline]
    pub(super) fn origin(&self) -> (f32, f32) {
        (self.offset.x as f32, self.offset.y as f32)
    }

    /// Explicitly closes the drawing transaction and returns any `EndDraw` HRESULT.
    pub(super) fn finish(mut self) -> Result<()> {
        self.end_inner()
    }

    fn end_inner(&mut self) -> Result<()> {
        if self.ended {
            return Ok(());
        }
        self.ended = true;
        // Drop DeviceContext BEFORE calling EndDraw per DirectComposition contract.
        let _ = self.dc.take();
        // SAFETY: pairs BeginDraw acquired in `begin`.
        let res = unsafe { self.interop.EndDraw() };
        CounterBank::inc(&self.counters.d2d_end_draw_calls);
        CounterBank::inc(&self.counters.surface_uploads);
        CounterBank::add(
            &self.counters.stage_d2d_draw_us,
            self.started.elapsed().as_micros() as u64,
        );
        res
    }
}

impl Drop for D2dDrawGuard<'_> {
    fn drop(&mut self) {
        let _ = self.end_inner();
    }
}

/// Executes a D2D painting closure inside an RAII `D2dDrawGuard`, guaranteeing
/// `EndDraw` runs even if `paint` returns `Err`.
pub(super) fn with_surface_dc<F>(
    surface: &CompositionDrawingSurface,
    counters: &CounterBank,
    paint: F,
) -> Result<()>
where
    F: FnOnce(&ID2D1DeviceContext, f32, f32) -> Result<()>,
{
    let guard = D2dDrawGuard::begin(surface, counters)?;
    let (ox, oy) = guard.origin();
    let paint_res = paint(guard.dc(), ox, oy);
    let end_res = guard.finish();
    paint_res?;
    end_res
}

#[inline]
pub(super) fn d2d_color(rgba: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgba.0 as f32 / 255.0,
        g: rgba.1 as f32 / 255.0,
        b: rgba.2 as f32 / 255.0,
        a: rgba.3 as f32 / 255.0,
    }
}

#[inline]
pub(super) fn comp_color(rgba: Rgba) -> Color {
    Color {
        A: rgba.3,
        R: rgba.0,
        G: rgba.1,
        B: rgba.2,
    }
}

/// Bounded shared `CompositionColorBrush` cache (`Rgba -> CompositionColorBrush`).
pub(super) struct BrushCache {
    entries: HashMap<Rgba, CompositionColorBrush>,
}

impl BrushCache {
    pub(super) fn new() -> Self {
        Self {
            entries: HashMap::with_capacity(24),
        }
    }

    pub(super) fn get_or_create(
        &mut self,
        c: &Compositor,
        rgba: Rgba,
        counters: &CounterBank,
    ) -> Result<CompositionColorBrush> {
        if let Some(brush) = self.entries.get(&rgba) {
            CounterBank::inc(&counters.brush_cache_hits);
            return Ok(brush.clone());
        }
        if self.entries.len() >= MAX_BRUSH_CACHE {
            self.entries.clear();
        }
        let brush = c.CreateColorBrushWithColor(comp_color(rgba))?;
        CounterBank::inc(&counters.brush_cache_creations);
        self.entries.insert(rgba, brush.clone());
        Ok(brush)
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct TextFormatKey {
    pub size_tenths: u16,
    pub weight: u16,
    pub align: TextAlign,
    pub wrap: bool,
}

/// Bounded shared DirectWrite `IDWriteTextFormat` cache.
pub(super) struct TextFormatCache {
    entries: HashMap<TextFormatKey, IDWriteTextFormat>,
}

impl TextFormatCache {
    pub(super) fn new() -> Self {
        Self {
            entries: HashMap::with_capacity(20),
        }
    }

    pub(super) fn get_or_create(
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
        if let Some(fmt) = self.entries.get(&key) {
            return Ok(fmt.clone());
        }
        if self.entries.len() >= MAX_TEXT_FORMAT_CACHE {
            self.entries.clear();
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
        self.entries.insert(key, fmt.clone());
        Ok(fmt)
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Bounded LRU cache of pre-rasterized `CompositionDrawingSurface` + `CompositionSurfaceBrush`
/// keyed by a deterministic 64-bit content+dimension+DPI hash.
///
/// Reuses static icons, pills, gradient tiles, and recurring labels across expand/collapse
/// cycles so first-submit latency stays low and surface allocations stay flat under stress.
struct SurfaceCacheEntry {
    _surface: CompositionDrawingSurface,
    brush: CompositionSurfaceBrush,
    last_use: u64,
}

pub(super) struct SurfaceCache {
    entries: HashMap<u64, SurfaceCacheEntry>,
    clock: u64,
    max_entries: usize,
}

impl SurfaceCache {
    pub(super) fn new(max_entries: usize) -> Self {
        Self {
            entries: HashMap::with_capacity(max_entries.min(96)),
            clock: 0,
            max_entries: max_entries.max(8),
        }
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.clock = 0;
    }

    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn get_or_paint<F>(
        &mut self,
        c: &Compositor,
        graphics: &CompositionGraphicsDevice,
        key: u64,
        px_dim: (i32, i32),
        counters: &CounterBank,
        paint: F,
    ) -> Result<CompositionSurfaceBrush>
    where
        F: FnOnce(&ID2D1DeviceContext, f32, f32) -> Result<()>,
    {
        self.clock = self.clock.wrapping_add(1);
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_use = self.clock;
            CounterBank::inc(&counters.surface_cache_hits);
            CounterBank::inc(&counters.surface_reuses);
            return Ok(entry.brush.clone());
        }
        CounterBank::inc(&counters.surface_cache_misses);

        if self.entries.len() >= self.max_entries {
            if let Some((&evict_k, _)) = self.entries.iter().min_by_key(|(_, v)| v.last_use) {
                self.entries.remove(&evict_k);
                CounterBank::inc(&counters.surface_cache_evictions);
            }
        }

        let w = px_dim.0.max(1) as f32;
        let h = px_dim.1.max(1) as f32;
        let surface = graphics.CreateDrawingSurface(
            Size {
                Width: w,
                Height: h,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        CounterBank::inc(&counters.surface_creations);

        with_surface_dc(&surface, counters, paint)?;

        let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        brush.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;

        self.entries.insert(
            key,
            SurfaceCacheEntry {
                _surface: surface,
                brush: brush.clone(),
                last_use: self.clock,
            },
        );
        Ok(brush)
    }
}

/// Bounded 4-entry LRU cache for decoded album covers, keeping the backing
/// `CompositionDrawingSurface` alive alongside its `CompositionSurfaceBrush`.
pub(super) struct CoverLru {
    entries: Vec<(u64, CompositionDrawingSurface, CompositionSurfaceBrush)>,
}

impl CoverLru {
    pub(super) fn new() -> Self {
        Self {
            entries: Vec::with_capacity(MAX_COVER_LRU),
        }
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
    }

    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn get(&mut self, hash: u64) -> Option<CompositionSurfaceBrush> {
        let pos = self.entries.iter().position(|(h, _, _)| *h == hash)?;
        let entry = self.entries.remove(pos);
        let brush = entry.2.clone();
        self.entries.push(entry);
        Some(brush)
    }

    pub(super) fn insert(
        &mut self,
        hash: u64,
        surface: CompositionDrawingSurface,
        brush: CompositionSurfaceBrush,
    ) {
        if let Some(pos) = self.entries.iter().position(|(h, _, _)| *h == hash) {
            self.entries.remove(pos);
        } else if self.entries.len() >= MAX_COVER_LRU {
            self.entries.remove(0);
        }
        self.entries.push((hash, surface, brush));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brush_cache_starts_empty() {
        let cache = BrushCache::new();
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn surface_cache_capacity_is_bounded() {
        let cache = SurfaceCache::new(MAX_SURFACE_CACHE);
        assert_eq!(cache.len(), 0);
        assert!(cache.max_entries <= MAX_SURFACE_CACHE);
    }
}
