//! Per-monitor wallpaper and compact music sample. No capture or network requests.
use super::{
    paint::{color, rect, Renderer},
    *,
};
use crate::core::{
    layout::{base_metrics_dip, COVER_COMPACT_DIP, SHOULDER_CURVE},
    model::{OverlayShape, PanelScale, SurfaceSkin, VisualState},
};
use windows::{
    core::{Interface, Result, PWSTR},
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::{
            Direct2D::{Common::*, *},
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        Storage::FileSystem::GetDriveTypeW,
        System::{
            Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL},
            WinRT::Composition::ICompositorDesktopInterop,
        },
        UI::Shell::{DesktopWallpaper, IDesktopWallpaper},
    },
    UI::{
        Color,
        Composition::{AnimationIterationBehavior, Compositor, Desktop::DesktopWindowTarget},
    },
};
use windows_numerics::{Matrix3x2, Vector2, Vector3};

pub(super) struct WallpaperPixels {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) bgra: Vec<u8>,
}

pub(super) type WaveKey = (f32, f32, f32, u32);

unsafe fn owned(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0.cast()));
    s
}
fn drive_root(path: &str) -> Option<&str> {
    let root = path.get(..3)?;
    (root.as_bytes()[0].is_ascii_alphabetic() && root.ends_with(":\\")).then_some(root)
}
/// Resolves and decodes the monitor wallpaper into CPU BGRA pixels.
/// MUST be called outside `WM_PAINT`, `BeginDraw()`, and `h.renderer` borrows
/// because `IDesktopWallpaper` is an out-of-process COM server whose STA RPC
/// call pumps messages and can re-enter `WM_DRAWITEM` on child buttons.
pub(super) unsafe fn load_wallpaper_pixels(device: &str) -> Result<WallpaperPixels> {
    let monitor = crate::platform::win_util::resolve_monitor(device);
    let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
    for i in 0..desktop.GetMonitorDevicePathCount()? {
        let id = HSTRING::from(owned(desktop.GetMonitorDevicePathAt(i)?));
        let Ok(rc) = desktop.GetMonitorRECT(&id) else {
            continue;
        };
        if (rc.left, rc.top, rc.right, rc.bottom) != monitor.monitor_rect_px {
            continue;
        }
        let path = owned(desktop.GetWallpaper(&id)?);
        let Some(root) = drive_root(&path) else { break };
        // DRIVE_FIXED excludes mapped shares in addition to rejecting UNC paths.
        if GetDriveTypeW(&HSTRING::from(root)) != 3 {
            break;
        }
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?;
        let decoder = wic.CreateDecoderFromFilename(
            &HSTRING::from(path),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 100_000_000 {
            break;
        }
        let factor = (1600. / w.max(h) as f32).min(1.);
        let tw = (w as f32 * factor).round().max(1.) as u32;
        let th = (h as f32 * factor).round().max(1.) as u32;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant)?;
        let image = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &scaler)?;
        let stride = tw.checked_mul(4).ok_or_else(windows::core::Error::empty)?;
        let len = stride
            .checked_mul(th)
            .ok_or_else(windows::core::Error::empty)?;
        let mut bgra = vec![0u8; len as usize];
        image.CopyPixels(std::ptr::null(), stride, &mut bgra)?;
        return Ok(WallpaperPixels {
            width: tw,
            height: th,
            bgra,
        });
    }
    Err(windows::core::Error::empty())
}

pub(super) unsafe fn create_bitmap_from_pixels(
    r: &Renderer,
    pixels: &WallpaperPixels,
) -> Result<ID2D1Bitmap> {
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.,
        dpiY: 96.,
    };
    r.dc.CreateBitmap(
        D2D_SIZE_U {
            width: pixels.width,
            height: pixels.height,
        },
        Some(pixels.bgra.as_ptr().cast()),
        pixels.width * 4,
        &props,
    )
}

const TOP: f32 = 72.;
const HEIGHT: f32 = 132.;
const BARS: [f32; 3] = [11., 15., 12.];
const BAR_WIDTH: f32 = 2.;
const BAR_PITCH: f32 = 5.;
const WAVE_PERIODS_MS: [i64; 3] = [1720, 2140, 1920];
// Matches Gogo Island v2 calm 3-bar EQ curves in src/render/compositor/content.rs.
const WAVE_CURVES: [[(f32, f32); 5]; 3] = [
    [
        (0.0, 4.2),
        (0.25, 13.8),
        (0.50, 5.0),
        (0.75, 10.6),
        (1.0, 4.2),
    ],
    [
        (0.0, 5.0),
        (0.25, 15.2),
        (0.50, 6.4),
        (0.75, 13.0),
        (1.0, 5.0),
    ],
    [
        (0.0, 4.4),
        (0.25, 12.6),
        (0.50, 4.2),
        (0.75, 14.2),
        (1.0, 4.4),
    ],
];
const PREVIEW_COMPACT_WIDTH_DIP: f32 = 200.;
const PREVIEW_TRACK_TITLE: &str = "Dunia Yang Nanti";

fn wave_bar_offset_x(cx: f32, i: usize, f: f32) -> f32 {
    cx + (i as f32 - 1.0) * BAR_PITCH * f - (BAR_WIDTH * 0.5) * f
}

fn preview_compact_width(base_width: f32, shoulder_w: f32, f: f32) -> f32 {
    let max_w = (CONTENT_W - 2. * shoulder_w - 16.).max(base_width);
    base_width.max(PREVIEW_COMPACT_WIDTH_DIP * f).min(max_w)
}

pub(super) struct Wave {
    _target: DesktopWindowTarget,
    _compositor: Compositor,
    key: (f32, f32, f32, u32),
}
impl Wave {
    unsafe fn new(hwnd: HWND, key: (f32, f32, f32, u32)) -> Result<Self> {
        let (x, y, f, c) = key;
        let compositor = Compositor::new()?;
        let target = compositor
            .cast::<ICompositorDesktopInterop>()?
            .CreateDesktopWindowTarget(hwnd, true)?;
        let group = compositor.CreateContainerVisual()?;
        let brush = compositor.CreateColorBrushWithColor(Color {
            A: 238,
            R: (c >> 16) as u8,
            G: (c >> 8) as u8,
            B: c as u8,
        })?;
        let ease = compositor.CreateCubicBezierEasingFunction(
            Vector2 { x: 0.37, y: 0.0 },
            Vector2 { x: 0.63, y: 1.0 },
        )?;
        for (i, height) in BARS.iter().enumerate() {
            let bar = compositor.CreateSpriteVisual()?;
            let bh = height * f;
            let bw = BAR_WIDTH * f;
            bar.SetSize(Vector2 { x: bw, y: bh })?;
            bar.SetOffset(Vector3 {
                x: wave_bar_offset_x(x, i, f),
                y: y - bh / 2.,
                z: 0.,
            })?;
            bar.SetCenterPoint(Vector3 {
                x: bw * 0.5,
                y: bh / 2.,
                z: 0.,
            })?;
            bar.SetBrush(&brush)?;
            let anim = compositor.CreateScalarKeyFrameAnimation()?;
            for (t, h_dip) in WAVE_CURVES[i] {
                anim.InsertKeyFrameWithEasingFunction(t, h_dip / height, &ease)?;
            }
            anim.SetDuration(windows::Foundation::TimeSpan {
                duration: WAVE_PERIODS_MS[i] * 10_000,
            })?;
            anim.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            bar.StartAnimation(&HSTRING::from("Scale.Y"), &anim)?;
            group.Children()?.InsertAtTop(&bar)?;
        }
        target.SetRoot(&group)?;
        Ok(Self {
            _target: target,
            _compositor: compositor,
            key,
        })
    }
}
// Keep the monitor's top edge behind the island, even for portrait wallpapers.
fn wallpaper_transform(width: f32, height: f32) -> Matrix3x2 {
    let scale = (CONTENT_W / width).max(HEIGHT / height);
    Matrix3x2::scale(scale, scale)
        * Matrix3x2::translation(CONTENT_X + (CONTENT_W - width * scale) * 0.5, TOP)
}

fn preview_frame() -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: rect(CONTENT_X, TOP, CONTENT_W, HEIGHT),
        radiusX: 12.,
        radiusY: 12.,
    }
}

fn notch_body_rect(left: f32, width: f32, height: f32) -> D2D_RECT_F {
    // Shift the notch top slightly above the preview frame edge so clipping removes any AA gap.
    rect(left, TOP - 0.5, width, height + 0.5)
}

unsafe fn backdrop(r: &Renderer, image: Option<&ID2D1Bitmap>) -> Result<()> {
    let frame = preview_frame();
    if let Some(image) = image {
        let size = image.GetSize();
        let brush = r.dc.CreateBitmapBrush(image, None, None)?;
        brush.SetTransform(&wallpaper_transform(size.width, size.height));
        r.dc.FillRoundedRectangle(&frame, &brush);
        return Ok(());
    }
    let stops = r.dc.CreateGradientStopCollection(
        &[
            (0., 0x52549a),
            (0.32, 0xba88b4),
            (0.64, 0xffb18f),
            (0.70, 0xffda9c),
            (1., 0x665792),
        ]
        .map(|(position, c)| D2D1_GRADIENT_STOP {
            position,
            color: color(c),
        }),
        D2D1_GAMMA_2_2,
        D2D1_EXTEND_MODE_CLAMP,
    )?;
    let brush = r.dc.CreateLinearGradientBrush(
        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { x: 0., y: TOP },
            endPoint: Vector2 {
                x: 0.,
                y: TOP + HEIGHT,
            },
        },
        None,
        &stops,
    )?;
    r.dc.FillRoundedRectangle(&frame, &brush);
    r.fill(
        rect(CONTENT_X + CONTENT_W * 0.68 - 15., TOP + 50., 30., 30.),
        15.,
        0xfff3c6,
    );
    let mask = r.factory.CreateRoundedRectangleGeometry(&frame)?;
    let layer = r.dc.CreateLayer(None)?;
    let params = D2D1_LAYER_PARAMETERS {
        contentBounds: frame.rect,
        geometricMask: std::mem::ManuallyDrop::new(Some(mask.cast()?)),
        maskTransform: Matrix3x2::identity(),
        opacity: 1.,
        ..Default::default()
    };
    r.dc.PushLayer(&params, &layer);
    drop(std::mem::ManuallyDrop::into_inner(params.geometricMask));
    let result = mountains(r);
    r.dc.PopLayer();
    result
}
unsafe fn mountains(r: &Renderer) -> Result<()> {
    for (c, points) in [
        (
            0xb37396,
            [
                (0., 65.),
                (70., 70.),
                (145., 84.),
                (180., 77.),
                (280., 98.),
                (330., 98.),
                (400., 91.),
                (470., 84.),
                (510., 77.),
                (611., 58.),
            ],
        ),
        (
            0x75588a,
            [
                (0., 55.),
                (82., 65.),
                (140., 88.),
                (173., 90.),
                (229., 104.),
                (328., 106.),
                (396., 106.),
                (486., 88.),
                (558., 70.),
                (611., 68.),
            ],
        ),
        (
            0x483e70,
            [
                (0., 78.),
                (70., 81.),
                (165., 105.),
                (210., 109.),
                (290., 119.),
                (372., 119.),
                (467., 111.),
                (515., 100.),
                (560., 87.),
                (611., 80.),
            ],
        ),
        (
            0x2a2851,
            [
                (0., 98.),
                (70., 105.),
                (150., 118.),
                (225., 125.),
                (290., 135.),
                (352., 135.),
                (467., 123.),
                (515., 115.),
                (560., 105.),
                (611., 97.),
            ],
        ),
        (
            0x16182f,
            [
                (0., 107.),
                (70., 119.),
                (140., 137.),
                (213., 150.),
                (290., 156.),
                (354., 156.),
                (460., 144.),
                (510., 131.),
                (558., 121.),
                (611., 109.),
            ],
        ),
    ] {
        for side in [false, true] {
            let path = r.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let point = |(x, y): (f32, f32)| Vector2 {
                x: CONTENT_X + x * (CONTENT_W / 611.),
                y: TOP + y * (HEIGHT / 156.),
            };
            let line = if side { &points[5..] } else { &points[..5] };
            sink.BeginFigure(point(line[0]), D2D1_FIGURE_BEGIN_FILLED);
            for &p in &line[1..] {
                sink.AddLine(point(p));
            }
            let y = if c == 0x16182f { 156. } else { points[4].1 };
            sink.AddLine(point((line[4].0, y)));
            sink.AddLine(point((line[0].0, y)));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            r.dc.FillGeometry(&path, r.ink(c), None);
        }
    }
    for (i, width) in [48., 28., 39., 17., 24., 12.].into_iter().enumerate() {
        r.fill(
            rect(
                CONTENT_X + 415. * (CONTENT_W / 611.) - width / 2.,
                TOP + (107. + i as f32 * 3.) * (HEIGHT / 156.),
                width,
                1.4,
            ),
            1.,
            0xffdcaa,
        )
    }
    Ok(())
}
pub(super) unsafe fn sync_wave(h: &WindowHost, desired: Option<WaveKey>) -> bool {
    let Some(key) = desired else {
        return h.wave.borrow_mut().take().is_some();
    };
    let mut wave = h.wave.borrow_mut();
    if wave.as_ref().is_none_or(|w| w.key != key) {
        let had = wave.take().is_some();
        *wave = Wave::new(h.hwnd.get(), key).ok();
        return wave.is_some() || had;
    }
    false
}

fn rgb_u32((r, g, b): (u8, u8, u8)) -> u32 {
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

unsafe fn build_notch_geometry(
    factory: &ID2D1Factory,
    body: D2D_RECT_F,
    radius: f32,
    shoulder_w: f32,
    shoulder_h: f32,
    closed: bool,
) -> Result<ID2D1PathGeometry> {
    let (l, t, b, rt) = (body.left, body.top, body.bottom, body.right);
    let path = factory.CreatePathGeometry()?;
    let sink = path.Open()?;
    let p = |x, y| Vector2 { x, y };
    let [a, d, e] =
        SHOULDER_CURVE.map(|(x, y)| p(l - shoulder_w + x * shoulder_w, t + y * shoulder_h));
    sink.BeginFigure(
        p(l - shoulder_w, t),
        if closed {
            D2D1_FIGURE_BEGIN_FILLED
        } else {
            D2D1_FIGURE_BEGIN_HOLLOW
        },
    );
    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
        point1: a,
        point2: d,
        point3: e,
    });
    sink.AddLine(p(l, b - radius));
    let k = radius * 0.552285;
    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
        point1: p(l, b - radius + k),
        point2: p(l + radius - k, b),
        point3: p(l + radius, b),
    });
    sink.AddLine(p(rt - radius, b));
    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
        point1: p(rt - radius + k, b),
        point2: p(rt, b - radius + k),
        point3: p(rt, b - radius),
    });
    sink.AddLine(p(rt, t + shoulder_h));
    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
        point1: p(rt, d.y),
        point2: p(rt + l - a.x, t),
        point3: p(rt + shoulder_w, t),
    });
    sink.EndFigure(if closed {
        D2D1_FIGURE_END_CLOSED
    } else {
        D2D1_FIGURE_END_OPEN
    });
    sink.Close()?;
    Ok(path)
}

pub(super) unsafe fn build_notch_path(
    factory: &ID2D1Factory,
    body: D2D_RECT_F,
    radius: f32,
    shoulder_w: f32,
    shoulder_h: f32,
) -> Result<ID2D1PathGeometry> {
    build_notch_geometry(factory, body, radius, shoulder_w, shoulder_h, true)
}

unsafe fn build_notch_rim_path(
    factory: &ID2D1Factory,
    body: D2D_RECT_F,
    radius: f32,
    shoulder_w: f32,
    shoulder_h: f32,
) -> Result<ID2D1PathGeometry> {
    build_notch_geometry(factory, body, radius, shoulder_w, shoulder_h, false)
}

unsafe fn draw_blurred_backdrop_clip(
    r: &Renderer,
    h: &WindowHost,
    body: D2D_RECT_F,
    radius: f32,
    shoulder_w: f32,
    shoulder_h: f32,
    sigma: f32,
) -> Result<()> {
    let dpi = h.dpi_scale.get();
    let scroll = h.scroll_y.get();
    let scene_left = CONTENT_X;
    let scene_top = TOP;
    let scene_right = CONTENT_X + CONTENT_W;
    let scene_bottom = TOP + HEIGHT;
    // Clamp capture strictly to the visible backdrop frame so blur never samples outside it.
    let src_l = (scene_left * dpi).floor().max(0.) as u32;
    let src_t = ((scene_top - scroll) * dpi).floor().max(0.) as u32;
    let src_r = (scene_right * dpi).ceil().max(src_l as f32 + 1.) as u32;
    let src_b = ((scene_bottom - scroll) * dpi)
        .ceil()
        .max(src_t as f32 + 1.) as u32;
    let px_w = src_r.saturating_sub(src_l).max(1);
    let px_h = src_b.saturating_sub(src_t).max(1);

    let dc_ctx: ID2D1DeviceContext = r.dc.cast()?;
    let bitmap = r.dc.CreateBitmap(
        D2D_SIZE_U {
            width: px_w,
            height: px_h,
        },
        None,
        0,
        &D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi * 96.,
            dpiY: dpi * 96.,
        },
    )?;
    let src_rc = D2D_RECT_U {
        left: src_l,
        top: src_t,
        right: src_r,
        bottom: src_b,
    };
    bitmap.CopyFromRenderTarget(Some(&D2D_POINT_2U { x: 0, y: 0 }), &r.dc, Some(&src_rc))?;

    let blur = dc_ctx.CreateEffect(&CLSID_D2D1GaussianBlur)?;
    blur.SetInput(0, &bitmap, false);
    blur.SetValue(
        D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
        D2D1_PROPERTY_TYPE_FLOAT,
        &sigma.to_ne_bytes(),
    )?;
    blur.SetValue(
        D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
        D2D1_PROPERTY_TYPE_ENUM,
        &(D2D1_BORDER_MODE_HARD.0 as u32).to_ne_bytes(),
    )?;
    blur.SetValue(
        D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0 as u32,
        D2D1_PROPERTY_TYPE_ENUM,
        &(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32).to_ne_bytes(),
    )?;

    let mask: ID2D1Geometry = if shoulder_w == 0. {
        r.factory
            .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                rect: body,
                radiusX: radius,
                radiusY: radius,
            })?
            .cast()?
    } else {
        build_notch_path(&r.factory, body, radius, shoulder_w, shoulder_h)?.cast()?
    };
    let output = blur.GetOutput()?;
    let frame_clip = if shoulder_w > 0. {
        let frame = preview_frame();
        let frame_mask: ID2D1Geometry = r.factory.CreateRoundedRectangleGeometry(&frame)?.cast()?;
        Some((frame.rect, frame_mask, r.dc.CreateLayer(None)?))
    } else {
        None
    };
    let layer = r.dc.CreateLayer(None)?;
    let params = D2D1_LAYER_PARAMETERS {
        contentBounds: D2D_RECT_F {
            left: body.left - shoulder_w - 2.,
            top: if shoulder_w > 0. { TOP } else { body.top - 2. },
            right: body.right + shoulder_w + 2.,
            bottom: body.bottom + 2.,
        },
        geometricMask: std::mem::ManuallyDrop::new(Some(mask)),
        maskTransform: Matrix3x2::identity(),
        opacity: 1.,
        ..Default::default()
    };
    if let Some((bounds, frame_mask, frame_layer)) = &frame_clip {
        let frame_params = D2D1_LAYER_PARAMETERS {
            contentBounds: *bounds,
            geometricMask: std::mem::ManuallyDrop::new(Some(frame_mask.clone())),
            maskTransform: Matrix3x2::identity(),
            opacity: 1.,
            ..Default::default()
        };
        r.dc.PushLayer(&frame_params, frame_layer);
        drop(std::mem::ManuallyDrop::into_inner(
            frame_params.geometricMask,
        ));
    }
    r.dc.PushLayer(&params, &layer);
    drop(std::mem::ManuallyDrop::into_inner(params.geometricMask));
    let target_pt = Vector2 {
        x: src_l as f32 / dpi,
        y: src_t as f32 / dpi + scroll,
    };
    dc_ctx.DrawImage(
        &output,
        Some(&target_pt),
        None,
        D2D1_INTERPOLATION_MODE_LINEAR,
        D2D1_COMPOSITE_MODE_SOURCE_OVER,
    );
    r.dc.PopLayer();
    if frame_clip.is_some() {
        r.dc.PopLayer();
    }
    Ok(())
}

unsafe fn shell(
    r: &Renderer,
    h: &WindowHost,
    body: D2D_RECT_F,
    radius: f32,
    shoulder_w: f32,
    shoulder_h: f32,
    skin: i32,
) -> Result<()> {
    let surface_skin = SurfaceSkin::from_index(skin);
    let mat = surface_skin.material();
    let blurred = if surface_skin.is_frosted() {
        draw_blurred_backdrop_clip(r, h, body, radius, shoulder_w, shoulder_h, mat.blur_sigma)
            .is_ok()
    } else {
        false
    };
    let alpha = if blurred || !surface_skin.is_frosted() {
        mat.alpha
    } else {
        mat.fallback_alpha
    };
    let brush = r.ink(rgb_u32(mat.tint_rgb));
    brush.SetOpacity(alpha as f32 / 255.);
    let rim_a = mat.rim_rgba.3;
    let rim_w = mat.rim_thickness;
    if shoulder_w == 0. {
        let rr = D2D1_ROUNDED_RECT {
            rect: body,
            radiusX: radius,
            radiusY: radius,
        };
        r.dc.FillRoundedRectangle(&rr, brush);
        if rim_a > 0 && rim_w > 0. {
            let rim = r.ink(rgb_u32((mat.rim_rgba.0, mat.rim_rgba.1, mat.rim_rgba.2)));
            rim.SetOpacity(rim_a as f32 / 255.);
            r.dc.DrawRoundedRectangle(&rr, rim, rim_w, None);
            rim.SetOpacity(1.);
        }
    } else {
        let path = build_notch_path(&r.factory, body, radius, shoulder_w, shoulder_h)?;
        let rim_path = if rim_a > 0 && rim_w > 0. {
            Some(build_notch_rim_path(
                &r.factory, body, radius, shoulder_w, shoulder_h,
            )?)
        } else {
            None
        };
        let frame = preview_frame();
        let frame_mask: ID2D1Geometry = r.factory.CreateRoundedRectangleGeometry(&frame)?.cast()?;
        let frame_layer = r.dc.CreateLayer(None)?;
        let frame_params = D2D1_LAYER_PARAMETERS {
            contentBounds: frame.rect,
            geometricMask: std::mem::ManuallyDrop::new(Some(frame_mask)),
            maskTransform: Matrix3x2::identity(),
            opacity: 1.,
            ..Default::default()
        };
        r.dc.PushLayer(&frame_params, &frame_layer);
        drop(std::mem::ManuallyDrop::into_inner(
            frame_params.geometricMask,
        ));
        r.dc.FillGeometry(&path, brush, None);
        if let Some(rim_path) = rim_path {
            let rim = r.ink(rgb_u32((mat.rim_rgba.0, mat.rim_rgba.1, mat.rim_rgba.2)));
            rim.SetOpacity(rim_a as f32 / 255.);
            r.dc.DrawGeometry(&rim_path, rim, rim_w, None);
            rim.SetOpacity(1.);
        }
        r.dc.PopLayer();
    }
    brush.SetOpacity(1.);
    Ok(())
}
pub(super) unsafe fn scene(
    r: &Renderer,
    h: &WindowHost,
    s: &SettingsState,
    image: Option<&ID2D1Bitmap>,
) -> Option<WaveKey> {
    if backdrop(r, image).is_err() {
        let _ = backdrop(r, None);
    }
    let shape = if s.shape == 1 {
        OverlayShape::Capsule
    } else {
        OverlayShape::Notch
    };
    let scale = PanelScale::ALL
        .get(s.scale as usize)
        .copied()
        .unwrap_or_default();
    let f = scale.factor();
    let m = base_metrics_dip(
        shape,
        VisualState::CompactMusic,
        scale,
        false,
        PanelTab::Music,
        true,
        false,
        0,
        0.,
    );
    let width = preview_compact_width(m.width, m.shoulder, f);
    let left = CONTENT_X + (CONTENT_W - width) / 2.;
    let visible_top = TOP + m.top_gap;
    let body = if shape == OverlayShape::Notch {
        notch_body_rect(left, width, m.height)
    } else {
        rect(left, visible_top, width, m.height)
    };
    let _ = shell(
        r,
        h,
        body,
        m.corner_radius,
        m.shoulder,
        m.shoulder_height,
        s.skin,
    );
    r.ink(0).SetOpacity(1.);
    let surface_skin = SurfaceSkin::from_index(s.skin);
    let mat = surface_skin.material();
    let cy = visible_top + m.height * 0.5;
    let art = COVER_COMPACT_DIP * f;
    let x = body.left + 14. * f;
    r.fill(rect(x, cy - art / 2., art, art), 8. * f, 0xe4796e);
    r.fill(
        rect(x + 10. * f, cy - 7. * f, 6. * f, 6. * f),
        3. * f,
        0xffedaa,
    );
    r.fill(rect(x, cy + f, art, 9. * f), 4.5 * f, 0x523753);
    let cx = body.right - 20. * f;
    let wave_left = wave_bar_offset_x(cx, 0, f);
    let title_x = x + art + 8. * f;
    let title_w = (wave_left - 8. * f - title_x).max(24. * f);
    r.text_w(
        rect(title_x, visible_top, title_w, m.height),
        PREVIEW_TRACK_TITLE,
        12. * f,
        500,
        rgb_u32(mat.fg_primary),
        windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    let c = if surface_skin.is_light() {
        0xab503e
    } else {
        0xff9478
    };
    let dpi = h.dpi_scale.get();
    let key = (cx * dpi, (cy - h.scroll_y.get()) * dpi, f * dpi, c);
    let desired = if s.reduced_motion || key.1 < 0. || !IsWindowVisible(h.hwnd.get()).as_bool() {
        None
    } else {
        Some(key)
    };
    let wave_ready = desired.is_some() && h.wave.borrow().as_ref().is_some_and(|w| w.key == key);
    if !wave_ready {
        for (i, bh) in BARS.into_iter().enumerate() {
            r.fill(
                rect(
                    wave_bar_offset_x(cx, i, f),
                    cy - bh * f / 2.,
                    BAR_WIDTH * f,
                    bh * f,
                ),
                BAR_WIDTH * f * 0.5,
                c,
            );
        }
    }
    desired
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notch_body_overhangs_preview_top_for_flush_clip() {
        let body = notch_body_rect(300., 180., 34.);
        assert_eq!(body.top, TOP - 0.5);
        assert_eq!(body.bottom, TOP + 34.);
        assert_eq!(body.left, 300.);
        assert_eq!(body.right, 480.);
    }

    #[test]
    fn preview_v2_uses_asymmetric_shoulders_and_calm_three_bar_eq() {
        let m = base_metrics_dip(
            OverlayShape::Notch,
            VisualState::CompactMusic,
            PanelScale::Standard,
            false,
            PanelTab::Music,
            true,
            false,
            0,
            0.,
        );
        assert_ne!(m.shoulder, m.shoulder_height);
        assert_eq!((m.shoulder, m.shoulder_height), (12., 14.));

        assert_eq!(BARS, [11., 15., 12.]);
        assert_eq!(WAVE_PERIODS_MS, [1720, 2140, 1920]);
        for (i, curve) in WAVE_CURVES.iter().enumerate() {
            assert_eq!(curve.len(), 5);
            assert_eq!(
                curve.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
                vec![0.0, 0.25, 0.50, 0.75, 1.0]
            );
            assert_eq!(curve[0].1, curve[4].1, "bar {i} must loop seamlessly");
        }

        // Bars stay centered symmetrically around `cx` within 14 DIP right padding.
        let left_0 = wave_bar_offset_x(180., 0, 1.);
        let right_2 = wave_bar_offset_x(180., 2, 1.) + BAR_WIDTH;
        assert!(((left_0 + right_2) * 0.5 - 180.).abs() < 0.001);
        assert!((200. - right_2 - 14.).abs() < 0.001);

        // Width scales smoothly and stays bounded inside the preview frame even at 120%.
        let w100 = preview_compact_width(m.width, m.shoulder, 1.0);
        assert!(w100 >= 200.);
        assert!(w100 + 2. * m.shoulder < CONTENT_W);
    }

    #[test]
    fn wallpaper_covers_preview_from_top_center() {
        for (width, height) in [(1920., 1080.), (1080., 1920.), (7680., 1080.)] {
            let m = wallpaper_transform(width, height);
            assert_eq!(m.m32, TOP);
            assert_eq!(m.m11, m.m22);
            assert!((m.m31 + width * m.m11 * 0.5 - (CONTENT_X + CONTENT_W * 0.5)).abs() < 0.001);
            assert!(width * m.m11 >= CONTENT_W - 0.001);
            assert!(height * m.m22 >= HEIGHT - 0.001);
        }
    }

    #[test]
    #[ignore = "requires an interactive Windows compositor"]
    fn waveform_attaches_to_a_native_settings_window() {
        use windows::Win32::System::WinRT::*;
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
            let queue = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: std::mem::size_of::<DispatcherQueueOptions>() as _,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })
            .unwrap();
            {
                let window = SettingsHost::new(|_| {}).unwrap();
                let wave = Wave::new(window.hwnd, (525., 90., 1., 0xff9478)).unwrap();
                drop(wave);
                let _another = Wave::new(window.hwnd, (525., 90., 1.2, 0xab503e)).unwrap();
            }
            let _ = queue.ShutdownQueueAsync();
            drop(queue);
            RoUninitialize();
        }
    }
    #[test]
    fn wallpaper_requires_drive_absolute_paths() {
        assert_eq!(drive_root(r"C:\Users\photo.jpg"), Some("C:\\"));
        for path in [
            r"\\server\share\image",
            r"\\?\UNC\host",
            r"C:photo",
            "https://example.org",
            "",
        ] {
            assert_eq!(drive_root(path), None)
        }
    }
}
