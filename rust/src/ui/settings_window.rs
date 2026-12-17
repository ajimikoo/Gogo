//! Native settings window (Slint software renderer in a standard Win32 window).
//!
//! The window is a regular `WS_OVERLAPPEDWINDOW` taskbar window titled
//! "GogoIsland Settings" hosting a 460x560 logical Slint surface. Slint paints
//! into a 32-bpp DIB on `WM_PAINT` and the host forwards mouse input as Slint
//! pointer events. All settings state lives in Rust; user interactions are
//! reported through the `on_action` callback as [`SettingsAction`].

use std::cell::Cell;
use std::rc::Rc;
use std::sync::OnceLock;

use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize};
use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint,
    InvalidateRect, SelectObject, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, PAINTSTRUCT, RGBQUAD, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, LoadCursorW,
    RegisterClassExW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, SystemParametersInfoW,
    GWLP_USERDATA, IDC_ARROW, SPI_GETWORKAREA, SW_HIDE, SW_SHOWNORMAL,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WINDOW_EX_STYLE, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_PAINT, WM_SIZE,
    WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
};

use crate::ui::settings_ui;
use crate::ui::slint_platform;

const SETTINGS_CLASS: windows::core::PCWSTR = w!("GogoIslandSettings");
const SETTINGS_TITLE: windows::core::PCWSTR = w!("GogoIsland Settings");
const LOGICAL_WIDTH: f32 = 460.0;
const LOGICAL_HEIGHT: f32 = 560.0;
const WM_MOUSELEAVE: u32 = 0x02A3;

thread_local! {
    static PENDING_HOST: Cell<isize> = const { Cell::new(0) };
}

static CLASS_REGISTRATION: OnceLock<Result<(), String>> = OnceLock::new();

/// User intent emitted by the settings window.
///
/// Encoding of integer arguments:
/// - `SetShape(0)` = Notch, `SetShape(1)` = Capsule.
/// - `SetScale(0)` = 90 %, `SetScale(1)` = 100 %, `SetScale(2)` = 115 %.
/// - `SetLanguage(0)` = Indonesia, `SetLanguage(1)` = English.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    SetShape(i32),
    SetScale(i32),
    SetHideWhenIdle(bool),
    SetLanguage(i32),
    SetReducedMotion(bool),
    SetShowMascot(bool),
    SetShowBattery(bool),
    SetHotkeyEnabled(bool),
    SetLyricsEnabled(bool),
    SetLyricsOnlineEnabled(bool),
    ResetDefaults,
    Close,
}

/// Localized strings displayed by the settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsLabels {
    pub title_text: String,
    pub subtitle_text: String,
    pub sec_appearance: String,
    pub sec_behavior: String,
    pub sec_widget: String,
    pub row_shape: String,
    pub shape_notch_option: String,
    pub shape_capsule_option: String,
    pub row_scale: String,
    pub scale_90_option: String,
    pub scale_100_option: String,
    pub scale_115_option: String,
    pub row_language: String,
    pub lang_id_option: String,
    pub lang_en_option: String,
    pub row_hide_when_idle: String,
    pub row_reduced_motion: String,
    pub row_show_mascot: String,
    pub row_show_battery: String,
    pub row_hotkey: String,
    pub row_lyrics_enabled: String,
    pub row_lyrics_online: String,
    pub privacy_hint: String,
    pub reset_text: String,
    pub close_text: String,
}

impl SettingsLabels {
    pub fn indonesian() -> Self {
        Self {
            title_text: "GogoIsland Settings".into(),
            subtitle_text: "Atur tampilan dan perilaku island".into(),
            sec_appearance: "TAMPILAN".into(),
            sec_behavior: "PERILAKU".into(),
            sec_widget: "WIDGET".into(),
            row_shape: "Bentuk".into(),
            shape_notch_option: "Notch".into(),
            shape_capsule_option: "Capsule".into(),
            row_scale: "Skala panel".into(),
            scale_90_option: "90%".into(),
            scale_100_option: "100%".into(),
            scale_115_option: "115%".into(),
            row_language: "Bahasa".into(),
            lang_id_option: "Indonesia".into(),
            lang_en_option: "English".into(),
            row_hide_when_idle: "Sembunyikan saat diam".into(),
            row_reduced_motion: "Kurangi animasi".into(),
            row_show_mascot: "Tampilkan maskot Gogo".into(),
            row_show_battery: "Tampilkan baterai".into(),
            row_hotkey: "Pintasan papan ketik".into(),
            row_lyrics_enabled: "Tampilkan lirik".into(),
            row_lyrics_online: "Cari lirik daring".into(),
            privacy_hint: "Lirik daring diambil dari lrclib.net hanya saat Anda mengaktifkannya."
                .into(),
            reset_text: "Atur ulang bawaan".into(),
            close_text: "Tutup".into(),
        }
    }

    pub fn english() -> Self {
        Self {
            title_text: "GogoIsland Settings".into(),
            subtitle_text: "Tune the island's look and behavior".into(),
            sec_appearance: "APPEARANCE".into(),
            sec_behavior: "BEHAVIOR".into(),
            sec_widget: "WIDGET".into(),
            row_shape: "Shape".into(),
            shape_notch_option: "Notch".into(),
            shape_capsule_option: "Capsule".into(),
            row_scale: "Panel scale".into(),
            scale_90_option: "90%".into(),
            scale_100_option: "100%".into(),
            scale_115_option: "115%".into(),
            row_language: "Language".into(),
            lang_id_option: "Indonesia".into(),
            lang_en_option: "English".into(),
            row_hide_when_idle: "Hide when idle".into(),
            row_reduced_motion: "Reduce motion".into(),
            row_show_mascot: "Show Gogo mascot".into(),
            row_show_battery: "Show battery".into(),
            row_hotkey: "Keyboard shortcut".into(),
            row_lyrics_enabled: "Show lyrics".into(),
            row_lyrics_online: "Look up lyrics online".into(),
            privacy_hint: "Online lyrics are fetched from lrclib.net only while you keep this on."
                .into(),
            reset_text: "Reset to defaults".into(),
            close_text: "Close".into(),
        }
    }

    pub fn from_language(language: i32) -> Self {
        if language == 1 {
            Self::english()
        } else {
            Self::indonesian()
        }
    }
}

impl Default for SettingsLabels {
    fn default() -> Self {
        Self::indonesian()
    }
}

/// Complete state snapshot rendered by the settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsState {
    /// 0 Notch, 1 Capsule.
    pub shape: i32,
    /// 0 = 90 %, 1 = 100 %, 2 = 115 %.
    pub scale: i32,
    /// 0 Indonesia, 1 English.
    pub language: i32,
    pub hide_when_idle: bool,
    pub reduced_motion: bool,
    pub show_mascot: bool,
    pub show_battery: bool,
    pub hotkey_enabled: bool,
    pub lyrics_enabled: bool,
    pub lyrics_online_enabled: bool,
    pub labels: SettingsLabels,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            shape: 0,
            scale: 1,
            language: 0,
            hide_when_idle: false,
            reduced_motion: false,
            show_mascot: true,
            show_battery: true,
            hotkey_enabled: false,
            lyrics_enabled: false,
            lyrics_online_enabled: false,
            labels: SettingsLabels::indonesian(),
        }
    }
}

struct PaintSurface {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
}

impl PaintSurface {
    fn empty() -> Self {
        Self {
            mem_dc: HDC::default(),
            bitmap: HBITMAP::default(),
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
                self.bitmap = HBITMAP::default();
            }
            let _ = DeleteDC(self.mem_dc);
            self.mem_dc = HDC::default();
        }
        self.bits = std::ptr::null_mut();
        self.width = 0;
        self.height = 0;
    }

    unsafe fn ensure(&mut self, width: i32, height: i32) -> Result<bool, String> {
        if width <= 0 || height <= 0 {
            return Err("settings surface size must be positive".to_string());
        }
        if self.is_valid() && self.width == width && self.height == height {
            return Ok(false);
        }
        self.release();
        let mem_dc = CreateCompatibleDC(None);
        if mem_dc.0.is_null() {
            return Err("CreateCompatibleDC failed for settings window".to_string());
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
                return Err(format!(
                    "CreateDIBSection failed for settings window: {err}"
                ));
            }
        };
        if bits.is_null() {
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(mem_dc);
            return Err("CreateDIBSection returned null bits for settings window".to_string());
        }
        let old_bitmap = SelectObject(mem_dc, bitmap.into());
        self.mem_dc = mem_dc;
        self.bitmap = bitmap;
        self.old_bitmap = old_bitmap;
        self.bits = bits as *mut u32;
        self.width = width;
        self.height = height;
        Ok(true)
    }
}

struct SettingsHostInner {
    hwnd: HWND,
    component: settings_ui::SettingsWindow,
    window: Rc<MinimalSoftwareWindow>,
    dpi_scale: f32,
    surface: PaintSurface,
    render_buffer: Vec<PremultipliedRgbaColor>,
    on_action: Rc<dyn Fn(SettingsAction)>,
    shown: bool,
    mouse_inside: bool,
    last_pointer: LogicalPosition,
}

impl SettingsHostInner {
    fn emit(&self, action: SettingsAction) {
        (self.on_action)(action);
    }

    fn invalidate(&self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }

    fn dispatch(&self, event: WindowEvent) {
        // `dispatch_event_with_result` never panics across the FFI boundary.
        let _ = self.component.window().dispatch_event_with_result(event);
    }

    fn to_logical(&self, lparam: LPARAM) -> LogicalPosition {
        let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
        let sf = if self.dpi_scale > 0.05 {
            self.dpi_scale
        } else {
            1.0
        };
        LogicalPosition::new(x / sf, y / sf)
    }

    fn sync_window_size(&mut self, width: i32, height: i32) {
        let sf = if self.dpi_scale > 0.05 {
            self.dpi_scale
        } else {
            1.0
        };
        let logical = LogicalSize::new(width as f32 / sf, height as f32 / sf);
        self.component.window().set_size(logical);
        self.window.request_redraw();
    }

    fn sync_surface(&mut self) -> Option<(i32, i32)> {
        let mut rc = RECT::default();
        if unsafe { GetClientRect(self.hwnd, &mut rc) }.is_err() {
            return None;
        }
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        match unsafe { self.surface.ensure(w, h) } {
            Ok(recreated) => {
                let needed = (w as usize).saturating_mul(h as usize);
                if recreated || self.render_buffer.len() != needed {
                    self.render_buffer = vec![
                        PremultipliedRgbaColor {
                            red: 0,
                            green: 0,
                            blue: 0,
                            alpha: 0
                        };
                        needed
                    ];
                    self.window.request_redraw();
                }
                Some((w, h))
            }
            Err(_) => None,
        }
    }

    fn render_into_dib(&mut self, width: i32, height: i32) -> bool {
        if !self.surface.is_valid() {
            return false;
        }
        let px_w = width as usize;
        let needed = px_w.saturating_mul(height as usize);
        if self.render_buffer.len() != needed {
            self.render_buffer = vec![
                PremultipliedRgbaColor {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0
                };
                needed
            ];
        }
        self.window.request_redraw();
        let window = Rc::clone(&self.window);
        let buffer = &mut self.render_buffer;
        let mut rendered = false;
        window.draw_if_needed(|renderer| {
            buffer.fill(PremultipliedRgbaColor {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            });
            renderer.render(buffer.as_mut_slice(), px_w);
            rendered = true;
        });
        if !rendered {
            return false;
        }
        unsafe {
            let out = std::slice::from_raw_parts_mut(self.surface.bits as *mut u8, needed * 4);
            for (i, px) in self.render_buffer[..needed].iter().enumerate() {
                let o = i * 4;
                out[o] = px.blue;
                out[o + 1] = px.green;
                out[o + 2] = px.red;
                out[o + 3] = px.alpha;
            }
        }
        true
    }

    unsafe fn paint(&mut self) {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(self.hwnd, &mut ps);
        if let Some((w, h)) = self.sync_surface() {
            self.render_into_dib(w, h);
            if !self.surface.mem_dc.0.is_null() {
                let _ = BitBlt(hdc, 0, 0, w, h, Some(self.surface.mem_dc), 0, 0, SRCCOPY);
            }
        }
        let _ = EndPaint(self.hwnd, &ps);
    }

    fn hide_native(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.shown = false;
    }

    fn close_requested(&mut self) {
        self.emit(SettingsAction::Close);
        self.hide_native();
    }

    /// Handle one Win32 message for the settings window.
    ///
    /// Returns `true` when the message was consumed (caller should return 0,
    /// or 1 for `WM_ERASEBKGND`); otherwise the caller should call `DefWindowProcW`.
    pub fn handle_message(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
        self.hwnd = hwnd;
        match msg {
            WM_ERASEBKGND => true,
            WM_PAINT => {
                unsafe { self.paint() };
                true
            }
            WM_SIZE => {
                let mut rc = RECT::default();
                unsafe {
                    if GetClientRect(self.hwnd, &mut rc).is_ok() {
                        let w = (rc.right - rc.left).max(1);
                        let h = (rc.bottom - rc.top).max(1);
                        self.sync_window_size(w, h);
                        if let Ok(recreated) = self.surface.ensure(w, h) {
                            if recreated {
                                let needed = (w as usize).saturating_mul(h as usize);
                                self.render_buffer = vec![
                                    PremultipliedRgbaColor {
                                        red: 0,
                                        green: 0,
                                        blue: 0,
                                        alpha: 0,
                                    };
                                    needed
                                ];
                            }
                        }
                    }
                }
                self.window.request_redraw();
                self.invalidate();
                true
            }
            WM_CLOSE => {
                self.close_requested();
                true
            }
            WM_KEYDOWN => {
                if wparam.0 == VK_ESCAPE.0 as usize {
                    self.close_requested();
                    true
                } else {
                    false
                }
            }
            WM_MOUSEMOVE => {
                let pos = self.to_logical(lparam);
                self.last_pointer = pos;
                self.dispatch(WindowEvent::PointerMoved { position: pos });
                if !self.mouse_inside {
                    self.mouse_inside = true;
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut track);
                    }
                }
                self.invalidate();
                true
            }
            WM_MOUSELEAVE => {
                self.mouse_inside = false;
                self.dispatch(WindowEvent::PointerExited);
                self.invalidate();
                true
            }
            WM_LBUTTONDOWN => {
                let pos = self.to_logical(lparam);
                self.last_pointer = pos;
                self.dispatch(WindowEvent::PointerMoved { position: pos });
                self.dispatch(WindowEvent::PointerPressed {
                    position: pos,
                    button: PointerEventButton::Left,
                });
                unsafe {
                    SetCapture(self.hwnd);
                }
                self.invalidate();
                true
            }
            WM_LBUTTONUP => {
                let pos = self.to_logical(lparam);
                self.last_pointer = pos;
                self.dispatch(WindowEvent::PointerMoved { position: pos });
                self.dispatch(WindowEvent::PointerReleased {
                    position: pos,
                    button: PointerEventButton::Left,
                });
                unsafe {
                    let _ = ReleaseCapture();
                }
                self.invalidate();
                true
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
                let pos = self.last_pointer;
                self.dispatch(WindowEvent::PointerScrolled {
                    position: pos,
                    delta_x: 0.0,
                    delta_y: -(delta / 120.0) * 40.0,
                });
                self.invalidate();
                true
            }
            _ => false,
        }
    }
}

impl Drop for SettingsHostInner {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.0.is_null() {
                let _ = DestroyWindow(self.hwnd);
                self.hwnd = HWND::default();
            }
            self.surface.release();
        }
    }
}

fn register_settings_class() -> Result<(), String> {
    CLASS_REGISTRATION
        .get_or_init(|| unsafe {
            let hmodule: HMODULE =
                GetModuleHandleW(None).map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
            let hinstance = HINSTANCE(hmodule.0);
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: Default::default(),
                lpfnWndProc: Some(settings_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: Default::default(),
                hCursor: cursor,
                hbrBackground: Default::default(),
                lpszMenuName: windows::core::PCWSTR::null(),
                lpszClassName: SETTINGS_CLASS,
                hIconSm: Default::default(),
            };
            let atom = RegisterClassExW(&wc);
            if atom == 0 {
                let err = windows::core::Error::from_thread();
                if err.code().0 != 0 && err.code().0 & 0xFFFF != 1410 {
                    return Err(format!(
                        "RegisterClassExW(GogoIslandSettings) failed: {err}"
                    ));
                }
            }
            Ok(())
        })
        .clone()
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let existing = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        if existing == 0 {
            let pending = PENDING_HOST.with(|cell| {
                let value = cell.get();
                cell.set(0);
                value
            });
            if pending != 0 {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, pending);
            }
        }
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr != 0 {
        // SAFETY: the pointer is owned by `SettingsHostInner`'s Box and only
        // cleared in `SettingsHost::drop` right before the Box is freed.
        let inner = &mut *(ptr as *mut SettingsHostInner);
        if inner.handle_message(hwnd, msg, wparam, lparam) {
            return LRESULT(if msg == WM_ERASEBKGND { 1 } else { 0 });
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Owns the native settings window and its Slint component.
pub struct SettingsHost {
    inner: Box<SettingsHostInner>,
}

impl SettingsHost {
    /// Create the (hidden) settings window and wire its Slint callbacks.
    pub fn new(on_action: impl Fn(SettingsAction) + 'static) -> Result<Self, String> {
        slint_platform::ensure_platform()?;
        register_settings_class()?;

        let window = slint_platform::new_software_window()?;
        let component = match settings_ui::SettingsWindow::new() {
            Ok(component) => component,
            Err(err) => {
                slint_platform::discard_pending_window(&window);
                return Err(format!("failed to create Slint settings component: {err}"));
            }
        };

        let on_action: Rc<dyn Fn(SettingsAction)> = Rc::new(on_action);
        {
            let emit = Rc::clone(&on_action);
            component.on_shape_changed(move |v| emit(SettingsAction::SetShape(v)));
        }
        {
            let emit = Rc::clone(&on_action);
            component.on_scale_changed(move |v| emit(SettingsAction::SetScale(v)));
        }
        {
            let emit = Rc::clone(&on_action);
            component.on_hide_when_idle_changed(move |v| emit(SettingsAction::SetHideWhenIdle(v)));
        }
        {
            let emit = Rc::clone(&on_action);
            component.on_language_changed(move |v| emit(SettingsAction::SetLanguage(v)));
        }
        {
            let emit = Rc::clone(&on_action);
            component.on_reduced_motion_changed(move |v| emit(SettingsAction::SetReducedMotion(v)));
        }
        {
            let emit = Rc::clone(&on_action);
            component.on_show_mascot_changed(move |v| emit(SettingsAction::SetShowMascot(v)));
        }
        {
            let emit = Rc::clone(&on_action);
            component.on_show_battery_changed(move |v| emit(SettingsAction::SetShowBattery(v)));
        }
        {
            let emit = Rc::clone(&on_action);
            component.on_hotkey_enabled_changed(move |v| emit(SettingsAction::SetHotkeyEnabled(v)));
        }
        {
            let emit = Rc::clone(&on_action);
            component.on_lyrics_enabled_changed(move |v| emit(SettingsAction::SetLyricsEnabled(v)));
        }
        {
            let emit = Rc::clone(&on_action);
            component.on_lyrics_online_enabled_changed(move |v| {
                emit(SettingsAction::SetLyricsOnlineEnabled(v))
            });
        }
        {
            let emit = Rc::clone(&on_action);
            component.on_reset_requested(move || emit(SettingsAction::ResetDefaults));
        }
        let hwnd_slot: Rc<Cell<isize>> = Rc::new(Cell::new(0));
        {
            let emit = Rc::clone(&on_action);
            let slot = Rc::clone(&hwnd_slot);
            component.on_close_requested(move || {
                emit(SettingsAction::Close);
                let raw = slot.get();
                if raw != 0 {
                    unsafe {
                        let _ = ShowWindow(HWND(raw as *mut std::ffi::c_void), SW_HIDE);
                    }
                }
            });
        }

        component
            .show()
            .map_err(|err| format!("failed to initialize Slint settings window: {err}"))?;

        let dpi = unsafe { GetDpiForSystem() };
        let dpi = if dpi == 0 { 96 } else { dpi };
        let dpi_scale = dpi as f32 / 96.0;

        window.dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: dpi_scale,
        });
        window.set_size(LogicalSize::new(LOGICAL_WIDTH, LOGICAL_HEIGHT));

        let client_w = (LOGICAL_WIDTH * dpi_scale).round().max(1.0) as i32;
        let client_h = (LOGICAL_HEIGHT * dpi_scale).round().max(1.0) as i32;
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: client_w,
            bottom: client_h,
        };
        let _ = unsafe {
            AdjustWindowRectExForDpi(
                &mut frame,
                WS_OVERLAPPEDWINDOW,
                false,
                WINDOW_EX_STYLE(0),
                dpi,
            )
        };
        let win_w = (frame.right - frame.left).max(1);
        let win_h = (frame.bottom - frame.top).max(1);

        let mut work = RECT::default();
        let work_ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work as *mut RECT as *mut std::ffi::c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        }
        .is_ok();
        if !work_ok || work.right <= work.left || work.bottom <= work.top {
            work = RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            };
        }
        let x = work.left + ((work.right - work.left) - win_w) / 2;
        let y = work.top + ((work.bottom - work.top) - win_h) / 2;

        let hmodule: HMODULE = unsafe { GetModuleHandleW(None) }
            .map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
        let hinstance = HINSTANCE(hmodule.0);

        let mut inner = Box::new(SettingsHostInner {
            hwnd: HWND::default(),
            component,
            window,
            dpi_scale,
            surface: PaintSurface::empty(),
            render_buffer: Vec::new(),
            on_action,
            shown: false,
            mouse_inside: false,
            last_pointer: LogicalPosition::new(0.0, 0.0),
        });

        let ptr = (&mut *inner as *mut SettingsHostInner) as isize;
        PENDING_HOST.with(|cell| cell.set(ptr));

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                SETTINGS_CLASS,
                SETTINGS_TITLE,
                WS_OVERLAPPEDWINDOW,
                x,
                y,
                win_w,
                win_h,
                None,
                None,
                Some(hinstance),
                None,
            )
        };
        PENDING_HOST.with(|cell| cell.set(0));
        let hwnd = match hwnd {
            Ok(hwnd) => hwnd,
            Err(err) => return Err(format!("CreateWindowExW(GogoIslandSettings) failed: {err}")),
        };
        unsafe {
            // Ensure the stable pointer is installed even if WM_NCCREATE was skipped.
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
        }
        inner.hwnd = hwnd;
        hwnd_slot.set(hwnd.0 as isize);

        let mut host = SettingsHost { inner };
        host.apply(&SettingsState::default());
        Ok(host)
    }

    /// Push a settings state snapshot into the Slint component.
    pub fn apply(&mut self, state: &SettingsState) {
        let c = &self.inner.component;
        c.set_shape(state.shape);
        c.set_scale_index(state.scale);
        c.set_language(state.language);
        c.set_hide_when_idle(state.hide_when_idle);
        c.set_reduced_motion(state.reduced_motion);
        c.set_show_mascot(state.show_mascot);
        c.set_show_battery(state.show_battery);
        c.set_hotkey_enabled(state.hotkey_enabled);
        c.set_lyrics_enabled(state.lyrics_enabled);
        c.set_lyrics_online_enabled(state.lyrics_online_enabled);

        let l = &state.labels;
        c.set_title_text(l.title_text.as_str().into());
        c.set_subtitle_text(l.subtitle_text.as_str().into());
        c.set_sec_appearance(l.sec_appearance.as_str().into());
        c.set_sec_behavior(l.sec_behavior.as_str().into());
        c.set_sec_widget(l.sec_widget.as_str().into());
        c.set_row_shape(l.row_shape.as_str().into());
        c.set_shape_notch_option(l.shape_notch_option.as_str().into());
        c.set_shape_capsule_option(l.shape_capsule_option.as_str().into());
        c.set_row_scale(l.row_scale.as_str().into());
        c.set_scale_90_option(l.scale_90_option.as_str().into());
        c.set_scale_100_option(l.scale_100_option.as_str().into());
        c.set_scale_115_option(l.scale_115_option.as_str().into());
        c.set_row_language(l.row_language.as_str().into());
        c.set_lang_id_option(l.lang_id_option.as_str().into());
        c.set_lang_en_option(l.lang_en_option.as_str().into());
        c.set_row_hide_when_idle(l.row_hide_when_idle.as_str().into());
        c.set_row_reduced_motion(l.row_reduced_motion.as_str().into());
        c.set_row_show_mascot(l.row_show_mascot.as_str().into());
        c.set_row_show_battery(l.row_show_battery.as_str().into());
        c.set_row_hotkey(l.row_hotkey.as_str().into());
        c.set_row_lyrics_enabled(l.row_lyrics_enabled.as_str().into());
        c.set_row_lyrics_online(l.row_lyrics_online.as_str().into());
        c.set_privacy_hint(l.privacy_hint.as_str().into());
        c.set_reset_text(l.reset_text.as_str().into());
        c.set_close_text(l.close_text.as_str().into());

        self.inner.window.request_redraw();
        self.inner.invalidate();
    }

    /// Show (or bring to foreground) the settings window.
    pub fn show(&mut self) {
        if !self.inner.hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(self.inner.hwnd, SW_SHOWNORMAL);
                let _ = SetForegroundWindow(self.inner.hwnd);
                let _ = UpdateWindow(self.inner.hwnd);
            }
        }
        self.inner.shown = true;
        self.inner.window.request_redraw();
        self.inner.invalidate();
    }

    /// Hide the settings window without destroying it.
    pub fn hide(&mut self) {
        self.inner.hide_native();
    }

    /// Native settings window handle.
    pub fn hwnd(&self) -> HWND {
        self.inner.hwnd
    }

    /// Dispatch a Win32 message directly to the host (for custom message loops).
    ///
    /// Returns `true` when the message was handled here.
    pub fn handle_message(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
        self.inner.handle_message(hwnd, msg, wparam, lparam)
    }
}

impl Drop for SettingsHost {
    fn drop(&mut self) {
        unsafe {
            if !self.inner.hwnd.0.is_null() {
                SetWindowLongPtrW(self.inner.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.inner.hwnd);
                self.inner.hwnd = HWND::default();
            }
            self.inner.surface.release();
        }
    }
}

#[cfg(test)]
mod smoke_tests {
    use super::*;
    use std::cell::RefCell;

    fn alpha_at(inner: &SettingsHostInner, x: i32, y: i32) -> u8 {
        let w = inner.surface.width;
        let h = inner.surface.height;
        assert!(x >= 0 && y >= 0 && x < w && y < h);
        unsafe {
            let bytes = inner.surface.bits as *const u8;
            *bytes.add(((y * w + x) as usize) * 4 + 3)
        }
    }

    #[test]
    fn settings_smoke_renders_and_clicks() {
        let actions: Rc<RefCell<Vec<SettingsAction>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&actions);
        let mut host = SettingsHost::new(move |action| sink.borrow_mut().push(action))
            .expect("settings host new");
        assert!(!host.hwnd().0.is_null());
        host.apply(&SettingsState::default());
        let (w, h) = host.inner.sync_surface().expect("surface");
        assert_eq!(w, (460.0 * host.inner.dpi_scale).round() as i32);
        assert!(host.inner.render_into_dib(w, h));
        assert!(
            alpha_at(&host.inner, 20, 100) > 200,
            "card background should be opaque"
        );

        // Click the "Capsule" segment in the Shape row: card x 18..442, segmented x about 170..428, half right.
        let sf = host.inner.dpi_scale;
        let lx = 400.0 * sf;
        let ly = 72.0 * sf + 6.0 * sf + 16.0 * sf;
        let lp =
            LPARAM((((ly as i32) as u32 & 0xFFFF) << 16 | ((lx as i32) as u32 & 0xFFFF)) as isize);
        let hwnd = host.hwnd();
        assert!(host.handle_message(hwnd, WM_LBUTTONDOWN, WPARAM(1), lp));
        assert!(host.handle_message(hwnd, WM_LBUTTONUP, WPARAM(0), lp));

        // Click the Close button: x 342..442, y 520..550.
        let cx = 390.0 * sf;
        let cy = 535.0 * sf;
        let cp =
            LPARAM((((cy as i32) as u32 & 0xFFFF) << 16 | ((cx as i32) as u32 & 0xFFFF)) as isize);
        assert!(host.handle_message(hwnd, WM_LBUTTONDOWN, WPARAM(1), cp));
        assert!(host.handle_message(hwnd, WM_LBUTTONUP, WPARAM(0), cp));

        let got = actions.borrow().clone();
        eprintln!("settings actions: {got:?}");
        assert!(
            got.contains(&SettingsAction::SetShape(1)),
            "expected SetShape(1) in {got:?}"
        );
        assert!(
            got.contains(&SettingsAction::Close),
            "expected Close in {got:?}"
        );
    }
}
