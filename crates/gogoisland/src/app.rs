use std::cell::RefCell;
use std::path::Path;
use std::time::Instant;

use gogoisland_core::{
    hit_test::HitZone,
    layout::WorkAreaDip,
    model::{
        AppConfig, AppEffects, AppEvent, MediaState, OverlayShape, OverlayVisualState, PanelScale,
        ResizeStrategy,
    },
    state_machine::StateMachine,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE, VK_RETURN, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW,
    EVENT_SYSTEM_FOREGROUND, GetForegroundWindow, GetMessageW, HTCLIENT, IDC_ARROW, IDC_HAND,
    KillTimer, LoadCursorW, MA_NOACTIVATE, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetCursor, SetForegroundWindow, SetTimer, TranslateMessage,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_ACTIVATE, WM_APP, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_NCHITTEST, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE,
    WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, Result};

const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

use crate::{
    overlay_window::{apply_window_geometry, hit_zone_from_client_px},
    renderer::Renderer,
    tray::{TrayManager, WM_TRAY_ICON},
    win_util::{
        capture_screen_rect_png, current_local_hh_mm, is_foreground_fullscreen_on_monitor,
        is_high_contrast_active, lparam_coords, primary_monitor_work_area, process_cpu_time_100ns,
        process_private_working_set_bytes, to_wide_null, window_monitor_work_area,
    },
};

const TIMER_FRAME: usize = 1;
const TIMER_CLOCK: usize = 2;
const WM_SYNC_FULLSCREEN: u32 = WM_APP + 20;
pub const OVERLAY_CLASS_NAME: &str = "GogoIslandOverlayClass";

thread_local! {
    static HOOK_HWND: RefCell<Option<HWND>> = const { RefCell::new(None) };
}

pub struct AppOptions {
    pub config: AppConfig,
    pub simulate_media: bool,
    pub snapshot_dir: Option<std::path::PathBuf>,
    pub run_benchmark: bool,
    pub static_check_secs: u64,
    pub run_click_test: bool,
    pub report_file: Option<std::path::PathBuf>,
}

struct AppController {
    hwnd: HWND,
    sm: StateMachine,
    renderer: Renderer,
    tray: Option<TrayManager>,
    work_area: WorkAreaDip,
    mon_rect: RECT,
    dpi_scale: f32,
    win_origin_px: (i32, i32),
    prev_foreground_hwnd: Option<HWND>,
    tracking_mouse: bool,
    last_cursor_hand: bool,
    start_instant: Instant,
    static_frame_requests: u64,
    counting_static_frames: bool,
    summon_msg: u32,
}

impl AppController {
    fn now_ms(&self) -> u64 {
        self.start_instant.elapsed().as_millis() as u64
    }

    fn dispatch(&mut self, event: AppEvent) {
        let now = self.now_ms();
        let effects = self.sm.handle_event(event, now);
        self.apply_effects(effects);
    }

    fn apply_effects(&mut self, effects: AppEffects) {
        if effects.take_focus {
            unsafe {
                let fg = GetForegroundWindow();
                if !fg.0.is_null() && fg != self.hwnd {
                    self.prev_foreground_hwnd = Some(fg);
                }
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
        if effects.restore_previous_focus
            && let Some(prev) = self.prev_foreground_hwnd.take()
        {
            unsafe {
                let _ = SetForegroundWindow(prev);
            }
        }

        if effects.update_region || effects.repaint {
            let geom = self
                .sm
                .current_geometry(self.work_area, self.dpi_scale, 1.0);
            self.win_origin_px =
                apply_window_geometry(self.hwnd, &geom, self.sm.state().config.resize_strategy);
            if effects.repaint {
                let _ = self.renderer.render(
                    self.sm.state(),
                    &geom,
                    self.sm.button_press_scale(),
                    self.win_origin_px,
                );
            }
        }

        if effects.sync_tray
            && let Some(tray) = &mut self.tray
        {
            let dpi = (self.dpi_scale * 96.0).round() as u32;
            tray.add_or_update(dpi, self.sm.state().high_contrast);
        }

        self.sync_timers();

        if effects.exit {
            unsafe { PostQuitMessage(0) };
        }
    }

    fn sync_timers(&mut self) {
        let now = self.now_ms();
        unsafe {
            match self.sm.next_frame_deadline_ms() {
                Some(deadline) => {
                    let wait_ms = deadline.saturating_sub(now).clamp(8, 1_000) as u32;
                    SetTimer(self.hwnd, TIMER_FRAME, wait_ms, None);
                }
                None => {
                    let _ = KillTimer(self.hwnd, TIMER_FRAME);
                }
            }

            if self.sm.state().visual_state == OverlayVisualState::Idle {
                let st = windows::Win32::System::SystemInformation::GetLocalTime();
                let ms_to_next_min = ((60 - st.wSecond as u32).max(1)) * 1_000;
                SetTimer(self.hwnd, TIMER_CLOCK, ms_to_next_min, None);
            } else {
                let _ = KillTimer(self.hwnd, TIMER_CLOCK);
            }
        }
    }

    fn refresh_monitor(&mut self) {
        let (wa, scale, mon) = window_monitor_work_area(self.hwnd);
        self.work_area = wa;
        self.dpi_scale = scale;
        self.mon_rect = mon;
        let geom = self
            .sm
            .current_geometry(self.work_area, self.dpi_scale, 1.0);
        self.win_origin_px =
            apply_window_geometry(self.hwnd, &geom, self.sm.state().config.resize_strategy);
        let _ = self.renderer.render(
            self.sm.state(),
            &geom,
            self.sm.button_press_scale(),
            self.win_origin_px,
        );
        if let Some(tray) = &mut self.tray {
            tray.add_or_update((scale * 96.0).round() as u32, self.sm.state().high_contrast);
        }
    }
}

pub fn run(opts: AppOptions) -> Result<String> {
    let class_wide = to_wide_null(OVERLAY_CLASS_NAME);
    let title_wide = to_wide_null("GogoIsland");
    let summon_wide = to_wide_null("GogoIsland_SummonPanel");

    let (work_area, dpi_scale, mon_rect) = primary_monitor_work_area();

    let mut sm = StateMachine::new(opts.config.clone());
    let (hh, mm) = current_local_hh_mm();
    sm.handle_event(
        AppEvent::ClockUpdated {
            hour: hh,
            minute: mm,
        },
        0,
    );
    sm.handle_event(AppEvent::SetHighContrast(is_high_contrast_active()), 0);
    if opts.simulate_media {
        sm.handle_event(
            AppEvent::MediaUpdated(MediaState::simulated_pasang(1, true)),
            0,
        );
    }

    let init_geom = sm.current_geometry(work_area, dpi_scale, 1.0);
    let init_w = init_geom.surface_px.width.max(32) as u32;
    let init_h = init_geom.surface_px.height.max(32) as u32;

    unsafe {
        let hinst = GetModuleHandleW(PCWSTR::null())?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: PCWSTR(class_wide.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE,
            PCWSTR(class_wide.as_ptr()),
            PCWSTR(title_wide.as_ptr()),
            WS_POPUP,
            init_geom.surface_px.x,
            init_geom.surface_px.y,
            init_w as i32,
            init_h as i32,
            None,
            None,
            hinst,
            None,
        )?;

        let renderer = Renderer::new(hwnd, init_w, init_h)?;
        let interactive_mode =
            opts.snapshot_dir.is_none() && !opts.run_benchmark && !opts.run_click_test;
        let tray = if interactive_mode {
            Some(TrayManager::new(
                hwnd,
                (dpi_scale * 96.0).round() as u32,
                sm.state().high_contrast,
            ))
        } else {
            None
        };

        let summon_msg = RegisterWindowMessageW(PCWSTR(summon_wide.as_ptr()));
        let win_origin_px =
            apply_window_geometry(hwnd, &init_geom, sm.state().config.resize_strategy);

        let mut ctrl = Box::new(AppController {
            hwnd,
            sm,
            renderer,
            tray,
            work_area,
            mon_rect,
            dpi_scale,
            win_origin_px,
            prev_foreground_hwnd: None,
            tracking_mouse: false,
            last_cursor_hand: false,
            start_instant: Instant::now(),
            static_frame_requests: 0,
            counting_static_frames: false,
            summon_msg,
        });

        let _ = ctrl.renderer.render(
            ctrl.sm.state(),
            &init_geom,
            ctrl.sm.button_press_scale(),
            ctrl.win_origin_px,
        );
        ctrl.sync_timers();

        // Automated verification / benchmark mode paths
        if let Some(dir) = &opts.snapshot_dir {
            let summary = run_snapshot_and_click_suite(&mut ctrl, dir, opts.run_click_test)?;
            if !opts.run_benchmark {
                let ptr = Box::into_raw(ctrl);
                windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                    ptr as isize,
                );
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                return Ok(summary);
            }
        }

        if opts.run_benchmark {
            let report = run_benchmark_suite(&mut ctrl, opts.static_check_secs)?;
            let ptr = Box::into_raw(ctrl);
            windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                ptr as isize,
            );
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
            return Ok(report);
        }

        let ctrl_ptr = Box::into_raw(ctrl);
        windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            ctrl_ptr as isize,
        );

        HOOK_HWND.with(|slot| *slot.borrow_mut() = Some(hwnd));
        let hook: HWINEVENTHOOK = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !hook.is_invalid() {
            let _ = UnhookWinEvent(hook);
        }
        HOOK_HWND.with(|slot| *slot.borrow_mut() = None);
        Ok(String::new())
    }
}

fn run_snapshot_and_click_suite(
    ctrl: &mut AppController,
    dir: &Path,
    run_click_test: bool,
) -> Result<String> {
    std::fs::create_dir_all(dir).expect("create snapshot dir");
    let mut lines = Vec::new();

    let settle = |c: &mut AppController| {
        for step in 1..=60 {
            let now = c.now_ms() + step * 16;
            let eff = c.sm.tick(now);
            let geom = c.sm.current_geometry(c.work_area, c.dpi_scale, 1.0);
            c.win_origin_px =
                apply_window_geometry(c.hwnd, &geom, c.sm.state().config.resize_strategy);
            if eff.repaint || !c.sm.needs_animation_frame() {
                let _ = c.renderer.render(
                    c.sm.state(),
                    &geom,
                    c.sm.button_press_scale(),
                    c.win_origin_px,
                );
            }
            if !c.sm.needs_animation_frame() {
                break;
            }
        }
        pump_messages_briefly();
        std::thread::sleep(std::time::Duration::from_millis(90));
    };

    let capture_state = |c: &mut AppController, name: &str, out: &mut Vec<String>| {
        let geom = c.sm.current_geometry(c.work_area, c.dpi_scale, 1.0);
        let pad_x = (24.0 * c.dpi_scale).round() as i32;
        let pad_y = (20.0 * c.dpi_scale).round() as i32;
        let rect = RECT {
            left: (geom.body_px.x - pad_x).max(c.mon_rect.left),
            top: (geom.body_px.y - pad_y).max(c.mon_rect.top),
            right: (geom.body_px.right() + pad_x).min(c.mon_rect.right),
            bottom: (geom.body_px.bottom() + pad_y).min(c.mon_rect.bottom),
        };
        if let Ok(png) = capture_screen_rect_png(rect) {
            let p = dir.join(format!("{name}.png"));
            let _ = std::fs::write(&p, png);
            out.push(format!("snapshot:{name}={}", p.display()));
        }
    };

    // 1. Notch Idle
    ctrl.dispatch(AppEvent::SetShape(OverlayShape::Notch));
    ctrl.dispatch(AppEvent::ClearMedia);
    settle(ctrl);
    capture_state(ctrl, "notch_idle", &mut lines);

    // 2. Notch Compact Music
    ctrl.dispatch(AppEvent::MediaUpdated(MediaState::simulated_pasang(
        1, true,
    )));
    settle(ctrl);
    capture_state(ctrl, "notch_compact", &mut lines);

    // 3. Notch Peek (hover >= 180ms)
    ctrl.dispatch(AppEvent::PointerHoverChanged(true));
    let t_peek = ctrl.now_ms() + 200;
    ctrl.sm.tick(t_peek);
    settle(ctrl);
    capture_state(ctrl, "notch_peek", &mut lines);

    // 4. Notch Expanded (body click)
    ctrl.dispatch(AppEvent::BodyClicked);
    settle(ctrl);
    capture_state(ctrl, "notch_expanded", &mut lines);

    // 5. Escape collapses Expanded
    ctrl.dispatch(AppEvent::EscapePressed);
    ctrl.dispatch(AppEvent::PointerHoverChanged(false));
    settle(ctrl);

    // 6. Capsule Compact + Expanded
    ctrl.dispatch(AppEvent::SetShape(OverlayShape::Capsule));
    settle(ctrl);
    capture_state(ctrl, "capsule_compact", &mut lines);

    ctrl.dispatch(AppEvent::BodyClicked);
    settle(ctrl);
    capture_state(ctrl, "capsule_expanded", &mut lines);
    ctrl.dispatch(AppEvent::EscapePressed);
    ctrl.dispatch(AppEvent::PointerHoverChanged(false));
    ctrl.dispatch(AppEvent::SetShape(OverlayShape::Notch));
    settle(ctrl);

    if run_click_test {
        let click_report = verify_transparent_click_through(ctrl);
        lines.push(click_report);
    }

    let tray_sheet = gogoisland_graphics::branding::render_tray_contact_sheet_png();
    let tray_path = dir.join("tray_contact_sheet.png");
    let _ = std::fs::write(&tray_path, tray_sheet);
    lines.push(format!("snapshot:tray_sheet={}", tray_path.display()));

    Ok(lines.join("\n"))
}

fn verify_transparent_click_through(ctrl: &mut AppController) -> String {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_TOPMOST, RegisterClassExW, SW_SHOWNOACTIVATE,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow, WNDCLASSEXW,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WindowFromPoint,
    };

    // Create a topmost backdrop window directly beneath the Notch overlay in Z-order.
    let cls = to_wide_null("GogoIslandClickProbeBackdrop");
    let mut backdrop_hwnd = HWND::default();
    unsafe {
        let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(probe_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let geom = ctrl
            .sm
            .current_geometry(ctrl.work_area, ctrl.dpi_scale, 1.0);
        if let Ok(h) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PCWSTR(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            geom.surface_px.x - 40,
            geom.surface_px.y,
            geom.surface_px.width + 80,
            geom.surface_px.height + 40,
            None,
            None,
            hinst,
            None,
        ) {
            backdrop_hwnd = h;
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                ctrl.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let _ = SetWindowPos(
                backdrop_hwnd,
                ctrl.hwnd,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pump_messages_briefly();
    let geom = ctrl
        .sm
        .current_geometry(ctrl.work_area, ctrl.dpi_scale, 1.0);
    let solid_pt = POINT {
        x: geom.body_px.x + (24.0 * ctrl.dpi_scale).round() as i32,
        y: geom.body_px.y + (20.0 * ctrl.dpi_scale).round() as i32,
    };
    let shoulder_transparent_pt = POINT {
        x: geom.body_px.x - (7.0 * ctrl.dpi_scale).round() as i32,
        y: geom.body_px.bottom() - (4.0 * ctrl.dpi_scale).round() as i32,
    };
    let margin_transparent_pt = POINT {
        x: geom.body_px.x + geom.body_px.width / 2,
        y: geom.body_px.bottom() + (8.0 * ctrl.dpi_scale).round() as i32,
    };

    let hit_solid = unsafe { WindowFromPoint(solid_pt) };
    let hit_shoulder = unsafe { WindowFromPoint(shoulder_transparent_pt) };
    let hit_margin = unsafe { WindowFromPoint(margin_transparent_pt) };

    let pass =
        hit_solid == ctrl.hwnd && hit_shoulder == backdrop_hwnd && hit_margin == backdrop_hwnd;

    unsafe {
        if !backdrop_hwnd.0.is_null() {
            let _ = DestroyWindow(backdrop_hwnd);
        }
    }

    format!(
        "click_through_probe: pass={pass} solid_is_overlay={} shoulder_is_backdrop={} margin_is_backdrop={} overlay_not_hit_on_transparent={}",
        hit_solid == ctrl.hwnd,
        hit_shoulder == backdrop_hwnd,
        hit_margin == backdrop_hwnd,
        hit_shoulder != ctrl.hwnd && hit_margin != ctrl.hwnd
    )
}

unsafe extern "system" fn probe_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn run_benchmark_suite(ctrl: &mut AppController, static_secs: u64) -> Result<String> {
    let mut out = Vec::new();
    let mem_before = process_private_working_set_bytes();

    // 1. Compare both resize strategies across 50 open/close + mid-flight reversal cycles
    for &strategy in &[
        ResizeStrategy::FixedMaxSurface,
        ResizeStrategy::PerStateResize,
    ] {
        ctrl.dispatch(AppEvent::SetResizeStrategy(strategy));
        ctrl.dispatch(AppEvent::SetShape(OverlayShape::Notch));
        ctrl.dispatch(AppEvent::MediaUpdated(MediaState::simulated_pasang(
            1, true,
        )));

        let mut frame_times_ms = Vec::with_capacity(50 * 24);
        let mem_start = process_private_working_set_bytes();

        for cycle in 0..50 {
            ctrl.dispatch(AppEvent::BodyClicked);
            // Step ~8 frames, then reverse mid-flight every even cycle
            let steps = if cycle % 2 == 0 { 8 } else { 18 };
            for s in 1..=steps {
                let t0 = Instant::now();
                let now = ctrl.now_ms() + (s as u64) * 16;
                ctrl.sm.tick(now);
                let geom = ctrl
                    .sm
                    .current_geometry(ctrl.work_area, ctrl.dpi_scale, 1.0);
                ctrl.win_origin_px = apply_window_geometry(ctrl.hwnd, &geom, strategy);
                let _ = ctrl.renderer.render(
                    ctrl.sm.state(),
                    &geom,
                    ctrl.sm.button_press_scale(),
                    ctrl.win_origin_px,
                );
                frame_times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            ctrl.dispatch(AppEvent::EscapePressed);
            for s in 1..=14 {
                let t0 = Instant::now();
                let now = ctrl.now_ms() + (s as u64) * 16;
                ctrl.sm.tick(now);
                let geom = ctrl
                    .sm
                    .current_geometry(ctrl.work_area, ctrl.dpi_scale, 1.0);
                ctrl.win_origin_px = apply_window_geometry(ctrl.hwnd, &geom, strategy);
                let _ = ctrl.renderer.render(
                    ctrl.sm.state(),
                    &geom,
                    ctrl.sm.button_press_scale(),
                    ctrl.win_origin_px,
                );
                frame_times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
        }

        frame_times_ms.sort_by(|a, b| a.total_cmp(b));
        let mean = frame_times_ms.iter().sum::<f64>() / frame_times_ms.len().max(1) as f64;
        let p95 = frame_times_ms[(frame_times_ms.len() * 95 / 100).min(frame_times_ms.len() - 1)];
        let max_ms = *frame_times_ms.last().unwrap_or(&0.0);
        let missed_60hz = frame_times_ms.iter().filter(|&&ms| ms > 16.67).count();
        let mem_end = process_private_working_set_bytes();

        out.push(format!(
            "strategy={strategy:?} frames={} mean_ms={mean:.3} p95_ms={p95:.3} max_ms={max_ms:.3} missed_60hz={missed_60hz} priv_ws_mb={:.2}->{:.2}",
            frame_times_ms.len(),
            mem_start as f64 / (1024.0 * 1024.0),
            mem_end as f64 / (1024.0 * 1024.0)
        ));
    }

    // 2. Static idle frame request check + idle CPU/memory sample
    ctrl.dispatch(AppEvent::SetResizeStrategy(ResizeStrategy::FixedMaxSurface));
    ctrl.dispatch(AppEvent::ClearMedia);
    ctrl.dispatch(AppEvent::SetScale(PanelScale::Standard));
    for s in 1..=40 {
        let now = ctrl.now_ms() + s * 16;
        ctrl.sm.tick(now);
    }
    ctrl.sync_timers();
    let frames_before_static = ctrl.renderer.total_frames_rendered;
    ctrl.static_frame_requests = 0;
    ctrl.counting_static_frames = true;
    let cpu_before = process_cpu_time_100ns();
    let wall_before = Instant::now();

    let end_wait = Instant::now() + std::time::Duration::from_secs(static_secs.max(1));
    while Instant::now() < end_wait {
        pump_messages_briefly();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let wall_ns = wall_before.elapsed().as_nanos() as f64;
    let cpu_ns = (process_cpu_time_100ns().saturating_sub(cpu_before)) as f64 * 100.0;
    let logical_cpus = std::thread::available_parallelism()
        .map(|n| n.get() as f64)
        .unwrap_or(1.0);
    let cpu_pct = (cpu_ns / (wall_ns * logical_cpus)) * 100.0;
    let frames_during_static = ctrl.renderer.total_frames_rendered - frames_before_static;
    let mem_idle = process_private_working_set_bytes();
    ctrl.counting_static_frames = false;

    out.push(format!(
        "static_check_secs={} static_extra_frames={} static_timer_requests={} idle_priv_ws_mb={:.2} initial_priv_ws_mb={:.2} idle_cpu_pct={cpu_pct:.4}",
        static_secs.max(1),
        frames_during_static,
        ctrl.static_frame_requests,
        mem_idle as f64 / (1024.0 * 1024.0),
        mem_before as f64 / (1024.0 * 1024.0),
    ));

    Ok(out.join("\n"))
}

fn pump_messages_briefly() {
    use windows::Win32::UI::WindowsAndMessaging::{PM_REMOVE, PeekMessageW};
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _time: u32,
) {
    HOOK_HWND.with(|slot| {
        if let Some(target) = *slot.borrow() {
            unsafe {
                let _ = PostMessageW(target, WM_SYNC_FULLSCREEN, WPARAM(0), LPARAM(0));
            }
        }
    });
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
        ) as *mut AppController
    };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let ctrl = unsafe { &mut *ptr };

    if let Some(tray) = &mut ctrl.tray
        && msg == tray.taskbar_created_msg()
    {
        tray.handle_taskbar_created(
            (ctrl.dpi_scale * 96.0).round() as u32,
            ctrl.sm.state().high_contrast,
        );
        return LRESULT(0);
    }

    if msg == ctrl.summon_msg {
        ctrl.dispatch(AppEvent::SummonPanelFromKeyboard);
        return LRESULT(0);
    }

    match msg {
        WM_PAINT => unsafe {
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        },
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_MOUSEACTIVATE => {
            let mut pt = windows::Win32::Foundation::POINT::default();
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            }
            let geom = ctrl
                .sm
                .current_geometry(ctrl.work_area, ctrl.dpi_scale, 1.0);
            let zone = hit_zone_from_client_px(&geom, ctrl.win_origin_px, pt.x, pt.y);
            if matches!(
                zone,
                HitZone::PlayPause | HitZone::Prev | HitZone::Next | HitZone::SeekBar
            ) && ctrl.sm.state().visual_state != OverlayVisualState::Expanded
            {
                return LRESULT(MA_NOACTIVATE as isize);
            }
            LRESULT(MA_NOACTIVATE as isize)
        }
        WM_MOUSEMOVE => {
            if !ctrl.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
                ctrl.tracking_mouse = true;
                ctrl.dispatch(AppEvent::PointerHoverChanged(true));
            }
            let (cx, cy) = lparam_coords(lparam);
            let geom = ctrl
                .sm
                .current_geometry(ctrl.work_area, ctrl.dpi_scale, 1.0);
            let zone = hit_zone_from_client_px(&geom, ctrl.win_origin_px, cx as i32, cy as i32);
            ctrl.last_cursor_hand = !matches!(zone, HitZone::Outside);
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            ctrl.tracking_mouse = false;
            ctrl.last_cursor_hand = false;
            ctrl.dispatch(AppEvent::PointerHoverChanged(false));
            LRESULT(0)
        }
        WM_SETCURSOR => unsafe {
            let id = if ctrl.last_cursor_hand {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            if let Ok(cur) = LoadCursorW(None, id) {
                SetCursor(cur);
            }
            LRESULT(1)
        },
        WM_LBUTTONUP => {
            let (cx, cy) = lparam_coords(lparam);
            let geom = ctrl
                .sm
                .current_geometry(ctrl.work_area, ctrl.dpi_scale, 1.0);
            let zone = hit_zone_from_client_px(&geom, ctrl.win_origin_px, cx as i32, cy as i32);
            match zone {
                HitZone::Outside => {}
                HitZone::PlayPause => ctrl.dispatch(AppEvent::PlayPauseClicked),
                HitZone::Prev => ctrl.dispatch(AppEvent::PrevClicked),
                HitZone::Next => ctrl.dispatch(AppEvent::NextClicked),
                HitZone::SeekBar => {
                    let dip_x = (ctrl.win_origin_px.0 + cx as i32) as f32 / geom.dpi_scale;
                    let ratio =
                        (dip_x - geom.seek_bar_rect_dip.x) / geom.seek_bar_rect_dip.width.max(1.0);
                    ctrl.dispatch(AppEvent::SeekRatio(ratio));
                }
                HitZone::Tab(tab) => ctrl.dispatch(AppEvent::SelectTab(tab)),
                HitZone::ClosePanel => ctrl.dispatch(AppEvent::EscapePressed),
                HitZone::Body => ctrl.dispatch(AppEvent::BodyClicked),
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if let Some(tray) = &ctrl.tray
                && let Some(ev) = tray.show_context_menu(ctrl.sm.state())
            {
                ctrl.dispatch(ev);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                ctrl.dispatch(AppEvent::EscapePressed);
                return LRESULT(0);
            }
            if vk == VK_SPACE.0 || vk == VK_RETURN.0 {
                ctrl.dispatch(AppEvent::PlayPauseClicked);
                return LRESULT(0);
            }
            if vk == VK_TAB.0 {
                let next_tab = match ctrl.sm.state().active_tab {
                    gogoisland_core::model::PanelTab::Music => {
                        gogoisland_core::model::PanelTab::Time
                    }
                    gogoisland_core::model::PanelTab::Time => {
                        gogoisland_core::model::PanelTab::Device
                    }
                    gogoisland_core::model::PanelTab::Device => {
                        gogoisland_core::model::PanelTab::Music
                    }
                };
                ctrl.dispatch(AppEvent::SelectTab(next_tab));
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_ACTIVATE => {
            let active_state = (wparam.0 & 0xFFFF) as u32;
            if active_state == 0 {
                // WA_INACTIVE: close Expanded panel cleanly so click reaches target window.
                ctrl.dispatch(AppEvent::ClickedOutside);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_FRAME => {
                    if ctrl.counting_static_frames {
                        ctrl.static_frame_requests += 1;
                    }
                    let now = ctrl.now_ms();
                    let effects = ctrl.sm.tick(now);
                    ctrl.apply_effects(effects);
                }
                TIMER_CLOCK => {
                    let (hh, mm) = current_local_hh_mm();
                    ctrl.dispatch(AppEvent::ClockUpdated {
                        hour: hh,
                        minute: mm,
                    });
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let event = (lparam.0 & 0xFFFF) as u32;
            use windows::Win32::UI::WindowsAndMessaging::{
                WM_LBUTTONUP as TRAY_LUP, WM_RBUTTONUP as TRAY_RUP,
            };
            if event == TRAY_RUP {
                if let Some(tray) = &ctrl.tray
                    && let Some(ev) = tray.show_context_menu(ctrl.sm.state())
                {
                    ctrl.dispatch(ev);
                }
            } else if event == TRAY_LUP {
                ctrl.dispatch(AppEvent::SummonPanelFromKeyboard);
            }
            LRESULT(0)
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            ctrl.refresh_monitor();
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            ctrl.dispatch(AppEvent::SetHighContrast(is_high_contrast_active()));
            LRESULT(0)
        }
        WM_SYNC_FULLSCREEN => {
            let fs = is_foreground_fullscreen_on_monitor(hwnd, ctrl.mon_rect);
            ctrl.dispatch(AppEvent::FullscreenChanged(fs));
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                let _ = KillTimer(hwnd, TIMER_FRAME);
                let _ = KillTimer(hwnd, TIMER_CLOCK);
                windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                    0,
                );
                drop(Box::from_raw(ptr));
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
