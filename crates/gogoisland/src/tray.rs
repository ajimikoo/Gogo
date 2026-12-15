use gogoisland_core::{
    i18n::strings,
    model::{AppEvent, AppState, OverlayShape, PanelScale},
};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED, LoadImageW, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_NULL,
};
use windows::core::PCWSTR;

use crate::win_util::to_wide_null;

pub const WM_TRAY_ICON: u32 = WM_APP + 10;
const TRAY_UID: u32 = 1;

pub const CMD_TOGGLE_PANEL: usize = 1001;
pub const CMD_SHAPE_NOTCH: usize = 1002;
pub const CMD_SHAPE_CAPSULE: usize = 1003;
pub const CMD_HIDE_WHEN_IDLE: usize = 1004;
pub const CMD_SCALE_SMALL: usize = 1005;
pub const CMD_SCALE_STANDARD: usize = 1006;
pub const CMD_SCALE_LARGE: usize = 1007;
pub const CMD_SIM_MEDIA_TOGGLE: usize = 1008;
pub const CMD_SIM_PLAY_PAUSE: usize = 1009;
pub const CMD_PAUSE_DISPLAY: usize = 1010;
pub const CMD_EXIT: usize = 1011;

static MONO_ICO_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/gogoisland-mono.ico"));

pub struct TrayManager {
    hwnd: HWND,
    taskbar_created_msg: u32,
    owned_hicon: Option<HICON>,
    added: bool,
}

impl TrayManager {
    pub fn new(hwnd: HWND, dpi: u32, high_contrast: bool) -> Self {
        let msg = unsafe {
            let w = to_wide_null("TaskbarCreated");
            RegisterWindowMessageW(PCWSTR(w.as_ptr()))
        };
        let mut mgr = Self {
            hwnd,
            taskbar_created_msg: msg,
            owned_hicon: None,
            added: false,
        };
        mgr.add_or_update(dpi, high_contrast);
        mgr
    }

    pub fn taskbar_created_msg(&self) -> u32 {
        self.taskbar_created_msg
    }

    pub fn handle_taskbar_created(&mut self, dpi: u32, high_contrast: bool) {
        self.added = false;
        self.add_or_update(dpi, high_contrast);
    }

    pub fn add_or_update(&mut self, dpi: u32, high_contrast: bool) {
        self.release_owned_icon();
        let hicon = self.load_tray_icon(dpi, high_contrast);

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_ICON,
            hIcon: hicon,
            ..Default::default()
        };

        let tip = "GogoIsland v0.0.1 (Prototipe)";
        for (dst, src) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
            *dst = src;
        }

        unsafe {
            let cmd = if self.added { NIM_MODIFY } else { NIM_ADD };
            if Shell_NotifyIconW(cmd, &nid).as_bool()
                || (self.added && Shell_NotifyIconW(NIM_ADD, &nid).as_bool())
            {
                self.added = true;
            }
        }
    }

    pub fn show_context_menu(&self, state: &AppState) -> Option<AppEvent> {
        let s = strings(state.config.language);
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return None;
            };
            let append = |id: usize, text: &str, checked: bool| {
                let wide = to_wide_null(text);
                let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
                let _ = AppendMenuW(menu, flags, id, PCWSTR(wide.as_ptr()));
            };

            append(CMD_TOGGLE_PANEL, s.tray_toggle_panel, false);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(
                CMD_SHAPE_NOTCH,
                s.tray_shape_notch,
                state.config.shape == OverlayShape::Notch,
            );
            append(
                CMD_SHAPE_CAPSULE,
                s.tray_shape_capsule,
                state.config.shape == OverlayShape::Capsule,
            );
            append(
                CMD_HIDE_WHEN_IDLE,
                s.tray_hide_when_idle,
                state.config.hide_when_idle,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(
                CMD_SCALE_SMALL,
                s.tray_scale_small,
                state.config.scale == PanelScale::Small,
            );
            append(
                CMD_SCALE_STANDARD,
                s.tray_scale_standard,
                state.config.scale == PanelScale::Standard,
            );
            append(
                CMD_SCALE_LARGE,
                s.tray_scale_large,
                state.config.scale == PanelScale::Large,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(
                CMD_SIM_MEDIA_TOGGLE,
                s.tray_sim_media_toggle,
                state.media.is_some(),
            );
            if let Some(m) = &state.media {
                append(CMD_SIM_PLAY_PAUSE, s.tray_sim_play_pause, m.playing);
            }
            append(
                CMD_PAUSE_DISPLAY,
                s.tray_pause_display,
                state.paused_from_tray,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(CMD_EXIT, s.tray_exit, false);

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                self.hwnd,
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
            );
            let _ = DestroyMenu(menu);

            map_menu_command(cmd.0 as usize, state)
        }
    }

    fn load_tray_icon(&mut self, dpi: u32, high_contrast: bool) -> HICON {
        unsafe {
            let sm_cx = GetSystemMetricsForDpi(SM_CXSMICON, dpi).clamp(16, 64);
            if high_contrast
                && let Some(icon) = load_ico_frame_from_bytes(MONO_ICO_BYTES, sm_cx as u32)
            {
                self.owned_hicon = Some(icon);
                return icon;
            }
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            if let Ok(handle) = LoadImageW(
                hinst,
                PCWSTR(std::ptr::without_provenance::<u16>(1)),
                IMAGE_ICON,
                sm_cx,
                sm_cx,
                LR_DEFAULTCOLOR | LR_SHARED,
            ) {
                return HICON(handle.0);
            }
            HICON::default()
        }
    }

    fn release_owned_icon(&mut self) {
        if let Some(icon) = self.owned_hicon.take() {
            unsafe {
                let _ = DestroyIcon(icon);
            }
        }
    }
}

impl Drop for TrayManager {
    fn drop(&mut self) {
        if self.added {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_UID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.added = false;
        }
        self.release_owned_icon();
    }
}

pub fn map_menu_command(cmd: usize, state: &AppState) -> Option<AppEvent> {
    match cmd {
        CMD_TOGGLE_PANEL => Some(AppEvent::BodyClicked),
        CMD_SHAPE_NOTCH => Some(AppEvent::SetShape(OverlayShape::Notch)),
        CMD_SHAPE_CAPSULE => Some(AppEvent::SetShape(OverlayShape::Capsule)),
        CMD_HIDE_WHEN_IDLE => Some(AppEvent::SetHideWhenIdle(!state.config.hide_when_idle)),
        CMD_SCALE_SMALL => Some(AppEvent::SetScale(PanelScale::Small)),
        CMD_SCALE_STANDARD => Some(AppEvent::SetScale(PanelScale::Standard)),
        CMD_SCALE_LARGE => Some(AppEvent::SetScale(PanelScale::Large)),
        CMD_SIM_MEDIA_TOGGLE => {
            if state.media.is_some() {
                Some(AppEvent::ClearMedia)
            } else {
                Some(AppEvent::MediaUpdated(
                    gogoisland_core::model::MediaState::simulated_pasang(1, true),
                ))
            }
        }
        CMD_SIM_PLAY_PAUSE => Some(AppEvent::PlayPauseClicked),
        CMD_PAUSE_DISPLAY => Some(AppEvent::SetPausedFromTray(!state.paused_from_tray)),
        CMD_EXIT => Some(AppEvent::ExitRequested),
        _ => None,
    }
}

unsafe fn load_ico_frame_from_bytes(ico: &[u8], desired_px: u32) -> Option<HICON> {
    if ico.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut best: Option<(u32, usize, usize)> = None;
    for i in 0..count {
        let off = 6 + i * 16;
        if off + 16 > ico.len() {
            break;
        }
        let w = if ico[off] == 0 { 256 } else { ico[off] as u32 };
        let size =
            u32::from_le_bytes([ico[off + 8], ico[off + 9], ico[off + 10], ico[off + 11]]) as usize;
        let data_off =
            u32::from_le_bytes([ico[off + 12], ico[off + 13], ico[off + 14], ico[off + 15]])
                as usize;
        if data_off + size > ico.len() {
            continue;
        }
        let diff = w.abs_diff(desired_px);
        if best.is_none_or(|(bd, _, _)| diff < bd) {
            best = Some((diff, data_off, size));
        }
    }
    let (_, data_off, size) = best?;
    unsafe {
        CreateIconFromResourceEx(
            &ico[data_off..data_off + size],
            true,
            0x0003_0000,
            desired_px as i32,
            desired_px as i32,
            LR_DEFAULTCOLOR,
        )
        .ok()
    }
}
