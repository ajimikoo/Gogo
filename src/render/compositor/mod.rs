//! Production Windows Composition renderer (`Windows.UI.Composition` + D3D11 + D2D + DirectWrite).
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

mod backdrop;
pub mod capture;
mod components;
use crate::core::motion::{Motion, MotionState, Profile};
mod content;
mod control_center;
pub mod counters;
mod d2d;
mod notes;
mod region;
mod shell;
mod today;
mod widgets;

pub use capture::{query_dwm_timing_info, CaptureProvenance};
pub use counters::CompositorStats;

use content::ContentScene;
use counters::CounterBank;
use d2d::Device;
use region::RegionController;
use shell::{RetainedShell, ShellTarget};

use super::{create_overlay_window, outcome_hash_str, RenderStepTiming, RenderedOutcome};
use crate::ui::{view_model::visual_state, UiState};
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
    smart_peek_bridge: bool,
    prev_smart_peek_bridge: bool,
    state: Option<UiState>,
    prev_visual_state: Option<i32>,
    last_motion: Option<(MotionState, Motion)>,
    synced_motion: Option<Motion>,
    frame_time_us: Option<u64>,
    dirty: bool,
    last_submitted_outcome: Option<RenderedOutcome>,
    last_capture_provenance: RefCell<CaptureProvenance>,
    next_retry_at: Option<Instant>,
    retry_backoff_ms: u64,
}

impl Host {
    pub fn new() -> std::result::Result<Self, String> {
        let window = Window(create_overlay_window()?);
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
        content_container.SetClip(shell.content_clip(true))?;

        let root = c.CreateContainerVisual()?;
        let children = root.Children()?;
        children.InsertAtTop(&shell.notch_backdrop_layer)?;
        children.InsertAtTop(&shell.notch_layer)?;
        children.InsertAtTop(&shell.smart_peek_hit)?;
        children.InsertAtTop(&shell.backdrop_body_visual)?;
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
            smart_peek_bridge: false,
            prev_smart_peek_bridge: false,
            state: None,
            prev_visual_state: None,
            last_motion: None,
            synced_motion: None,
            frame_time_us: None,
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

    /// Predicted live shell bounds (DIP) from the analytical spring track.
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
        match (
            self.region.pending_settle_delay_ms(),
            self.content.pending_exit_delay_ms(),
        ) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    /// Applies any deferred collapse region shrink and hides finished exiting content layers.
    pub fn settle_region(&mut self) -> bool {
        let _ = self
            .content
            .finish_exiting(self.frame_now_us(), &self.counters);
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
        if self.dpi != dpi || self.canvas_px != ((w * dpi).round() as i32, (h * dpi).round() as i32)
        {
            self.prev_visual_state = None;
            self.last_motion = None;
        }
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

    /// Synchronizes the controller's authoritative `Motion` so compositor
    /// transitions never silently fall back to `Motion::default()` after `set_canvas`.
    pub fn set_motion(&mut self, motion: Motion) {
        self.synced_motion = Some(motion);
    }

    /// Supplies the unified monotonic microsecond timestamp for the current frame.
    pub fn set_frame_time_us(&mut self, now_us: u64) {
        self.frame_time_us = Some(now_us);
    }

    /// Active frame timestamp in microseconds from the shared monotonic clock.
    pub fn frame_now_us(&self) -> u64 {
        self.frame_time_us
            .unwrap_or_else(crate::runtime::clock::now_us)
    }

    /// Invalidates cached OS preference state (e.g. transparency toggle) on `WM_SETTINGCHANGE`.
    pub fn invalidate_system_prefs(&mut self) {
        self.shell.invalidate_system_prefs();
        self.dirty = true;
    }

    /// Keeps the Win32 input region covering the top-center Smart Peek trigger zone
    /// while a suppressed window is temporarily peeked open (prevents `WM_MOUSELEAVE`
    /// oscillation in Click mode, on outer trigger edges, and across Capsule's top gap).
    pub fn set_smart_peek_bridge(&mut self, active: bool) {
        if self.smart_peek_bridge != active {
            self.smart_peek_bridge = active;
            self.dirty = true;
        }
    }

    fn transition_duration_ms(&self, u: &UiState, motion: Motion) -> u64 {
        if u.reduced_motion {
            return 0;
        }
        if self.prev_visual_state.is_some() {
            motion.horizon()
        } else {
            0
        }
    }

    fn update(&mut self) -> Result<bool> {
        let Some(u) = self.state.take() else {
            return Ok(false);
        };
        if matches!(
            u.visual_state,
            visual_state::EXPANDED | visual_state::SMART_PEEK
        ) && self.prev_visual_state != Some(u.visual_state)
        {
            self.repair_z_order();
        }
        let now_us = self.frame_now_us();
        let mut motion = self.synced_motion.unwrap_or_else(|| {
            self.last_motion
                .map_or_else(Motion::default, |(prev, m)| m.select(prev, u.motion_state))
        });
        motion.slow = u.slow_motion;
        let base_horizon_ms = self.transition_duration_ms(&u, motion);
        let is_smart_peek = u.visual_state == visual_state::SMART_PEEK;
        let is_notch = u.shape == 0 && !is_smart_peek;
        let dpi = self.dpi;
        let w_px = (u.body_w * dpi).round().max(1.0);
        let h_px = (u.body_h * dpi).round().max(1.0);
        let r_px = (u.corner_radius * dpi).clamp(0.0, (w_px * 0.5).min(h_px));
        let s_px = if is_notch {
            (u.shoulder * dpi).clamp(0.0, (h_px - r_px).max(0.0))
        } else {
            0.0
        };
        let sh_px = if is_notch {
            let raw_sh = if u.shoulder_height > 0.0 {
                u.shoulder_height
            } else {
                u.shoulder
            };
            (raw_sh * dpi).clamp(0.0, (h_px - r_px).max(0.0))
        } else {
            0.0
        };
        let target = ShellTarget {
            x: (u.body_x + u.body_w / 2.) * dpi - w_px / 2.,
            y: (u.body_y * dpi).round(),
            w: w_px,
            h: h_px,
            r: r_px,
            s: s_px,
            sh: sh_px,
            notch: if is_notch { 1.0 } else { 0.0 },
            expand: if u.visual_state == visual_state::EXPANDED {
                1.0
            } else {
                0.0
            },
        };
        let smart_peek_bridge = self.smart_peek_bridge;
        let bridge_changed = self.prev_smart_peek_bridge != smart_peek_bridge;
        let trigger_target = {
            let canvas_w_px = (u.canvas_w * dpi).round().max(1.0);
            let trig_w = (crate::core::layout::SMART_PEEK_TRIGGER_WIDTH_DIP * dpi)
                .round()
                .min(canvas_w_px)
                .max(1.0);
            let trig_h = (crate::core::layout::SMART_PEEK_TRIGGER_HEIGHT_DIP * dpi)
                .round()
                .max(1.0);
            let center_x = ((u.body_x + u.body_w * 0.5) * dpi).round();
            let trig_x = (center_x - trig_w * 0.5).clamp(0.0, (canvas_w_px - trig_w).max(0.0));
            ShellTarget {
                x: trig_x,
                y: 0.0,
                w: trig_w,
                h: trig_h,
                r: 0.0,
                s: -1.0,
                sh: 0.0,
                notch: 0.0,
                expand: 0.0,
            }
        };
        let region_target = if is_smart_peek {
            trigger_target
        } else if smart_peek_bridge {
            let target_encloses_trigger = target.x <= trigger_target.x
                && target.x + target.w >= trigger_target.x + trigger_target.w
                && target.y <= trigger_target.y
                && target.y + target.h >= trigger_target.y + trigger_target.h;
            if target_encloses_trigger {
                target
            } else {
                let x0 = target.x.min(trigger_target.x);
                let y0 = target.y.min(trigger_target.y);
                let x1 = (target.x + target.w).max(trigger_target.x + trigger_target.w);
                let y1 = (target.y + target.h).max(trigger_target.y + trigger_target.h);
                ShellTarget {
                    x: x0,
                    y: y0,
                    w: (x1 - x0).max(1.0),
                    h: (y1 - y0).max(1.0),
                    r: 0.0,
                    s: -1.0,
                    sh: 0.0,
                    notch: 0.0,
                    expand: 0.0,
                }
            }
        } else {
            target
        };

        let origin = self.shell.current_live_at(now_us).unwrap_or(target);
        let span_px = origin.max_span_px(target);
        let duration_ms = if base_horizon_ms == 0 {
            0
        } else {
            motion.settle_horizon_ms(span_px)
        };
        let is_hover_only = self.prev_visual_state == Some(u.visual_state)
            && self
                .last_motion
                .is_some_and(|(prev, _)| prev == u.motion_state);
        let result = (|| -> Result<bool> {
            #[cfg(test)]
            recovery_tests::fail_once("draw")?;
            self.shell.ensure_shoulder_surfaces(
                &self.c,
                &self.device.graphics,
                &self.device.d2d_factory,
                dpi,
                u.skin,
                &self.counters,
            )?;
            self.shell
                .sync_content_clip(&self.content_container, is_notch)?;
            self.shell.set_smart_peek_visual(
                &self.c,
                is_smart_peek,
                u.skin,
                dpi,
                if base_horizon_ms == 0 {
                    0
                } else {
                    duration_ms.max(motion.settle_horizon_ms(64.0))
                },
                now_us,
                &self.counters,
            )?;
            self.shell.set_smart_peek_hit_zone(
                is_smart_peek,
                region_target.x,
                region_target.y,
                region_target.w,
                region_target.h,
            )?;
            self.shell
                .set_key_line(u.skin, key_line_accent(&u), is_smart_peek)?;
            let shell_changed =
                self.shell
                    .animate_to(target, motion, duration_ms, now_us, &self.counters)?;
            let reg_t0 = Instant::now();
            if shell_changed
                || bridge_changed
                || base_horizon_ms == 0
                || self.region.needs_initial_region()
            {
                // Leave room for the analytical elastic peak in one SetWindowRgn call until settle.
                // Overdamped / critical profiles (overshoot_ratio == 0.0) skip ExpandThenShrink.
                let overshoot = motion.overshoot_ratio();
                let peak = (!is_smart_peek
                    && duration_ms > 0
                    && overshoot > 0.0
                    && (target.w > origin.w || target.h > origin.h))
                    .then(|| {
                        let mut p = ShellTarget::lerp(origin, target, 1.0 + overshoot);
                        p.r = origin.r.min(target.r);
                        p
                    });
                self.region.on_target_with_peak(
                    self.window.0,
                    region_target,
                    peak,
                    duration_ms,
                    &self.counters,
                )?;
            }
            CounterBank::add(
                &self.counters.stage_region_us,
                reg_t0.elapsed().as_micros() as u64,
            );

            let content_base_ms = if base_horizon_ms == 0 {
                0
            } else if shell_changed {
                duration_ms.max(motion.settle_horizon_ms(96.0))
            } else {
                base_horizon_ms
            };
            let (content_motion, content_duration_ms) = content_timing(
                u.reduced_motion,
                motion,
                content_base_ms,
                shell_changed,
                self.shell.is_animating_at(now_us),
                is_hover_only,
            );
            let content_changed = self.content.sync(
                &self.c,
                &self.content_container,
                &self.device.graphics,
                &self.device.d2d_factory,
                &self.device.write,
                &u,
                dpi,
                now_us,
                content_duration_ms,
                content_motion,
                |height| self.shell.room_delay(height * dpi, now_us),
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
        let state = u.motion_state;
        self.state = Some(u);

        let changed = result?;
        self.prev_visual_state = Some(vs);
        self.prev_smart_peek_bridge = smart_peek_bridge;
        self.last_motion = Some((state, motion));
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
        self.frame_time_us = None;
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

    /// Windows can retain WS_EX_TOPMOST while ordering a normal window above us.
    /// Check only on discrete transitions, never on animation frames or a timer.
    pub fn repair_z_order(&self) {
        if !self.shown {
            return;
        }
        let hwnd = self.hwnd();
        // SAFETY: query handles only, then reposition our own popup without activation.
        unsafe {
            let mut above = hwnd;
            // Bound the walk because other processes can reorder HWNDs concurrently.
            for _ in 0..64 {
                let Ok(next) = GetWindow(above, GW_HWNDPREV) else {
                    break;
                };
                above = next;
                if !IsWindowVisible(above).as_bool()
                    || GetWindowLongW(above, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0
                {
                    continue;
                }
                CounterBank::inc(&self.counters.set_window_pos_calls);
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
                break;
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
            self.repair_z_order();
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

    pub fn name(&self) -> &'static str {
        "compositor"
    }

    pub fn render_now(&mut self) -> bool {
        self.render_now_timed().presented
    }

    pub fn compositor_stats(&self) -> Option<CompositorStats> {
        Some(self.stats())
    }

    pub fn reset_compositor_stats(&self) {
        self.reset_stats();
    }

    pub fn compositor_is_animating(&self) -> bool {
        self.is_animating()
    }

    pub fn compositor_live_bounds_dip(&self) -> Option<(f32, f32, f32, f32)> {
        self.live_shell_bounds_dip()
    }

    pub fn compositor_submitted_bounds_dip(&self) -> Option<(f32, f32, f32, f32)> {
        self.submitted_shell_bounds_dip()
    }

    pub fn compositor_pending_settle_delay_ms(&self) -> Option<u64> {
        self.pending_region_settle_delay_ms()
    }

    pub fn compositor_settle_region(&mut self) -> bool {
        self.settle_region()
    }

    pub fn compositor_capture_provenance(&self) -> Option<CaptureProvenance> {
        Some(self.capture_provenance())
    }

    pub fn compositor_resource_counts(&self) -> Option<CompositorResourceCounts> {
        Some(self.resource_counts())
    }

    pub fn compositor_inject_update_failure(&mut self) -> std::result::Result<(), String> {
        self.inject_update_failure()
    }

    pub(crate) fn recorder(&self) -> Result<capture::Recorder> {
        capture::Recorder::start(self.hwnd(), &self.device.d3d)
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

    pub fn dxgi_memory_info(&self) -> (u64, u64, u64) {
        let m = d2d::query_dxgi_memory_info(&self.device.d3d);
        (
            m.local_usage_bytes,
            m.local_budget_bytes,
            m.nonlocal_usage_bytes,
        )
    }

    pub fn cache_bytes(&self) -> (usize, usize) {
        (
            self.content.surface_cache_bytes(),
            self.content.cover_lru_bytes(),
        )
    }
}

/// Uses a brisk responsive duration for hover-only updates when the shell is
/// settled, while preserving the full transition motion during layout morphs.
fn content_timing(
    reduced_motion: bool,
    motion: Motion,
    duration_ms: u64,
    shell_changed: bool,
    shell_animating: bool,
    is_hover_only: bool,
) -> (Motion, u64) {
    if reduced_motion || duration_ms == 0 {
        return (motion, 0);
    }
    if is_hover_only && !shell_changed && !shell_animating {
        let hover_motion = Motion {
            profile: Profile::RESPONSIVE,
            rate: 26.,
            slow: motion.slow,
        };
        let hover_ms = ((Profile::RESPONSIVE.fade * 1.5).round() as u64)
            .saturating_mul(hover_motion.stretch())
            .min(duration_ms);
        return (hover_motion, hover_ms);
    }
    (motion, duration_ms)
}

/// Resolves the active content tint for the Apple HIG Dynamic Island key line
/// on dark surfaces, returning `None` when idle so the shell uses a neutral hairline.
fn key_line_accent(u: &UiState) -> Option<(u8, u8, u8)> {
    use crate::core::model::HudKind;

    if u.visual_state == visual_state::HUD {
        if let Some(hud) = &u.hud {
            return match hud.kind {
                HudKind::LowBattery | HudKind::BatteryWarning | HudKind::IncomingCall => {
                    Some((255, 69, 58))
                }
                HudKind::Charging | HudKind::ConnectedCall => Some((48, 209, 88)),
                HudKind::PomodoroDone => Some((255, 159, 10)),
                _ => None,
            };
        }
    }

    if u.has_battery && !u.charging && u.battery_pct <= 15 {
        return Some((255, 69, 58));
    }
    if u.timer_running {
        return Some(if u.break_mode {
            (48, 209, 88)
        } else {
            (255, 159, 10)
        });
    }
    if u.has_media && (u.playing || (u.visual_state == visual_state::EXPANDED && u.active_tab == 0))
    {
        return Some(u.cover_accent);
    }
    None
}

/// Phase A diagnostic: measure process, GDI/USER, handle, DXGI GPU memory, and
/// compositor cache checkpoints from raw startup through 1,000 transitions and idle.
pub fn run_memory_checkpoint_profile(
    out_path: &std::path::Path,
) -> std::result::Result<(), String> {
    use crate::core::model::AppEvent::*;
    use crate::core::model::{
        AppState, DeviceStatus, Language, OverlayShape, PanelMode, PanelScale,
    };
    use crate::core::state_machine::StateMachine;
    use crate::platform::win_util::{primary_monitor, query_process_memory_metrics};
    use crate::runtime::registry::PRODUCTION_WIDGETS;
    use crate::shell::geometry::compute_geometry_for_state_with_width;
    use windows::Win32::Graphics::{
        Direct2D::*, Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, DirectWrite::*,
        Dxgi::IDXGIDevice,
    };
    use windows::Win32::System::WinRT::Composition::ICompositorInterop;

    let mut csv = String::from(
        "checkpoint,working_set_mib,private_ws_mib,private_commit_mib,peak_ws_mib,peak_commit_mib,dxgi_local_mib,dxgi_budget_mib,dxgi_nonlocal_mib,handles,gdi_objects,user_objects,active_layers,pooled_layers,surface_cache_entries,surface_cache_kb,cover_lru_entries,cover_lru_kb,anim_creations,anim_starts\n",
    );
    let mib = |b: u64| b as f64 / (1024.0 * 1024.0);
    let mut record = |label: &str,
                      dxgi: (u64, u64, u64),
                      rc: CompositorResourceCounts,
                      cache_kb: (f64, f64),
                      stats: CompositorStats| {
        let m = query_process_memory_metrics();
        csv.push_str(&format!(
            "{label},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{},{},{},{},{},{},{:.1},{},{:.1},{},{}\n",
            mib(m.working_set_bytes),
            mib(m.private_working_set_bytes),
            mib(m.private_commit_bytes),
            mib(m.peak_working_set_bytes),
            mib(m.peak_pagefile_bytes),
            mib(dxgi.0),
            mib(dxgi.1),
            mib(dxgi.2),
            m.handle_count,
            m.gdi_objects,
            m.user_objects,
            rc.active_layers,
            rc.pooled_layers,
            rc.surface_cache_entries,
            cache_kb.0,
            rc.cover_lru_entries,
            cache_kb.1,
            stats.animation_creations,
            stats.animation_starts,
        ));
    };

    let pump_msgs = |ms: u64| {
        let start = Instant::now();
        let mut msg = MSG::default();
        loop {
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if start.elapsed().as_millis() as u64 >= ms {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    };

    // 1. Process startup
    record(
        "01_process_startup",
        (0, 0, 0),
        Default::default(),
        (0.0, 0.0),
        Default::default(),
    );

    // 2. Win32 window creation
    let window = Window(create_overlay_window()?);
    record(
        "02_win32_window",
        (0, 0, 0),
        Default::default(),
        (0.0, 0.0),
        Default::default(),
    );

    // 3. Composition initialization
    let (apt, queue, c, target) = (|| -> Result<_> {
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
        let target = unsafe {
            c.cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(window.0, true)?
        };
        Ok((apt, queue, c, target))
    })()
    .map_err(|e| format!("Composition init failed: {e}"))?;
    record(
        "03_composition_init",
        (0, 0, 0),
        Default::default(),
        (0.0, 0.0),
        Default::default(),
    );

    // 4. D3D11 device initialization
    let d3d: ID3D11Device = unsafe {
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
        )
        .map_err(|e| format!("D3D11CreateDevice failed: {e}"))?;
        d.ok_or_else(|| "D3D11CreateDevice returned None".to_string())?
    };
    let dxgi_info = d2d::query_dxgi_memory_info(&d3d);
    record(
        "04_d3d11_device",
        (
            dxgi_info.local_usage_bytes,
            dxgi_info.local_budget_bytes,
            dxgi_info.nonlocal_usage_bytes,
        ),
        Default::default(),
        (0.0, 0.0),
        Default::default(),
    );

    // 5. Direct2D + CompositionGraphicsDevice initialization
    let (d2d_device, d2d_factory, graphics) = unsafe {
        let dx: IDXGIDevice = d3d.cast().map_err(|e| e.to_string())?;
        let d2d_device = D2D1CreateDevice(&dx, None).map_err(|e| e.to_string())?;
        let d2d_factory: ID2D1Factory1 = d2d_device
            .GetFactory()
            .map_err(|e| e.to_string())?
            .cast()
            .map_err(|e| e.to_string())?;
        let graphics = c
            .cast::<ICompositorInterop>()
            .map_err(|e| e.to_string())?
            .CreateGraphicsDevice(&d2d_device)
            .map_err(|e| e.to_string())?;
        (d2d_device, d2d_factory, graphics)
    };
    let dxgi_info = d2d::query_dxgi_memory_info(&d3d);
    record(
        "05_d2d_init",
        (
            dxgi_info.local_usage_bytes,
            dxgi_info.local_budget_bytes,
            dxgi_info.nonlocal_usage_bytes,
        ),
        Default::default(),
        (0.0, 0.0),
        Default::default(),
    );

    // 6. DirectWrite initialization
    let write: IDWriteFactory =
        unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).map_err(|e| e.to_string())? };
    let dxgi_info = d2d::query_dxgi_memory_info(&d3d);
    record(
        "06_dwrite_init",
        (
            dxgi_info.local_usage_bytes,
            dxgi_info.local_budget_bytes,
            dxgi_info.nonlocal_usage_bytes,
        ),
        Default::default(),
        (0.0, 0.0),
        Default::default(),
    );

    // 7. Shell construction
    let counters = CounterBank::default();
    let shell = RetainedShell::new(&c, &counters).map_err(|e| e.to_string())?;
    let content_container = c.CreateContainerVisual().map_err(|e| e.to_string())?;
    content_container
        .SetClip(shell.content_clip(true))
        .map_err(|e| e.to_string())?;
    let root = c.CreateContainerVisual().map_err(|e| e.to_string())?;
    let children = root.Children().map_err(|e| e.to_string())?;
    children
        .InsertAtTop(&shell.notch_backdrop_layer)
        .map_err(|e| e.to_string())?;
    children
        .InsertAtTop(&shell.notch_layer)
        .map_err(|e| e.to_string())?;
    children
        .InsertAtTop(&shell.backdrop_body_visual)
        .map_err(|e| e.to_string())?;
    children
        .InsertAtTop(&shell.body_visual)
        .map_err(|e| e.to_string())?;
    children
        .InsertAtTop(&content_container)
        .map_err(|e| e.to_string())?;
    target.SetRoot(&root).map_err(|e| e.to_string())?;
    let dxgi_info = d2d::query_dxgi_memory_info(&d3d);
    record(
        "07_shell_construction",
        (
            dxgi_info.local_usage_bytes,
            dxgi_info.local_budget_bytes,
            dxgi_info.nonlocal_usage_bytes,
        ),
        Default::default(),
        (0.0, 0.0),
        counters.snapshot(),
    );

    // 8. Persistent animation initialization
    let content = ContentScene::new(&c, &counters).map_err(|e| e.to_string())?;
    let device = Device {
        graphics,
        d3d,
        d2d_device,
        d2d_factory,
        write,
    };
    let mut host = Host {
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
        smart_peek_bridge: false,
        prev_smart_peek_bridge: false,
        state: None,
        prev_visual_state: None,
        last_motion: None,
        synced_motion: None,
        frame_time_us: None,
        dirty: true,
        last_submitted_outcome: None,
        last_capture_provenance: RefCell::new(CaptureProvenance::NotCaptured),
        next_retry_at: None,
        retry_backoff_ms: 100,
    };
    let mon = primary_monitor();
    let dpi = mon.dpi_scale;
    host.set_canvas(480.0, 282.0, dpi)?;
    record(
        "08_persistent_animations",
        host.dxgi_memory_info(),
        host.resource_counts(),
        (
            host.cache_bytes().0 as f64 / 1024.0,
            host.cache_bytes().1 as f64 / 1024.0,
        ),
        host.stats(),
    );

    let mut sm = StateMachine::new(AppState {
        grid_modes: PRODUCTION_WIDGETS.modes().collect(),
        ..Default::default()
    });
    let mut t = 1_000u64;
    for ev in [
        SetReducedMotion(false),
        SetLanguage(Language::En),
        SetScale(PanelScale::Standard),
        SetShape(OverlayShape::Notch),
        ClockUpdated {
            hour: 21,
            minute: 43,
            text: "21:43".into(),
        },
        ClearMedia,
    ] {
        sm.handle_event(&ev, t);
    }

    let render_step = |host: &mut Host, sm: &StateMachine, t: u64| {
        let compact_w = crate::shell::geometry::estimate_compact_width_dip(sm.state());
        let g = compute_geometry_for_state_with_width(sm.state(), mon.work_area, dpi, compact_w);
        let ui = crate::app::widgets::snapshot_with_target(sm.state(), &g, &g, t);
        host.apply(&ui);
        let _ = host.render_now_timed();
    };

    let mut snap_host = |label: &str, host: &Host| {
        let (sb, cb) = host.cache_bytes();
        record(
            label,
            host.dxgi_memory_info(),
            host.resource_counts(),
            (sb as f64 / 1024.0, cb as f64 / 1024.0),
            host.stats(),
        );
    };

    // 9. First idle
    render_step(&mut host, &sm, t);
    pump_msgs(40);
    snap_host("09_first_idle", &host);

    // 10. First compact music
    t += 100;
    sm.handle_event(&ToggleSimulatedMedia, t);
    render_step(&mut host, &sm, t);
    pump_msgs(40);
    snap_host("10_first_compact_music", &host);

    // 11. First expansion
    t += 100;
    sm.handle_event(&PointerHoverChanged(true), t);
    render_step(&mut host, &sm, t);
    pump_msgs(40);
    snap_host("11_first_expansion", &host);

    // 12. First lyrics view
    t += 100;
    sm.handle_event(&ToggleLyricsClicked, t);
    render_step(&mut host, &sm, t);
    pump_msgs(40);
    snap_host("12_first_lyrics", &host);
    sm.handle_event(&ToggleLyricsClicked, t + 10);

    // 13. First inline volume change
    t += 100;
    sm.handle_event(&ToggleMusicVolumeClicked, t);
    sm.handle_event(
        &RealDeviceUpdated {
            device: DeviceStatus {
                audio_available: true,
                volume_pct: 72,
                muted: false,
                output_name: "Speakers (Realtek Audio)".into(),
                has_battery: true,
                battery_pct: 84,
                charging: true,
                brightness_supported: true,
                brightness_pct: 65,
                ..Default::default()
            },
            suppress_hud: true,
        },
        t,
    );
    render_step(&mut host, &sm, t);
    pump_msgs(40);
    snap_host("13_inline_volume", &host);

    // 14. First focus view
    t += 100;
    sm.handle_event(&SelectMode(PanelMode::Focus), t);
    render_step(&mut host, &sm, t);
    pump_msgs(40);
    snap_host("14_first_focus", &host);

    // 15. First mode grid
    t += 100;
    sm.handle_event(&ToggleModeGrid, t);
    render_step(&mut host, &sm, t);
    pump_msgs(40);
    snap_host("15_first_mode_grid", &host);
    sm.handle_event(&ToggleModeGrid, t + 10);
    sm.handle_event(&SelectMode(PanelMode::Music), t + 20);

    // 16. After 1,000 transitions (expand/collapse + playback ticks)
    for i in 0..500u64 {
        t += 120;
        sm.handle_event(&PointerHoverChanged(true), t);
        if i % 5 == 0 {
            sm.handle_event(&PlaybackTick1s, t);
        }
        render_step(&mut host, &sm, t);
        t += 120;
        sm.handle_event(&PointerHoverChanged(false), t);
        sm.tick(t + 100);
        render_step(&mut host, &sm, t + 100);
        if i % 10 == 0 {
            pump_msgs(2);
        }
    }
    pump_msgs(40);
    snap_host("16_after_1000_transitions", &host);

    // 17. After settlement
    pump_msgs(320);
    let _ = host.settle_region();
    pump_msgs(60);
    snap_host("17_after_settlement", &host);

    // 18. After prolonged idle (10 s)
    pump_msgs(10_000);
    snap_host("18_after_prolonged_idle", &host);

    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(out_path, &csv).map_err(|e| format!("write memory profile failed: {e}"))?;
    print!("{csv}");
    Ok(())
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use std::cell::Cell;
    use windows::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };

    // The test binary skips app startup. Match its DPI awareness before creating
    // the HWND so Windows does not rescale the fixed-pixel WGC fixtures.
    struct CaptureDpi(DPI_AWARENESS_CONTEXT);

    impl CaptureDpi {
        fn enter() -> Self {
            Self(unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            })
        }
    }

    impl Drop for CaptureDpi {
        fn drop(&mut self) {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }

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
    #[ignore = "requires interactive Windows Graphics Capture"]
    fn notch_top_stays_solid_after_smart_peek() {
        use std::time::{Duration, Instant};
        let _dpi = CaptureDpi::enter();
        let mut host = Host::new().unwrap();
        host.set_canvas(540., 282., 1.).unwrap();
        host.set_position_px(80, 80);
        let mut u = UiState {
            visible: true,
            shape: 0,
            skin: crate::core::model::SurfaceSkin::AppleOled,
            canvas_w: 540.,
            canvas_h: 282.,
            body_y: 0.,
            reduced_motion: false,
            ..Default::default()
        };
        u.layout.ui_scale = 1.;
        let mut failures = Vec::new();
        let recorder = host.recorder().unwrap();
        for (state, w, h, r) in [
            (visual_state::COMPACT_MUSIC, 190., 36., 18.),
            (visual_state::SMART_PEEK, 92., 6., 3.),
            (visual_state::COMPACT_MUSIC, 190., 36., 18.),
            (visual_state::EXPANDED, 420., 208., 28.),
        ] {
            u.visual_state = state;
            u.body_w = w;
            u.body_h = h;
            u.body_x = (540. - w) / 2.;
            u.corner_radius = r;
            u.shoulder = 14.;
            host.apply(&u);
            assert!(host.render_now_timed().presented);
            // Wait until the compositor spring settles plus a DWM frame margin so
            // slow/busy desktops never inspect a mid-flight frame from the previous size.
            let start = Instant::now();
            let mut settled_at: Option<Instant> = None;
            let mut last = None;
            while start.elapsed() < Duration::from_millis(2500) {
                capture::pump_capture();
                if let Some(frame) = recorder.next().unwrap() {
                    last = Some(frame);
                }
                if !host.is_animating() {
                    let done = *settled_at.get_or_insert_with(Instant::now);
                    if done.elapsed() >= Duration::from_millis(180) && last.is_some() {
                        break;
                    }
                }
            }
            if state == visual_state::SMART_PEEK {
                continue;
            }
            let (stride, _, pixels) = last.expect("live frame");
            for side in [0, 1] {
                let mut seams = 0;
                for dx in 2..14 {
                    let x = u.body_x as i32 + if side == 0 { dx } else { w as i32 - 1 - dx };
                    for y in 1..10 {
                        let i = ((y * stride + x) * 4) as usize;
                        if pixels[i..i + 4] != [0, 0, 0, 255] {
                            seams += 1;
                        }
                    }
                }
                eprintln!("width={w} side={side} seam pixels={seams}");
                if seams > 0 {
                    failures.push((w, side, seams));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }
    #[test]
    #[ignore = "requires interactive Windows Graphics Capture"]
    fn notch_rim_is_continuous_across_shoulders_walls_and_corners() {
        use std::time::{Duration, Instant};
        let _dpi = CaptureDpi::enter();
        let mut host = Host::new().unwrap();
        host.set_canvas(540., 282., 1.).unwrap();
        host.set_position_px(80, 80);
        for (label, state, w, h, r) in [
            ("expanded", visual_state::EXPANDED, 412., 208., 28.),
            ("compact", visual_state::COMPACT_MUSIC, 190., 36., 18.),
        ] {
            let mut u = UiState {
                visible: true,
                shape: 0,
                skin: crate::core::model::SurfaceSkin::AppleOled,
                visual_state: state,
                canvas_w: 540.,
                canvas_h: 282.,
                body_x: (540. - w) / 2.,
                body_y: 0.,
                body_w: w,
                body_h: h,
                corner_radius: r,
                shoulder: 14.,
                reduced_motion: true,
                ..Default::default()
            };
            u.layout.ui_scale = 1.;
            host.apply(&u);
            assert!(host.render_now_timed().presented);
            let recorder = host.recorder().unwrap();
            let start = Instant::now();
            let mut last = None;
            while start.elapsed() < Duration::from_millis(500) {
                capture::pump_capture();
                if let Some(frame) = recorder.next().unwrap() {
                    last = Some(frame);
                }
            }
            let (stride, height, pixels) = last.expect("live frame");
            let max_rgb = |x: i32, y: i32| -> u8 {
                if x < 0 || y < 0 || x >= stride || y >= height {
                    return 0;
                }
                let i = ((y * stride + x) * 4) as usize;
                pixels[i].max(pixels[i + 1]).max(pixels[i + 2])
            };
            let bx = u.body_x as i32;
            let bw = w as i32;
            let bh = h as i32;
            let mut missing_rows = Vec::new();
            for y in 0..bh {
                let l_vals: Vec<u8> = (bx - 16..bx + 42).map(|x| max_rgb(x, y)).collect();
                let r_vals: Vec<u8> = (bx + bw - 42..bx + bw + 16)
                    .map(|x| max_rgb(x, y))
                    .collect();
                let l_peak = l_vals.iter().copied().max().unwrap_or(0);
                let r_peak = r_vals.iter().copied().max().unwrap_or(0);
                let l_sum: u32 = l_vals.iter().map(|&v| v as u32).sum();
                let r_sum: u32 = r_vals.iter().map(|&v| v as u32).sum();
                if y < 18 || (label == "expanded" && (167..182).contains(&y)) || y == bh / 2 {
                    eprintln!("{label} y={y:3} L(pk={l_peak:2},sum={l_sum:3}) R(pk={r_peak:2},sum={r_sum:3})");
                }
                if l_peak < 15 || r_peak < 15 {
                    missing_rows.push((y, l_peak, r_peak));
                }
            }
            let bot_peak = (bh - 4..bh)
                .map(|y| max_rgb(bx + bw / 2, y))
                .max()
                .unwrap_or(0);
            eprintln!("{label} bottom_center_peak={bot_peak}");
            assert!(
                missing_rows.is_empty(),
                "{label}: missing/broken rim rows: {missing_rows:?}"
            );
            if label == "expanded" {
                let wall_peak = max_rgb(bx, bh / 2);
                assert!(
                    (wall_peak as i32 - bot_peak as i32).abs() <= 4,
                    "wall_peak={wall_peak} vs bot_peak={bot_peak}"
                );
                let junction_peak = (167..174)
                    .map(|y| (bx - 2..bx + 4).map(|x| max_rgb(x, y)).max().unwrap_or(0))
                    .max()
                    .unwrap_or(0);
                assert!(
                    junction_peak <= bot_peak + 3,
                    "junction spike: junction_peak={junction_peak} > bot_peak+3={}",
                    bot_peak + 3
                );
            }
        }
    }
    #[test]
    #[ignore = "requires interactive Windows Graphics Capture"]
    fn live_text_stays_visible_across_ticks() {
        use crate::ui::{view_model::lyric_status, UiRect};
        use std::time::{Duration, Instant};
        let _dpi = CaptureDpi::enter();
        let mut host = Host::new().unwrap();
        host.set_canvas(540., 282., 1.).unwrap();
        host.set_position_px(80, 80);
        host.content.clock_fixture = Some(windows::Win32::Foundation::SYSTEMTIME {
            wHour: 9,
            wMinute: 53,
            wSecond: 59,
            wMilliseconds: 200,
            ..Default::default()
        });
        let mut u = UiState {
            visible: true,
            has_media: true,
            playing: true,
            lyrics_enabled: true,
            lyrics_status: lyric_status::SYNCED,
            lyrics_panel_open: true,
            corner_radius: 18.,
            canvas_w: 540.,
            canvas_h: 282.,
            ..Default::default()
        };
        u.layout.ui_scale = 1.;
        u.layout.header_mode = UiRect {
            x: 140.,
            y: 0.,
            w: 140.,
            h: 32.,
        };
        u.layout.header_clock = u.layout.header_mode;
        u.layout.lyric_box = UiRect {
            x: 100.,
            y: 110.,
            w: 220.,
            h: 100.,
        };
        u.layout.timer_display = UiRect {
            x: 130.,
            y: 65.,
            w: 160.,
            h: 64.,
        };
        for (name, expanded, timer, x, y, w, h) in [
            ("compact timer", false, true, 246, 6, 48, 24),
            ("expanded timer", true, true, 202, 65, 136, 64),
            ("header", true, false, 288, 4, 44, 24),
            ("expanded lyrics", true, false, 163, 135, 200, 50),
            ("compact lyrics", false, false, 220, 5, 100, 26),
            ("compact clock", false, false, 260, 5, 52, 26),
        ] {
            u.visual_state = if expanded {
                visual_state::EXPANDED
            } else {
                visual_state::COMPACT_MUSIC
            };
            u.active_tab = if timer { 1 } else { 0 };
            u.timer_running = timer;
            u.has_media = name != "compact clock";
            u.playing = name != "compact clock";
            u.lyrics_enabled = name != "compact clock";
            u.body_h = if expanded { 230. } else { 36. };
            u.body_w = if expanded { 420. } else { 190. };
            u.body_x = (540. - u.body_w) / 2.;
            u.timer_text = "09:54".into();
            u.clock_text = if expanded {
                "Sun, 20 Dec  09:53"
            } else {
                "09:53"
            }
            .into();
            u.lyrics_line = "First line".into();
            u.lyrics_next_line = "A longer second line".into();
            u.lyrics_prev_line.clear();
            u.lyric_index = 0;
            u.lyric_track_key = "fixture".into();
            host.apply(&u);
            assert!(host.render_now_timed().presented);
            let recorder = host.recorder().unwrap();
            let start = Instant::now();
            let mut baseline_seen = false;
            while start.elapsed() < Duration::from_millis(900) {
                capture::pump_capture();
                if recorder.next().unwrap().is_some() {
                    baseline_seen = true;
                }
                if baseline_seen && start.elapsed() >= Duration::from_millis(650) {
                    break;
                }
            }
            u.timer_text = "09:53".into();
            u.clock_text = if expanded {
                "Sun, 20 Dec  09:54"
            } else {
                "09:54"
            }
            .into();
            u.lyrics_line = "A longer second line".into();
            u.lyrics_prev_line = "First line".into();
            u.lyrics_next_line.clear();
            u.lyric_index = 1;
            if name == "compact lyrics" {
                u.body_w = 260.;
                u.body_x = 140.;
            }
            host.apply(&u);
            assert!(host.render_now_timed().presented);
            let start = Instant::now();
            let mut samples = Vec::new();
            let mut centers = Vec::new();
            while start.elapsed() < Duration::from_millis(650) {
                capture::pump_capture();
                if let Some((stride, _, pixels)) = recorder.next().unwrap() {
                    let mut bright = 0;
                    let mut sum_y = 0;
                    let top = y + u.body_y as i32;
                    for row in top..top + h {
                        for col in x..x + w {
                            if pixels[((row * stride + col) * 4 + 1) as usize] > 80 {
                                bright += 1;
                                sum_y += row - top;
                            }
                        }
                    }
                    samples.push(bright);
                    centers.push(sum_y as f32 / bright.max(1) as f32);
                }
            }
            eprintln!("{name}: {samples:?}");
            if name.ends_with("lyrics") {
                let min = centers.iter().copied().fold(f32::INFINITY, f32::min);
                let max = centers.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                assert!(max - min > 1., "{name} {centers:?}");
            }
            assert!(
                samples.len() >= 2
                    && samples.iter().all(|&n| n > 10)
                    && samples.iter().any(|&n| n != samples[0]),
                "{name}: {samples:?}"
            );
        }
        assert_eq!(host.stats().rebuilds, 0);
    }

    #[test]
    #[ignore = "requires interactive Windows composition and D3D hardware"]
    fn marquee_and_pomodoro_submit_without_rebuild() {
        let mut host = Host::new().unwrap();
        host.set_canvas(540., 282., 1.).unwrap();
        let mut ui = UiState {
            visible: true,
            has_media: true,
            visual_state: visual_state::EXPANDED,
            body_w: 412.,
            body_h: 190.,
            body_x: 64.,
            corner_radius: 28.,
            title: "Laguna ".repeat(20),
            ..Default::default()
        };
        ui.layout.title = crate::ui::UiRect {
            x: 76.,
            y: 42.,
            w: 290.,
            h: 22.,
        };
        for reduced in [false, true, false] {
            ui.reduced_motion = reduced;
            host.apply(&ui);
            assert!(host.render_now_timed().presented);
            assert_eq!(host.content.marquee_active(), !reduced);
        }
        ui.active_tab = 1;
        ui.layout.ui_scale = 1.;
        ui.layout.timer_display = crate::ui::UiRect {
            x: 180.,
            y: 60.,
            w: 152.,
            h: 60.,
        };
        ui.timer_text = "15:00".into();
        ui.timer_running = true;
        ui.timer_remaining_ms = 900000;
        ui.timer_minutes = 25;
        ui.body_w = 434.;
        ui.body_h = 184.;
        host.apply(&ui);
        assert!(host.render_now_timed().presented);
        assert!(!host.content.marquee_active());
        for (ms, text) in [(899000, "14:59"), (898000, "14:58")] {
            ui.timer_remaining_ms = ms;
            ui.timer_text = text.into();
            host.apply(&ui);
            assert!(host.render_now_timed().presented);
        }
        for (state, w, h) in [
            (visual_state::COMPACT_MUSIC, 190., 36.),
            (visual_state::EXPANDED, 434., 184.),
        ] {
            ui.visual_state = state;
            ui.body_w = w;
            ui.body_h = h;
            ui.body_x = (540. - w) / 2.;
            host.apply(&ui);
            let before = host.stats();
            assert!(host.render_now_timed().presented);
            assert!(host.stats().animation_starts > before.animation_starts);
        }
        for dpi in [1., 1.25, 1.5, 1.75, 2.] {
            host.set_canvas(540., 282., dpi).unwrap();
            ui.reduced_motion = true;
            host.apply(&ui);
            host.render_now_timed();
            assert!(!host.is_animating());
            assert!(host.next_recovery_delay_ms().is_none());
        }
        assert_eq!(host.stats().rebuilds, 0);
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
            body_w: 196.,
            body_h: 36.,
            corner_radius: 18.,
            shoulder: 14.,
            ..Default::default()
        };
        ui.layout.ui_scale = 1.;
        for phase in ["first", "content", "upload", "dpi", "idle"] {
            match phase {
                "content" => ui.playing = true,
                "upload" => {
                    ui.visual_state = visual_state::EXPANDED;
                    ui.body_w = 412.;
                    ui.body_h = 190.;
                    ui.body_x = 34.;
                    ui.corner_radius = 28.;
                    ui.layout.cover = crate::ui::UiRect {
                        x: 16.,
                        y: 38.,
                        w: 54.,
                        h: 54.,
                    };
                    ui.cover = Some(crate::ui::CoverImage {
                        w: 16,
                        h: 8,
                        hash: 99,
                        rgba8: vec![255; 16 * 8 * 4].into(),
                    })
                }
                "dpi" => host.set_canvas(480., 282., 1.5).unwrap(),
                "idle" => {
                    ui.body_w = 196.;
                    ui.body_h = 36.;
                    ui.body_x = 142.;
                    ui.corner_radius = 18.;
                    ui.playing = false;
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
            assert_eq!(host.submitted_shell_bounds_dip().unwrap().2, ui.body_w);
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

    /// Exercises device-loss recovery through the production
    /// `DeadlineScheduler<TaskKey>` + `ShellTaskId::Recovery` + `NativeTimerState`
    /// + real Win32 `SetTimer`/`WM_TIMER` path without mutating `next_retry_at` directly.
    #[test]
    #[ignore = "requires interactive Windows composition and D3D hardware"]
    fn recover_via_production_event_loop() {
        use crate::runtime::scheduler::{
            DeadlineScheduler, NativeTimerAction, NativeTimerState, TaskPriority,
        };
        use crate::widgets::{ShellTaskId, TaskKey};
        use std::cell::RefCell;
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, KillTimer, PeekMessageW, SetTimer, TranslateMessage, MSG, PM_REMOVE,
            WM_TIMER,
        };

        let host = RefCell::new(Host::new().unwrap());
        host.borrow_mut().set_canvas(480., 282., 1.25).unwrap();
        let mut ui = UiState {
            visible: true,
            visual_state: visual_state::COMPACT_MUSIC,
            has_media: true,
            title: "Production Loop Recovery".into(),
            body_x: 144.,
            body_w: 196.,
            body_h: 36.,
            corner_radius: 18.,
            shoulder: 14.,
            ..Default::default()
        };
        ui.layout.ui_scale = 1.0;

        // First render succeeds cleanly.
        {
            let mut h = host.borrow_mut();
            h.apply(&ui);
            let step = h.render_now_timed();
            assert!(step.presented);
        }

        // Inject a double fault on a new visual update: draw fails with
        // DXGI_ERROR_DEVICE_REMOVED and the immediate rebuild fails at "init",
        // leaving the new state pending until the scheduled backoff retry fires.
        ui.playing = true;
        FAILURE.set(Some("init"));
        {
            let mut h = host.borrow_mut();
            h.apply(&ui);
            h.render_with_update(|_| {
                Err(windows::core::Error::from_hresult(
                    windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED,
                ))
            });
            assert!(
                h.next_recovery_delay_ms().is_some(),
                "double fault must schedule backoff retry"
            );
        }

        const SCHEDULER_TIMER_ID: usize = 9001;
        let hwnd = host.borrow().hwnd();
        let start = Instant::now();
        let now_ms = || start.elapsed().as_millis() as u64;
        let mut scheduler: DeadlineScheduler<TaskKey> = DeadlineScheduler::default();
        let mut native_timer = NativeTimerState::new();
        let mut arm_calls = 0usize;

        let sync_timer = |scheduler: &DeadlineScheduler<TaskKey>,
                          native_timer: &mut NativeTimerState,
                          fired_now: bool,
                          arm_calls: &mut usize| {
            let next = scheduler.next_deadline_ms();
            match native_timer.plan_sync(next, fired_now) {
                NativeTimerAction::Arm(deadline) => {
                    let delay = deadline.saturating_sub(now_ms()).max(16) as u32;
                    let ok = unsafe { SetTimer(Some(hwnd), SCHEDULER_TIMER_ID, delay, None) };
                    assert_ne!(ok, 0, "SetTimer must succeed on production HWND");
                    native_timer.on_arm_succeeded(deadline);
                    *arm_calls += 1;
                }
                NativeTimerAction::Disarm => {
                    let _ = unsafe { KillTimer(Some(hwnd), SCHEDULER_TIMER_ID) };
                    native_timer.on_disarm_succeeded();
                }
                NativeTimerAction::Noop => {}
            }
        };

        // Schedule recovery via the exact production TaskKey::Shell(ShellTaskId::Recovery).
        let first_delay = host.borrow().next_recovery_delay_ms().unwrap();
        scheduler.schedule(
            TaskKey::Shell(ShellTaskId::Recovery),
            now_ms() + first_delay,
            TaskPriority::Background,
        );
        sync_timer(&scheduler, &mut native_timer, false, &mut arm_calls);
        assert!(native_timer.is_armed());
        assert_eq!(arm_calls, 1, "must arm exactly one recovery timer");

        // Pump the real Win32 message queue until WM_TIMER fires and drives recovery.
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut recovery_tasks_executed = 0usize;
        let mut recovered = false;
        while Instant::now() < deadline && !recovered {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_TIMER && msg.wParam.0 == SCHEDULER_TIMER_ID {
                        let due = scheduler.take_due(now_ms());
                        for task in due {
                            if task.key == TaskKey::Shell(ShellTaskId::Recovery) {
                                recovery_tasks_executed += 1;
                                let mut h = host.borrow_mut();
                                let step = h.render_now_timed();
                                if let Some(next_ms) = h.next_recovery_delay_ms() {
                                    scheduler.schedule(
                                        TaskKey::Shell(ShellTaskId::Recovery),
                                        now_ms() + next_ms,
                                        TaskPriority::Background,
                                    );
                                } else if step.presented {
                                    recovered = true;
                                }
                            }
                        }
                        sync_timer(&scheduler, &mut native_timer, true, &mut arm_calls);
                    } else {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        unsafe {
            let _ = KillTimer(Some(hwnd), SCHEDULER_TIMER_ID);
        }

        let h = host.borrow();
        assert!(
            recovery_tasks_executed >= 1,
            "ShellTaskId::Recovery must execute via WM_TIMER without pointer input"
        );
        assert!(
            recovery_tasks_executed <= 4,
            "recovery must not spin in an infinite retry loop"
        );
        assert!(recovered, "host must recover automatically via WM_TIMER");
        assert!(h.next_recovery_delay_ms().is_none());
        assert!(
            scheduler.next_deadline_ms().is_none(),
            "recovery task must be cleared after success"
        );
        assert!(
            !native_timer.is_armed(),
            "Win32 timer must disarm once recovery succeeds"
        );
        assert_eq!(h.stats().d2d_begin_draw_calls, h.stats().d2d_end_draw_calls);
        assert!(h.resource_counts().active_layers > 0);
        assert_eq!(h.submitted_shell_bounds_dip().unwrap().2, 196.0);
    }

    #[test]
    fn production_recovery_scheduler_arms_single_timer_and_disarms_on_success() {
        use crate::runtime::scheduler::{
            DeadlineScheduler, NativeTimerAction, NativeTimerState, TaskPriority,
        };
        use crate::widgets::{ShellTaskId, TaskKey};

        let mut scheduler: DeadlineScheduler<TaskKey> = DeadlineScheduler::default();
        let mut timer = NativeTimerState::new();
        let key = TaskKey::Shell(ShellTaskId::Recovery);

        // Initial fault schedules a single recovery task at t = 1_250ms.
        scheduler.schedule(key, 1_250, TaskPriority::Background);
        assert_eq!(
            timer.plan_sync(scheduler.next_deadline_ms(), false),
            NativeTimerAction::Arm(1_250)
        );
        timer.on_arm_succeeded(1_250);

        // Duplicate schedule for the same deadline must not re-arm (Noop).
        scheduler.schedule(key, 1_250, TaskPriority::Background);
        assert_eq!(
            timer.plan_sync(scheduler.next_deadline_ms(), false),
            NativeTimerAction::Noop
        );

        // Due wakeup delivers ShellTaskId::Recovery; a second failure backs off to 2_000ms.
        let due = scheduler.take_due(1_250);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].key, key);
        scheduler.schedule(key, 2_000, TaskPriority::Background);
        assert_eq!(
            timer.plan_sync(scheduler.next_deadline_ms(), true),
            NativeTimerAction::Arm(2_000)
        );
        timer.on_arm_succeeded(2_000);

        // Recovery succeeds at t = 2_000ms -> no further task scheduled -> Disarm.
        let due2 = scheduler.take_due(2_000);
        assert_eq!(due2.len(), 1);
        assert_eq!(due2[0].key, key);
        assert!(scheduler.next_deadline_ms().is_none());
        assert_eq!(
            timer.plan_sync(scheduler.next_deadline_ms(), true),
            NativeTimerAction::Disarm
        );
        timer.on_disarm_succeeded();
        assert!(!timer.is_armed());
    }

    #[test]
    fn volatile_text_ids_are_classified_correctly() {
        use super::components::ElementId;
        assert!(ElementId::CompactLyric.is_volatile_text());
        assert!(ElementId::HeaderClock.is_volatile_text());
        assert!(ElementId::TimeElapsed.is_volatile_text());
        assert!(ElementId::TimeDuration.is_volatile_text());
        assert!(ElementId::TimeMainDisplay.is_volatile_text());
        assert!(ElementId::HudValue.is_volatile_text());
        assert!(!ElementId::TrackTitle.is_volatile_text());
        assert!(!ElementId::TrackArtist.is_volatile_text());
    }

    #[test]
    fn hover_only_updates_use_responsive_content_timing_when_settled() {
        let silky = Motion {
            profile: Profile::SILKY,
            ..Default::default()
        };
        let horizon = silky.horizon();

        // Settled hover-only update uses responsive profile and short duration.
        let (hm, hms) = content_timing(false, silky, horizon, false, false, true);
        assert_eq!(hm.profile, Profile::RESPONSIVE);
        assert_eq!(hms, 165);

        // If shell is still animating or changed, preserve the full transition motion.
        assert_eq!(
            content_timing(false, silky, horizon, false, true, true),
            (silky, horizon)
        );
        assert_eq!(
            content_timing(false, silky, horizon, true, false, true),
            (silky, horizon)
        );

        // Non-hover state transition preserves full motion.
        assert_eq!(
            content_timing(false, silky, horizon, false, false, false),
            (silky, horizon)
        );

        // Reduced motion stays immediate.
        assert_eq!(
            content_timing(true, silky, horizon, false, false, true).1,
            0
        );
    }
}
