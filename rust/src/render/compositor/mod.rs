//! Sprint R04.1 experimental compositor-driven renderer (`--renderer compositor`).
//!
//! Architecture:
//! - Retained GPU-driven island shell (`RetainedShell`: `ShapeVisual`, `CompositionRoundedRectangleGeometry`,
//!   2 DPI/theme-cached supersampled concave shoulder sprites, and `InsetClip`), all bound via
//!   persistent `ExpressionAnimation`s to a shared `CompositionPropertySet`.
//! - Retained shared-element content scene (`ContentScene`: artwork LRU, cached text/glyph surfaces,
//!   pure `CompositionColorBrush` progress bars & visualizers).
//! - Boundary-only `SetWindowRgn(..., false)` updates (1x per state transition, 0x during
//!   intermediate animation).
//! - Zero per-frame Direct2D shell `BeginDraw`/`EndDraw` and zero per-frame application-side
//!   animation ticks during steady static-content motion.

mod content;
pub mod counters;
mod shell;

pub use counters::CompositorStats;

use content::ContentScene;
use counters::CounterBank;
use shell::{RetainedShell, ShellTarget};

use crate::ui::{
    overlay::{create_overlay_window, outcome_hash_str, RenderStepTiming, RenderedOutcome},
    view_model::visual_state,
    UiState,
};
use std::time::{Duration, Instant};
use windows::{
    core::{Interface, Result},
    System::DispatcherQueueController,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::*,
            Direct3D::*,
            Direct3D11::*,
            DirectWrite::*,
            Dxgi::IDXGIDevice,
            Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn},
        },
        System::WinRT::{Composition::*, *},
        UI::WindowsAndMessaging::*,
    },
    UI::Composition::{Desktop::DesktopWindowTarget, *},
};
use windows_numerics::Vector2;

const EXPAND_DURATION_MS: u64 = 240;
const COLLAPSE_DURATION_MS: u64 = 200;
const MODE_DURATION_MS: u64 = 180;

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balanced on the same UI thread after releasing the dispatcher.
        unsafe { RoUninitialize() }
    }
}

struct DispatcherGuard(DispatcherQueueController);
impl Drop for DispatcherGuard {
    fn drop(&mut self) {
        let _shutdown = self.0.ShutdownQueueAsync();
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
        // SAFETY: typed COM locals; D2D retains DXGI device.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BoundaryRegionKey {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    r: i32,
    s: i32,
}

impl BoundaryRegionKey {
    fn from_target(t: ShellTarget) -> Self {
        let s = if t.notch > 0.5 { t.s.round() as i32 } else { 0 };
        Self {
            x: (t.x - s as f32).floor() as i32,
            y: t.y.floor() as i32,
            w: (t.w + 2.0 * s as f32).ceil() as i32,
            h: t.h.ceil() as i32,
            r: t.r.round() as i32,
            s,
        }
    }
}

pub struct Host {
    counters: CounterBank,
    shell: RetainedShell,
    content_container: ContainerVisual,
    content: ContentScene,
    device: Device,
    _target: DesktopWindowTarget,
    c: Compositor,
    window: Window,
    _queue: DispatcherGuard,
    _apt: Apartment,
    dpi: f32,
    canvas_px: (i32, i32),
    shown: bool,
    state: Option<UiState>,
    prev_visual_state: Option<i32>,
    dirty: bool,
    last_region: Option<BoundaryRegionKey>,
    last_submitted_outcome: Option<RenderedOutcome>,
    next_retry_at: Option<Instant>,
    retry_backoff_ms: u64,
}

impl Host {
    pub fn new() -> std::result::Result<Self, String> {
        let window = Window(create_overlay_window(true)?);
        Self::attach(window).map_err(|e| format!("Compositor initialization failed: {e}"))
    }

    fn attach(window: Window) -> Result<Self> {
        // SAFETY: STA + DispatcherQueue on current UI thread.
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let apt = Apartment;
        let queue = DispatcherGuard(unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: std::mem::size_of::<DispatcherQueueOptions>() as _,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?
        });
        let c = Compositor::new()?;
        // SAFETY: window outlives DesktopWindowTarget due to field drop order.
        let target = unsafe {
            c.cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(window.0, true)?
        };
        let device = Device::new(&c)?;
        let counters = CounterBank::default();
        let shell = RetainedShell::new(&c, &counters)?;
        let content_container = c.CreateContainerVisual()?;
        content_container.SetClip(&shell.content_clip)?;

        let root = c.CreateContainerVisual()?;
        let children = root.Children()?;
        children.InsertAtTop(&shell.left_shoulder)?;
        children.InsertAtTop(&shell.right_shoulder)?;
        children.InsertAtTop(&shell.body_visual)?;
        children.InsertAtTop(&content_container)?;
        target.SetRoot(&root)?;

        Ok(Self {
            counters,
            shell,
            content_container,
            content: ContentScene::new(),
            device,
            _target: target,
            c,
            window,
            _queue: queue,
            _apt: apt,
            dpi: 1.0,
            canvas_px: (0, 0),
            shown: false,
            state: None,
            prev_visual_state: None,
            dirty: true,
            last_region: None,
            last_submitted_outcome: None,
            next_retry_at: None,
            retry_backoff_ms: 100,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.window.0
    }

    pub fn stats(&self) -> CompositorStats {
        self.counters.snapshot()
    }

    pub fn reset_stats(&self) {
        self.counters.reset();
    }

    pub fn is_animating(&self) -> bool {
        self.shell.is_animating()
    }

    pub fn live_shell_bounds_dip(&self) -> Option<(f32, f32, f32, f32)> {
        let inv = if self.dpi > 0.01 { 1.0 / self.dpi } else { 1.0 };
        self.shell
            .current_live()
            .map(|t| (t.x * inv, t.y * inv, t.w * inv, t.h * inv))
    }

    pub fn last_rendered_outcome(&self) -> Option<RenderedOutcome> {
        self.last_submitted_outcome
    }

    pub fn next_recovery_delay_ms(&self) -> Option<u64> {
        self.next_retry_at
            .map(|at| at.saturating_duration_since(Instant::now()).as_millis() as u64)
    }

    pub fn set_canvas(&mut self, w: f32, h: f32, dpi: f32) -> std::result::Result<(), String> {
        self.dpi = dpi;
        self.last_region = None;
        self.dirty = true;
        let px_w = (w * dpi).round().max(1.0) as i32;
        let px_h = (h * dpi).round().max(1.0) as i32;
        self.canvas_px = (px_w, px_h);
        self.shell
            .set_canvas_size(px_w as f32, px_h as f32, &self.counters)
            .map_err(|e| e.to_string())?;
        self.content_container
            .SetSize(Vector2 {
                x: px_w as f32,
                y: px_h as f32,
            })
            .map_err(|e| e.to_string())?;
        CounterBank::inc(&self.counters.set_window_pos_calls);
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
        CounterBank::inc(&self.counters.set_window_pos_calls);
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
        // Compositor owns intermediate morphing on GPU; CPU fast-morph is not needed.
        false
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_morph_geometry(
        &mut self,
        _v: bool,
        _x: f32,
        _y: f32,
        _w: f32,
        _h: f32,
        _r: f32,
        _s: f32,
        _g: f32,
    ) {
        // Intentionally a no-op: intermediate shell motion executes on the Windows Compositor.
    }

    pub fn apply(&mut self, u: &UiState) {
        if self.state.as_ref() != Some(u) {
            self.state = Some(u.clone());
            self.dirty = true;
        }
    }

    fn transition_duration_ms(&self, u: &UiState) -> u64 {
        if u.reduced_motion {
            return 0;
        }
        match (self.prev_visual_state, u.visual_state) {
            (None, _) => 0,
            (Some(a), b) if a != b && b == visual_state::EXPANDED => EXPAND_DURATION_MS,
            (Some(a), b) if a != b && a == visual_state::EXPANDED => COLLAPSE_DURATION_MS,
            _ => MODE_DURATION_MS,
        }
    }

    fn apply_boundary_region(&mut self, target: ShellTarget) -> Result<()> {
        let key = BoundaryRegionKey::from_target(target);
        if self.last_region == Some(key) {
            return Ok(());
        }
        // SAFETY: HRGN ownership transfers to Win32 on successful SetWindowRgn;
        // redraw=false avoids GDI repaint flicker because DirectComposition owns presentation.
        unsafe {
            let hrgn = CreateRoundRectRgn(
                key.x,
                key.y,
                key.x + key.w.max(1) + 1,
                key.y + key.h.max(1) + 1,
                (key.r * 2).max(0),
                (key.r * 2).max(0),
            );
            if hrgn.is_invalid() {
                return Err(windows::core::Error::from_thread());
            }
            if SetWindowRgn(self.hwnd(), Some(hrgn), false) == 0 {
                let _ = DeleteObject(hrgn.into());
                return Err(windows::core::Error::from_thread());
            }
        }
        CounterBank::inc(&self.counters.set_window_rgn_calls);
        self.last_region = Some(key);
        Ok(())
    }

    fn update(&mut self) -> Result<bool> {
        let Some(u) = self.state.take() else {
            return Ok(false);
        };
        let duration_ms = self.transition_duration_ms(&u);
        let is_notch = u.shape == 0;
        let dpi = self.dpi;
        let w_px = (u.body_w * dpi).max(1.0);
        let h_px = (u.body_h * dpi).max(1.0);
        let r_px = (u.corner_radius * dpi).clamp(0.0, (w_px * 0.5).min(h_px));
        let s_px = if is_notch {
            (u.shoulder * dpi).clamp(0.0, (h_px - r_px).max(0.0))
        } else {
            0.0
        };
        let target = ShellTarget {
            x: u.body_x * dpi,
            y: u.body_y * dpi,
            w: w_px,
            h: h_px,
            r: r_px,
            s: s_px,
            notch: if is_notch { 1.0 } else { 0.0 },
            expand: if u.visual_state == visual_state::EXPANDED {
                1.0
            } else {
                0.0
            },
        };

        let result = (|| -> Result<bool> {
            self.shell.ensure_shoulder_surfaces(
                &self.c,
                &self.device.graphics,
                &self.device.d2d_factory,
                dpi,
                u.high_contrast,
                &self.counters,
            )?;
            let shell_changed =
                self.shell
                    .animate_to(&self.c, target, duration_ms, &self.counters)?;
            self.apply_boundary_region(target)?;
            let content_changed = self.content.sync(
                &self.c,
                &self.content_container,
                &self.device.graphics,
                &self.device.d2d_factory,
                &self.device.write,
                &u,
                dpi,
                duration_ms,
                &self.counters,
            )?;
            Ok(shell_changed || content_changed)
        })();

        let dip_rect = (u.body_x, u.body_y, u.body_w, u.body_h);
        let outcome = RenderedOutcome {
            body_dip: dip_rect,
            visual_state: u.visual_state,
            active_tab: u.active_tab,
            lyrics_open: u.is_music_lyrics_open(),
            mode_grid_open: u.mode_grid_open,
            position_sec: u.position_sec,
            cover_hash: u
                .cover
                .as_ref()
                .filter(|c| c.is_valid())
                .map(|c| c.hash)
                .unwrap_or(0),
            title_hash: outcome_hash_str(&u.title),
            layer_count: self.content.layer_count(),
        };
        let vs = u.visual_state;
        self.state = Some(u);

        let changed = result?;
        self.prev_visual_state = Some(vs);
        if changed {
            self.last_submitted_outcome = Some(outcome);
        }
        Ok(changed)
    }

    fn rebuild(&mut self) -> Result<bool> {
        CounterBank::inc(&self.counters.rebuilds);
        self.device = Device::new(&self.c)?;
        self.shell.invalidate_surfaces();
        self.content.clear(&self.content_container)?;
        self.last_region = None;
        self.dirty = true;
        self.update()
    }

    pub fn render_now_timed(&mut self) -> RenderStepTiming {
        if !self.dirty {
            return Default::default();
        }
        let now = Instant::now();
        if self.next_retry_at.is_some_and(|at| now < at) {
            return Default::default();
        }
        CounterBank::inc(&self.counters.app_render_calls);
        crate::runtime::metrics::record_render_request();
        let t0 = Instant::now();
        let mut res = self.update();
        if res.is_err() || unsafe { self.device.d3d.GetDeviceRemovedReason() }.is_err() {
            res = self.rebuild();
        }
        let elapsed_us = t0.elapsed().as_micros() as u64;
        match res {
            Ok(changed) => {
                self.dirty = false;
                self.next_retry_at = None;
                self.retry_backoff_ms = 100;
                if changed {
                    crate::runtime::metrics::record_actual_render();
                    crate::runtime::metrics::record_present_call();
                }
                RenderStepTiming {
                    raster_us: elapsed_us,
                    present_us: 0,
                    rendered: changed,
                    presented: changed,
                }
            }
            Err(e) => {
                eprintln!("Compositor render error (scheduling recovery): {e}");
                self.next_retry_at = Some(now + Duration::from_millis(self.retry_backoff_ms));
                self.retry_backoff_ms = (self.retry_backoff_ms * 2).min(4_000);
                RenderStepTiming::default()
            }
        }
    }

    pub fn show_overlay(&mut self) {
        if !self.shown {
            // SAFETY: non-activating show on owned overlay window.
            unsafe {
                let _ = ShowWindow(self.hwnd(), SW_SHOWNOACTIVATE);
            }
            self.shown = true;
        }
    }

    pub fn hide_overlay(&mut self) {
        if self.shown {
            // SAFETY: hide owned overlay window.
            unsafe {
                let _ = ShowWindow(self.hwnd(), SW_HIDE);
            }
            self.shown = false;
        }
    }

    pub fn set_click_through_all(&mut self, enabled: bool) {
        // SAFETY: toggle WS_EX_TRANSPARENT on owned window.
        unsafe {
            let ex = GetWindowLongW(self.hwnd(), GWL_EXSTYLE);
            let next = if enabled {
                ex | WS_EX_TRANSPARENT.0 as i32
            } else {
                ex & !(WS_EX_TRANSPARENT.0 as i32)
            };
            if next != ex {
                SetWindowLongW(self.hwnd(), GWL_EXSTYLE, next);
            }
        }
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    pub fn copy_bgra_pixels(&self) -> (i32, i32, Vec<u8>) {
        let (w, h) = self.canvas_px;
        (w, h, Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundary_region_key_is_symmetric_and_deduplicates() {
        let t1 = ShellTarget {
            x: 100.0,
            y: 0.0,
            w: 192.0,
            h: 30.0,
            r: 11.0,
            s: 10.0,
            notch: 1.0,
            expand: 0.0,
        };
        let k1 = BoundaryRegionKey::from_target(t1);
        assert_eq!(k1.x, 90);
        assert_eq!(k1.w, 212);
        assert_eq!(k1.h, 30);

        let k2 = BoundaryRegionKey::from_target(t1);
        assert_eq!(k1, k2);
    }
}
