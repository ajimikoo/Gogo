//! UI-thread desktop target. The HWND region is also the input boundary.
use crate::ui::{
    overlay::{create_overlay_window, RenderStepTiming},
    UiState,
};
use std::time::{Duration, Instant};
use windows::{
    core::{Interface, Result, HSTRING},
    System::DispatcherQueueController,
    Win32::{
        Foundation::*,
        Graphics::{Direct2D::*, Direct3D::*, Direct3D11::*, DirectWrite::*, Dxgi::IDXGIDevice},
        System::WinRT::{Composition::*, *},
        UI::WindowsAndMessaging::*,
    },
    UI::Composition::{Desktop::DesktopWindowTarget, *},
};
mod animation;
pub(crate) mod capture;
mod paint;
mod shell_geom;
use paint::Layer;
use shell_geom::ShellContourPx;
use windows_numerics::{Vector2, Vector3};
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balanced on the same thread after releasing the dispatcher.
        unsafe { RoUninitialize() }
    }
}
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: exclusively owned window created on this thread.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
struct Device {
    graphics: CompositionGraphicsDevice,
    d3d: ID3D11Device,
    d2d_factory: ID2D1Factory1,
    write: IDWriteFactory,
}
impl Device {
    fn new(c: &Compositor) -> Result<Self> {
        // SAFETY: all COM outputs use typed local storage. D2D retains the DXGI device.
        unsafe {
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
            let d2 = D2D1CreateDevice(&dx, None)?;
            let d2d_factory: ID2D1Factory1 = d2.GetFactory()?.cast()?;
            let graphics = c.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&d2)?;
            let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                graphics,
                d3d,
                d2d_factory,
                write,
            })
        }
    }
}
pub struct Host {
    layers: Vec<Layer>,
    covers: Vec<(u64, CompositionSurfaceBrush)>,
    content: ContainerVisual,
    content_clip: InsetClip,
    shell: SpriteVisual,
    shell_surface: Option<CompositionDrawingSurface>,
    shell_surface_size: (i32, i32),
    last_shell_contour: Option<ShellContourPx>,
    bounds: CompositionPropertySet,
    animating: bool,
    device: Device,
    target: DesktopWindowTarget,
    c: Compositor,
    window: Window,
    queue: DispatcherQueueController,
    _apt: Apartment,
    dpi: f32,
    canvas_px: (i32, i32),
    shown: bool,
    state: Option<UiState>,
    dirty: bool,
    geometry_dirty: bool,
    mode: Option<(i32, i32, bool, bool)>,
    region: Option<[i32; 6]>,
    region_points: Vec<POINT>,
}
impl Host {
    pub fn new() -> std::result::Result<Self, String> {
        let window = Window(create_overlay_window(true)?);
        Self::attach(window).map_err(|e| e.to_string())
    }
    fn attach(window: Window) -> Result<Self> {
        // SAFETY: STA and queue belong to the current window thread.
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let apt = Apartment;
        // SAFETY: no worker thread or callback, options match this STA.
        let queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: std::mem::size_of::<DispatcherQueueOptions>() as _,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?
        };
        let c = Compositor::new()?;
        // SAFETY: the HWND outlives the desktop target.
        let target = unsafe {
            c.cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(window.0, true)?
        };
        let device = Device::new(&c)?;
        let root = c.CreateContainerVisual()?;
        let shell = c.CreateSpriteVisual()?;
        let bounds = c.CreatePropertySet()?;
        bounds.InsertVector4(&HSTRING::from("Body"), windows_numerics::Vector4::default())?;
        let content = c.CreateContainerVisual()?;
        let content_clip = c.CreateInsetClip()?;
        content.SetClip(&content_clip)?;
        root.Children()?.InsertAtTop(&shell)?;
        root.Children()?.InsertAtTop(&content)?;
        target.SetRoot(&root)?;
        Ok(Self {
            layers: vec![],
            covers: vec![],
            content,
            content_clip,
            shell,
            shell_surface: None,
            shell_surface_size: (0, 0),
            last_shell_contour: None,
            bounds,
            animating: false,
            device,
            target,
            c,
            window,
            queue,
            _apt: apt,
            dpi: 1.,
            canvas_px: (0, 0),
            shown: false,
            state: None,
            dirty: true,
            geometry_dirty: true,
            mode: None,
            region: None,
            region_points: Vec::new(),
        })
    }
    pub fn hwnd(&self) -> HWND {
        self.window.0
    }
    pub fn set_canvas(&mut self, w: f32, h: f32, dpi: f32) -> std::result::Result<(), String> {
        self.dpi = dpi;
        self.region = None;
        self.last_shell_contour = None;
        self.dirty = true;
        self.geometry_dirty = true;
        let px_w = (w * dpi).round().max(1.0) as i32;
        let px_h = (h * dpi).round().max(1.0) as i32;
        self.canvas_px = (px_w, px_h);
        let size = Vector2 {
            x: px_w as f32,
            y: px_h as f32,
        };
        self.shell.SetSize(size).map_err(|e| e.to_string())?;
        self.content.SetSize(size).map_err(|e| e.to_string())?;
        if self.shell_surface_size != self.canvas_px {
            self.shell_surface = None;
            self.shell_surface_size = (0, 0);
        }
        self.finish_motion();
        // SAFETY: preserve activation and position of the owned popup.
        unsafe {
            SetWindowPos(
                self.hwnd(),
                Some(HWND_TOPMOST),
                0,
                0,
                px_w,
                px_h,
                SWP_NOMOVE | SWP_NOACTIVATE,
            )
        }
        .map_err(|e| e.to_string())
    }
    pub fn set_position_px(&mut self, x: i32, y: i32) {
        // SAFETY: signed virtual desktop coordinates, no activation.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd(),
                Some(HWND_TOPMOST),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
    pub fn can_fast_morph(&self) -> bool {
        self.state.is_some()
    }
    #[allow(clippy::too_many_arguments)]
    pub fn apply_morph_geometry(
        &mut self,
        v: bool,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        s: f32,
        g: f32,
    ) {
        if let Some(u) = &mut self.state {
            (
                u.visible,
                u.body_x,
                u.body_y,
                u.body_w,
                u.body_h,
                u.corner_radius,
                u.shoulder,
                u.top_gap,
            ) = (v, x, y, w, h, r, s, g);
            self.geometry_dirty = true;
        }
    }
    pub fn apply(&mut self, u: &UiState) {
        if self.state.as_ref() != Some(u) {
            self.state = Some(u.clone());
            self.dirty = true;
            self.geometry_dirty = true;
        }
    }
    fn ensure_shell_surface(&mut self) -> Result<()> {
        let (cw, ch) = self.canvas_px;
        if cw <= 0 || ch <= 0 {
            return Ok(());
        }
        if self.shell_surface.is_some() && self.shell_surface_size == (cw, ch) {
            return Ok(());
        }
        let surface = self.device.graphics.CreateDrawingSurface(
            windows::Foundation::Size {
                Width: cw as f32,
                Height: ch as f32,
            },
            windows::Graphics::DirectX::DirectXPixelFormat::B8G8R8A8UIntNormalized,
            windows::Graphics::DirectX::DirectXAlphaMode::Premultiplied,
        )?;
        let brush = self.c.CreateSurfaceBrushWithSurface(&surface)?;
        self.shell.SetBrush(&brush)?;
        self.shell_surface = Some(surface);
        self.shell_surface_size = (cw, ch);
        Ok(())
    }
    fn paint_shell_contour(&mut self, contour: ShellContourPx) -> Result<()> {
        self.ensure_shell_surface()?;
        let Some(surface) = self.shell_surface.as_ref() else {
            return Ok(());
        };
        let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
        let mut p = POINT::default();
        // SAFETY: one outstanding draw per device, always ended even on paint errors.
        let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut p)? };
        let res = shell_geom::paint_shell(&dc, &self.device.d2d_factory, p, contour);
        drop(dc);
        // SAFETY: pairs the successful BeginDraw above.
        unsafe {
            interop.EndDraw()?;
        }
        res
    }
    fn update(&mut self) -> Result<bool> {
        let (contour, body_vec4, mode, reduced_motion) = {
            let Some(u) = self.state.as_ref() else {
                return Ok(false);
            };
            (
                ShellContourPx::from_dip(
                    u.body_x,
                    u.body_y,
                    u.body_w,
                    u.body_h,
                    u.corner_radius,
                    u.shoulder,
                    u.shape == 0,
                    u.high_contrast,
                    self.dpi,
                ),
                animation::body(
                    u.canvas_w, u.body_w, u.body_h, u.top_gap, u.shoulder, self.dpi,
                ),
                (
                    u.visual_state,
                    u.active_tab,
                    u.mode_grid_open,
                    u.lyrics_panel_open,
                ),
                u.reduced_motion,
            )
        };
        let key = contour.region_key();
        let mut changed = false;

        // 1. Update GPU-antialiased D2D shell contour whenever fractional geometry changes.
        let shell_changed = self
            .last_shell_contour
            .is_none_or(|prev| !prev.approx_eq(contour));
        if shell_changed {
            self.paint_shell_contour(contour)?;
            self.last_shell_contour = Some(contour);
            changed = true;
            // Clip content container to the live visual body so sprites never bleed into the AA margin.
            let (cw, ch) = (self.canvas_px.0 as f32, self.canvas_px.1 as f32);
            self.content_clip.SetLeftInset(contour.x.max(0.0))?;
            self.content_clip
                .SetRightInset((cw - (contour.x + contour.w)).max(0.0))?;
            self.content_clip.SetTopInset(0.0)?;
            self.content_clip
                .SetBottomInset((ch - (contour.y + contour.h)).max(0.0))?;
        }

        // 2. Update cross-process Win32 input routing region only when quantized integer contour changes.
        let region_changed = self.region != Some(key);
        if region_changed {
            shell_geom::apply_input_region(self.hwnd(), &mut self.region_points, key)?;
            changed = true;
            let y = key[1];
            if !self.animating {
                self.bounds
                    .InsertVector4(&HSTRING::from("Body"), body_vec4)?;
            }
            if self.region.is_none_or(|previous| previous[1] != y) {
                self.content.SetOffset(Vector3 {
                    x: 0.,
                    y: y as f32,
                    z: 0.,
                })?;
            }
            self.region = Some(key);
        }
        if self.dirty {
            if self.mode != Some(mode) {
                changed = true;
                let opacity = HSTRING::from("Opacity");
                self.content.StopAnimation(&opacity)?;
                self.content.StopAnimation(&HSTRING::from("Offset"))?;
                self.content.SetOffset(Vector3 {
                    x: 0.,
                    y: key[1] as f32,
                    z: 0.,
                })?;
                self.content.SetOpacity(1.)?;
                if self.mode.is_some() && !reduced_motion {
                    let fade = self.c.CreateScalarKeyFrameAnimation()?;
                    fade.InsertKeyFrame(0., 0.15)?;

                    fade.InsertKeyFrame(1., 1.)?;
                    let mut span = fade.Duration()?;
                    span.duration = 1_650_000;
                    fade.SetDuration(span)?;

                    let slide = self.c.CreateVector3KeyFrameAnimation()?;
                    let rest = self.content.Offset()?;
                    slide.InsertKeyFrame(
                        0.,
                        Vector3 {
                            y: rest.y + 6. * self.dpi,
                            ..rest
                        },
                    )?;
                    slide.InsertKeyFrame(1., rest)?;
                    slide.SetDuration(span)?;
                    self.content
                        .StartAnimation(&HSTRING::from("Offset"), &slide)?;
                    self.content.StartAnimation(&opacity, &fade)?;
                }
                self.mode = Some(mode);
            }
            let u_clone = self.state.as_ref().unwrap().clone();
            changed |= self.sync_layers(u_clone)?;
        }
        self.geometry_dirty = false;
        Ok(changed)
    }
    fn rebuild(&mut self) -> Result<bool> {
        self.device = Device::new(&self.c)?;
        self.content.Children()?.RemoveAll()?;
        self.layers.clear();
        self.covers.clear();
        self.shell_surface = None;
        self.shell_surface_size = (0, 0);
        self.last_shell_contour = None;
        self.dirty = true;
        self.region = None;
        self.update()
    }
    pub fn render_now_timed(&mut self) -> RenderStepTiming {
        if !self.dirty && !self.geometry_dirty {
            return Default::default();
        }
        crate::runtime::metrics::record_render_request();
        let t = Instant::now();
        let submitted = self
            .update()
            .or_else(|e| {
                eprintln!("Native update failed: {e}. Rebuilding device resources once.");
                self.rebuild()
            })
            .unwrap_or_else(|e| {
                eprintln!("Native recovery failed: {e}");
                false
            });
        if submitted {
            crate::runtime::metrics::record_actual_render();
            crate::runtime::metrics::record_present_call();
        }
        self.dirty = false;
        RenderStepTiming {
            rendered: submitted,
            presented: submitted,
            raster_us: t.elapsed().as_micros() as _,
            present_us: 0,
        }
    }
    pub fn show_overlay(&mut self) {
        // SAFETY: non-activating show on the owner thread.
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_SHOWNOACTIVATE);
        }
        self.shown = true;
    }
    pub fn hide_overlay(&mut self) {
        // SAFETY: this popup is owned and valid.
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_HIDE);
        }
        self.shown = false;
    }
    pub fn is_shown(&self) -> bool {
        self.shown
    }
    pub fn set_click_through_all(&mut self, _enabled: bool) {
        // Keep the remaining opaque contour interactive through reversal.
    }
    pub fn copy_bgra_pixels(&self) -> (i32, i32, Vec<u8>) {
        self.capture().unwrap_or_else(|e| {
            eprintln!("Capture failed: {e}");
            Default::default()
        })
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.target.Close();
        let _ = self.c.Close();
        let _shutdown = self.queue.ShutdownQueueAsync();
    }
}

#[cfg(test)]
mod tests;
