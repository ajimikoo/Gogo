//! Sprint R04.2 production-candidate Windows Compositor renderer (`--renderer compositor`).
//!
//! Architecture:
//! - Retained GPU-driven island shell (`RetainedShell`: `ShapeVisual`,
//!   `CompositionRoundedRectangleGeometry`, 2 DPI/theme-cached supersampled concave
//!   shoulder sprites, and `InsetClip`) bound via persistent `ExpressionAnimation`s.
//! - Pooled retained shared-element content scene (`ContentScene`: `SetIsVisible` layer
//!   pool, bounded `BrushCache`, `TextFormatCache`, `SurfaceCache`, `CoverLru`, live
//!   in-flight `AnimTrack` reversal continuity, and coordinated reveal animations).
//! - Native widget scenes sharing the Rust view model and layout.
//! - Exact symmetric concave-shoulder polygon input region (`region.rs`) with deferred
//!   collapse shrink (`ShellTaskId::CompositorSettle`) preventing collapse visual clipping
//!   while guaranteeing 0 per-frame `SetWindowRgn` calls and true settled click-through.
//! - Centralized RAII `D2dDrawGuard` (`d2d.rs`) guaranteeing balanced `BeginDraw`/`EndDraw`
//!   even on error paths.
//! - Real WGC capture with explicit provenance reporting & D2D offscreen scene fallback
//!   (`capture.rs`).

pub mod capture;
mod components;
mod content;
pub mod counters;
mod d2d;
mod region;
mod shell;
mod widgets;

pub use capture::{query_dwm_timing_info, CaptureProvenance};
pub use counters::CompositorStats;

use content::ContentScene;
use counters::CounterBank;
use d2d::Device;
use region::RegionController;
use shell::{RetainedShell, ShellTarget};

use crate::ui::{
    overlay::{create_overlay_window, outcome_hash_str, RenderStepTiming, RenderedOutcome},
    view_model::visual_state,
    UiState,
};
use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows::{
    core::{Interface, Result},
    System::DispatcherQueueController,
    Win32::{
        Foundation::*,
        System::WinRT::{Composition::*, *},
        UI::WindowsAndMessaging::*,
    },
    UI::Composition::{Desktop::DesktopWindowTarget, *},
};
use windows_numerics::Vector2;

const EXPAND_DURATION_MS: u64 = 240;
const COLLAPSE_DURATION_MS: u64 = 200;
const MODE_DURATION_MS: u64 = 180;

#[derive(Clone, Copy, Debug, Default)]
pub struct CompositorResourceCounts {
    pub active_layers: usize,
    pub pooled_layers: usize,
    pub surface_cache_entries: usize,
    pub cover_lru_entries: usize,
}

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

pub struct Host {
    counters: CounterBank,
    shell: RetainedShell,
    content_container: ContainerVisual,
    content: ContentScene,
    region: RegionController,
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
    last_submitted_outcome: Option<RenderedOutcome>,
    last_capture_provenance: RefCell<CaptureProvenance>,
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
        let device = Device::new(&c).or_else(|e| match e.code() {
            windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED
            | windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_RESET => Device::new(&c),
            _ => Err(e),
        })?;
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

        let content = ContentScene::new(&c, &counters)?;
        Ok(Self {
            counters,
            shell,
            content_container,
            content,
            region: RegionController::new(),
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
            last_submitted_outcome: None,
            last_capture_provenance: RefCell::new(CaptureProvenance::NotCaptured),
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

    /// Predicted live shell bounds (DIP) from the analytical cubic-bezier track.
    pub fn live_shell_bounds_dip(&self) -> Option<(f32, f32, f32, f32)> {
        let inv = if self.dpi > 0.01 { 1.0 / self.dpi } else { 1.0 };
        self.shell
            .current_live()
            .map(|t| (t.x * inv, t.y * inv, t.w * inv, t.h * inv))
    }

    /// Last submitted destination shell bounds (DIP) sent to `CompositionPropertySet`.
    pub fn submitted_shell_bounds_dip(&self) -> Option<(f32, f32, f32, f32)> {
        let inv = if self.dpi > 0.01 { 1.0 / self.dpi } else { 1.0 };
        self.shell
            .current_target()
            .map(|t| (t.x * inv, t.y * inv, t.w * inv, t.h * inv))
    }

    pub fn resource_counts(&self) -> CompositorResourceCounts {
        CompositorResourceCounts {
            active_layers: self.content.layer_count(),
            pooled_layers: self.content.pooled_layer_count(),
            surface_cache_entries: self.content.surface_cache_len(),
            cover_lru_entries: self.content.cover_lru_len(),
        }
    }

    pub fn capture_provenance(&self) -> CaptureProvenance {
        self.last_capture_provenance.borrow().clone()
    }

    pub fn pending_region_settle_delay_ms(&self) -> Option<u64> {
        self.region.pending_settle_delay_ms()
    }

    /// Applies any deferred collapse region shrink once the compositor animation settles.
    pub fn settle_region(&mut self) -> bool {
        match self.region.settle(self.hwnd(), &self.counters) {
            Ok(applied) => applied,
            Err(e) => {
                eprintln!("Compositor deferred region settle error: {e}");
                false
            }
        }
    }

    pub fn last_rendered_outcome(&self) -> Option<RenderedOutcome> {
        self.last_submitted_outcome
    }

    pub fn next_recovery_delay_ms(&self) -> Option<u64> {
        self.next_retry_at
            .map(|at| at.saturating_duration_since(Instant::now()).as_millis() as u64)
    }

    /// Audit-only one-shot failure at the update boundary. Exercise normal recovery.
    pub fn inject_update_failure(&mut self) -> std::result::Result<(), String> {
        let previous = self.shell.current_target();
        let before = self.stats().rebuilds;
        self.dirty = true;
        self.render_with_update(|_| {
            Err(windows::core::Error::from_hresult(
                windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED,
            ))
        });
        if self.dirty
            || self.stats().rebuilds != before + 1
            || !previous
                .zip(self.shell.current_target())
                .is_some_and(|(a, b)| a.approx_eq(b))
        {
            return Err("Device recovery did not restore the submitted target".into());
        }
        Ok(())
    }
    pub fn set_canvas(&mut self, w: f32, h: f32, dpi: f32) -> std::result::Result<(), String> {
        self.dpi = dpi;
        self.region.reset();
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
            #[cfg(test)]
            recovery_tests::fail_once("draw")?;
            self.shell.ensure_shoulder_surfaces(
                &self.c,
                &self.device.graphics,
                &self.device.d2d_factory,
                dpi,
                u.high_contrast,
                &self.counters,
            )?;
            let shell_changed = self.shell.animate_to(target, duration_ms, &self.counters)?;

            let reg_t0 = Instant::now();
            let _ = self
                .region
                .on_target(self.window.0, target, duration_ms, &self.counters)?;
            CounterBank::add(
                &self.counters.stage_region_us,
                reg_t0.elapsed().as_micros() as u64,
            );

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
        self.region.reset();
        self.dirty = true;
        self.update()
    }

    pub fn render_now_timed(&mut self) -> RenderStepTiming {
        self.render_with_update(Self::update)
    }
    fn render_with_update(
        &mut self,
        update: impl FnOnce(&mut Self) -> Result<bool>,
    ) -> RenderStepTiming {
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
        let mut res = update(self);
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

    pub(crate) fn recorder(&self) -> Result<super::native::capture::Recorder> {
        super::native::capture::Recorder::start(self.hwnd(), &self.device.d3d)
    }
    pub fn copy_bgra_pixels(&self) -> (i32, i32, Vec<u8>) {
        let (frame, provenance) = capture::capture_overlay_bgra(
            self.hwnd(),
            &self.device,
            self.canvas_px,
            self.dpi,
            self.state.as_ref(),
        );
        *self.last_capture_provenance.borrow_mut() = provenance;
        frame
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {static FAILURE:Cell<Option<&'static str>>=const { Cell::new(None) };}

    pub(super) fn fail_once(stage: &str) -> Result<()> {
        if FAILURE.get() == Some(stage) {
            FAILURE.set(None);
            return Err(windows::core::Error::from_hresult(
                windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED,
            ));
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires interactive Windows composition and D3D hardware"]
    fn recover_without_input() {
        FAILURE.set(Some("init"));
        let mut host = Host::new().unwrap();
        assert!(FAILURE.get().is_none());
        host.set_canvas(480., 282., 1.).unwrap();
        let mut ui = UiState {
            visible: true,
            visual_state: visual_state::COMPACT_MUSIC,
            has_media: true,
            body_x: 144.,
            body_w: 192.,
            body_h: 30.,
            corner_radius: 11.,
            shoulder: 10.,
            ..Default::default()
        };
        ui.layout.ui_scale = 1.;
        for phase in ["first", "content", "upload", "dpi", "idle"] {
            match phase {
                "content" => ui.title = "Rebuild fixture".into(),
                "upload" => {
                    ui.cover = Some(crate::ui::CoverImage {
                        w: 16,
                        h: 8,
                        hash: 99,
                        rgba8: vec![255; 16 * 8 * 4].into(),
                    })
                }
                "dpi" => host.set_canvas(480., 282., 1.5).unwrap(),
                "idle" => {
                    ui.visual_state = visual_state::IDLE;
                    ui.has_media = false;
                    ui.cover = None;
                }
                _ => {}
            }
            host.apply(&ui);
            FAILURE.set(Some(if phase == "upload" { "upload" } else { "draw" }));
            let before = host.stats();
            let step = host.render_now_timed();
            assert!(FAILURE.get().is_none(), "{phase}");
            assert!(step.presented, "{phase}");
            assert_eq!(host.stats().rebuilds, before.rebuilds + 1);
            assert_eq!(host.state.as_ref(), Some(&ui));
            assert_eq!(
                host.stats().d2d_begin_draw_calls,
                host.stats().d2d_end_draw_calls
            );
            assert_eq!(host.submitted_shell_bounds_dip().unwrap().2, 192.);
            assert!(host.next_recovery_delay_ms().is_none());
            assert!(!host.render_now_timed().rendered);
            assert!(host.resource_counts().active_layers > 0);
        }
        // Simulate a second failure while creating the replacement device.
        FAILURE.set(Some("init"));
        host.dirty = true;
        host.render_with_update(|_| Err(windows::core::Error::from_hresult(E_FAIL)));
        assert!(host.next_recovery_delay_ms().is_some());
        let retries = host.stats().rebuilds;
        assert!(!host.render_now_timed().rendered);
        assert_eq!(host.stats().rebuilds, retries);
        host.next_retry_at = Some(Instant::now());
        host.render_now_timed();
        assert!(host.next_recovery_delay_ms().is_none());
    }
}
