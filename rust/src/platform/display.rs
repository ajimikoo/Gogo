use crate::runtime::frame_timing::DisplayTimingInfo;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};

/// Query real display refresh timing via DWM (`DwmGetCompositionTimingInfo`) first,
/// falling back to `EnumDisplaySettingsW(ENUM_CURRENT_SETTINGS)`, then 60 Hz.
///
/// Supports fractional refresh rates (e.g., 59.94 Hz = 60000 / 1001).
pub fn query_display_timing(monitor_device: &str, dpi_scale: f32) -> DisplayTimingInfo {
    let mut dwm_info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    if unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut dwm_info) }.is_ok() {
        let num = dwm_info.rateRefresh.uiNumerator as f64;
        let den = dwm_info.rateRefresh.uiDenominator as f64;
        if num > 0.0 && den > 0.0 {
            let hz = num / den;
            if (20.0..=500.0).contains(&hz) {
                return DisplayTimingInfo {
                    refresh_hz: hz,
                    period_ms: 1000.0 / hz,
                    source: "dwm_composition_timing",
                    dwm_composition_timing_available: true,
                    dwm_cframe_displayed: Some(dwm_info.cFrameDisplayed).filter(|n| *n != 0),
                    monitor_device: monitor_device.to_string(),
                    dpi_scale,
                };
            }
        }
    }

    // Fallback to GDI EnumDisplaySettingsW for the active monitor device.
    let mut dm = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let wide: Vec<u16> = if monitor_device.is_empty() {
        Vec::new()
    } else {
        monitor_device
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect()
    };
    let dev_ptr = if wide.is_empty() {
        PCWSTR::null()
    } else {
        PCWSTR(wide.as_ptr())
    };
    if unsafe { EnumDisplaySettingsW(dev_ptr, ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool() {
        let freq = dm.dmDisplayFrequency as f64;
        if (20.0..=500.0).contains(&freq) {
            return DisplayTimingInfo {
                refresh_hz: freq,
                period_ms: 1000.0 / freq,
                source: "gdi_enum_display_settings",
                dwm_composition_timing_available: false,
                dwm_cframe_displayed: None,
                monitor_device: monitor_device.to_string(),
                dpi_scale,
            };
        }
    }

    DisplayTimingInfo {
        monitor_device: monitor_device.to_string(),
        dpi_scale,
        ..DisplayTimingInfo::default()
    }
}

/// Snapshot of DWM's desktop-wide displayed frame counter when available.
/// Note: `cFrameDisplayed` is compositor-wide, NOT per-window layered FPS.
pub fn query_dwm_cframe_displayed() -> Option<u64> {
    let mut dwm_info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    if unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut dwm_info) }.is_ok() {
        Some(dwm_info.cFrameDisplayed).filter(|n| *n != 0)
    } else {
        None
    }
}

use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_FAILED},
    System::Threading::*,
    UI::WindowsAndMessaging::*,
};
pub(crate) struct WakeTimer(HANDLE);
impl WakeTimer {
    pub fn new() -> Option<Self> {
        // SAFETY: unnamed auto-reset timer, owned until Drop.
        unsafe {
            CreateWaitableTimerExW(
                None,
                None,
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
            .ok()
            .map(Self)
        }
    }
    pub fn wait(&self, delay: Option<u64>) -> windows::core::Result<()> {
        // SAFETY: the handle stays valid during this wait, with no callbacks or periodic signals.
        unsafe {
            let handles = [self.0];
            if let Some(ms) = delay {
                SetWaitableTimer(
                    self.0,
                    &(-(ms.min(i32::MAX as u64) as i64) * 10000),
                    0,
                    None,
                    None,
                    false,
                )?;
            } else {
                let _ = CancelWaitableTimer(self.0);
            }
            if MsgWaitForMultipleObjectsEx(
                delay.map(|_| handles.as_slice()),
                INFINITE,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            ) == WAIT_FAILED
            {
                return Err(windows::core::Error::from_thread());
            }
            Ok(())
        }
    }
}
impl Drop for WakeTimer {
    fn drop(&mut self) {
        // SAFETY: sole owner, pump has exited.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
