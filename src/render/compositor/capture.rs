//! Visual capture and DWM timing inspection for the Sprint R04.2 Compositor renderer.
//!
//! Provenance contract (P0):
//! - Attempts live Windows Graphics Capture (`Direct3D11CaptureFramePool` via
//!   `IGraphicsCaptureItemInterop::CreateForWindow`) first.
//! - If WGC is unavailable or blocked (for example `0x80070005 E_ACCESSDENIED` in
//!   non-interactive automation shells or when the overlay window is hidden), falls back
//!   to an explicitly-labeled Direct2D offscreen compositor-scene rasterizer
//!   (`CaptureProvenance::D2dOffscreenSceneFallback { wgc_error }`) that executes the
//!   exact same shell geometry + `widgets::build_full_scene` + `components::paint_*_dc`
//!   primitives.
//! - Never misrepresents predicted geometry or offscreen fallback output as live DWM output.

use super::components::{
    paint_glyph_dc, paint_gradient_tile_dc, paint_pill_dc, paint_text_dc, Ink,
};
use super::d2d::{d2d_color, Device, TextFormatCache};
use super::widgets::build_full_scene;
use crate::ui::UiState;
use std::time::{Duration, Instant};
use windows::{
    core::{Interface, Result},
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D11::*,
            Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO},
            Dxgi::{Common::*, IDXGIDevice, IDXGISurface},
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::{
            DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
        },
    },
};
use windows_numerics::Vector2;

/// Explicit provenance of the last `copy_bgra_pixels()` capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureProvenance {
    NotCaptured,
    WgcLiveWindow,
    D2dOffscreenSceneFallback { wgc_error: String },
}

impl CaptureProvenance {
    pub fn label(&self) -> String {
        match self {
            Self::NotCaptured => "not_captured".into(),
            Self::WgcLiveWindow => "wgc_live_window".into(),
            Self::D2dOffscreenSceneFallback { wgc_error } => {
                format!("d2d_offscreen_scene_fallback(wgc_error={wgc_error})")
            }
        }
    }
}

/// Real Windows Desktop Window Manager timing counters from `DwmGetCompositionTimingInfo`.
#[derive(Clone, Copy, Debug, Default)]
pub struct DwmTimingSnapshot {
    pub refresh_hz: f64,
    pub period_ms: f64,
    pub c_refresh: u64,
    pub c_frame: u64,
    pub c_frames_missed: u64,
    pub c_frames_dropped: u64,
}

/// Queries live DWM composition timing counters.
pub fn query_dwm_timing_info() -> Option<DwmTimingSnapshot> {
    let mut info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    // SAFETY: valid DWM_TIMING_INFO with cbSize initialized; HWND::default() queries desktop DWM.
    unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut info).ok()? };
    let refresh_hz = if info.rateRefresh.uiDenominator > 0 {
        info.rateRefresh.uiNumerator as f64 / info.rateRefresh.uiDenominator as f64
    } else {
        0.0
    };
    let period_ms = if refresh_hz > 1.0 {
        1000.0 / refresh_hz
    } else {
        0.0
    };
    Some(DwmTimingSnapshot {
        refresh_hz,
        period_ms,
        c_refresh: info.cRefresh,
        c_frame: info.cFrame,
        c_frames_missed: info.cFramesMissed,
        c_frames_dropped: info.cFramesDropped,
    })
}

/// Captures the compositor overlay as premultiplied BGRA pixels (`width, height, bytes`).
/// Tries live WGC first; falls back to an explicitly-labeled D2D offscreen scene rasterizer.
pub(super) fn capture_overlay_bgra(
    hwnd: HWND,
    device: &Device,
    canvas_px: (i32, i32),
    dpi: f32,
    state: Option<&UiState>,
) -> ((i32, i32, Vec<u8>), CaptureProvenance) {
    match try_capture_wgc(hwnd, &device.d3d, canvas_px) {
        Ok(frame) => (frame, CaptureProvenance::WgcLiveWindow),
        Err(err) => {
            let err_str = err.to_string();
            let frame = render_offscreen_scene_bgra(device, canvas_px, dpi, state)
                .unwrap_or_else(|_| (0, 0, Vec::new()));
            (
                frame,
                CaptureProvenance::D2dOffscreenSceneFallback { wgc_error: err_str },
            )
        }
    }
}

fn try_capture_wgc(
    hwnd: HWND,
    d3d: &ID3D11Device,
    canvas_px: (i32, i32),
) -> Result<(i32, i32, Vec<u8>)> {
    if canvas_px.0 <= 0 || canvas_px.1 <= 0 {
        return Err(windows::core::Error::new(
            windows::Win32::Foundation::E_INVALIDARG,
            "Invalid canvas dimensions for WGC capture",
        ));
    }
    let dxgi: IDXGIDevice = d3d.cast()?;
    let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? };
    let winrt_device: IDirect3DDevice = inspectable.cast()?;

    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(hwnd) }
        .map_err(|e| windows::core::Error::new(e.code(), format!("CreateForWindow: {e}")))?;
    let size = item.Size().unwrap_or(SizeInt32 {
        Width: canvas_px.0,
        Height: canvas_px.1,
    });
    if size.Width <= 0 || size.Height <= 0 {
        return Err(windows::core::Error::new(
            windows::Win32::Foundation::E_FAIL,
            "WGC item reported empty size",
        ));
    }

    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &winrt_device,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        1,
        size,
    )?;
    let session = pool.CreateCaptureSession(&item)?;
    let _ = session.SetIsCursorCaptureEnabled(false);
    let result = (|| {
        session
            .StartCapture()
            .map_err(|e| windows::core::Error::new(e.code(), format!("StartCapture: {e}")))?;

        let deadline = Instant::now() + Duration::from_millis(220);
        let mut captured = None;
        let mut msg = MSG::default();
        while Instant::now() < deadline {
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if let Ok(frame) = pool.TryGetNextFrame() {
                captured = Some(frame);
                break;
            }
            std::thread::sleep(Duration::from_millis(8));
        }

        let frame = captured.ok_or_else(|| {
            windows::core::Error::new(
                windows::Win32::Foundation::E_FAIL,
                "WGC frame timeout (no frame delivered within 220ms)",
            )
        })?;
        let content_size = frame.ContentSize().unwrap_or(size);
        let surface = frame.Surface()?;
        let access: IDirect3DDxgiInterfaceAccess = surface.cast()?;
        let src_tex: ID3D11Texture2D = unsafe { access.GetInterface()? };
        readback_d3d11_texture(d3d, &src_tex, content_size.Width, content_size.Height)
    })();
    let _ = session.Close();
    let _ = pool.Close();
    result
}

fn readback_d3d11_texture(
    d3d: &ID3D11Device,
    src_tex: &ID3D11Texture2D,
    w: i32,
    h: i32,
) -> Result<(i32, i32, Vec<u8>)> {
    if w <= 0 || h <= 0 {
        return Ok((0, 0, Vec::new()));
    }
    let mut src_desc = D3D11_TEXTURE2D_DESC::default();
    unsafe { src_tex.GetDesc(&mut src_desc) };
    let copy_w = (w as u32).min(src_desc.Width);
    let copy_h = (h as u32).min(src_desc.Height);

    let staging_desc = D3D11_TEXTURE2D_DESC {
        Width: copy_w,
        Height: copy_h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut staging: Option<ID3D11Texture2D> = None;
    unsafe { d3d.CreateTexture2D(&staging_desc, None, Some(&mut staging))? };
    let staging = staging.ok_or_else(windows::core::Error::from_thread)?;
    let ctx = unsafe { d3d.GetImmediateContext()? };
    let src_box = D3D11_BOX {
        left: 0,
        top: 0,
        front: 0,
        right: copy_w,
        bottom: copy_h,
        back: 1,
    };
    unsafe {
        ctx.CopySubresourceRegion(&staging, 0, 0, 0, 0, src_tex, 0, Some(&src_box));
    }

    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe { ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))? };
    let row_bytes = (copy_w as usize) * 4;
    let mut out = vec![0u8; row_bytes * (copy_h as usize)];
    unsafe {
        let src_ptr = mapped.pData as *const u8;
        let pitch = mapped.RowPitch as usize;
        for row in 0..(copy_h as usize) {
            std::ptr::copy_nonoverlapping(
                src_ptr.add(row * pitch),
                out.as_mut_ptr().add(row * row_bytes),
                row_bytes,
            );
        }
        ctx.Unmap(&staging, 0);
    }
    Ok((copy_w as i32, copy_h as i32, out))
}

fn render_offscreen_scene_bgra(
    device: &Device,
    canvas_px: (i32, i32),
    dpi: f32,
    state: Option<&UiState>,
) -> Result<(i32, i32, Vec<u8>)> {
    let (w, h) = canvas_px;
    if w <= 0 || h <= 0 {
        return Ok((0, 0, Vec::new()));
    }
    let Some(u) = state else {
        return Ok((w, h, vec![0u8; (w as usize) * (h as usize) * 4]));
    };

    let tex_desc = D3D11_TEXTURE2D_DESC {
        Width: w as u32,
        Height: h as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut rt_tex: Option<ID3D11Texture2D> = None;
    unsafe {
        device
            .d3d
            .CreateTexture2D(&tex_desc, None, Some(&mut rt_tex))?
    };
    let rt_tex = rt_tex.ok_or_else(windows::core::Error::from_thread)?;
    let dxgi_surface: IDXGISurface = rt_tex.cast()?;

    let dc = unsafe {
        device
            .d2d_device
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?
    };
    let bmp_props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
        ..Default::default()
    };
    let target_bmp = unsafe { dc.CreateBitmapFromDxgiSurface(&dxgi_surface, Some(&bmp_props))? };
    unsafe {
        dc.SetTarget(&target_bmp);
        dc.BeginDraw();
        dc.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));
    }

    let paint_res = paint_offscreen_island(&dc, device, u, dpi);
    let end_res = unsafe { dc.EndDraw(None, None) };
    unsafe { dc.SetTarget(None) };
    paint_res?;
    end_res?;

    readback_d3d11_texture(&device.d3d, &rt_tex, w, h)
}

fn paint_offscreen_island(
    dc: &ID2D1DeviceContext,
    device: &Device,
    u: &UiState,
    dpi: f32,
) -> Result<()> {
    let bx = u.body_x * dpi;
    let by = u.body_y * dpi;
    let bw = (u.body_w * dpi).max(1.0);
    let bh = (u.body_h * dpi).max(1.0);
    let r = (u.corner_radius * dpi).clamp(0.0, (bw * 0.5).min(bh));
    let is_notch = u.shape == 0;
    let s = if is_notch {
        (u.shoulder * dpi).clamp(0.0, (bh - r).max(0.0))
    } else {
        0.0
    };

    let bg_color = super::shell::surface_color(u.skin);

    // 1. Paint island shell matching `RetainedShell` (rounded body + concave shoulders).
    unsafe {
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        let shell_brush = dc.CreateSolidColorBrush(&d2d_color(bg_color), None)?;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: bx,
                top: if is_notch { by - r } else { by },
                right: bx + bw,
                bottom: by + bh,
            },
            radiusX: r,
            radiusY: r,
        };
        if is_notch {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: (bx - s).max(0.0),
                    top: by,
                    right: bx + bw + s,
                    bottom: by + bh,
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
        dc.FillRoundedRectangle(&rr, &shell_brush);
        if is_notch && s > 0.5 {
            for left_side in [true, false] {
                let path = device.d2d_factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                if left_side {
                    sink.BeginFigure(Vector2 { x: bx - s, y: by }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(Vector2 { x: bx, y: by });
                    sink.AddLine(Vector2 { x: bx, y: by + s });
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: Vector2 { x: bx - s, y: by },
                        size: D2D_SIZE_F {
                            width: s,
                            height: s,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                } else {
                    sink.BeginFigure(
                        Vector2 {
                            x: bx + bw + s,
                            y: by,
                        },
                        D2D1_FIGURE_BEGIN_FILLED,
                    );
                    sink.AddLine(Vector2 { x: bx + bw, y: by });
                    sink.AddLine(Vector2 {
                        x: bx + bw,
                        y: by + s,
                    });
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: Vector2 {
                            x: bx + bw + s,
                            y: by,
                        },
                        size: D2D_SIZE_F {
                            width: s,
                            height: s,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&path, &shell_brush, None);
            }
        }
        if is_notch {
            dc.PopAxisAlignedClip();
        }
        if u.skin == crate::core::model::SurfaceSkin::FrostedGlass {
            let hc_brush = dc.CreateSolidColorBrush(&d2d_color((255, 255, 255, 31)), None)?;
            dc.DrawRoundedRectangle(&rr, &hc_brush, 0.75, None);
        }

        // Clip content to body bounds (matches `content_container.SetClip(&shell.content_clip)`).
        dc.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: bx,
                top: by,
                right: bx + bw,
                bottom: by + bh,
            },
            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
    }

    // 2. Render full declarative widget scene using the exact same primitives as live surfaces.
    let items = build_full_scene(u);
    let mut text_cache = TextFormatCache::new();
    for item in items {
        let (ox, oy, w, h) = super::components::canvas_rect(u, item.rect, dpi);
        match &item.ink {
            Ink::Solid(rgba) => unsafe {
                let brush = dc.CreateSolidColorBrush(&d2d_color(*rgba), None)?;
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: ox,
                        top: oy,
                        right: ox + w,
                        bottom: oy + h,
                    },
                    &brush,
                );
            },
            Ink::Pill {
                fill,
                radius,
                border,
                border_width,
            } => {
                paint_pill_dc(
                    dc,
                    ox,
                    oy,
                    w,
                    h,
                    *fill,
                    *radius,
                    *border,
                    *border_width,
                    dpi,
                )?;
            }
            Ink::SliderPill {
                track,
                fill,
                frac,
                radius,
            } => {
                super::components::paint_slider_pill_dc(
                    dc,
                    &device.d2d_factory,
                    ox,
                    oy,
                    w,
                    h,
                    *track,
                    *fill,
                    *frac,
                    *radius,
                )?;
            }
            Ink::GradientTile {
                top,
                bottom,
                radius,
                border,
            } => {
                paint_gradient_tile_dc(dc, ox, oy, w, h, *top, *bottom, *radius, *border, dpi)?;
            }
            Ink::Text {
                text,
                size,
                weight,
                color,
                align,
                wrap,
            } => {
                let fmt = text_cache.get_or_create(&device.write, *size, *weight, *align, *wrap)?;
                paint_text_dc(&device.write, dc, ox, oy, w, h, text, &fmt, *color)?;
            }
            Ink::Glyph(kind, color) => {
                paint_glyph_dc(dc, &device.d2d_factory, ox, oy, w, h, *kind, *color, dpi)?;
            }
            Ink::Cover {
                image,
                accent,
                seed,
                radius,
            } => {
                if let Some(cov) = image.as_ref().filter(|c| c.is_valid()) {
                    paint_cover_bitmap_dc(
                        dc,
                        &device.d2d_factory,
                        ox,
                        oy,
                        w,
                        h,
                        cov,
                        *radius * dpi,
                    )?;
                } else {
                    paint_cover_bitmap_dc(
                        dc,
                        &device.d2d_factory,
                        ox,
                        oy,
                        w,
                        h,
                        &super::components::procedural_cover(*seed, *accent),
                        *radius * dpi,
                    )?;
                }
            }
        }
    }

    unsafe { dc.PopAxisAlignedClip() };
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_cover_bitmap_dc(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    cov: &crate::ui::CoverImage,
    radius: f32,
) -> Result<()> {
    let cw = cov.w;
    let ch = cov.h;
    let mut bgra = Vec::with_capacity((cw * ch * 4) as usize);
    for px in cov.rgba8.as_chunks::<4>().0 {
        let a = px[3] as u16;
        bgra.push(((px[2] as u16 * a) / 255) as u8);
        bgra.push(((px[1] as u16 * a) / 255) as u8);
        bgra.push(((px[0] as u16 * a) / 255) as u8);
        bgra.push(px[3]);
    }
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };
    unsafe {
        let bmp = dc.CreateBitmap(
            D2D_SIZE_U {
                width: cw,
                height: ch,
            },
            Some(bgra.as_ptr() as *const _),
            cw * 4,
            &props,
        )?;
        let _ = factory;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: ox,
                top: oy,
                right: ox + w,
                bottom: oy + h,
            },
            radiusX: radius.min(w * 0.5).min(h * 0.5),
            radiusY: radius.min(w * 0.5).min(h * 0.5),
        };
        let scale = (w / cw as f32).max(h / ch as f32);
        let dx = (cw as f32 * scale - w) * 0.5;
        let dy = (ch as f32 * scale - h) * 0.5;
        let brush_props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
        };
        let xform = windows_numerics::Matrix3x2 {
            m11: scale,
            m12: 0.0,
            m21: 0.0,
            m22: scale,
            m31: ox - dx,
            m32: oy - dy,
        };
        let base_props = D2D1_BRUSH_PROPERTIES {
            opacity: 1.0,
            transform: xform,
        };
        let brush = dc.CreateBitmapBrush(&bmp, Some(&brush_props), Some(&base_props))?;
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.FillRoundedRectangle(&rr, &brush);
    }
    Ok(())
}

/// Live Windows Graphics Capture recorder for `--record-native` diagnostics.
pub(crate) struct Recorder {
    pool: Direct3D11CaptureFramePool,
    session: windows::Graphics::Capture::GraphicsCaptureSession,
    d: ID3D11Device,
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

impl Recorder {
    pub(crate) fn start(hwnd: HWND, d: &ID3D11Device) -> Result<Self> {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
        // SAFETY: only captures this owned overlay window and its D3D11 device.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let factory: IGraphicsCaptureItemInterop =
                windows::core::factory::<GraphicsCaptureItem, _>()?;
            let item: GraphicsCaptureItem = factory.CreateForWindow(hwnd)?;

            let dx: IDXGIDevice = d.cast()?;
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dx)?.cast()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                item.Size()?,
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            session.SetIsCursorCaptureEnabled(false)?;
            session.StartCapture()?;

            Ok(Recorder {
                pool,
                session,
                d: d.clone(),
            })
        }
    }

    pub(crate) fn next(&self) -> Result<Option<(i32, i32, Vec<u8>)>> {
        let d = &self.d;
        let Ok(frame) = self.pool.TryGetNextFrame() else {
            return Ok(None);
        };
        // SAFETY: texture and device belong to the same capture session; rows copied before Unmap.
        unsafe {
            let texture: ID3D11Texture2D = frame
                .Surface()?
                .cast::<IDirect3DDxgiInterfaceAccess>()?
                .GetInterface()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as _;
            let mut staging = None;
            d.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let staging = staging.ok_or_else(windows::core::Error::from_thread)?;
            let context = d.GetImmediateContext()?;
            context.CopyResource(&staging, &texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let mut pixels = Vec::new();
            for row in 0..desc.Height {
                pixels.extend_from_slice(std::slice::from_raw_parts(
                    map.pData
                        .cast::<u8>()
                        .add(row as usize * map.RowPitch as usize),
                    desc.Width as usize * 4,
                ));
            }
            context.Unmap(&staging, 0);
            frame.Close()?;

            Ok(Some((desc.Width as _, desc.Height as _, pixels)))
        }
    }
}

/// Pumps Win32 messages briefly while waiting for WGC capture or receiver events.
pub(crate) fn pump_capture() {
    let mut msg = MSG::default();
    // SAFETY: called on the UI thread owning the overlay window with no active TLS borrow.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    std::thread::sleep(Duration::from_millis(4));
}
