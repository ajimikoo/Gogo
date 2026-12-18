//! Tray icon and popup menu via Shell_NotifyIconW.

use std::mem::size_of;
use std::sync::Mutex;

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    GetSystemMetrics, LoadIconW, LoadImageW, PostMessageW, RegisterWindowMessageW,
    SetForegroundWindow, TrackPopupMenu, HICON, HMENU, ICONINFO, IDI_APPLICATION, IMAGE_ICON,
    LR_DEFAULTCOLOR, MENU_ITEM_FLAGS, MF_CHECKED, MF_SEPARATOR, MF_STRING, SM_CXSMICON,
    SM_CYSMICON, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_COMMAND, WM_CONTEXTMENU,
    WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

use crate::core::i18n::ui_strings;
use crate::core::model::Language;

/// Default callback message the host window should forward to
/// [`TrayManager::handle_message`] (mirrors the C++ `WM_TRAY_ICON`).
pub const WM_TRAY_ICON: u32 = WM_APP + 10;

const TRAY_ICON_ID: u32 = 1;

const CMD_TOGGLE_PANEL: u32 = 2001;
const CMD_OPEN_SETTINGS: u32 = 2002;
const CMD_TOGGLE_SIM: u32 = 2003;
const CMD_PLAY_PAUSE: u32 = 2004;
const CMD_NEXT_TRACK: u32 = 2005;
const CMD_SHAPE_NOTCH: u32 = 2006;
const CMD_SHAPE_CAPSULE: u32 = 2007;
const CMD_HIDE_IDLE: u32 = 2008;
const CMD_PAUSE_DISPLAY: u32 = 2012;
const CMD_SLOW_MOTION: u32 = 2013;
const CMD_LYRICS: u32 = 2014;
const CMD_QUIT: u32 = 2099;

const NIN_SELECT: u32 = 1024; // WM_USER + 0
const NIN_KEYSELECT: u32 = 1025; // WM_USER + 1

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    ShowPanel,
    Settings,
    ToggleSimulated,
    PlayPause,
    NextTrack,
    ShapeNotch,
    ShapeCapsule,
    ToggleHideWhenIdle,
    TogglePauseDisplay,
    ToggleSlowMotion,
    ToggleLyrics,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayMenuState {
    pub shape_notch: bool,
    pub hide_when_idle: bool,
    pub tray_paused: bool,
    pub slow_motion: bool,
    pub simulated_active: bool,
    pub lyrics_enabled: bool,
}

impl Default for TrayMenuState {
    fn default() -> Self {
        Self {
            shape_notch: true,
            hide_when_idle: false,
            tray_paused: false,
            slow_motion: false,
            simulated_active: false,
            lyrics_enabled: false,
        }
    }
}

pub struct TrayManager {
    hwnd: HWND,
    callback_msg: u32,
    taskbar_created_msg: u32,
    icon: HICON,
    owns_icon: bool,
    added: bool,
    tooltip: Mutex<String>,
    menu_state: Mutex<TrayMenuState>,
    language: Mutex<Language>,
}

impl TrayManager {
    /// Register the tray icon (`uID = 1`) with callback message `callback_msg`.
    pub fn new(hwnd: HWND, callback_msg: u32) -> Self {
        let (icon, owns_icon) = match load_resource_icon().or_else(create_app_icon) {
            Some(icon) => (icon, true),
            None => match unsafe { LoadIconW(None, IDI_APPLICATION) } {
                Ok(icon) => (icon, false),
                Err(_) => (HICON::default(), false),
            },
        };
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let mut manager = Self {
            hwnd,
            callback_msg,
            taskbar_created_msg,
            icon,
            owns_icon,
            added: false,
            tooltip: Mutex::new("GogoIsland".to_string()),
            menu_state: Mutex::new(TrayMenuState::default()),
            language: Mutex::new(Language::default()),
        };
        manager.add_or_update();
        manager
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn callback_message(&self) -> u32 {
        self.callback_msg
    }

    pub fn taskbar_created_message(&self) -> u32 {
        self.taskbar_created_msg
    }

    pub fn set_tooltip(&self, text: &str) {
        {
            let mut guard = self.tooltip.lock().unwrap_or_else(|e| e.into_inner());
            *guard = text.to_string();
        }
        if self.hwnd.0.is_null() {
            return;
        }
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_TIP,
            ..Default::default()
        };
        copy_wide_fixed(&mut nid.szTip, text);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn set_menu_state(&self, state: TrayMenuState) {
        let mut guard = self.menu_state.lock().unwrap_or_else(|e| e.into_inner());
        *guard = state;
    }

    pub fn set_language(&self, lang: Language) {
        let mut guard = self.language.lock().unwrap_or_else(|e| e.into_inner());
        *guard = lang;
    }

    /// Handle window messages relevant to the tray icon:
    /// * the registered `TaskbarCreated` message re-adds the icon;
    /// * `callback_msg` with right-click / `WM_CONTEXTMENU` shows the popup menu
    ///   and returns the chosen command;
    /// * `callback_msg` with left-click selects `ShowPanel`;
    /// * `WM_COMMAND` maps a menu id to a `TrayCommand`.
    pub fn handle_message(
        &mut self,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<TrayCommand> {
        if msg == 0 {
            return None;
        }
        if msg == self.taskbar_created_msg {
            self.added = false;
            self.add_or_update();
            return None;
        }
        if msg == WM_COMMAND {
            let id = (wparam.0 & 0xFFFF) as u32;
            return command_from_id(id);
        }
        if msg == WM_CONTEXTMENU {
            return self.show_popup_menu();
        }
        if msg != self.callback_msg {
            return None;
        }

        // Legacy notification versions place the mouse event directly in
        // lParam; NOTIFYICON_VERSION_4 places it in the low word of lParam.
        let event = (lparam.0 as usize & 0xFFFF) as u32;
        if event == WM_CONTEXTMENU
            || event == WM_RBUTTONUP
            || event == WM_RBUTTONDOWN
            || event == WM_RBUTTONDBLCLK
        {
            return self.show_popup_menu();
        }
        if event == WM_LBUTTONUP
            || event == WM_LBUTTONDBLCLK
            || event == NIN_SELECT
            || event == NIN_KEYSELECT
        {
            return Some(TrayCommand::ShowPanel);
        }
        if event == WM_COMMAND {
            let id = (wparam.0 & 0xFFFF) as u32;
            return command_from_id(id);
        }
        None
    }

    /// Remove the icon and release generated icon resources. Idempotent.
    pub fn shutdown(&mut self) {
        if !self.hwnd.0.is_null() && self.added {
            let nid = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_ICON_ID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
        self.added = false;
        if self.owns_icon {
            if !self.icon.0.is_null() {
                unsafe {
                    let _ = DestroyIcon(self.icon);
                }
            }
            self.owns_icon = false;
            self.icon = HICON::default();
        }
    }

    fn add_or_update(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        let tooltip = {
            let guard = self.tooltip.lock().unwrap_or_else(|e| e.into_inner());
            guard.clone()
        };
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: self.callback_msg,
            hIcon: self.icon,
            ..Default::default()
        };
        copy_wide_fixed(&mut nid.szTip, &tooltip);

        unsafe {
            let mut ok =
                Shell_NotifyIconW(if self.added { NIM_MODIFY } else { NIM_ADD }, &nid).as_bool();
            if !ok {
                // Explorer may have restarted or the first add raced startup.
                ok = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
            }
            if ok {
                self.added = true;
                let mut version = NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: self.hwnd,
                    uID: TRAY_ICON_ID,
                    ..Default::default()
                };
                version.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &version);
            }
        }
    }

    fn show_popup_menu(&self) -> Option<TrayCommand> {
        let state = *self.menu_state.lock().unwrap_or_else(|e| e.into_inner());
        let lang = *self.language.lock().unwrap_or_else(|e| e.into_inner());
        let s = ui_strings(lang);

        let check = |on: bool| {
            if on {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            }
        };

        unsafe {
            let menu = CreatePopupMenu().ok()?;

            append_item(menu, MF_STRING, CMD_TOGGLE_PANEL, s.tray_show_panel);
            append_item(menu, MF_STRING, CMD_OPEN_SETTINGS, s.tray_settings);
            append_item(menu, MF_SEPARATOR, 0, "");
            append_item(
                menu,
                check(state.simulated_active),
                CMD_TOGGLE_SIM,
                s.tray_toggle_sim,
            );
            append_item(menu, MF_STRING, CMD_PLAY_PAUSE, s.tray_play_pause);
            append_item(menu, MF_STRING, CMD_NEXT_TRACK, s.tray_next_track);
            append_item(menu, MF_SEPARATOR, 0, "");
            append_item(
                menu,
                check(state.shape_notch),
                CMD_SHAPE_NOTCH,
                s.tray_shape_notch,
            );
            append_item(
                menu,
                check(!state.shape_notch),
                CMD_SHAPE_CAPSULE,
                s.tray_shape_capsule,
            );
            append_item(
                menu,
                check(state.hide_when_idle),
                CMD_HIDE_IDLE,
                s.tray_hide_when_idle,
            );
            append_item(menu, MF_SEPARATOR, 0, "");
            append_item(
                menu,
                check(state.tray_paused),
                CMD_PAUSE_DISPLAY,
                s.tray_pause_display,
            );
            append_item(
                menu,
                check(state.slow_motion),
                CMD_SLOW_MOTION,
                s.tray_slow_motion,
            );
            append_item(
                menu,
                check(state.lyrics_enabled),
                CMD_LYRICS,
                s.tray_lyrics_toggle,
            );
            append_item(menu, MF_SEPARATOR, 0, "");
            append_item(menu, MF_STRING, CMD_QUIT, s.tray_quit);

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                None,
                self.hwnd,
                None,
            )
            .0 as u32;
            let _ = DestroyMenu(menu);
            if !self.hwnd.0.is_null() {
                // Standard tray-menu workaround so the next outside click
                // dismisses the popup reliably.
                let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            }
            if cmd == 0 {
                None
            } else {
                command_from_id(cmd)
            }
        }
    }
}

impl Drop for TrayManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn command_from_id(id: u32) -> Option<TrayCommand> {
    match id {
        CMD_TOGGLE_PANEL => Some(TrayCommand::ShowPanel),
        CMD_OPEN_SETTINGS => Some(TrayCommand::Settings),
        CMD_TOGGLE_SIM => Some(TrayCommand::ToggleSimulated),
        CMD_PLAY_PAUSE => Some(TrayCommand::PlayPause),
        CMD_NEXT_TRACK => Some(TrayCommand::NextTrack),
        CMD_SHAPE_NOTCH => Some(TrayCommand::ShapeNotch),
        CMD_SHAPE_CAPSULE => Some(TrayCommand::ShapeCapsule),
        CMD_HIDE_IDLE => Some(TrayCommand::ToggleHideWhenIdle),
        CMD_PAUSE_DISPLAY => Some(TrayCommand::TogglePauseDisplay),
        CMD_SLOW_MOTION => Some(TrayCommand::ToggleSlowMotion),
        CMD_LYRICS => Some(TrayCommand::ToggleLyrics),
        CMD_QUIT => Some(TrayCommand::Quit),
        _ => None,
    }
}

fn copy_wide_fixed(dst: &mut [u16], text: &str) {
    for v in dst.iter_mut() {
        *v = 0;
    }
    if dst.is_empty() {
        return;
    }
    let max = dst.len() - 1;
    for (i, unit) in text.encode_utf16().take(max).enumerate() {
        dst[i] = unit;
    }
}

unsafe fn append_item(menu: HMENU, flags: MENU_ITEM_FLAGS, id: u32, label: &str) {
    if id == 0 {
        let _ = AppendMenuW(menu, flags, 0, PCWSTR::null());
    } else {
        let wide: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(wide.as_ptr()));
    }
}

fn rounded_rect_coverage(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) -> f32 {
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let hx = (x1 - x0) * 0.5;
    let hy = (y1 - y0) * 0.5;
    let r = radius.min(hx).min(hy).max(0.0);
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let outside_x = qx.max(0.0);
    let outside_y = qy.max(0.0);
    let outside = (outside_x * outside_x + outside_y * outside_y).sqrt();
    let inside = qx.max(qy).min(0.0);
    let dist = outside + inside - r;
    (0.5 - dist).clamp(0.0, 1.0)
}

/// Load the small Laguna icon from the running executable.
fn load_resource_icon() -> Option<HICON> {
    const IDI_TRAY_ICON: usize = 103;
    const IDI_APP_ICON: usize = 101;
    // LR_SHARED is intentionally absent. TrayManager owns and destroys this icon.
    unsafe {
        let module = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok()?;
        let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        [IDI_TRAY_ICON, IDI_APP_ICON].into_iter().find_map(|id| {
            LoadImageW(
                Some(module.into()),
                PCWSTR(id as *const u16),
                IMAGE_ICON,
                cx,
                cy,
                LR_DEFAULTCOLOR,
            )
            .ok()
            .map(|handle| HICON(handle.0))
        })
    }
}

/// Procedural fallback for executables built without native resources.
fn create_app_icon() -> Option<HICON> {
    const SIZE: i32 = 32;
    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE,
                biHeight: -SIZE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let color = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(color.0));
            return None;
        }

        {
            let pixels =
                std::slice::from_raw_parts_mut(bits as *mut u8, (SIZE * SIZE * 4) as usize);
            let blue = (0x14u32 as f32, 0x6eu32 as f32, 0xffu32 as f32);
            let cyan = (0x64u32 as f32, 0xd2u32 as f32, 0xffu32 as f32);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let a_bg = rounded_rect_coverage(px, py, 1.0, 1.0, 31.0, 31.0, 7.0);
                    let a_pill = rounded_rect_coverage(px, py, 7.0, 12.0, 25.0, 20.0, 4.0) * a_bg;
                    let r = blue.0 * (1.0 - a_pill) + cyan.0 * a_pill;
                    let g = blue.1 * (1.0 - a_pill) + cyan.1 * a_pill;
                    let b = blue.2 * (1.0 - a_pill) + cyan.2 * a_pill;
                    let a = a_bg;
                    let idx = ((y * SIZE + x) * 4) as usize;
                    // Premultiplied BGRA for the icon color bitmap.
                    pixels[idx] = (b * a + 0.5) as u8;
                    pixels[idx + 1] = (g * a + 0.5) as u8;
                    pixels[idx + 2] = (r * a + 0.5) as u8;
                    pixels[idx + 3] = (a * 255.0 + 0.5) as u8;
                }
            }
        }

        let mask_bytes = [0u8; 128];
        let mask = CreateBitmap(
            SIZE,
            SIZE,
            1,
            1,
            Some(mask_bytes.as_ptr() as *const core::ffi::c_void),
        );
        if mask.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(color.0));
            return None;
        }

        let info = ICONINFO {
            fIcon: BOOL(1),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(HGDIOBJ(mask.0));
        let _ = DeleteObject(HGDIOBJ(color.0));
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_map_to_commands() {
        assert_eq!(
            command_from_id(CMD_TOGGLE_PANEL),
            Some(TrayCommand::ShowPanel)
        );
        assert_eq!(
            command_from_id(CMD_OPEN_SETTINGS),
            Some(TrayCommand::Settings)
        );
        assert_eq!(
            command_from_id(CMD_TOGGLE_SIM),
            Some(TrayCommand::ToggleSimulated)
        );
        assert_eq!(
            command_from_id(CMD_PLAY_PAUSE),
            Some(TrayCommand::PlayPause)
        );
        assert_eq!(
            command_from_id(CMD_NEXT_TRACK),
            Some(TrayCommand::NextTrack)
        );
        assert_eq!(
            command_from_id(CMD_SHAPE_NOTCH),
            Some(TrayCommand::ShapeNotch)
        );
        assert_eq!(
            command_from_id(CMD_SHAPE_CAPSULE),
            Some(TrayCommand::ShapeCapsule)
        );
        assert_eq!(
            command_from_id(CMD_HIDE_IDLE),
            Some(TrayCommand::ToggleHideWhenIdle)
        );
        assert_eq!(
            command_from_id(CMD_PAUSE_DISPLAY),
            Some(TrayCommand::TogglePauseDisplay)
        );
        assert_eq!(
            command_from_id(CMD_SLOW_MOTION),
            Some(TrayCommand::ToggleSlowMotion)
        );
        assert_eq!(command_from_id(CMD_LYRICS), Some(TrayCommand::ToggleLyrics));
        assert_eq!(command_from_id(CMD_QUIT), Some(TrayCommand::Quit));
        assert_eq!(command_from_id(0), None);
        assert_eq!(command_from_id(9999), None);
    }

    #[test]
    fn menu_state_default_and_copy_helpers() {
        let state = TrayMenuState::default();
        assert!(state.shape_notch);
        assert!(!state.hide_when_idle);
        assert!(!state.tray_paused);
        assert!(!state.slow_motion);
        assert!(!state.simulated_active);
        assert!(!state.lyrics_enabled);

        let mut buf = [7u16; 4];
        copy_wide_fixed(&mut buf, "abcdef");
        assert_eq!(&buf[..3], &['a' as u16, 'b' as u16, 'c' as u16]);
        assert_eq!(buf[3], 0);
    }

    #[test]
    fn icon_geometry_helpers() {
        assert!(rounded_rect_coverage(16.0, 16.0, 1.0, 1.0, 31.0, 31.0, 7.0) > 0.99);
        assert!(rounded_rect_coverage(-5.0, 16.0, 1.0, 1.0, 31.0, 31.0, 7.0) < 0.01);
        if let Some(icon) = create_app_icon() {
            unsafe {
                let _ = DestroyIcon(icon);
            }
        }
    }
}
