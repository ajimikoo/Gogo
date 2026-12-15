use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

use gogoisland_core::{layout::WorkAreaDip, model::AppLanguage};
use windows::Win32::Foundation::{GetLastError, HWND, LPARAM, POINT, RECT};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromWindow, ReleaseDC, SRCCOPY,
    SelectObject,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetDpiForWindow,
    MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, IsIconic,
    IsWindowVisible, SPI_GETHIGHCONTRAST, SystemParametersInfoW, WS_CAPTION, WS_POPUP,
};
use windows::core::PCWSTR;

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn enable_per_monitor_dpi_v2() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn detect_windows_language() -> AppLanguage {
    // Primary language ID 0x21 = Indonesian (LANG_INDONESIAN), fallback English.
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    let primary = lang_id & 0x03FF;
    if primary == 0x21 {
        AppLanguage::Indonesian
    } else {
        AppLanguage::English
    }
}

pub fn is_high_contrast_active() -> bool {
    unsafe {
        let mut hc = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&mut hc as *mut HIGHCONTRASTW).cast()),
            Default::default(),
        )
        .is_ok()
        {
            return (hc.dwFlags & HCF_HIGHCONTRASTON) == HCF_HIGHCONTRASTON;
        }
    }
    false
}

pub fn primary_monitor_work_area() -> (WorkAreaDip, f32, RECT) {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        monitor_metrics(hmon)
    }
}

pub fn window_monitor_work_area(hwnd: HWND) -> (WorkAreaDip, f32, RECT) {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let (work, mut scale, mon_rect) = monitor_metrics(hmon);
        let win_dpi = GetDpiForWindow(hwnd);
        if win_dpi > 0 {
            scale = win_dpi as f32 / 96.0;
        }
        (work, scale, mon_rect)
    }
}

unsafe fn monitor_metrics(
    hmon: windows::Win32::Graphics::Gdi::HMONITOR,
) -> (WorkAreaDip, f32, RECT) {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = unsafe { GetMonitorInfoW(hmon, &mut info) };

    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    let _ = unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    let scale = (dpi_x.max(96) as f32) / 96.0;

    let wa = info.rcWork;
    let work_dip = WorkAreaDip {
        x: wa.left as f32 / scale,
        y: wa.top as f32 / scale,
        width: (wa.right - wa.left) as f32 / scale,
        height: (wa.bottom - wa.top) as f32 / scale,
    };
    (work_dip, scale, info.rcMonitor)
}

pub fn is_foreground_fullscreen_on_monitor(own_hwnd: HWND, mon_rect: RECT) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null()
            || fg == own_hwnd
            || !IsWindowVisible(fg).as_bool()
            || IsIconic(fg).as_bool()
        {
            return false;
        }

        let mut class_buf = [0u16; 128];
        let len = GetClassNameW(fg, &mut class_buf) as usize;
        let class_name = OsString::from_wide(&class_buf[..len])
            .to_string_lossy()
            .into_owned();
        if matches!(
            class_name.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }

        let mut fg_rect = RECT::default();
        if GetWindowRect(fg, &mut fg_rect).is_err() {
            return false;
        }
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        let has_caption = (style & WS_CAPTION.0) == WS_CAPTION.0;
        let is_popup_or_borderless = (style & WS_POPUP.0) != 0 || !has_caption;

        let covers_monitor = fg_rect.left <= mon_rect.left
            && fg_rect.top <= mon_rect.top
            && fg_rect.right >= mon_rect.right
            && fg_rect.bottom >= mon_rect.bottom;

        covers_monitor && is_popup_or_borderless
    }
}

pub fn current_local_hh_mm() -> (u8, u8) {
    unsafe {
        let st = windows::Win32::System::SystemInformation::GetLocalTime();
        (st.wHour as u8, st.wMinute as u8)
    }
}

pub fn process_private_working_set_bytes() -> u64 {
    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        if GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            pmc.cb,
        )
        .is_ok()
        {
            return pmc.PrivateUsage as u64;
        }
    }
    0
}

pub fn process_cpu_time_100ns() -> u64 {
    unsafe {
        let mut creation = Default::default();
        let mut exit = Default::default();
        let mut kernel = Default::default();
        let mut user = Default::default();
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
        .is_ok()
        {
            let k = ((kernel.dwHighDateTime as u64) << 32) | (kernel.dwLowDateTime as u64);
            let u = ((user.dwHighDateTime as u64) << 32) | (user.dwLowDateTime as u64);
            return k + u;
        }
    }
    0
}

pub fn capture_screen_rect_png(rect: RECT) -> Result<Vec<u8>, String> {
    let w = (rect.right - rect.left).max(1);
    let h = (rect.bottom - rect.top).max(1);
    unsafe {
        let screen_dc = GetDC(HWND::default());
        if screen_dc.is_invalid() {
            return Err("GetDC(NULL) failed".into());
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmp = CreateCompatibleBitmap(screen_dc, w, h);
        let old = SelectObject(mem_dc, bmp);

        let ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, rect.left, rect.top, SRCCOPY);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        if ok.is_ok() {
            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let rows = GetDIBits(
                mem_dc,
                bmp,
                0,
                h as u32,
                Some(rgba.as_mut_ptr().cast()),
                &mut bi,
                DIB_RGB_COLORS,
            );
            if rows == 0 {
                let err = GetLastError();
                SelectObject(mem_dc, old);
                let _ = DeleteObject(bmp);
                let _ = DeleteDC(mem_dc);
                ReleaseDC(HWND::default(), screen_dc);
                return Err(format!("GetDIBits failed: {err:?}"));
            }
            for px in rgba.as_chunks_mut::<4>().0 {
                px.swap(0, 2); // BGRA -> RGBA
                px[3] = 255;
            }
        }

        SelectObject(mem_dc, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(HWND::default(), screen_dc);
        ok.map_err(|e| format!("BitBlt failed: {e}"))?;
        gogoisland_graphics::branding::encode_rgba_png(w as u32, h as u32, &rgba)
            .map_err(|e| format!("PNG encode failed: {e}"))
    }
}

pub fn attach_parent_console_if_present() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[allow(dead_code)]
pub fn pcwstr(buf: &[u16]) -> PCWSTR {
    PCWSTR(buf.as_ptr())
}

#[allow(dead_code)]
pub fn lparam_coords(lparam: LPARAM) -> (i16, i16) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16;
    (x, y)
}
