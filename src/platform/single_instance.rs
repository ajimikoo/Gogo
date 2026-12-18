//! Single-instance guard (per user session) and summon notification.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, PostMessageW, RegisterWindowMessageW, HWND_BROADCAST,
};

/// Per-session mutex name.
pub const SINGLE_INSTANCE_MUTEX_NAME: &str = "Local\\GogoIsland.SingleInstance";
/// Registered window message posted to an existing instance to summon it.
pub const SUMMON_MESSAGE_NAME: &str = "GogoIslandSummon";
/// Window class name the Rust overlay host should register (use with
/// [`OVERLAY_WINDOW_TITLE`] when creating the Win32 window so a second
/// instance can find it).
pub const OVERLAY_WINDOW_CLASS: &str = "GogoIslandOverlay";
/// Legacy C++ overlay window class name, also searched.
pub const OVERLAY_WINDOW_CLASS_LEGACY: &str = "GogoIslandOverlayClass";
/// Window title the overlay host should use.
pub const OVERLAY_WINDOW_TITLE: &str = "GogoIsland";
/// Alternate title searched in addition to [`OVERLAY_WINDOW_TITLE`].
pub const OVERLAY_WINDOW_TITLE_ALTERNATE: &str = "GogoIsland Overlay";

/// Registered `RegisterWindowMessageW("GogoIslandSummon")` message id (0 on
/// failure). The UI/app message loop should handle this message by summoning
/// the panel, and a second instance posts it via [`notify_existing_instance`].
pub fn registered_summon_message() -> u32 {
    unsafe { RegisterWindowMessageW(w!("GogoIslandSummon")) }
}

/// Find the first existing overlay window, searching both the new Rust class
/// name, the legacy C++ class name, and both titles.
pub fn find_existing_overlay_window() -> Option<HWND> {
    unsafe {
        for class in [w!("GogoIslandOverlay"), w!("GogoIslandOverlayClass")] {
            if let Ok(hwnd) = FindWindowW(class, PCWSTR::null()) {
                if !hwnd.0.is_null() {
                    return Some(hwnd);
                }
            }
        }
        for title in [w!("GogoIsland"), w!("GogoIsland Overlay")] {
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), title) {
                if !hwnd.0.is_null() {
                    return Some(hwnd);
                }
            }
        }
    }
    None
}

/// Post the summon message to the existing overlay window(s); if no window is
/// found (for example during startup), broadcast to all top-level windows.
pub fn notify_existing_instance() -> bool {
    let msg = registered_summon_message();
    if msg == 0 {
        return false;
    }
    unsafe {
        let mut targets: Vec<HWND> = Vec::new();
        for class in [w!("GogoIslandOverlay"), w!("GogoIslandOverlayClass")] {
            if let Ok(hwnd) = FindWindowW(class, PCWSTR::null()) {
                if !hwnd.0.is_null() && !targets.contains(&hwnd) {
                    targets.push(hwnd);
                }
            }
        }
        for title in [w!("GogoIsland"), w!("GogoIsland Overlay")] {
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), title) {
                if !hwnd.0.is_null() && !targets.contains(&hwnd) {
                    targets.push(hwnd);
                }
            }
        }
        let mut sent = false;
        for hwnd in targets {
            if PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(0)).is_ok() {
                sent = true;
            }
        }
        if sent {
            return true;
        }
    }
    broadcast_summon()
}

/// Broadcast the registered summon message to all top-level windows.
pub fn broadcast_summon() -> bool {
    let msg = registered_summon_message();
    if msg == 0 {
        return false;
    }
    unsafe { PostMessageW(Some(HWND_BROADCAST), msg, WPARAM(0), LPARAM(0)).is_ok() }
}

/// Owns the single-instance mutex; closing (Drop) releases it.
pub struct SingleInstance {
    mutex: HANDLE,
}

impl SingleInstance {
    /// Returns `None` if another instance is already running (after notifying
    /// it with the summon message). Returns `Some` when this process owns the
    /// per-session mutex.
    pub fn acquire() -> Option<Self> {
        Self::acquire_with_notification(true)
    }
    pub fn acquire_with_notification(notify: bool) -> Option<Self> {
        unsafe {
            match CreateMutexW(None, true, w!("Local\\GogoIsland.SingleInstance")) {
                Ok(handle) => {
                    if GetLastError() == ERROR_ALREADY_EXISTS {
                        let _ = CloseHandle(handle);
                        if notify {
                            let _ = notify_existing_instance();
                        }
                        None
                    } else {
                        Some(Self { mutex: handle })
                    }
                }
                Err(_) => {
                    // Fail open: allow the app to start even if the mutex could
                    // not be created for an unexpected reason.
                    Some(Self {
                        mutex: HANDLE::default(),
                    })
                }
            }
        }
    }

    /// True when the mutex handle is valid (not the fail-open fallback).
    pub fn is_owned(&self) -> bool {
        !self.mutex.0.is_null()
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.mutex.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.mutex);
            }
            self.mutex = HANDLE::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summon_message_registers() {
        assert_ne!(registered_summon_message(), 0);
        assert!(!SINGLE_INSTANCE_MUTEX_NAME.is_empty());
        assert!(!OVERLAY_WINDOW_CLASS.is_empty());
        assert!(!OVERLAY_WINDOW_TITLE.is_empty());
        let _ = find_existing_overlay_window();
    }
}
