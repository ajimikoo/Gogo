//! Cross-process Win32 click-through and moving-island input probe.
//!
//! Replaces the legacy C++ `tests/receiver.cpp` with a Rust-native binary built
//! against `windows-rs`.
//!
//! Usage:
//!   cargo run --example click_receiver -- <path-to-GogoIsland.exe> [--motion]
//!
//! Exit codes:
//!   0  - PASS: all click-through, hit-target, and no-focus-steal assertions passed
//!        with verified `WM_LBUTTONUP` delivery (`clicks >= expected`).
//!   2  - BLOCKED: input injection (`SetCursorPos` / `SendInput`) was blocked by
//!        UIPI or a non-interactive desktop session (`clicks == 0`). Never reported as PASS.
//!   >2 - FAIL: probe setup or assertion failure.

use std::env;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetSysColorBrush, COLOR_WINDOW};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEINPUT, VK_LBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, PeekMessageW, RegisterClassW,
    SetCursorPos, SetWindowPos, WindowFromPoint, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, WM_LBUTTONUP, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_POPUP,
};

static RECEIVER_CLICKS: AtomicI32 = AtomicI32::new(0);

unsafe extern "system" fn receiver_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_LBUTTONUP {
        RECEIVER_CLICKS.fetch_add(1, Ordering::SeqCst);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn pump(duration: Duration) {
    let start = Instant::now();
    loop {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = DispatchMessageW(&msg);
            }
        }
        if start.elapsed() >= duration {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum ClickResult {
    Ok,
    Blocked,
    Mismatch,
}

fn click_point(pt: POINT, expected: HWND) -> ClickResult {
    unsafe {
        let initial = WindowFromPoint(pt);
        if initial != expected {
            println!(
                "target_mismatch point=({},{}) actual={:?} expected={:?}",
                pt.x, pt.y, initial, expected
            );
            return ClickResult::Mismatch;
        }
        if SetCursorPos(pt.x, pt.y).is_err() {
            return ClickResult::Blocked;
        }
        pump(Duration::from_millis(20));
        let mut actual = POINT::default();
        if GetCursorPos(&mut actual).is_err() || actual.x != pt.x || actual.y != pt.y {
            return ClickResult::Blocked;
        }
        if WindowFromPoint(pt) != expected {
            return ClickResult::Mismatch;
        }
        if GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 {
            return ClickResult::Blocked;
        }
        let inputs = [
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: MOUSEEVENTF_LEFTDOWN,
                        ..Default::default()
                    },
                },
            },
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: MOUSEEVENTF_LEFTUP,
                        ..Default::default()
                    },
                },
            },
        ];
        let sent = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        if sent != 2 {
            return ClickResult::Blocked;
        }
        pump(Duration::from_millis(25));
        ClickResult::Ok
    }
}

fn parse_i32(s: &str) -> Result<i32, String> {
    s.parse::<i32>().map_err(|e| format!("bad int {s}: {e}"))
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 || args.len() > 3 {
        eprintln!("Usage: click_receiver <path-to-GogoIsland.exe> [--motion]");
        std::process::exit(1);
    }
    let exe_path = &args[1];
    let motion_mode = args.get(2).is_some_and(|a| a == "--motion");

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let class_name: Vec<u16> = "GogoIslandRustReceiver\0".encode_utf16().collect();
    let title: Vec<u16> = "Receiver\0".encode_utf16().collect();

    let (receiver, saved_cursor) = unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            lpfnWndProc: Some(receiver_wnd_proc),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            eprintln!("RegisterClassW failed");
            std::process::exit(3);
        }
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
        .unwrap_or_else(|e| {
            eprintln!("CreateWindowExW failed: {e}");
            std::process::exit(4);
        });
        let mut saved = POINT::default();
        if GetCursorPos(&mut saved).is_err() {
            let _ = DestroyWindow(hwnd);
            eprintln!("GetCursorPos failed (likely non-interactive session)");
            println!("STATUS=BLOCKED reason=get_cursor_pos_failed");
            std::process::exit(2);
        }
        (hwnd, saved)
    };

    let mut cmd = Command::new(exe_path);
    cmd.arg("--click-test")
        .env("GOGO_RECEIVER_PROBE", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    if motion_mode {
        cmd.env("GOGO_RECEIVER_MOTION", "1");
    }

    let mut child = cmd.spawn().unwrap_or_else(|e| {
        unsafe {
            let _ = DestroyWindow(receiver);
        }
        eprintln!("Failed to spawn {exe_path}: {e}");
        std::process::exit(5);
    });

    let tag = if motion_mode { "motion " } else { "probe " };
    let stdout = child.stdout.take().expect("piped stdout");
    let mut reader = BufReader::new(stdout);
    let mut matched_line = None;
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        if let Some(pos) = line.find(tag) {
            matched_line = Some(line[pos + tag.len()..].trim().to_string());
            break;
        }
        line.clear();
    }

    let Some(payload) = matched_line else {
        let _ = child.kill();
        unsafe {
            let _ = DestroyWindow(receiver);
        }
        eprintln!("Did not receive '{tag}' line from overlay");
        std::process::exit(6);
    };

    let parts: Vec<&str> = payload.split_whitespace().collect();
    let handle_val = parts
        .first()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let island = HWND(handle_val as *mut _);

    unsafe {
        let mut owner_pid = 0u32;
        GetWindowThreadProcessId(island, Some(&mut owner_pid));
        if owner_pid != child.id() {
            let _ = child.kill();
            let _ = DestroyWindow(receiver);
            eprintln!("HWND owner mismatch: {owner_pid} != {}", child.id());
            std::process::exit(7);
        }
        let mut rect = RECT::default();
        if GetWindowRect(island, &mut rect).is_err()
            || SetWindowPos(
                receiver,
                Some(island),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .is_err()
        {
            let _ = child.kill();
            let _ = DestroyWindow(receiver);
            eprintln!("Failed to position receiver behind island");
            std::process::exit(8);
        }
    }

    let (any_blocked, expected_receiver_clicks, passed_checks) = if motion_mode {
        if parts.len() < 9 {
            let _ = child.kill();
            unsafe {
                let _ = DestroyWindow(receiver);
            }
            eprintln!("Malformed motion payload: {payload}");
            std::process::exit(9);
        }
        let corner = POINT {
            x: parse_i32(parts[1]).unwrap(),
            y: parse_i32(parts[2]).unwrap(),
        };
        let shoulder_out = POINT {
            x: parse_i32(parts[3]).unwrap(),
            y: parse_i32(parts[4]).unwrap(),
        };
        let control = POINT {
            x: parse_i32(parts[5]).unwrap(),
            y: parse_i32(parts[6]).unwrap(),
        };
        let vacated = POINT {
            x: parse_i32(parts[7]).unwrap(),
            y: parse_i32(parts[8]).unwrap(),
        };

        // Mid-expansion (~60ms into expand animation)
        pump(Duration::from_millis(60));
        let exp_corner = click_point(corner, receiver);
        let exp_shoulder = click_point(shoulder_out, receiver);
        let exp_inside = click_point(control, island);
        let no_focus_exp = unsafe { GetForegroundWindow() != island };

        // Active collapse (~380ms total)
        pump(Duration::from_millis(320));
        let vacated_during_collapse = unsafe { WindowFromPoint(vacated) };
        let col_corner = click_point(corner, receiver);

        // Settled collapse (~700ms total)
        pump(Duration::from_millis(320));
        let col_vacated_settled = click_point(vacated, receiver);
        let no_focus_final = unsafe { GetForegroundWindow() != island };

        let blocked = [
            exp_corner,
            exp_shoulder,
            exp_inside,
            col_corner,
            col_vacated_settled,
        ]
        .contains(&ClickResult::Blocked);

        let expected = 4;
        let clicks = RECEIVER_CLICKS.load(Ordering::SeqCst);
        let no_focus = no_focus_exp && no_focus_final;

        println!(
            "motion_probe exp_corner={:?} exp_shoulder={:?} exp_inside={:?} col_corner={:?} vacated_during_collapse_is_island={} col_vacated_settled={:?} no_focus_steal={} clicks={} expected_clicks={}",
            exp_corner,
            exp_shoulder,
            exp_inside,
            col_corner,
            i32::from(vacated_during_collapse == island),
            col_vacated_settled,
            i32::from(no_focus),
            clicks,
            expected,
        );

        let passed = exp_corner == ClickResult::Ok
            && exp_shoulder == ClickResult::Ok
            && exp_inside == ClickResult::Ok
            && col_corner == ClickResult::Ok
            && col_vacated_settled == ClickResult::Ok
            && no_focus
            && clicks >= expected;
        (blocked, expected, passed)
    } else {
        if parts.len() < 5 {
            let _ = child.kill();
            unsafe {
                let _ = DestroyWindow(receiver);
            }
            eprintln!("Malformed probe payload: {payload}");
            std::process::exit(9);
        }
        let corner = POINT {
            x: parse_i32(parts[1]).unwrap(),
            y: parse_i32(parts[2]).unwrap(),
        };
        let control = POINT {
            x: parse_i32(parts[3]).unwrap(),
            y: parse_i32(parts[4]).unwrap(),
        };
        pump(Duration::from_millis(300));
        let outside = click_point(corner, receiver);
        pump(Duration::from_millis(20));
        unsafe {
            let _ = SetWindowPos(
                receiver,
                Some(island),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
        let inside = click_point(control, island);
        let no_focus = unsafe { GetForegroundWindow() != island };

        let blocked = [outside, inside].contains(&ClickResult::Blocked);
        let expected = 1;
        let clicks = RECEIVER_CLICKS.load(Ordering::SeqCst);

        println!(
            "static_probe corner=({},{}) control=({},{}) outside={:?} inside={:?} no_focus_steal={} clicks={} expected_clicks={}",
            corner.x,
            corner.y,
            control.x,
            control.y,
            outside,
            inside,
            i32::from(no_focus),
            clicks,
            expected,
        );

        let passed = outside == ClickResult::Ok
            && inside == ClickResult::Ok
            && no_focus
            && clicks >= expected;
        (blocked, expected, passed)
    };

    unsafe {
        let _ = SetCursorPos(saved_cursor.x, saved_cursor.y);
        pump(Duration::from_millis(80));
        let _ = DestroyWindow(receiver);
    }

    let overlay_exit = child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
    let clicks = RECEIVER_CLICKS.load(Ordering::SeqCst);

    if any_blocked || clicks == 0 {
        println!(
            "STATUS=BLOCKED clicks={clicks} expected_clicks={expected_receiver_clicks} overlay_exit={overlay_exit}"
        );
        std::process::exit(2);
    }

    if passed_checks && overlay_exit == 0 {
        println!(
            "STATUS=PASS clicks={clicks} expected_clicks={expected_receiver_clicks} overlay_exit={overlay_exit}"
        );
        std::process::exit(0);
    } else {
        println!(
            "STATUS=FAIL clicks={clicks} expected_clicks={expected_receiver_clicks} overlay_exit={overlay_exit}"
        );
        std::process::exit(10);
    }
}
