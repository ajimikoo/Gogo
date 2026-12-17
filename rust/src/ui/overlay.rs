//! Win32 layered window host for the Slint software renderer.
//!
//! The overlay is a fixed-size `WS_POPUP` layered window (`GogoIslandOverlay`)
//! that never resizes per animation frame. Each frame Slint renders the island
//! into a premultiplied RGBA buffer, which is swizzled to premultiplied BGRA and
//! presented atomically with `UpdateLayeredWindow(ULW_ALPHA)`.
//!
//! The window is non-activating and never becomes foreground; all motion and hit
//! testing live in `core::layout` and the app controller.

use std::rc::Rc;
use std::sync::OnceLock;

use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor};
use slint::platform::WindowEvent;
use slint::{ComponentHandle, LogicalSize};
use windows::core::w;
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB,
    BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HDC, HGDIOBJ, RGBQUAD,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW,
    RegisterClassExW, SetWindowLongPtrW, SetWindowPos, ShowWindow, UpdateLayeredWindow,
    HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOZORDER, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_ERASEBKGND,
    WM_MOUSEACTIVATE, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::ui::island_ui;
use crate::ui::slint_platform;
use crate::ui::view_model::{format_media_time, format_percent, CoverImage, UiState};

const OVERLAY_CLASS: windows::core::PCWSTR = w!("GogoIslandOverlay");
const OVERLAY_TITLE: windows::core::PCWSTR = w!("GogoIsland Overlay");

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
        let bitmap = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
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

/// Owns the layered overlay window and its Slint software-rendered component.
pub struct OverlayHost {
    hwnd: HWND,
    component: island_ui::IslandWindow,
    window: Rc<MinimalSoftwareWindow>,
    surface: Surface,
    render_buffer: Vec<PremultipliedRgbaColor>,
    px_w: i32,
    px_h: i32,
    canvas_w: f32,
    canvas_h: f32,
    dpi_scale: f32,
    pos_x: i32,
    pos_y: i32,
    shown: bool,
    has_presented: bool,
    click_through_all: bool,
    cover_key: Option<(u32, u32, u64)>,
}

impl OverlayHost {
    /// Create the overlay window (hidden) and its Slint component.
    ///
    /// Must be called on the thread that owns the UI message loop; the same
    /// thread must call `apply` / `render_now` / `show_overlay`.
    pub fn new() -> Result<Self, String> {
        slint_platform::ensure_platform()?;
        register_overlay_class()?;

        let window = slint_platform::new_software_window()?;
        let component = match island_ui::IslandWindow::new() {
            Ok(component) => component,
            Err(err) => {
                slint_platform::discard_pending_window(&window);
                return Err(format!("failed to create Slint island component: {err}"));
            }
        };

        let hmodule: HMODULE =
            unsafe { GetModuleHandleW(None) }.map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
        let hinstance = HINSTANCE(hmodule.0);

        let ex_style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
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

        let mut host = Self {
            hwnd,
            component,
            window,
            surface: Surface::empty(),
            render_buffer: Vec::new(),
            px_w: 0,
            px_h: 0,
            canvas_w: 480.0,
            canvas_h: 272.0,
            dpi_scale: 1.0,
            pos_x: 0,
            pos_y: 0,
            shown: false,
            has_presented: false,
            click_through_all: false,
            cover_key: None,
        };

        // Show the component once so Slint attaches it to our software window
        // without trying to create a native window of its own.
        host.component.show().map_err(|err| format!("failed to show Slint island component: {err}"))?;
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
    pub fn set_canvas(&mut self, logical_w: f32, logical_h: f32, dpi_scale: f32) -> Result<(), String> {
        let cw = if logical_w.is_finite() && logical_w >= 1.0 { logical_w } else { 1.0 };
        let ch = if logical_h.is_finite() && logical_h >= 1.0 { logical_h } else { 1.0 };
        let sf = if dpi_scale.is_finite() && dpi_scale > 0.05 { dpi_scale } else { 1.0 };
        let px_w = (cw * sf).round().max(1.0) as i32;
        let px_h = (ch * sf).round().max(1.0) as i32;

        unsafe { self.surface.ensure(px_w, px_h)? };
        let needed = (px_w as usize).saturating_mul(px_h as usize);
        if self.render_buffer.len() != needed {
            self.render_buffer = vec![
                PremultipliedRgbaColor { red: 0, green: 0, blue: 0, alpha: 0 };
                needed
            ];
        }

        self.canvas_w = cw;
        self.canvas_h = ch;
        self.dpi_scale = sf;
        self.px_w = px_w;
        self.px_h = px_h;

        let window = &self.window;
        window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: sf });
        window.set_size(LogicalSize::new(cw, ch));

        self.component.set_canvas_w(cw);
        self.component.set_canvas_h(ch);
        window.request_redraw();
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

    /// Push a complete view-model snapshot into the Slint component and mark it dirty.
    pub fn apply(&mut self, state: &UiState) {
        // Geometry-driven canvas changes are tolerated even if the controller
        // only ever calls `apply` and never calls `set_canvas` again.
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

        let c = &self.component;
        c.set_overlay_visible(state.visible);
        c.set_visual_state(state.visual_state);
        c.set_shape(state.shape);
        c.set_active_tab(state.active_tab);
        c.set_pinned(state.pinned);
        c.set_multi_session(state.multi_session);
        c.set_lyrics_label(if state.labels.tab_music == "Musik" { "Lirik" } else { "Lyrics" }.into());
        c.set_focus_x(state.focus.x);
        c.set_focus_y(state.focus.y);
        c.set_focus_w(state.focus.width);
        c.set_focus_h(state.focus.height);

        c.set_body_x(sanitize(state.body_x));
        c.set_body_y(sanitize(state.body_y));
        c.set_body_w(sanitize(state.body_w));
        c.set_body_h(sanitize(state.body_h));
        c.set_corner_radius(sanitize(state.corner_radius));
        c.set_shoulder(sanitize(state.shoulder));
        c.set_top_gap(sanitize(state.top_gap));
        let (r, g, b) = state.accent;
        c.set_accent(slint::Color::from_rgb_u8(r, g, b));

        // Media.
        c.set_has_media(state.has_media);
        c.set_track_title(state.title.as_str().into());
        c.set_track_artist(state.artist.as_str().into());
        c.set_playing(state.playing);
        c.set_position_sec(state.position_sec.min(i32::MAX as u32) as i32);
        c.set_duration_sec(state.duration_sec.min(i32::MAX as u32) as i32);
        c.set_can_play_pause(state.can_play_pause);
        c.set_can_next(state.can_next);
        c.set_can_prev(state.can_prev);
        c.set_can_seek(state.can_seek);

        let cover_valid = state.cover.as_ref().is_some_and(CoverImage::is_valid);
        if cover_valid {
            let cover = state.cover.as_ref().expect("cover_valid implies Some");
            let key = (cover.w, cover.h, fnv1a(&cover.rgba8));
            if self.cover_key != Some(key) {
                let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &cover.rgba8,
                    cover.w,
                    cover.h,
                );
                c.set_cover(slint::Image::from_rgba8(buffer));
                self.cover_key = Some(key);
            }
            c.set_has_cover(true);
        } else {
            c.set_has_cover(false);
            self.cover_key = None;
        }

        let lyric_text = state.resolved_lyric_text();
        c.set_lyrics_enabled(state.lyrics_enabled);
        c.set_lyrics_text(lyric_text.as_str().into());
        c.set_lyrics_open(state.is_music_lyrics_open());
        c.set_simulated(state.simulated);
        c.set_elapsed_text(format_media_time(state.position_sec).as_str().into());
        c.set_duration_text(format_media_time(state.duration_sec).as_str().into());

        // Time.
        c.set_time_show_stopwatch(state.time_show_stopwatch);
        c.set_timer_text(state.timer_text.as_str().into());
        c.set_timer_running(state.timer_running);
        c.set_timer_finished(state.timer_finished);
        c.set_timer_minutes(state.timer_minutes);
        let timer_minutes_text =
            format!("{} {}", state.timer_minutes.max(0), state.labels.timer_minutes_unit);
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
                (hud.kind, hud.value_pct, label, format_percent(hud.value_pct))
            }
            None => (0, 0, String::new(), String::new()),
        };
        c.set_hud_kind(hud_kind);
        c.set_hud_value(hud_value);
        c.set_hud_label(hud_label.as_str().into());
        c.set_hud_value_text(hud_value_text.as_str().into());

        // Labels.
        let l = &state.labels;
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

        self.window.request_redraw();
    }

    /// Render and present a frame if Slint has pending changes.
    ///
    /// Returns `true` when a frame was rendered and presented.
    pub fn render_now(&mut self) -> bool {
        if self.px_w <= 0 || self.px_h <= 0 || !self.surface.is_valid() {
            return false;
        }
        let px_w = self.px_w as usize;
        let expected = px_w.saturating_mul(self.px_h as usize);
        if self.render_buffer.len() != expected {
            self.render_buffer = vec![
                PremultipliedRgbaColor { red: 0, green: 0, blue: 0, alpha: 0 };
                expected
            ];
        }

        let window = Rc::clone(&self.window);
        let buffer = &mut self.render_buffer;
        let mut rendered = false;
        window.draw_if_needed(|renderer| {
            buffer.fill(PremultipliedRgbaColor { red: 0, green: 0, blue: 0, alpha: 0 });
            renderer.render(buffer.as_mut_slice(), px_w);
            rendered = true;
        });
        if !rendered {
            return false;
        }

        if !self.write_surface() {
            return false;
        }
        if let Err(err) = self.present() {
            // Presentation errors (e.g. session teardown) must not panic the UI thread.
            let _ = err;
            return false;
        }
        self.has_presented = true;
        true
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
            let style = GetWindowLongPtrW(self.hwnd, windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE);
            let transparent = WS_EX_TRANSPARENT.0 as isize;
            let new_style = if enabled { style | transparent } else { style & !transparent };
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

    fn write_surface(&mut self) -> bool {
        let s = &self.surface;
        if !s.is_valid() {
            return false;
        }
        let pixel_count = (self.px_w as usize).saturating_mul(self.px_h as usize);
        if self.render_buffer.len() < pixel_count {
            return false;
        }
        unsafe {
            let out = std::slice::from_raw_parts_mut(s.bits as *mut u8, pixel_count * 4);
            for (i, px) in self.render_buffer[..pixel_count].iter().enumerate() {
                let o = i * 4;
                // DIB 32bpp memory layout is B, G, R, A; Slint output is premultiplied RGBA.
                out[o] = px.blue;
                out[o + 1] = px.green;
                out[o + 2] = px.red;
                out[o + 3] = px.alpha;
            }
        }
        true
    }

    fn present(&self) -> Result<(), String> {
        if !self.surface.is_valid() {
            return Err("overlay surface is not allocated".to_string());
        }
        let dst = POINT { x: self.pos_x, y: self.pos_y };
        let size = SIZE { cx: self.px_w, cy: self.px_h };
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

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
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
        let mut state = UiState::default();
        state.visible = true;
        state.canvas_w = 480.0;
        state.canvas_h = 272.0;
        state.body_x = 44.0;
        state.body_y = 28.0;
        state.body_w = 392.0;
        state.body_h = 30.0;
        state.corner_radius = 15.0;
        state.shape = 1;
        state.show_mascot = true;
        state.visual_state = visual_state::IDLE;
        host.apply(&state);
        assert!(host.render_now());
        assert!(alpha_at(&host, 46 + 4, 28 + 15) > 200, "idle body should be opaque");
        assert_eq!(alpha_at(&host, 1, 1), 0, "canvas corner must stay transparent");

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
            rgba8: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255],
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
        state.hud = Some(crate::ui::view_model::HudView { kind: 0, value_pct: 70 });
        host.apply(&state);
        assert!(host.render_now());
        assert!(alpha_at(&host, 60, 50) > 200);
        assert_eq!(alpha_at(&host, 479, 271), 0);

        host.show_overlay();
        host.hide_overlay();
        host.set_position_px(10, 20);
    }
}
