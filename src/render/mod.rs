//! Native Windows.UI.Composition renderer backend and overlay window host.

pub mod compositor;

pub(crate) use compositor::capture::pump_capture;
pub use compositor::{
    query_dwm_timing_info, run_memory_checkpoint_profile, CompositorStats, Host as Backend,
};

use std::sync::OnceLock;
use windows::core::w;
use windows::Win32::{
    Foundation::{HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, LoadCursorW, RegisterClassExW, IDC_ARROW, MA_NOACTIVATE,
        WM_ERASEBKGND, WM_MOUSEACTIVATE, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    },
};

const OVERLAY_CLASS: windows::core::PCWSTR = w!("GogoIslandOverlay");
const OVERLAY_TITLE: windows::core::PCWSTR = w!("GogoIsland Overlay");

static CLASS_REGISTRATION: OnceLock<Result<(), String>> = OnceLock::new();

fn register_overlay_class() -> Result<(), String> {
    CLASS_REGISTRATION
        .get_or_init(|| {
            // SAFETY: constant class metadata and valid process module handle; registered once.
            unsafe {
                let hmodule: HMODULE = GetModuleHandleW(None)
                    .map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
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
                    let err = windows::core::Error::from_thread();
                    // ERROR_CLASS_ALREADY_EXISTS = 1410
                    if err.code().0 != 0 && (err.code().0 & 0xFFFF) != 1410 {
                        return Err(format!("RegisterClassExW(GogoIslandOverlay) failed: {err}"));
                    }
                }
                Ok(())
            }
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

/// Creates the borderless, non-activating, topmost Win32 overlay window configured
/// for `Windows.UI.Composition` (`WS_EX_NOREDIRECTIONBITMAP`).
pub(crate) fn create_overlay_window() -> Result<HWND, String> {
    register_overlay_class()?;
    // SAFETY: registered class and module handle remain valid for the process lifetime.
    let hmodule: HMODULE = unsafe { GetModuleHandleW(None) }
        .map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
    let hinstance = HINSTANCE(hmodule.0);
    let ex_style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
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

/// QPC-measured render and presentation durations for a frame submission.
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
