//! Win32 monitor / DPI / fullscreen helpers.

use std::mem::size_of;

use crate::core::layout::WorkAreaDip;
use crate::core::model::Language;
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, K32QueryWorkingSet, PROCESS_MEMORY_COUNTERS,
    PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemInfo, SYSTEM_INFO};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, SystemParametersInfoW,
    GWL_STYLE, MONITORINFOF_PRIMARY, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WS_CAPTION,
};

#[derive(Clone, Debug, PartialEq)]
pub struct MonitorInfo {
    /// Working area and full monitor geometry in DIP, preserving the monitor's
    /// virtual-desktop origin in physical pixels divided by this monitor's DPI
    /// scale (negative origins are valid on multi-monitor setups).
    pub work_area: WorkAreaDip,
    pub dpi_scale: f32,
    pub device_name: String,
    pub is_primary: bool,
    /// Raw Win32 `HMONITOR` handle as `isize` (0 when unavailable/fallback).
    pub hmonitor: isize,
    /// Full monitor rect in physical pixels: `(left, top, right, bottom)`.
    pub monitor_rect_px: (i32, i32, i32, i32),
    /// Working area rect in physical pixels: `(left, top, right, bottom)`.
    pub work_rect_px: (i32, i32, i32, i32),
}

impl Default for MonitorInfo {
    fn default() -> Self {
        Self {
            work_area: WorkAreaDip::default(),
            dpi_scale: 1.0,
            device_name: String::new(),
            is_primary: true,
            hmonitor: 0,
            monitor_rect_px: (0, 0, 1920, 1080),
            work_rect_px: (0, 0, 1920, 1032),
        }
    }
}

impl MonitorInfo {
    pub fn hmonitor(&self) -> HMONITOR {
        HMONITOR(self.hmonitor as *mut core::ffi::c_void)
    }

    pub fn monitor_size_px(&self) -> (i32, i32) {
        let (l, t, r, b) = self.monitor_rect_px;
        ((r - l).max(0), (b - t).max(0))
    }
}

/// Opt into Per-Monitor V2 DPI awareness for this process. Failure is ignored
/// (for example when a manifest already set an awareness context).
pub fn set_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn internal_display(device: &str) -> Option<bool> {
    use windows::Win32::Devices::Display::*;
    let (mut n, mut m) = (0, 0);
    // Both buffers are sized for the same topology. Fall back to standard
    // scaling if the display configuration changes between the two calls.
    unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m)
            .ok()
            .ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut n,
            paths.as_mut_ptr(),
            &mut m,
            modes.as_mut_ptr(),
            None,
        )
        .ok()
        .ok()?;
        for path in paths.iter().take(n as usize) {
            let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut name.header) != 0 {
                continue;
            }
            let raw = &name.viewGdiDeviceName;
            if String::from_utf16_lossy(
                &raw[..raw.iter().position(|c| *c == 0).unwrap_or(raw.len())],
            )
            .eq_ignore_ascii_case(device)
            {
                return match path.targetInfo.outputTechnology {
                    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED => Some(true),
                    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DVI
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HD15 => Some(false),
                    _ => None,
                };
            }
        }
    }
    None
}

#[test]
#[ignore = "requires active displays"]
fn auto_scale_live_displays() {
    set_dpi_awareness();
    let monitors = refresh_monitors();
    assert!(!monitors.is_empty());
    for m in monitors {
        let internal = internal_display(&m.device_name);
        let scale = crate::core::model::PanelScale::Auto.resolve(internal, m.dpi_scale);
        eprintln!(
            "{} dpi={} internal={internal:?} scale={scale:?}",
            m.device_name, m.dpi_scale
        );
    }
}

unsafe fn query_dpi_scale(mon: HMONITOR, fallback_hwnd: Option<HWND>) -> f32 {
    let mut dx: u32 = 96;
    let mut dy: u32 = 96;
    if !mon.0.is_null()
        && GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok()
        && dx > 0
    {
        return dx as f32 / 96.0;
    }
    let mut dpi = match fallback_hwnd {
        Some(h) if !h.0.is_null() => GetDpiForWindow(h),
        _ => 0,
    };
    if dpi == 0 {
        dpi = GetDpiForSystem();
    }
    if dpi == 0 {
        dpi = 96;
    }
    dpi as f32 / 96.0
}

unsafe fn monitor_info_from_hmonitor(
    mon: HMONITOR,
    fallback_hwnd: Option<HWND>,
) -> Option<MonitorInfo> {
    if mon.0.is_null() {
        return None;
    }
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !GetMonitorInfoW(mon, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
        return None;
    }

    let raw_scale = query_dpi_scale(mon, fallback_hwnd);
    let scale = if raw_scale.is_finite() && raw_scale > 0.0 {
        raw_scale
    } else {
        1.0
    };

    let dev_len = mi
        .szDevice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(mi.szDevice.len());
    let device_name = String::from_utf16_lossy(&mi.szDevice[..dev_len]);

    let rc_mon = mi.monitorInfo.rcMonitor;
    let rc_work = mi.monitorInfo.rcWork;
    let is_primary = (mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;

    let work_area = WorkAreaDip {
        x: rc_work.left as f32 / scale,
        y: rc_work.top as f32 / scale,
        width: (rc_work.right - rc_work.left) as f32 / scale,
        height: (rc_work.bottom - rc_work.top) as f32 / scale,
        monitor_x: rc_mon.left as f32 / scale,
        monitor_width: (rc_mon.right - rc_mon.left) as f32 / scale,
    };

    Some(MonitorInfo {
        work_area,
        dpi_scale: scale,
        device_name,
        is_primary,
        hmonitor: mon.0 as isize,
        monitor_rect_px: (rc_mon.left, rc_mon.top, rc_mon.right, rc_mon.bottom),
        work_rect_px: (rc_work.left, rc_work.top, rc_work.right, rc_work.bottom),
    })
}

unsafe extern "system" fn enum_monitor_proc(
    mon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    if lparam.0 != 0 {
        let list = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
        if let Some(info) = monitor_info_from_hmonitor(mon, None) {
            list.push(info);
        }
    }
    BOOL(1)
}

/// Enumerate all active display monitors (fresh query, useful for settings).
pub fn refresh_monitors() -> Vec<MonitorInfo> {
    let mut list: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_monitor_proc),
            LPARAM(&mut list as *mut Vec<MonitorInfo> as isize),
        );
    }
    list
}

/// Alias for [`refresh_monitors`] matching the C++ naming.
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    refresh_monitors()
}

/// Primary monitor, or a sensible 1920x1032 @ 100% fallback.
pub fn primary_monitor() -> MonitorInfo {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        monitor_info_from_hmonitor(mon, None).unwrap_or_default()
    }
}

/// Look up a monitor by device name (for example `\\.\DISPLAY1`, matched
/// case-insensitively). An empty device string resolves to the primary monitor.
/// Returns `None` when a non-empty device name is not currently attached.
pub fn monitor_for_device(device: &str) -> Option<MonitorInfo> {
    if device.is_empty() {
        return Some(primary_monitor());
    }
    refresh_monitors()
        .into_iter()
        .find(|m| m.device_name.eq_ignore_ascii_case(device))
}

/// Resolve a configured monitor device name the same way the C++ host did:
/// matching device name, else the primary monitor, else the first monitor,
/// else a fallback primary monitor.
pub fn resolve_monitor(device: &str) -> MonitorInfo {
    let monitors = refresh_monitors();
    if !device.is_empty() {
        if let Some(m) = monitors
            .iter()
            .find(|m| m.device_name.eq_ignore_ascii_case(device))
        {
            return m.clone();
        }
    }
    if let Some(primary) = monitors.iter().find(|m| m.is_primary) {
        return primary.clone();
    }
    if let Some(first) = monitors.first() {
        return first.clone();
    }
    primary_monitor()
}

/// Monitor containing the given point in physical pixels (nearest monitor when
/// the point is outside the virtual desktop).
pub fn monitor_for_point(x: i32, y: i32) -> MonitorInfo {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if let Some(info) = monitor_info_from_hmonitor(mon, None) {
            return info;
        }
    }
    primary_monitor()
}

/// Current cursor position in physical pixels.
pub fn cursor_pos() -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            (pt.x, pt.y)
        } else {
            (0, 0)
        }
    }
}

/// Friendly display label matching the C++ settings list:
/// `\\.\DISPLAY1 (1920x1080 @ 100%) [Primary]`.
pub fn monitor_label(info: &MonitorInfo) -> String {
    let (w, h) = info.monitor_size_px();
    let pct = (info.dpi_scale * 100.0).round() as i32;
    let name = if info.device_name.is_empty() {
        "Display"
    } else {
        info.device_name.as_str()
    };
    format!(
        "{} ({}x{} @ {}%){}",
        name,
        w,
        h,
        pct,
        if info.is_primary { " [Primary]" } else { "" }
    )
}

/// Detect whether the foreground window is a borderless/fullscreen application
/// on its monitor, mirroring the C++ implementation while also skipping our
/// own process and desktop/taskbar shell windows.
pub fn is_fullscreen_foreground(ignore_hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == ignore_hwnd {
            return false;
        }

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid != 0 && pid == GetCurrentProcessId() {
            return false;
        }

        if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }

        let mut cls_buf = [0u16; 64];
        let len = GetClassNameW(fg, &mut cls_buf);
        if len > 0 {
            let len = (len as usize).min(cls_buf.len());
            let cls = String::from_utf16_lossy(&cls_buf[..len]);
            if matches!(
                cls.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }
        }

        let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONULL);
        if fg_mon.0.is_null() {
            return false;
        }
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(fg_mon, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
            return false;
        }
        let mon_rect = mi.monitorInfo.rcMonitor;

        let mut wr = RECT::default();
        if GetWindowRect(fg, &mut wr).is_err() {
            return false;
        }

        // Maximized normal windows with a caption/frame stop at the work area;
        // they are not fullscreen (borderless games have no WS_CAPTION).
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        let caption = WS_CAPTION.0;
        if (style & caption) == caption && IsZoomed(fg).as_bool() {
            return false;
        }

        let tol = 2;
        wr.left <= mon_rect.left + tol
            && wr.top <= mon_rect.top + tol
            && wr.right >= mon_rect.right - tol
            && wr.bottom >= mon_rect.bottom - tol
    }
}

/// Local wall-clock hour, minute and 24-hour `"HH:MM"` text.
pub fn current_clock() -> (u8, u8, String) {
    let st = unsafe { GetLocalTime() };
    let hh = st.wHour.min(23) as u8;
    let mm = st.wMinute.min(59) as u8;
    (hh, mm, format!("{:02}:{:02}", hh, mm))
}

/// Whether Windows High Contrast mode is active.
pub fn high_contrast() -> bool {
    unsafe {
        let mut hc = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            dwFlags: Default::default(),
            lpszDefaultScheme: PWSTR::null(),
        };
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut HIGHCONTRASTW as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            hc.dwFlags.contains(HCF_HIGHCONTRASTON)
        } else {
            false
        }
    }
}

/// C++ parity alias for [`high_contrast`].
pub fn is_high_contrast_active() -> bool {
    high_contrast()
}

/// Whether client-area animations are enabled system-wide.
pub fn system_animations_enabled() -> bool {
    unsafe {
        let mut anim = BOOL(1);
        if SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut anim as *mut BOOL as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            anim.as_bool()
        } else {
            true
        }
    }
}

/// C++ parity helper: true when Windows animations are disabled ("show animations"
/// off in Settings / reduced motion preference).
pub fn is_system_reduced_motion_active() -> bool {
    !system_animations_enabled()
}

/// Detect Indonesian UI language from the user's default UI language.
pub fn detect_system_language() -> Language {
    const PRIMARYLANGID_MASK: u16 = 0x03FF;
    const LANG_INDONESIAN_PRIMARY: u16 = 0x21;
    let lang = unsafe { GetUserDefaultUILanguage() };
    if (lang & PRIMARYLANGID_MASK) == LANG_INDONESIAN_PRIMARY {
        Language::Id
    } else {
        Language::En
    }
}

/// Native Win32 process memory metrics distinguishing total Working Set,
/// exact Private Working Set (`K32QueryWorkingSet` non-shared resident pages),
/// and Private Committed Memory (`PrivateUsage` / commit charge).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcessMemoryMetrics {
    pub working_set_bytes: u64,
    pub private_working_set_bytes: u64,
    pub private_commit_bytes: u64,
    pub peak_working_set_bytes: u64,
    pub peak_pagefile_bytes: u64,
    pub handle_count: u32,
    pub gdi_objects: u32,
    pub user_objects: u32,
}

/// Query current process memory, handle, and GDI/USER object metrics directly from Win32.
pub fn query_process_memory_metrics() -> ProcessMemoryMetrics {
    let mut out = ProcessMemoryMetrics::default();
    unsafe {
        let proc = GetCurrentProcess();
        let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        if K32GetProcessMemoryInfo(
            proc,
            &mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            pmc.cb,
        )
        .as_bool()
        {
            out.working_set_bytes = pmc.WorkingSetSize as u64;
            out.private_commit_bytes = pmc.PrivateUsage as u64;
            out.peak_working_set_bytes = pmc.PeakWorkingSetSize as u64;
            out.peak_pagefile_bytes = pmc.PeakPagefileUsage as u64;
        }
        let mut handles: u32 = 0;
        if windows::Win32::System::Threading::GetProcessHandleCount(proc, &mut handles).is_ok() {
            out.handle_count = handles;
        }
        out.gdi_objects = windows::Win32::System::Threading::GetGuiResources(
            proc,
            windows::Win32::System::Threading::GR_GDIOBJECTS,
        );
        out.user_objects = windows::Win32::System::Threading::GetGuiResources(
            proc,
            windows::Win32::System::Threading::GR_USEROBJECTS,
        );

        let mut si = SYSTEM_INFO::default();
        GetSystemInfo(&mut si);
        let page_size = (si.dwPageSize as u64).max(4096);

        // Buffer layout matches PSAPI_WORKING_SET_INFORMATION: [NumberOfEntries, block_0, block_1, ...]
        let mut cap_entries = ((out.working_set_bytes / page_size) as usize + 512).max(2048);
        for _ in 0..4 {
            let mut words = vec![0usize; 1 + cap_entries];
            let bytes = (words.len() * size_of::<usize>()) as u32;
            let ok = K32QueryWorkingSet(proc, words.as_mut_ptr() as *mut core::ffi::c_void, bytes)
                .as_bool();
            let count = words[0];
            if ok {
                let n = count.min(cap_entries);
                // Bit 8 of PSAPI_WORKING_SET_BLOCK.Flags is `Shared` (0 = Private Working Set page).
                let private_pages = words[1..1 + n]
                    .iter()
                    .filter(|&&flags| (flags & (1usize << 8)) == 0)
                    .count() as u64;
                out.private_working_set_bytes = private_pages.saturating_mul(page_size);
                break;
            }
            if count > cap_entries {
                cap_entries = count + 512;
            } else {
                break;
            }
        }
    }
    out
}

const STARTUP_RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const STARTUP_VALUE_NAME: &str = "GogoIsland";

/// Whether GogoIsland is registered to launch automatically on Windows sign-in
/// via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub fn is_startup_enabled() -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };

    unsafe {
        let mut hkey = HKEY::default();
        let subkey = HSTRING::from(STARTUP_RUN_SUBKEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, &subkey, Some(0), KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let name = HSTRING::from(STARTUP_VALUE_NAME);
        let mut cb_data = 0u32;
        let exists = RegQueryValueExW(hkey, &name, None, None, None, Some(&mut cb_data)).is_ok()
            && cb_data > 0;
        let _ = RegCloseKey(hkey);
        exists
    }
}

/// Enable or disable launch-at-login in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub fn set_startup_enabled(enabled: bool) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    unsafe {
        let mut hkey = HKEY::default();
        let subkey = HSTRING::from(STARTUP_RUN_SUBKEY);
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &subkey,
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
        .is_err()
        {
            return false;
        }
        let name = HSTRING::from(STARTUP_VALUE_NAME);
        let ok = if enabled {
            match std::env::current_exe() {
                Ok(exe) => {
                    let cmd = format!("\"{}\"", exe.display());
                    let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
                    let bytes = core::slice::from_raw_parts(
                        wide.as_ptr() as *const u8,
                        wide.len() * size_of::<u16>(),
                    );
                    RegSetValueExW(hkey, &name, Some(0), REG_SZ, Some(bytes)).is_ok()
                }
                Err(_) => false,
            }
        } else {
            let _ = RegDeleteValueW(hkey, &name);
            true
        };
        let _ = RegCloseKey(hkey);
        ok
    }
}

/// Synthesize a gentle, non-jarring two-note bell chime as a 16-bit mono PCM WAV in memory.
fn build_chime_wav(freq1: f32, freq2: f32) -> Vec<u8> {
    const SAMPLE_RATE: u32 = 22_050;
    const TOTAL_SAMPLES: usize = (SAMPLE_RATE as usize * 95) / 100; // 0.95 s
    const NOTE2_START: usize = (SAMPLE_RATE as usize * 22) / 100; // 0.22 s
    let data_bytes = (TOTAL_SAMPLES * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes()); // Mono
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // Byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // Block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // Bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());

    let note = |t: f32, freq: f32, decay: f32| -> f32 {
        if t < 0.0 {
            return 0.0;
        }
        let attack = (t / 0.015).min(1.0);
        let env = attack * (-decay * t).exp();
        let w = core::f32::consts::TAU * freq * t;
        env * (w.sin() + 0.16 * (2.0 * w).sin())
    };
    for i in 0..TOTAL_SAMPLES {
        let t1 = i as f32 / SAMPLE_RATE as f32;
        let t2 = (i as isize - NOTE2_START as isize) as f32 / SAMPLE_RATE as f32;
        let sample = (note(t1, freq1, 5.2) * 0.22 + note(t2, freq2, 4.4) * 0.26).clamp(-0.95, 0.95);
        let pcm = (sample * i16::MAX as f32) as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }
    wav
}

#[link(name = "winmm")]
extern "system" {
    fn PlaySoundW(psz_sound: *const u16, hmod: *mut core::ffi::c_void, fdw_sound: u32) -> i32;
}

/// Play a soft, non-blocking Pomodoro chime asynchronously from memory.
pub fn play_pomodoro_chime(is_break: bool) {
    use std::sync::OnceLock;
    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;
    static FOCUS_WAV: OnceLock<Vec<u8>> = OnceLock::new();
    static BREAK_WAV: OnceLock<Vec<u8>> = OnceLock::new();
    let wav = if is_break {
        BREAK_WAV.get_or_init(|| build_chime_wav(659.25, 880.0))
    } else {
        FOCUS_WAV.get_or_init(|| build_chime_wav(523.25, 783.99))
    };
    unsafe {
        let _ = PlaySoundW(
            wav.as_ptr() as *const u16,
            core::ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

/// Stop any active Pomodoro chime immediately.
pub fn stop_pomodoro_chime() {
    unsafe {
        let _ = PlaySoundW(core::ptr::null(), core::ptr::null_mut(), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pomodoro_chime_wav_is_valid_pcm() {
        let wav = build_chime_wav(523.25, 783.99);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert!(wav.len() > 44);
    }

    #[test]
    fn process_memory_metrics_distinguish_working_set_private_ws_and_commit() {
        let mem = query_process_memory_metrics();
        assert!(mem.working_set_bytes > 0);
        assert!(mem.private_working_set_bytes > 0);
        assert!(mem.private_commit_bytes > 0);
        assert!(mem.private_working_set_bytes <= mem.working_set_bytes);
    }

    #[test]
    fn clock_is_24h_hh_mm() {
        let (hh, mm, text) = current_clock();
        assert!(hh < 24);
        assert!(mm < 60);
        assert_eq!(text.len(), 5);
        assert_eq!(&text[2..3], ":");
        assert_eq!(text, format!("{:02}:{:02}", hh, mm));
    }

    #[test]
    fn monitor_queries_are_sane() {
        let primary = primary_monitor();
        assert!(primary.dpi_scale >= 0.5 && primary.dpi_scale <= 8.0);
        assert!(primary.work_area.width > 0.0);
        assert!(primary.work_area.height > 0.0);
        assert!(primary.work_area.monitor_width > 0.0);
        let (mw, mh) = primary.monitor_size_px();
        assert!(mw > 0 && mh > 0);

        let all = refresh_monitors();
        assert!(!all.is_empty(), "EnumDisplayMonitors should find a display");
        assert!(all.iter().any(|m| m.is_primary));
        for m in &all {
            assert!(m.work_area.width > 0.0);
            assert!(m.work_area.height > 0.0);
            assert!(m.dpi_scale > 0.0);
            assert!(!monitor_label(m).is_empty());
        }

        let resolved = resolve_monitor("");
        assert!(resolved.work_area.width > 0.0);
        assert!(resolved.work_area.monitor_width > 0.0);
        let missing = resolve_monitor("\\\\.\\DISPLAY_NOT_THERE");
        assert!(missing.work_area.width > 0.0);

        assert!(monitor_for_device("").is_some());
        assert!(monitor_for_device("\\\\.\\DISPLAY_NOT_THERE").is_none());
        if let Some(first) = all.first() {
            let exact = monitor_for_device(&first.device_name);
            assert!(exact.is_some());
        }

        let at_origin = monitor_for_point(0, 0);
        assert!(at_origin.work_area.width > 0.0);
        let _ = cursor_pos();
    }

    #[test]
    fn fullscreen_probe_does_not_panic() {
        let _ = is_fullscreen_foreground(HWND::default());
    }

    #[test]
    fn system_flags_do_not_panic() {
        let _ = high_contrast();
        let _ = is_high_contrast_active();
        let _ = system_animations_enabled();
        let _ = is_system_reduced_motion_active();
        let _ = detect_system_language();
    }
}
