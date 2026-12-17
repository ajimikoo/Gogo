//! UI-thread desktop target with antialiased Direct2D shell geometry,
//! retained semantic shared-element layers, and hardened resource recovery.
use crate::ui::{
    overlay::{create_overlay_window, outcome_hash_str, RenderStepTiming, RenderedOutcome},
    UiState,
};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::{
    core::{w, Interface, Result, HSTRING},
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
mod profile;
mod recovery;
mod shell_geom;
use paint::{Layer, TextAlign, TextFormatKey};
use profile::Op;
use recovery::RecoveryController;
use shell_geom::ShellContourPx;
use windows_numerics::{Vector2, Vector3};

/// Balanced WinRT STA guard. Dropped last so `RoUninitialize` runs after
/// `DispatcherGuard` has initiated queue shutdown.
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balanced on the same UI thread after releasing the dispatcher.
        unsafe { RoUninitialize() }
    }
}

/// Deterministic ownership guard for `DispatcherQueueController`.
/// Guarantees `ShutdownQueueAsync` runs even if `Host::attach()` fails mid-construction.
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
    round_stroke: ID2D1StrokeStyle,
    write: IDWriteFactory,
    text_formats: HashMap<TextFormatKey, IDWriteTextFormat>,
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
            let round_stroke = ID2D1Factory::CreateStrokeStyle(
                &d2d_factory,
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 4.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )?;
            let graphics = c.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&d2)?;
            let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                graphics,
                d3d,
                d2d_factory,
                round_stroke,
                write,
                text_formats: HashMap::with_capacity(24),
            })
        }
    }

    pub(super) fn get_or_create_text_format(
        &mut self,
        size_px: f32,
        weight: u16,
        align: TextAlign,
        wrap: bool,
    ) -> Result<IDWriteTextFormat> {
        let key = TextFormatKey {
            size_tenths: (size_px.clamp(4.0, 200.0) * 10.0).round() as u16,
            weight,
            align,
            wrap,
        };
        if let Some(fmt) = self.text_formats.get(&key) {
            return Ok(fmt.clone());
        }
        // Keep cache bounded so arbitrary DPI/scale changes never leak unbounded formats.
        if self.text_formats.len() >= 64 {
            self.text_formats.clear();
        }
        let dw_weight = match weight {
            700.. => DWRITE_FONT_WEIGHT_BOLD,
            600..=699 => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            500..=599 => DWRITE_FONT_WEIGHT_MEDIUM,
            _ => DWRITE_FONT_WEIGHT_NORMAL,
        };
        // SAFETY: `self.write` is valid for the lifetime of `Device`.
        let format = unsafe {
            let format = self.write.CreateTextFormat(
                w!("Segoe UI"),
                None,
                dw_weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                key.size_tenths as f32 * 0.1,
                w!("en-us"),
            )?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            format.SetTextAlignment(match align {
                TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            let sign = self.write.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &sign,
            )?;
            format
        };
        self.text_formats.insert(key, format.clone());
        Ok(format)
    }
}

#[derive(Clone, Copy, Default)]
struct SyncedContent {
    visual_state: i32,
    active_tab: i32,
    lyrics_open: bool,
    mode_grid_open: bool,
    position_sec: u32,
    cover_hash: u64,
    title_hash: u64,
    layer_count: usize,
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
    last_synced_content: Option<SyncedContent>,
    last_submitted_outcome: Option<RenderedOutcome>,
    bounds: CompositionPropertySet,
    animating: bool,
    motion_gen: u64,
    recovery: RecoveryController,
    device: Device,
    target: DesktopWindowTarget,
    c: Compositor,
    window: Window,
    _queue: DispatcherGuard,
    _apt: Apartment,
    dpi: f32,
    canvas_px: (i32, i32),
    shown: bool,
    state: Option<UiState>,
    dirty: bool,
    geometry_dirty: bool,
    mode: Option<(i32, i32, bool, bool)>,
    mode_just_changed: bool,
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
        // Wrapped immediately in `DispatcherGuard` so any subsequent `?` failure
        // shuts down the queue deterministically before `apt` drops.
        let queue = DispatcherGuard(unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: std::mem::size_of::<DispatcherQueueOptions>() as _,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?
        });
        let c = Compositor::new()?;
        // SAFETY: the HWND outlives the desktop target (field drop order guarantees target closes first).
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
            layers: Vec::with_capacity(32),
            covers: Vec::with_capacity(4),
            content,
            content_clip,
            shell,
            shell_surface: None,
            shell_surface_size: (0, 0),
            last_shell_contour: None,
            last_synced_content: None,
            last_submitted_outcome: None,
            bounds,
            animating: false,
            motion_gen: 0,
            recovery: RecoveryController::new(),
            device,
            target,
            c,
            window,
            _queue: queue,
            _apt: apt,
            dpi: 1.0,
            canvas_px: (0, 0),
            shown: false,
            state: None,
            dirty: true,
            geometry_dirty: true,
            mode: None,
            mode_just_changed: false,
            region: None,
            region_points: Vec::new(),
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.window.0
    }

    /// Returns the independent visual outcome of the last frame submitted by this renderer.
    pub fn last_rendered_outcome(&self) -> Option<RenderedOutcome> {
        self.last_submitted_outcome
    }

    /// Returns milliseconds until the next autonomous recovery retry when a prior
    /// graphics rebuild failed, or `None` when healthy.
    pub fn next_recovery_delay_ms(&self) -> Option<u64> {
        self.recovery.next_retry_delay_ms(Instant::now())
    }

    /// Exports opt-in native profiler counters if `GOGOISLAND_NATIVE_PROFILE` is set.
    pub fn flush_profile(&self) {
        profile::flush_report();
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
            let prev_reveal = paint::RevealMask::from_ui(u);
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
            if paint::RevealMask::from_ui(u) != prev_reveal {
                self.dirty = true;
            }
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
        let (cw, ch) = self.canvas_px;
        let (update_rect, origin_offset) = if let Some(prev) = self.last_shell_contour {
            let r1 = prev.bounds_rect(cw, ch);
            let r2 = contour.bounds_rect(cw, ch);
            let union = RECT {
                left: r1.left.min(r2.left),
                top: r1.top.min(r2.top),
                right: r1.right.max(r2.right),
                bottom: r1.bottom.max(r2.bottom),
            };
            // SAFETY: one outstanding draw per device, always ended even on paint errors.
            let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(Some(&union), &mut p)? };
            let off = (
                p.x as f32 - union.left as f32,
                p.y as f32 - union.top as f32,
            );
            (dc, off)
        } else {
            // SAFETY: full surface clear on first paint after creation/resize.
            let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut p)? };
            (dc, (p.x as f32, p.y as f32))
        };
        let res = shell_geom::paint_shell(
            &update_rect,
            &self.device.d2d_factory,
            origin_offset,
            contour,
        );
        drop(update_rect);
        // SAFETY: pairs the successful BeginDraw above.
        unsafe {
            interop.EndDraw()?;
        }
        res
    }

    fn update(&mut self) -> Result<bool> {
        let (contour, dip_rect, body_vec4, mode) = {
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
                (u.body_x, u.body_y, u.body_w, u.body_h),
                animation::body(
                    u.canvas_w, u.body_w, u.body_h, u.top_gap, u.shoulder, self.dpi,
                ),
                (
                    u.visual_state,
                    u.active_tab,
                    u.mode_grid_open,
                    u.lyrics_panel_open,
                ),
            )
        };
        let key = contour.region_key();
        let mut changed = false;

        // 1. Update GPU-antialiased D2D shell contour whenever fractional geometry changes.
        let shell_changed = self
            .last_shell_contour
            .is_none_or(|prev| !prev.approx_eq(contour));
        if shell_changed {
            let t_shell = profile::start();
            self.paint_shell_contour(contour)?;
            profile::finish(Op::ShellPaint, t_shell);
            // Clip content container to the live visual body so sprites never bleed into the AA margin.
            let t_clip = profile::start();
            let (cw, ch) = (self.canvas_px.0 as f32, self.canvas_px.1 as f32);
            self.content_clip.SetLeftInset(contour.x.max(0.0))?;
            self.content_clip
                .SetRightInset((cw - (contour.x + contour.w)).max(0.0))?;
            self.content_clip.SetTopInset(0.0)?;
            self.content_clip
                .SetBottomInset((ch - (contour.y + contour.h)).max(0.0))?;
            profile::finish(Op::ContentClip, t_clip);
            // Commit cached contour transactionally only after paint + all clip insets succeed.
            self.last_shell_contour = Some(contour);
            changed = true;
        }

        // 2. Update cross-process Win32 input routing region only when quantized integer contour changes.
        let region_changed = self.region != Some(key);
        if region_changed {
            let t_reg = profile::start();
            shell_geom::apply_input_region(self.hwnd(), &mut self.region_points, key)?;
            profile::finish(Op::RegionApply, t_reg);
            changed = true;
            let y = key[1];
            if !self.animating {
                self.bounds
                    .InsertVector4(&HSTRING::from("Body"), body_vec4)?;
            }
            if self.region.is_none_or(|previous| previous[1] != y) {
                self.content.SetOffset(Vector3 {
                    x: 0.0,
                    y: y as f32,
                    z: 0.0,
                })?;
            }
            self.region = Some(key);
        }

        // 3. Synchronize retained semantic layers (zero UiState::clone, no blanket fade!).
        if self.dirty {
            self.mode_just_changed = self.mode.is_some() && self.mode != Some(mode);
            if self.mode != Some(mode) {
                self.mode = Some(mode);
            }
            let u_owned = self.state.take().unwrap();
            let t_sync = profile::start();
            let sync_res = self.sync_layers(&u_owned);
            profile::finish(Op::LayerSyncTotal, t_sync);
            let synced = SyncedContent {
                visual_state: u_owned.visual_state,
                active_tab: u_owned.active_tab,
                lyrics_open: u_owned.is_music_lyrics_open(),
                mode_grid_open: u_owned.mode_grid_open,
                position_sec: u_owned.position_sec,
                cover_hash: u_owned
                    .cover
                    .as_ref()
                    .filter(|c| c.is_valid())
                    .map(|c| c.hash)
                    .unwrap_or(0),
                title_hash: outcome_hash_str(&u_owned.title),
                layer_count: self.layers.len(),
            };
            self.state = Some(u_owned);
            let did_sync = sync_res?;
            self.last_synced_content = Some(synced);
            changed |= did_sync;
            self.mode_just_changed = false;
        }

        if changed {
            let sc = self.last_synced_content.unwrap_or_default();
            self.last_submitted_outcome = Some(RenderedOutcome {
                body_dip: dip_rect,
                visual_state: sc.visual_state,
                active_tab: sc.active_tab,
                lyrics_open: sc.lyrics_open,
                mode_grid_open: sc.mode_grid_open,
                position_sec: sc.position_sec,
                cover_hash: sc.cover_hash,
                title_hash: sc.title_hash,
                layer_count: sc.layer_count,
            });
        }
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
        self.geometry_dirty = true;
        self.region = None;
        self.update()
    }

    pub fn render_now_timed(&mut self) -> RenderStepTiming {
        if !self.dirty && !self.geometry_dirty {
            return Default::default();
        }
        let now = Instant::now();
        if !self.recovery.can_attempt(now) {
            return Default::default();
        }
        crate::runtime::metrics::record_render_request();
        let t = Instant::now();
        let mut recovery = self.recovery.clone();
        let mut dirty = self.dirty;
        let mut geometry_dirty = self.geometry_dirty;
        let submitted = recovery::run_with_recovery(
            self,
            &mut recovery,
            &mut dirty,
            &mut geometry_dirty,
            now,
            |host| host.update(),
            |host| host.rebuild(),
        );
        self.recovery = recovery;
        self.dirty = dirty;
        self.geometry_dirty = geometry_dirty;
        if submitted {
            crate::runtime::metrics::record_actual_render();
            crate::runtime::metrics::record_present_call();
        }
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
        // Keep the shrinking opaque contour interactive through collapse so hover-reversal
        // responds immediately; transparent outside space is already click-through via SetWindowRgn.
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
        profile::flush_report();
        let _ = self.target.Close();
        let _ = self.c.Close();
        // `_queue: DispatcherGuard` shuts down the queue automatically after `target` & `c` close,
        // and before `_apt: Apartment` calls `RoUninitialize`.
    }
}

#[cfg(test)]
mod tests;
