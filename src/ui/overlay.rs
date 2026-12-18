//! Win32 layered window host for the Slint software renderer.
//!
//! The overlay is a fixed-size `WS_POPUP` layered window (`GogoIslandOverlay`)
//! that never resizes per animation frame. Slint renders incrementally
//! (`RepaintBufferType::ReusedBuffer`) directly into a premultiplied BGRA
//! Win32 DIBSection via a custom `TargetPixel`, eliminating redundant buffer
//! clears and full-frame RGBA-to-BGRA copies. The surface is presented
//! atomically to DWM via `UpdateLayeredWindow(ULW_ALPHA)`.
//!
//! The window is non-activating and never becomes foreground; all motion and hit
//! testing live in `shell::geometry` / `shell::interaction` and the app controller.

use std::rc::Rc;
use std::sync::OnceLock;

use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, TargetPixel,
};
use slint::platform::WindowEvent;
use slint::{ComponentHandle, LogicalSize};
use windows::core::w;
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HDC, HGDIOBJ, RGBQUAD,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW,
    RegisterClassExW, SetWindowLongPtrW, SetWindowPos, ShowWindow, UpdateLayeredWindow,
    HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_ERASEBKGND,
    WM_MOUSEACTIVATE, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::runtime::metrics;
use crate::ui::island_ui;
use crate::ui::slint_platform;
use crate::ui::view_model::{
    format_media_time, format_percent, format_remaining_time, CoverImage, UiRect, UiState,
};

const OVERLAY_CLASS: windows::core::PCWSTR = w!("GogoIslandOverlay");
const OVERLAY_TITLE: windows::core::PCWSTR = w!("GogoIsland Overlay");
const COVER_LRU_CAP: usize = 4;

/// 32-bpp little-endian premultiplied BGRA pixel matching Win32 DIBSection memory layout.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct BgraPremultipliedPixel {
    blue: u8,
    green: u8,
    red: u8,
    alpha: u8,
}

impl TargetPixel for BgraPremultipliedPixel {
    #[inline]
    fn blend(&mut self, color: PremultipliedRgbaColor) {
        let a = (u8::MAX - color.alpha) as u16;
        self.red = (self.red as u16 * a / 255) as u8 + color.red;
        self.green = (self.green as u16 * a / 255) as u8 + color.green;
        self.blue = (self.blue as u16 * a / 255) as u8 + color.blue;
        self.alpha = (self.alpha as u16 + color.alpha as u16
            - (self.alpha as u16 * color.alpha as u16) / 255) as u8;
    }

    #[inline]
    fn from_rgb(red: u8, green: u8, blue: u8) -> Self {
        Self {
            blue,
            green,
            red,
            alpha: 255,
        }
    }

    #[inline]
    fn background() -> Self {
        Self {
            blue: 0,
            green: 0,
            red: 0,
            alpha: 0,
        }
    }
}

static CLASS_REGISTRATION: OnceLock<Result<(), String>> = OnceLock::new();

struct Surface {
    mem_dc: HDC,
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
}

impl Surface {
    fn empty() -> Self {
        Self {
            mem_dc: HDC::default(),
            bitmap: windows::Win32::Graphics::Gdi::HBITMAP::default(),
            old_bitmap: HGDIOBJ::default(),
            bits: std::ptr::null_mut(),
            width: 0,
            height: 0,
        }
    }

    fn is_valid(&self) -> bool {
        !self.mem_dc.0.is_null()
            && !self.bitmap.0.is_null()
            && !self.bits.is_null()
            && self.width > 0
            && self.height > 0
    }

    unsafe fn release(&mut self) {
        if !self.mem_dc.0.is_null() {
            if !self.old_bitmap.0.is_null() {
                SelectObject(self.mem_dc, self.old_bitmap);
                self.old_bitmap = HGDIOBJ::default();
            }
            if !self.bitmap.0.is_null() {
                let _ = DeleteObject(self.bitmap.into());
                self.bitmap = windows::Win32::Graphics::Gdi::HBITMAP::default();
            }
            let _ = DeleteDC(self.mem_dc);
            self.mem_dc = HDC::default();
        } else if !self.bitmap.0.is_null() {
            let _ = DeleteObject(self.bitmap.into());
            self.bitmap = windows::Win32::Graphics::Gdi::HBITMAP::default();
        }
        self.bits = std::ptr::null_mut();
        self.width = 0;
        self.height = 0;
    }

    unsafe fn ensure(&mut self, width: i32, height: i32) -> Result<(), String> {
        if width <= 0 || height <= 0 {
            return Err("overlay surface size must be positive".to_string());
        }
        if self.is_valid() && self.width == width && self.height == height {
            return Ok(());
        }
        self.release();

        let mem_dc = windows::Win32::Graphics::Gdi::CreateCompatibleDC(None);
        if mem_dc.0.is_null() {
            return Err("CreateCompatibleDC failed for overlay".to_string());
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD::default()],
        };

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bitmap = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        {
            Ok(bitmap) => bitmap,
            Err(err) => {
                let _ = DeleteDC(mem_dc);
                return Err(format!("CreateDIBSection failed for overlay: {err}"));
            }
        };
        if bits.is_null() {
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(mem_dc);
            return Err("CreateDIBSection returned null bits for overlay".to_string());
        }

        let old_bitmap = SelectObject(mem_dc, bitmap.into());
        let pixel_count = (width as usize).saturating_mul(height as usize);
        std::ptr::write_bytes(bits as *mut u32, 0, pixel_count);
        self.mem_dc = mem_dc;
        self.bitmap = bitmap;
        self.old_bitmap = old_bitmap;
        self.bits = bits as *mut u32;
        self.width = width;
        self.height = height;
        Ok(())
    }
}

fn register_overlay_class() -> Result<(), String> {
    CLASS_REGISTRATION
        .get_or_init(|| unsafe {
            let hmodule: HMODULE =
                GetModuleHandleW(None).map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
            let hinstance = HINSTANCE(hmodule.0);
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: Default::default(),
                lpfnWndProc: Some(overlay_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: Default::default(),
                hCursor: cursor,
                hbrBackground: Default::default(),
                lpszMenuName: windows::core::PCWSTR::null(),
                lpszClassName: OVERLAY_CLASS,
                hIconSm: Default::default(),
            };
            let atom = RegisterClassExW(&wc);
            if atom == 0 {
                // A previous registration in this process (or a hot reload) owns the class.
                // Only report failure if the class truly is not available.
                let err = windows::core::Error::from_thread();
                if err.code().0 != 0 {
                    // ERROR_CLASS_ALREADY_EXISTS = 1410
                    if err.code().0 & 0xFFFF == 1410 {
                        return Ok(());
                    }
                    return Err(format!("RegisterClassExW(GogoIslandOverlay) failed: {err}"));
                }
            }
            Ok(())
        })
        .clone()
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => crate::app::message(hwnd, msg, wparam, lparam)
            .unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam)),
    }
}

pub(crate) fn create_overlay_window(native: bool) -> Result<HWND, String> {
    register_overlay_class()?;
    // SAFETY: registered class and module live for the entire process.
    let hmodule: HMODULE = unsafe { GetModuleHandleW(None) }
        .map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
    let hinstance = HINSTANCE(hmodule.0);

    let ex_style = (if native {
        windows::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP
    } else {
        WS_EX_LAYERED
    }) | WS_EX_TOOLWINDOW
        | WS_EX_TOPMOST
        | WS_EX_NOACTIVATE;
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            OVERLAY_CLASS,
            OVERLAY_TITLE,
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinstance),
            None,
        )
    }
    .map_err(|err| format!("CreateWindowExW(GogoIslandOverlay) failed: {err}"))?;

    Ok(hwnd)
}
/// QPC-measured software rasterization and Win32 presentation durations for a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStepTiming {
    pub rendered: bool,
    pub presented: bool,
    pub raster_us: u64,
    pub present_us: u64,
}

/// Deterministic 64-bit FNV-1a hash for renderer outcome identity verification.
pub fn outcome_hash_str(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in s.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Independent renderer-reported visual outcome of the last presented frame.
///
/// Captures both submitted shell geometry and rendered content identity so benchmarks
/// reject a renderer that updates only shell bounds without updating content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderedOutcome {
    pub body_dip: (f32, f32, f32, f32),
    pub visual_state: i32,
    pub active_tab: i32,
    pub lyrics_open: bool,
    pub mode_grid_open: bool,
    pub position_sec: u32,
    pub cover_hash: u64,
    pub title_hash: u64,
    pub layer_count: usize,
}

/// Owns the layered overlay window and its Slint software-rendered component.
pub struct OverlayHost {
    hwnd: HWND,
    component: island_ui::IslandWindow,
    window: Rc<MinimalSoftwareWindow>,
    surface: Surface,
    px_w: i32,
    px_h: i32,
    canvas_w: f32,
    canvas_h: f32,
    dpi_scale: f32,
    pos_x: i32,
    pos_y: i32,
    shown: bool,
    has_presented: bool,
    force_redraw: bool,
    click_through_all: bool,
    cover_key: Option<(u32, u32, u64)>,
    cover_lru: Vec<((u32, u32, u64), slint::Image)>,
    last_applied: Option<UiState>,
    last_submitted_outcome: Option<RenderedOutcome>,
}

impl OverlayHost {
    /// Create the overlay window (hidden) and its Slint component.
    ///
    /// Must be called on the thread that owns the UI message loop; the same
    /// thread must call `apply` / `render_now` / `show_overlay`.
    pub fn new() -> Result<Self, String> {
        slint_platform::ensure_platform()?;
        register_overlay_class()?;

        let window = slint_platform::new_reused_software_window()?;
        let component = match island_ui::IslandWindow::new() {
            Ok(component) => component,
            Err(err) => {
                slint_platform::discard_pending_window(&window);
                return Err(format!("failed to create Slint island component: {err}"));
            }
        };

        let hwnd = create_overlay_window(false)?;
        let mut host = Self {
            hwnd,
            component,
            window,
            surface: Surface::empty(),
            px_w: 0,
            px_h: 0,
            canvas_w: 480.0,
            canvas_h: 272.0,
            dpi_scale: 1.0,
            pos_x: 0,
            pos_y: 0,
            shown: false,
            has_presented: false,
            force_redraw: true,
            click_through_all: false,
            cover_key: None,
            cover_lru: Vec::with_capacity(COVER_LRU_CAP),
            last_applied: None,
            last_submitted_outcome: None,
        };

        // Show the component once so Slint attaches it to our software window
        // without trying to create a native window of its own.
        host.component
            .show()
            .map_err(|err| format!("failed to show Slint island component: {err}"))?;
        host.set_canvas(480.0, 272.0, 1.0)?;
        Ok(host)
    }

    /// Native overlay window handle.
    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Configure the fixed logical canvas and the DPI scale factor.
    ///
    /// The window is created once at its maximum canvas size; this only updates
    /// the physical buffer/backing surface when the logical canvas or DPI changes.
    pub fn set_canvas(
        &mut self,
        logical_w: f32,
        logical_h: f32,
        dpi_scale: f32,
    ) -> Result<(), String> {
        let cw = if logical_w.is_finite() && logical_w >= 1.0 {
            logical_w
        } else {
            1.0
        };
        let ch = if logical_h.is_finite() && logical_h >= 1.0 {
            logical_h
        } else {
            1.0
        };
        let sf = if dpi_scale.is_finite() && dpi_scale > 0.05 {
            dpi_scale
        } else {
            1.0
        };
        let px_w = (cw * sf).round().max(1.0) as i32;
        let px_h = (ch * sf).round().max(1.0) as i32;

        let resized = !self.surface.is_valid() || self.px_w != px_w || self.px_h != px_h;
        unsafe { self.surface.ensure(px_w, px_h)? };

        let size_changed = resized
            || (cw - self.canvas_w).abs() > 0.25
            || (ch - self.canvas_h).abs() > 0.25
            || (sf - self.dpi_scale).abs() > 0.001;

        self.canvas_w = cw;
        self.canvas_h = ch;
        self.dpi_scale = sf;
        self.px_w = px_w;
        self.px_h = px_h;

        if size_changed || !self.has_presented {
            let window = &self.window;
            window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: sf });
            window.set_size(LogicalSize::new(cw, ch));

            self.component.set_canvas_w(cw);
            self.component.set_canvas_h(ch);
            self.force_redraw = true;
            window.request_redraw();
            metrics::record_render_request();
        }
        Ok(())
    }

    /// Move the overlay window to a physical-pixel desktop position.
    pub fn set_position_px(&mut self, x: i32, y: i32) {
        self.pos_x = x;
        self.pos_y = y;
        if self.shown {
            let flags = SWP_NOACTIVATE | SWP_NOSIZE;
            unsafe {
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, 0, 0, flags);
            }
        }
    }

    /// Returns `true` once a full `UiState` snapshot has been applied and the
    /// overlay can take the zero-allocation morph geometry fast path.
    #[inline]
    pub fn can_fast_morph(&self) -> bool {
        self.last_applied.is_some() && !self.force_redraw
    }

    /// Zero-allocation fast path for animation frames where only the live shell
    /// morph contour changed (`body_x/y/w/h`, `corner_radius`, `shoulder`,
    /// `top_gap`, `visible`). Avoids rebuilding `UiState`, cloning strings/labels,
    /// or touching unchanged Slint layout/content properties.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_morph_geometry(
        &mut self,
        visible: bool,
        body_x: f32,
        body_y: f32,
        body_w: f32,
        body_h: f32,
        corner_radius: f32,
        shoulder: f32,
        top_gap: f32,
    ) -> bool {
        let Some(prev) = self.last_applied.as_mut() else {
            return false;
        };
        let bx = sanitize(body_x);
        let by = sanitize(body_y);
        let bw = sanitize(body_w);
        let bh = sanitize(body_h);
        let cr = sanitize(corner_radius);
        let sh = sanitize(shoulder);
        let tg = sanitize(top_gap);

        let changed = prev.visible != visible
            || (prev.body_x - bx).abs() > 0.005
            || (prev.body_y - by).abs() > 0.005
            || (prev.body_w - bw).abs() > 0.005
            || (prev.body_h - bh).abs() > 0.005
            || (prev.corner_radius - cr).abs() > 0.005
            || (prev.shoulder - sh).abs() > 0.005
            || (prev.top_gap - tg).abs() > 0.005;

        if !changed && !self.force_redraw {
            return false;
        }

        let c = &self.component;
        if prev.visible != visible {
            c.set_overlay_visible(visible);
            prev.visible = visible;
        }
        if (prev.body_x - bx).abs() > 0.005 {
            c.set_body_x(bx);
            prev.body_x = bx;
        }
        if (prev.body_y - by).abs() > 0.005 {
            c.set_body_y(by);
            prev.body_y = by;
        }
        if (prev.body_w - bw).abs() > 0.005 {
            c.set_body_w(bw);
            prev.body_w = bw;
        }
        if (prev.body_h - bh).abs() > 0.005 {
            c.set_body_h(bh);
            prev.body_h = bh;
        }
        if (prev.corner_radius - cr).abs() > 0.005 {
            c.set_corner_radius(cr);
            prev.corner_radius = cr;
        }
        if (prev.shoulder - sh).abs() > 0.005 {
            c.set_shoulder(sh);
            prev.shoulder = sh;
        }
        if (prev.top_gap - tg).abs() > 0.005 {
            c.set_top_gap(tg);
            prev.top_gap = tg;
        }

        self.force_redraw = false;
        self.window.request_redraw();
        metrics::record_render_request();
        true
    }

    /// Push a complete view-model snapshot into the Slint component, separating
    /// geometry, content, label, and artwork invalidations. Static snapshots
    /// avoid Slint property updates and suppress unnecessary redraws.
    pub fn apply(&mut self, state: &UiState) {
        let cw = if state.canvas_w.is_finite() && state.canvas_w >= 1.0 {
            state.canvas_w
        } else {
            self.canvas_w
        };
        let ch = if state.canvas_h.is_finite() && state.canvas_h >= 1.0 {
            state.canvas_h
        } else {
            self.canvas_h
        };
        if (cw - self.canvas_w).abs() > 0.25 || (ch - self.canvas_h).abs() > 0.25 {
            let _ = self.set_canvas(cw, ch, self.dpi_scale);
        }

        let prev = self.last_applied.as_ref();
        let geom_changed = prev.is_none_or(|p| {
            p.layout != state.layout
                || p.visible != state.visible
                || p.visual_state != state.visual_state
                || p.shape != state.shape
                || p.active_tab != state.active_tab
                || p.pinned != state.pinned
                || p.mode_grid_open != state.mode_grid_open
                || p.music_volume_open != state.music_volume_open
                || p.focus != state.focus
                || p.body_x != state.body_x
                || p.body_y != state.body_y
                || p.body_w != state.body_w
                || p.body_h != state.body_h
                || p.corner_radius != state.corner_radius
                || p.shoulder != state.shoulder
                || p.top_gap != state.top_gap
                || p.lyrics_panel_open != state.lyrics_panel_open
        });

        let cover_key = state
            .cover
            .as_ref()
            .filter(|c| c.is_valid())
            .map(|c| (c.w, c.h, c.hash));
        let artwork_changed = self.cover_key != cover_key
            || prev.is_none_or(|p| {
                p.cover.as_ref().is_some_and(CoverImage::is_valid) != cover_key.is_some()
            });

        let labels_changed = prev.is_none_or(|p| p.labels != state.labels);
        let grid_changed = prev.is_none_or(|p| p.grid_items != state.grid_items);
        let content_changed = prev.is_none_or(|p| {
            p.high_contrast != state.high_contrast
                || p.multi_session != state.multi_session
                || p.active_mode_name != state.active_mode_name
                || p.active_mode_accent != state.active_mode_accent
                || p.accent != state.accent
                || p.has_media != state.has_media
                || p.title != state.title
                || p.artist != state.artist
                || p.source_badge_kind != state.source_badge_kind
                || p.cover_seed != state.cover_seed
                || p.playing != state.playing
                || p.position_sec != state.position_sec
                || p.duration_sec != state.duration_sec
                || p.can_play_pause != state.can_play_pause
                || p.can_next != state.can_next
                || p.can_prev != state.can_prev
                || p.can_seek != state.can_seek
                || p.lyrics_prev_line != state.lyrics_prev_line
                || p.lyrics_line != state.lyrics_line
                || p.lyrics_next_line != state.lyrics_next_line
                || p.lyrics_enabled != state.lyrics_enabled
                || p.lyrics_status != state.lyrics_status
                || p.simulated != state.simulated
                || p.time_show_stopwatch != state.time_show_stopwatch
                || p.timer_text != state.timer_text
                || p.timer_running != state.timer_running
                || p.timer_finished != state.timer_finished
                || p.timer_minutes != state.timer_minutes
                || p.stopwatch_text != state.stopwatch_text
                || p.stopwatch_running != state.stopwatch_running
                || p.audio_available != state.audio_available
                || p.volume_pct != state.volume_pct
                || p.muted != state.muted
                || p.output_name != state.output_name
                || p.has_battery != state.has_battery
                || p.battery_pct != state.battery_pct
                || p.charging != state.charging
                || p.brightness_supported != state.brightness_supported
                || p.brightness_pct != state.brightness_pct
                || p.clock_text != state.clock_text
                || p.show_mascot != state.show_mascot
                || p.show_battery != state.show_battery
                || p.hud != state.hud
        });

        if !geom_changed
            && !artwork_changed
            && !labels_changed
            && !grid_changed
            && !content_changed
            && !self.force_redraw
        {
            return;
        }

        let artwork_image = if artwork_changed {
            cover_key.map(|key| {
                if self.cover_key != Some(key) {
                    let img = Self::get_or_upload_cover_image(
                        &mut self.cover_lru,
                        key,
                        state.cover.as_ref().expect("valid cover"),
                    );
                    self.cover_key = Some(key);
                    img
                } else {
                    Self::get_or_upload_cover_image(
                        &mut self.cover_lru,
                        key,
                        state.cover.as_ref().expect("valid cover"),
                    )
                }
            })
        } else {
            None
        };

        let to_rect = |r: UiRect| island_ui::UiRect {
            x: sanitize(r.x),
            y: sanitize(r.y),
            w: sanitize(r.w),
            h: sanitize(r.h),
        };

        let c = &self.component;
        if geom_changed {
            let l = &state.layout;
            c.set_overlay_visible(state.visible);
            c.set_visual_state(state.visual_state);
            c.set_shape(state.shape);
            c.set_active_tab(state.active_tab);
            c.set_pinned(state.pinned);
            c.set_mode_grid_open(state.mode_grid_open);
            c.set_music_volume_open(state.music_volume_open);
            c.set_focus_x(state.focus.x);
            c.set_focus_y(state.focus.y);
            c.set_focus_w(state.focus.width);
            c.set_focus_h(state.focus.height);
            c.set_body_x(sanitize(state.body_x));
            c.set_body_y(sanitize(state.body_y));
            c.set_body_w(sanitize(state.body_w));
            c.set_body_h(sanitize(state.body_h));
            c.set_target_body_w(sanitize(l.target_body_w));
            c.set_target_body_h(sanitize(l.target_body_h));
            c.set_ui_scale(sanitize(l.ui_scale));
            c.set_corner_radius(sanitize(state.corner_radius));
            c.set_shoulder(sanitize(state.shoulder));
            c.set_top_gap(sanitize(state.top_gap));
            c.set_lyrics_open(state.is_music_lyrics_open());

            c.set_rect_header_mode(to_rect(l.header_mode));
            c.set_rect_header_eyes(to_rect(l.header_eyes));
            c.set_rect_header_clock(to_rect(l.header_clock));
            c.set_rect_header_pin(to_rect(l.header_pin));
            c.set_rect_header_settings(to_rect(l.header_settings));
            c.set_rect_cover(to_rect(l.cover));
            c.set_rect_badge(to_rect(l.badge));
            c.set_rect_session_prev(to_rect(l.session_prev));
            c.set_rect_session_next(to_rect(l.session_next));
            c.set_rect_title(to_rect(l.title));
            c.set_subtitle_y(sanitize(l.subtitle_y));
            c.set_rect_lyric_box(to_rect(l.lyric_box));
            c.set_time_elapsed_x(sanitize(l.time_elapsed_x));
            c.set_time_duration_x(sanitize(l.time_duration_x));
            c.set_time_w(sanitize(l.time_w));
            c.set_time_y(sanitize(l.time_y));
            c.set_rect_seek_track(to_rect(l.seek_track));
            c.set_rect_music_vol_mute(to_rect(l.music_vol_mute));
            c.set_rect_music_vol_track(to_rect(l.music_vol_track));
            c.set_rect_lyric_btn(to_rect(l.lyric_btn));
            c.set_rect_prev_btn(to_rect(l.prev_btn));
            c.set_rect_play_btn(to_rect(l.play_btn));
            c.set_rect_next_btn(to_rect(l.next_btn));
            c.set_rect_music_vol_btn(to_rect(l.music_vol_btn));
            c.set_rect_device_mute(to_rect(l.device_mute));
            c.set_rect_device_vol_track(to_rect(l.device_vol_track));
            c.set_rect_time_subtab_timer(to_rect(l.time_subtab_timer));
            c.set_rect_time_subtab_stopwatch(to_rect(l.time_subtab_stopwatch));
            c.set_rect_timer_minus(to_rect(l.timer_minus));
            c.set_rect_timer_toggle(to_rect(l.timer_toggle));
            c.set_rect_timer_plus(to_rect(l.timer_plus));
            c.set_rect_timer_reset(to_rect(l.timer_reset));
            c.set_rect_stopwatch_toggle(to_rect(l.stopwatch_toggle));
            c.set_rect_stopwatch_reset(to_rect(l.stopwatch_reset));
        }

        if grid_changed {
            let model: Vec<island_ui::GridModeItem> = state
                .grid_items
                .iter()
                .map(|item| island_ui::GridModeItem {
                    kind: item.kind,
                    name: item.name.as_str().into(),
                    accent: slint::Color::from_rgb_u8(item.accent.0, item.accent.1, item.accent.2),
                    selected: item.selected,
                    focused: item.focused,
                    x: sanitize(item.rect.x),
                    y: sanitize(item.rect.y),
                    w: sanitize(item.rect.w),
                    h: sanitize(item.rect.h),
                })
                .collect();
            c.set_grid_items(slint::ModelRc::new(slint::VecModel::from(model)));
        }

        if artwork_changed {
            if let Some(image) = artwork_image {
                c.set_cover(image);
                c.set_has_cover(true);
            } else {
                c.set_has_cover(false);
                self.cover_key = None;
            }
        }

        if content_changed || labels_changed {
            c.set_high_contrast(state.high_contrast);
            c.set_multi_session(state.multi_session);
            c.set_active_mode_name(state.active_mode_name.as_str().into());
            let (mr, mg, mb) = state.active_mode_accent;
            c.set_mode_accent(slint::Color::from_rgb_u8(mr, mg, mb));
            let (r, g, b) = state.accent;
            c.set_accent(slint::Color::from_rgb_u8(r, g, b));

            // Media.
            c.set_has_media(state.has_media);
            c.set_track_title(state.title.as_str().into());
            c.set_track_artist(state.artist.as_str().into());
            c.set_source_badge_kind(state.source_badge_kind);
            c.set_cover_seed(state.cover_seed.min(i32::MAX as u32) as i32);
            c.set_playing(state.playing);
            c.set_position_sec(state.position_sec.min(i32::MAX as u32) as i32);
            c.set_duration_sec(state.duration_sec.min(i32::MAX as u32) as i32);
            c.set_can_play_pause(state.can_play_pause);
            c.set_can_next(state.can_next);
            c.set_can_prev(state.can_prev);
            c.set_can_seek(state.can_seek);

            let lyric_text = state.resolved_lyric_text();
            c.set_lyrics_enabled(state.lyrics_enabled);
            c.set_lyrics_prev_line(state.lyrics_prev_line.as_str().into());
            c.set_lyrics_text(lyric_text.as_str().into());
            c.set_lyrics_next_line(state.lyrics_next_line.as_str().into());
            c.set_lyrics_open(state.is_music_lyrics_open());
            c.set_simulated(state.simulated);
            c.set_elapsed_text(format_media_time(state.position_sec).as_str().into());
            c.set_duration_text(
                format_remaining_time(state.position_sec, state.duration_sec)
                    .as_str()
                    .into(),
            );

            // Time.
            c.set_time_show_stopwatch(state.time_show_stopwatch);
            c.set_timer_text(state.timer_text.as_str().into());
            c.set_timer_running(state.timer_running);
            c.set_timer_finished(state.timer_finished);
            c.set_timer_minutes(state.timer_minutes);
            let timer_minutes_text = format!(
                "{} {}",
                state.timer_minutes.max(0),
                state.labels.timer_minutes_unit
            );
            c.set_timer_minutes_text(timer_minutes_text.as_str().into());
            c.set_stopwatch_text(state.stopwatch_text.as_str().into());
            c.set_stopwatch_running(state.stopwatch_running);

            // Device.
            c.set_audio_available(state.audio_available);
            c.set_volume_pct(state.volume_pct);
            c.set_muted(state.muted);
            c.set_output_name(state.output_name.as_str().into());
            c.set_has_battery(state.has_battery);
            c.set_battery_pct(state.battery_pct);
            c.set_charging(state.charging);
            c.set_brightness_supported(state.brightness_supported);
            c.set_brightness_pct(state.brightness_pct);
            c.set_volume_text(if state.muted {
                state.labels.hud_muted.as_str().into()
            } else {
                format_percent(state.volume_pct).as_str().into()
            });
            c.set_battery_text(format_percent(state.battery_pct).as_str().into());
            c.set_brightness_text(format_percent(state.brightness_pct).as_str().into());

            // Idle.
            c.set_clock_text(state.clock_text.as_str().into());
            c.set_show_mascot(state.show_mascot);
            c.set_show_battery(state.show_battery);

            // HUD.
            let (hud_kind, hud_value, hud_label, hud_value_text) = match &state.hud {
                Some(hud) => {
                    let label = match hud.kind {
                        1 => state.labels.hud_muted.clone(),
                        2 => state.labels.hud_brightness.clone(),
                        _ => state.labels.hud_volume.clone(),
                    };
                    (
                        hud.kind,
                        hud.value_pct,
                        label,
                        format_percent(hud.value_pct),
                    )
                }
                None => (0, 0, String::new(), String::new()),
            };
            c.set_hud_kind(hud_kind);
            c.set_hud_value(hud_value);
            c.set_hud_label(hud_label.as_str().into());
            c.set_hud_value_text(hud_value_text.as_str().into());
        }

        if labels_changed {
            let l = &state.labels;
            c.set_lyrics_label(
                if l.tab_music == "Musik" {
                    "Lirik"
                } else {
                    "Lyrics"
                }
                .into(),
            );
            c.set_all_modes_label(l.all_modes_title.as_str().into());
            c.set_tab_music(l.tab_music.as_str().into());
            c.set_tab_time(l.tab_time.as_str().into());
            c.set_tab_device(l.tab_device.as_str().into());
            c.set_no_media_prompt(l.no_media_prompt.as_str().into());
            c.set_simulated_badge(l.simulated_badge.as_str().into());
            c.set_time_subtab_timer(l.time_subtab_timer.as_str().into());
            c.set_time_subtab_stopwatch(l.time_subtab_stopwatch.as_str().into());
            c.set_label_timer_start(l.timer_start.as_str().into());
            c.set_label_timer_pause(l.timer_pause.as_str().into());
            c.set_label_timer_reset(l.timer_reset.as_str().into());
            c.set_label_timer_finished(l.timer_finished.as_str().into());
            c.set_label_timer_again(l.timer_again.as_str().into());
            c.set_label_timer_done(l.timer_done.as_str().into());
            c.set_label_device_volume(l.device_volume.as_str().into());
            c.set_label_device_muted(l.device_muted.as_str().into());
            c.set_label_device_battery(l.device_battery.as_str().into());
            c.set_label_device_charging(l.device_charging.as_str().into());
            c.set_label_device_brightness(l.device_brightness.as_str().into());
            c.set_label_device_unavailable(l.device_unavailable.as_str().into());
            c.set_label_device_output(l.device_output.as_str().into());
        }

        self.last_applied = Some(state.clone());
        self.force_redraw = false;
        self.window.request_redraw();
        metrics::record_render_request();
    }

    fn get_or_upload_cover_image(
        cache: &mut Vec<((u32, u32, u64), slint::Image)>,
        key: (u32, u32, u64),
        cover: &CoverImage,
    ) -> slint::Image {
        if let Some(pos) = cache.iter().position(|(k, _)| *k == key) {
            let entry = cache.remove(pos);
            let img = entry.1.clone();
            cache.push(entry);
            metrics::record_artwork_cache_hit();
            return img;
        }
        let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
            &cover.rgba8,
            cover.w,
            cover.h,
        );
        let img = slint::Image::from_rgba8(buffer);
        metrics::record_artwork_conversion();
        if cache.len() >= COVER_LRU_CAP {
            cache.remove(0);
        }
        cache.push((key, img.clone()));
        img
    }

    /// Render and present a frame if Slint has pending changes.
    ///
    /// Returns `true` when a frame was rendered and presented.
    pub fn render_now(&mut self) -> bool {
        self.render_now_timed().presented
    }

    /// Render and present a frame while returning QPC-timed raster & present durations.
    pub fn render_now_timed(&mut self) -> RenderStepTiming {
        if self.px_w <= 0 || self.px_h <= 0 || !self.surface.is_valid() {
            return RenderStepTiming::default();
        }
        let px_w = self.px_w as usize;
        let expected = px_w.saturating_mul(self.px_h as usize);

        let window = Rc::clone(&self.window);
        let bits_ptr = self.surface.bits as *mut BgraPremultipliedPixel;
        let mut rendered = false;
        let mut empty_region = false;
        let raster_start = std::time::Instant::now();
        window.draw_if_needed(|renderer| {
            // SAFETY: `self.surface.is_valid()` guarantees `bits_ptr` points to a
            // valid, exclusive DIBSection buffer of `expected` 32-bpp BGRA pixels
            // until `self.surface` is dropped or reallocated.
            let slice = unsafe { std::slice::from_raw_parts_mut(bits_ptr, expected) };
            let region = renderer.render(slice, px_w);
            let box_size = region.bounding_box_size();
            empty_region = box_size.width == 0 || box_size.height == 0;
            rendered = true;
        });
        let raster_us = raster_start.elapsed().as_micros() as u64;
        if !rendered {
            return RenderStepTiming::default();
        }
        metrics::record_actual_render();
        if empty_region && self.has_presented {
            return RenderStepTiming {
                rendered: true,
                presented: false,
                raster_us,
                present_us: 0,
            };
        }

        let present_start = std::time::Instant::now();
        if let Err(err) = self.present() {
            // Presentation errors (e.g. session teardown) must not panic the UI thread.
            let _ = err;
            return RenderStepTiming {
                rendered: true,
                presented: false,
                raster_us,
                present_us: present_start.elapsed().as_micros() as u64,
            };
        }
        let present_us = present_start.elapsed().as_micros() as u64;
        metrics::record_present_call();
        self.has_presented = true;
        let c = &self.component;
        let title = c.get_track_title();
        self.last_submitted_outcome = Some(RenderedOutcome {
            body_dip: (
                c.get_body_x(),
                c.get_body_y(),
                c.get_body_w(),
                c.get_body_h(),
            ),
            visual_state: c.get_visual_state(),
            active_tab: c.get_active_tab(),
            lyrics_open: c.get_lyrics_open(),
            mode_grid_open: c.get_mode_grid_open(),
            position_sec: c.get_position_sec().max(0) as u32,
            cover_hash: if c.get_has_cover() {
                self.cover_key.map(|(_, _, h)| h).unwrap_or(0)
            } else {
                0
            },
            title_hash: outcome_hash_str(title.as_str()),
            layer_count: 1,
        });
        RenderStepTiming {
            rendered: true,
            presented: true,
            raster_us,
            present_us,
        }
    }

    /// Independent visual outcome of the last frame actually submitted by `present()`.
    pub fn last_rendered_outcome(&self) -> Option<RenderedOutcome> {
        self.last_submitted_outcome
    }

    /// Show the overlay without activating it or stealing foreground focus.
    pub fn show_overlay(&mut self) {
        if !self.has_presented {
            let _ = self.render_now();
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        self.shown = true;
    }

    /// Hide the overlay window.
    pub fn hide_overlay(&mut self) {
        if self.shown {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.shown = false;
        }
    }

    /// Optional global click-through toggle (`WS_EX_TRANSPARENT`).
    pub fn set_click_through_all(&mut self, enabled: bool) {
        if self.click_through_all == enabled {
            return;
        }
        self.click_through_all = enabled;
        unsafe {
            let style = GetWindowLongPtrW(
                self.hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
            );
            let transparent = WS_EX_TRANSPARENT.0 as isize;
            let new_style = if enabled {
                style | transparent
            } else {
                style & !transparent
            };
            if new_style != style {
                SetWindowLongPtrW(
                    self.hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
                    new_style,
                );
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    /// True if the overlay window is currently visible.
    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// Save a BGRA DIBSection surface to an uncompressed RGBA PNG / or capture raw buffer helper.
    pub fn copy_bgra_pixels(&self) -> (i32, i32, Vec<u8>) {
        if !self.surface.is_valid() || self.px_w <= 0 || self.px_h <= 0 {
            return (0, 0, Vec::new());
        }
        let byte_len = (self.px_w as usize)
            .saturating_mul(self.px_h as usize)
            .saturating_mul(4);
        let mut out = vec![0u8; byte_len];
        unsafe {
            std::ptr::copy_nonoverlapping(
                self.surface.bits as *const u8,
                out.as_mut_ptr(),
                byte_len,
            );
        }
        (self.px_w, self.px_h, out)
    }

    fn present(&self) -> Result<(), String> {
        if !self.surface.is_valid() {
            return Err("overlay surface is not allocated".to_string());
        }
        let dst = POINT {
            x: self.pos_x,
            y: self.pos_y,
        };
        let size = SIZE {
            cx: self.px_w,
            cy: self.px_h,
        };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&dst),
                Some(&size),
                Some(self.surface.mem_dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
        .map_err(|err| format!("UpdateLayeredWindow failed: {err}"))
    }
}

impl Drop for OverlayHost {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.0.is_null() {
                let _ = DestroyWindow(self.hwnd);
                self.hwnd = HWND::default();
            }
            self.surface.release();
        }
        // Drop component/window on the same thread while the Slint platform is alive.
        let _ = &self.component;
        let _ = &self.window;
    }
}

fn sanitize(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

#[cfg(test)]
mod smoke_tests {
    use super::*;
    use crate::ui::view_model::{lyric_status, visual_state, CoverImage};

    fn alpha_at(host: &OverlayHost, x: i32, y: i32) -> u8 {
        assert!(x >= 0 && y >= 0 && x < host.px_w && y < host.px_h);
        unsafe {
            let bytes = host.surface.bits as *const u8;
            *bytes.add(((y * host.px_w + x) as usize) * 4 + 3)
        }
    }

    #[test]
    fn overlay_smoke_renders_all_states() {
        let mut host = OverlayHost::new().expect("overlay new");
        assert!(!host.hwnd().0.is_null());
        let mut state = UiState {
            visible: true,
            canvas_w: 480.0,
            canvas_h: 272.0,
            body_x: 44.0,
            body_y: 28.0,
            body_w: 392.0,
            body_h: 30.0,
            corner_radius: 15.0,
            shape: 1,
            show_mascot: true,
            visual_state: visual_state::IDLE,
            ..Default::default()
        };
        host.apply(&state);
        assert!(host.render_now());
        assert!(
            alpha_at(&host, 46 + 4, 28 + 15) > 200,
            "idle body should be opaque"
        );
        assert_eq!(
            alpha_at(&host, 1, 1),
            0,
            "canvas corner must stay transparent"
        );

        // Compact music.
        state.body_h = 30.0;
        state.visual_state = visual_state::COMPACT_MUSIC;
        state.has_media = true;
        state.title = "Senja di Pelabuhan".into();
        state.artist = "Gogo".into();
        state.playing = true;
        state.duration_sec = 200;
        state.position_sec = 40;
        state.can_play_pause = true;
        host.apply(&state);
        assert!(host.render_now());
        assert!(alpha_at(&host, 50, 43) > 200);

        // Expanded music with cover and lyrics.
        state.visual_state = visual_state::EXPANDED;
        state.active_tab = 0;
        state.body_h = 182.0;
        state.body_y = 28.0;
        state.corner_radius = 28.0;
        state.shape = 0;
        state.can_next = true;
        state.can_prev = true;
        state.can_seek = true;
        state.simulated = true;
        state.lyrics_enabled = true;
        state.lyrics_status = lyric_status::SYNCED;
        state.lyrics_line = "Mentari tenggelam perlahan".into();
        state.cover = Some(CoverImage {
            w: 2,
            h: 2,
            hash: 7,
            rgba8: vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ]
            .into(),
        });
        host.apply(&state);
        assert!(host.render_now());
        assert!(alpha_at(&host, 60, 50) > 100, "shoulder/body pixels opaque");
        assert!(alpha_at(&host, 44 + 3, 28 + 150) > 200);

        // Wide lyrics variant.
        state.body_h = 244.0;
        state.lyrics_panel_open = true;
        host.apply(&state);
        assert!(host.render_now());
        assert!(alpha_at(&host, 44 + 200, 28 + 230) > 200);

        // Time panels.
        state.body_h = 182.0;
        state.lyrics_panel_open = false;
        state.active_tab = 1;
        state.time_show_stopwatch = false;
        host.apply(&state);
        assert!(host.render_now());
        assert!(alpha_at(&host, 60, 80) > 200);
        state.timer_finished = true;
        state.time_show_stopwatch = true;
        host.apply(&state);
        assert!(host.render_now());
        assert!(alpha_at(&host, 60, 80) > 200);

        // Device panel.
        state.active_tab = 2;
        state.audio_available = true;
        state.volume_pct = 64;
        state.has_battery = true;
        state.battery_pct = 87;
        state.charging = true;
        state.brightness_supported = true;
        state.brightness_pct = 45;
        state.output_name = "Speaker (Realtek)".into();
        host.apply(&state);
        assert!(host.render_now());
        assert!(alpha_at(&host, 60, 100) > 200);

        // HUD.
        state.visual_state = visual_state::HUD;
        state.body_w = 244.0;
        state.body_h = 48.0;
        state.corner_radius = 24.0;
        state.hud = Some(crate::ui::view_model::HudView {
            kind: 0,
            value_pct: 70,
        });
        host.apply(&state);
        assert!(host.render_now());
        assert!(alpha_at(&host, 60, 50) > 200);
        assert_eq!(alpha_at(&host, 479, 271), 0);

        host.show_overlay();
        host.hide_overlay();
        host.set_position_px(10, 20);
    }

    #[test]
    fn reused_buffer_skips_static_renders_caches_artwork_and_has_no_ghosting() {
        metrics::reset();
        metrics::set_enabled(true);

        let mut host = OverlayHost::new().expect("overlay new");
        let cover_a = CoverImage {
            w: 2,
            h: 2,
            hash: 111,
            rgba8: vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ]
            .into(),
        };
        let cover_b = CoverImage {
            w: 2,
            h: 2,
            hash: 222,
            rgba8: vec![
                10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 255, 200, 100, 255,
            ]
            .into(),
        };

        let mut state = UiState {
            visible: true,
            canvas_w: 480.0,
            canvas_h: 272.0,
            body_x: 44.0,
            body_y: 28.0,
            body_w: 392.0,
            body_h: 182.0,
            corner_radius: 28.0,
            visual_state: visual_state::EXPANDED,
            has_media: true,
            title: "Track A".into(),
            cover: Some(cover_a.clone()),
            ..Default::default()
        };

        host.apply(&state);
        assert!(host.render_now());
        assert!(alpha_at(&host, 200, 180) > 200, "expanded body opaque");

        // Static apply + render_now produces zero redundant renders or conversions.
        let before = metrics::snapshot();
        host.apply(&state);
        assert!(!host.render_now(), "static frame must not re-render");
        let after = metrics::snapshot();
        assert_eq!(after.actual_renders, before.actual_renders);
        assert_eq!(after.artwork_conversions, before.artwork_conversions);

        // Switch to cover B, then back to cached cover A (LRU cache hit!).
        state.cover = Some(cover_b);
        host.apply(&state);
        assert!(host.render_now());
        let before_hit = metrics::snapshot();
        state.cover = Some(cover_a);
        host.apply(&state);
        assert!(host.render_now());
        let after_hit = metrics::snapshot();
        assert_eq!(
            after_hit.artwork_cache_hits,
            before_hit.artwork_cache_hits + 1
        );
        assert_eq!(
            after_hit.artwork_conversions,
            before_hit.artwork_conversions
        );

        // Collapse from Expanded 392x182 down to Idle 120x30 capsule: previous expanded pixels must be cleared.
        state.visual_state = visual_state::IDLE;
        state.shape = 1;
        state.body_x = 180.0;
        state.body_w = 120.0;
        state.body_h = 30.0;
        state.corner_radius = 15.0;
        state.cover = None;
        host.apply(&state);
        assert!(host.render_now());
        assert_eq!(
            alpha_at(&host, 80, 150),
            0,
            "ghost pixel in old expanded body cleared"
        );
        assert_eq!(
            alpha_at(&host, 200, 180),
            0,
            "ghost pixel below collapsed pill cleared"
        );
        assert!(
            alpha_at(&host, 240, 43) > 200,
            "collapsed idle pill remains opaque"
        );
    }
}
