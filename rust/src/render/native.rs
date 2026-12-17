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
        Graphics::{
            Direct2D::*, Direct3D::*, Direct3D11::*, DirectWrite::*, Dxgi::IDXGIDevice, Gdi::*,
        },
        System::WinRT::{Composition::*, *},
        UI::WindowsAndMessaging::*,
    },
    UI::Composition::{Desktop::DesktopWindowTarget, *},
};
mod animation;
pub(crate) mod capture;
mod paint;
use paint::Layer;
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
            let graphics = c.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&d2)?;
            let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                graphics,
                d3d,
                write,
            })
        }
    }
}
pub struct Host {
    layers: Vec<Layer>,
    covers: Vec<(u64, CompositionSurfaceBrush)>,
    content: ContainerVisual,
    shell: SpriteVisual,
    bounds: CompositionPropertySet,
    animating: bool,
    device: Device,
    target: DesktopWindowTarget,
    c: Compositor,
    window: Window,
    queue: DispatcherQueueController,
    _apt: Apartment,
    dpi: f32,
    shown: bool,
    state: Option<UiState>,
    dirty: bool,
    geometry_dirty: bool,
    mode: Option<(i32, i32, bool, bool)>,
    region: Option<[i32; 6]>,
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
        shell.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color {
            A: 255,
            R: 3,
            G: 3,
            B: 5,
        })?)?;
        let bounds = c.CreatePropertySet()?;
        bounds.InsertVector4(&HSTRING::from("Body"), windows_numerics::Vector4::default())?;
        let content = c.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&shell)?;
        root.Children()?.InsertAtTop(&content)?;
        target.SetRoot(&root)?;
        Ok(Self {
            layers: vec![],
            covers: vec![],
            content,
            shell,
            bounds,
            animating: false,
            device,
            target,
            c,
            window,
            queue,
            _apt: apt,
            dpi: 1.,
            shown: false,
            state: None,
            dirty: true,
            geometry_dirty: true,
            mode: None,
            region: None,
        })
    }
    pub fn hwnd(&self) -> HWND {
        self.window.0
    }
    pub fn set_canvas(&mut self, w: f32, h: f32, dpi: f32) -> std::result::Result<(), String> {
        self.dpi = dpi;
        self.region = None;
        self.dirty = true;
        self.geometry_dirty = true;
        let size = Vector2 {
            x: (w * dpi).round(),
            y: (h * dpi).round(),
        };
        // Keep the fill under the entire HWND clip even when DWM trails a reversal.
        self.shell.SetSize(size).map_err(|e| e.to_string())?;
        self.finish_motion();
        // SAFETY: preserve activation and position of the owned popup.
        unsafe {
            SetWindowPos(
                self.hwnd(),
                Some(HWND_TOPMOST),
                0,
                0,
                size.x as _,
                size.y as _,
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
    fn update(&mut self) -> Result<bool> {
        let Some(u) = self.state.as_ref() else {
            return Ok(false);
        };
        let key = [
            u.body_x,
            u.body_y,
            u.body_w,
            u.body_h,
            u.corner_radius,
            if u.shape == 0 { u.shoulder } else { -1. },
        ]
        .map(|n| (n * self.dpi).round() as i32);
        let mut changed = self.region != Some(key);
        if changed {
            set_region(self.hwnd(), key)?;
            // Keep shell and content at the shared live origin. Use a one-pixel
            // overlap around the region to absorb separate edge rounding.
            let y = key[1];
            if !self.animating {
                self.bounds.InsertVector4(
                    &HSTRING::from("Body"),
                    animation::body(
                        u.canvas_w, u.body_w, u.body_h, u.top_gap, u.shoulder, self.dpi,
                    ),
                )?;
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
            let mode = (
                u.visual_state,
                u.active_tab,
                u.mode_grid_open,
                u.lyrics_panel_open,
            );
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
                if self.mode.is_some() && !u.reduced_motion {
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
            changed |= self.sync_layers(u.clone())?;
        }
        self.geometry_dirty = false;
        Ok(changed)
    }
    fn rebuild(&mut self) -> Result<bool> {
        self.device = Device::new(&self.c)?;
        self.content.Children()?.RemoveAll()?;
        self.layers.clear();
        self.covers.clear();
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
fn set_region(hwnd: HWND, [x, y, w, h, r, s]: [i32; 6]) -> Result<()> {
    let mut points = Vec::with_capacity(4 * h.max(0) as usize);
    for side in [false, true] {
        for i in 0..h {
            let row = if side { h - i - 1 } else { i };
            let t = row as f32 + 0.5;
            let arc = |rad: i32, d: f32| rad as f32 - ((rad * rad) as f32 - d * d).max(0.).sqrt();
            let inset = if t > (h - r) as f32 {
                arc(r, t - (h - r) as f32)
            } else if s < 0 && t < r as f32 {
                arc(r, r as f32 - t)
            } else if t < s as f32 {
                -arc(s, s as f32 - t)
            } else {
                0.
            };
            let px = if side {
                x + w - inset.round() as i32
            } else {
                x + inset.round() as i32
            };
            for offset in [side as i32, (!side) as i32] {
                points.push(POINT {
                    x: px,
                    y: y + row + offset,
                });
            }
        }
    }
    // SAFETY: GDI copies polygon points and takes ownership only on success.
    unsafe {
        let region = CreatePolygonRgn(&points, WINDING);
        if region.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
