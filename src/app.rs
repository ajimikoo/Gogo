use crate::{
    core::{
        i18n::ui_strings,
        model::{AppEvent::*, *},
        motion::ShellMotionModel,
        state_machine::StateMachine,
    },
    platform::{
        device::DeviceBridge, gsmtc::GsmtcBridge, lyrics_bridge::LyricsBridge, settings_store::*,
        single_instance::*, tray::*, updater::*, win_util::*,
    },
    runtime::{
        frame_clock::FrameClock,
        metrics,
        registry::PRODUCTION_WIDGETS,
        scheduler::{DeadlineScheduler, NativeTimerAction, NativeTimerState},
    },
    services::ServiceBundle,
    shell::geometry::{
        compute_geometry_for_state_with_width, estimate_compact_width_dip, HitZone,
        OverlayGeometry, RectDip,
    },
    shell::interaction::{focus_rect, slider_event, step_focus, zone_activation_event},
    ui::{settings_window::SettingsTab, *},
    widgets::{
        is_widget_panel_visible, shell_task_priority, ScheduleContext, ShellTaskId, TaskKey,
        WidgetRuntime, WidgetTaskAction, SCHEDULER_TIMER_ID,
    },
};
use std::{
    cell::RefCell,
    sync::atomic::{AtomicBool, AtomicIsize, Ordering},
};
use windows::core::w;
use windows::Win32::{
    Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
    System::{
        Power::{RegisterPowerSettingNotification, HPOWERNOTIFY},
        RemoteDesktop::*,
        SystemInformation::GetLocalTime,
        SystemServices::{
            GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING, GUID_CONSOLE_DISPLAY_STATE,
        },
    },
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

mod audit;
mod control_center;
mod input;
mod notes;
#[derive(Clone, Copy)]
struct PickerDrag {
    from: usize,
    to: usize,
    start: u64,
    last: u64,
    x: f32,
    y: f32,
    tilt: f32,
    dragging: bool,
}
mod today;
pub(crate) mod widgets;

const MEDIA: u32 = WM_APP + 22;
const DEVICE: u32 = WM_APP + 23;
const LYRICS: u32 = WM_APP + 24;
const FOREGROUND: u32 = WM_APP + 20;
const SETTINGS: u32 = WM_APP + 25;
const UPDATE: u32 = WM_APP + 26;
const TODAY: u32 = WM_APP + 29;
const CONTROL_CENTER: u32 = WM_APP + 30;
const OUTSIDE_CLICK: u32 = WM_APP + 27;
const FOREGROUND_ACTIVATED: u32 = WM_APP + 28;
const SCHEDULER_TIMER: usize = SCHEDULER_TIMER_ID;
static TARGET: AtomicIsize = AtomicIsize::new(0);
static WATCH_WINDOW_STATE: AtomicBool = AtomicBool::new(true);
thread_local! {
    static APP:RefCell<Option<App>>=const { RefCell::new(None) };
    static ACTIONS:RefCell<Vec<SettingsAction>>=const { RefCell::new(Vec::new()) };
}
#[inline]
fn now_us() -> u64 {
    crate::runtime::clock::now_us()
}
#[inline]
fn now() -> u64 {
    crate::runtime::clock::now_ms()
}
fn post(id: u32) {
    let raw = TARGET.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as _)), id, WPARAM(0), LPARAM(0));
        }
    }
}
fn post_lparam(id: u32, lparam: LPARAM) {
    let raw = TARGET.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as _)), id, WPARAM(0), lparam);
        }
    }
}
unsafe extern "system" fn foreground(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    post(FOREGROUND_ACTIVATED);
}
unsafe extern "system" fn window_state_event(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _: u32,
    _: u32,
) {
    if !WATCH_WINDOW_STATE.load(Ordering::Acquire) {
        return;
    }
    if id_object == OBJID_WINDOW.0 && id_child == CHILDID_SELF as i32 && !hwnd.0.is_null() {
        post(FOREGROUND);
    }
}
unsafe extern "system" fn location_change_event(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _: u32,
    _: u32,
) {
    if !WATCH_WINDOW_STATE.load(Ordering::Acquire) {
        return;
    }
    if id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32 || hwnd.0.is_null() {
        return;
    }
    // Same-HWND maximize/restore/monitor move fires OBJECT_LOCATIONCHANGE.
    // Filter strictly to the active foreground window so background/child moves
    // never spam the message queue.
    if hwnd == GetForegroundWindow() {
        post(FOREGROUND);
    }
}
unsafe extern "system" fn outside_mouse_hook(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code >= 0 && l_param.0 != 0 {
        let msg = w_param.0 as u32;
        if matches!(
            msg,
            WM_LBUTTONDOWN
                | WM_RBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_NCLBUTTONDOWN
                | WM_NCRBUTTONDOWN
                | WM_NCMBUTTONDOWN
        ) {
            let info = &*(l_param.0 as *const MSLLHOOKSTRUCT);
            let packed = ((info.pt.x as u16) as isize) | (((info.pt.y as u16) as isize) << 16);
            post_lparam(OUTSIDE_CLICK, LPARAM(packed));
        }
    }
    // Always pass the click straight through — never swallow user clicks.
    CallNextHookEx(None, n_code, w_param, l_param)
}

struct App {
    hwnd: HWND,
    sm: StateMachine,
    motion: ShellMotionModel,
    adaptive: crate::core::motion::Motion,
    last_motion_state: crate::core::motion::MotionState,
    monitor: MonitorInfo,
    widgets: WidgetRuntime,
    services: Option<ServiceBundle>,
    updater: UpdateBridge,
    last_update_attempt_sec: u64,
    settings: Option<SettingsHost>,
    notes_host: notes::NotesHost,
    today: today::Host,
    control_center: control_center::Host,
    overlay: crate::render::Backend,
    previous: HWND,
    picker_drag: Option<PickerDrag>,
    caps_on: bool,
    caps_down: bool,
    pressed: HitZone,
    is_scrubbing: bool,
    compact_press: bool,
    blind_task_tap: bool,
    mouse_hook: HHOOK,
    focus: HitZone,
    hand: bool,
    last_wheel: u64,
    task_wheel_accum: i32,
    pending_high_surrogate: Option<u16>,
    suppress_until: u64,
    summon: u32,
    collapsing: bool,
    ui_content_dirty: bool,
    frame_clock: FrameClock,
    scheduler: DeadlineScheduler<TaskKey>,
    batching: bool,
    redraw: bool,
    precise_wait: bool,
    native_timer: NativeTimerState,
    native_timer_enabled: bool,
    chime_active: bool,
}

impl Drop for App {
    fn drop(&mut self) {
        self.flush_note();
        self.notes_host.listener = None;
        self.uninstall_outside_click_hook();
        self.disarm_native_timer();
    }
}

pub fn run() -> Result<(), String> {
    set_dpi_awareness();
    metrics::init_from_env();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(path) = args
        .windows(2)
        .find(|a| a[0] == "--memory-profile")
        .map(|a| std::path::PathBuf::from(&a[1]))
    {
        return crate::render::run_memory_checkpoint_profile(&path);
    }
    if args.iter().any(|a| a == "--renderer") {
        return Err(
            "--renderer selection has been removed. Gogo uses Windows Composition exclusively."
                .into(),
        );
    }
    let click_test = args.iter().any(|a| a == "--click-test");
    let compositor_proof = args.iter().any(|a| a == "--compositor-proof");
    let mut compositor_stress: Option<std::path::PathBuf> = None;
    let mut snapshot_dir: Option<std::path::PathBuf> = None;
    let mut perf_audit: Option<std::path::PathBuf> = None;
    let mut idle_timer_test_secs: Option<u64> = None;
    let mut motion_benchmark = false;
    let mut benchmark_runs: u32 = 30;
    let mut benchmark_warmup_secs: u64 = 1;
    let mut benchmark_report_dir: Option<std::path::PathBuf> = None;
    let mut idx = 0usize;
    while idx < args.len() {
        match args[idx].to_str() {
            Some("--snapshot-dir") => {
                idx += 1;
                snapshot_dir = args.get(idx).map(std::path::PathBuf::from);
            }
            Some("--perf-audit") => {
                idx += 1;
                perf_audit = args.get(idx).map(std::path::PathBuf::from);
            }
            Some("--compositor-stress") => {
                idx += 1;
                compositor_stress = args.get(idx).map(std::path::PathBuf::from);
            }
            Some("--idle-timer-test") => {
                let secs = args
                    .get(idx + 1)
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse::<u64>().ok());
                if let Some(s) = secs {
                    idx += 1;
                    idle_timer_test_secs = Some(s);
                } else {
                    idle_timer_test_secs = Some(30);
                }
            }
            Some("--motion-benchmark") => {
                motion_benchmark = true;
            }
            Some("--runs") => {
                idx += 1;
                if let Some(v) = args
                    .get(idx)
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse::<u32>().ok())
                {
                    benchmark_runs = v.max(1);
                }
            }
            Some("--warmup-secs") => {
                idx += 1;
                if let Some(v) = args
                    .get(idx)
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse::<u64>().ok())
                {
                    benchmark_warmup_secs = v;
                }
            }
            Some("--report-dir") => {
                idx += 1;
                benchmark_report_dir = args.get(idx).map(std::path::PathBuf::from);
            }
            _ => {}
        }
        idx += 1;
    }
    let observe = args
        .windows(2)
        .find(|a| a[0] == "--observe")
        .map(|a| a[1].to_string_lossy().into_owned());
    let recording = args
        .windows(2)
        .find(|a| a[0] == "--record-native")
        .map(|a| std::path::PathBuf::from(&a[1]));
    let headless = recording.is_some()
        || observe.is_some()
        || click_test
        || compositor_proof
        || compositor_stress.is_some()
        || snapshot_dir.is_some()
        || perf_audit.is_some()
        || idle_timer_test_secs.is_some()
        || motion_benchmark;
    let after_update = args.iter().any(|a| a == "--after-update");
    let _guard = if !headless {
        let lock = if after_update {
            let mut acquired = None;
            for _ in 0..60 {
                if let Some(l) = SingleInstance::acquire_with_notification(false) {
                    acquired = Some(l);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            acquired
        } else {
            SingleInstance::acquire_with_notification(true)
        };
        let Some(lock) = lock else {
            return Ok(());
        };
        cleanup_stale_old_exe();
        Some(lock)
    } else {
        None
    };
    let path = default_settings_path();
    let mut s = AppState {
        grid_modes: PRODUCTION_WIDGETS.modes().collect(),
        ..Default::default()
    };
    let mut settings_can_write = true;
    let mut notes_host = notes::NotesHost::default();
    if !headless {
        s.config.language = detect_system_language();
        let first_launch = matches!(path.try_exists(), Ok(false));
        let loaded = load_settings_from_path(&path, &s.config);
        s.config = loaded.config;
        settings_can_write = loaded.can_write;
        notes_host.path = crate::platform::notes_store::path();
        match notes_host
            .path
            .as_deref()
            .map(crate::platform::notes_store::load)
        {
            Some(Ok(text)) => s.notes.text = text.into(),
            _ => s.notes.save = crate::core::notes::NoteSave::Failed,
        }
        let persisted_tasks = crate::platform::tasks_store::load_tasks();
        s.tasks.replace_items(
            persisted_tasks
                .into_iter()
                .map(|t| crate::core::tasks::TaskItem {
                    id: t.id,
                    title: t.title,
                    done: t.done,
                    due: t.due,
                })
                .collect(),
        );
        // Seed first-run / pre-feature configs to the installed version so users
        // never see a false "New" badge on About before their first upgrade.
        if settings_can_write && s.config.last_seen_changelog_version.trim().is_empty() {
            s.config.last_seen_changelog_version = env!("CARGO_PKG_VERSION").to_string();
            if save_config_to_path(&path, &s.config) && first_launch {
                // Inno Setup owns the installer's explicit startup choice.
                // Only seed standalone builds once, never on ordinary launches.
                if let Ok(exe) = std::env::current_exe() {
                    if let Some(dir) = exe.parent() {
                        if !dir.join("unins000.dat").exists() && !is_startup_enabled() {
                            let _ = set_startup_enabled(true);
                        }
                    }
                }
            }
        }
        if let Some(warning) = loaded.warning {
            let message = if matches!(warning, SettingsLoadWarning::FutureVersion(_)) {
                w!("Settings were created by a newer Gogo version and will not be overwritten.")
            } else {
                w!("Settings could not be read safely and will not be overwritten.")
            };
            unsafe {
                let _ = MessageBoxW(None, message, w!("Gogo settings"), MB_OK | MB_ICONWARNING);
            }
        }
        s.system_reduced_motion = is_system_reduced_motion_active();
        s.high_contrast = high_contrast();
    }
    let today = today::Host::new(!headless);
    today.project(&mut s);
    let mut simulate = click_test;
    for arg in &args {
        match arg.to_str() {
            Some("--simulate") => simulate = true,
            Some("--no-sim") => simulate = false,
            Some("--capsule") => s.config.shape = OverlayShape::Capsule,
            Some("--hide-when-idle") => s.config.hide_when_idle = true,
            Some("--reduced-motion") => s.config.reduced_motion = true,
            Some("--slow-motion") => s.config.slow_motion = true,
            _ => {}
        }
    }
    s.config.reduced_motion |= click_test || snapshot_dir.is_some() || perf_audit.is_some();
    (s.clock_hour, s.clock_minute, s.clock_text) = current_clock();
    s.today_date = current_date();
    let _ = s.config.sync_daily_focus_date(&s.today_date);
    let monitor = resolve_monitor(&s.config.monitor_device);
    let overlay = crate::render::Backend::new()
        .map_err(|e| format!("Compositor initialization: {e}"))
        .inspect_err(|message| {
            if !headless {
                let text = windows::core::HSTRING::from(message.as_str());
                // SAFETY: text lives through this synchronous call.
                unsafe {
                    MessageBoxW(None, &text, w!("Gogo renderer"), MB_OK | MB_ICONERROR);
                }
            }
        })?;
    eprintln!("renderer={}", overlay.name());
    let hwnd = overlay.hwnd();
    TARGET.store(hwnd.0 as isize, Ordering::Release);
    let services = (!headless).then(|| ServiceBundle {
        tray: TrayManager::new(hwnd, WM_TRAY_ICON),
        writer: AsyncSettingsWriter::new_with_write_permission(path, 250, settings_can_write),
        device: DeviceBridge::new(|| post(DEVICE)),
        media: GsmtcBridge::new(|| post(MEDIA)),
        lyrics: LyricsBridge::new(|| post(LYRICS)),
    });
    let frame_clock = FrameClock::from_monitor(&monitor.device_name, monitor.dpi_scale);
    let mut app = App {
        hwnd,
        sm: StateMachine::new(s),
        control_center: control_center::Host::default(),
        motion: Default::default(),
        adaptive: Default::default(),
        last_motion_state: Default::default(),
        monitor,
        widgets: WidgetRuntime::production(),
        services,
        updater: UpdateBridge::new(|| post(UPDATE)),
        last_update_attempt_sec: 0,
        overlay,
        previous: HWND::default(),
        settings: None,
        notes_host,
        today,
        picker_drag: None,
        caps_on: unsafe { GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 },
        caps_down: false,
        pressed: HitZone::Outside,
        is_scrubbing: false,
        compact_press: false,
        blind_task_tap: false,
        mouse_hook: HHOOK::default(),
        focus: HitZone::Outside,
        hand: false,
        last_wheel: 0,
        task_wheel_accum: 0,
        pending_high_surrogate: None,
        suppress_until: now() + 1500,
        summon: registered_summon_message(),
        collapsing: false,
        ui_content_dirty: true,
        frame_clock,
        scheduler: DeadlineScheduler::default(),
        batching: false,
        redraw: false,
        precise_wait: false,
        native_timer: NativeTimerState::new(),
        native_timer_enabled: observe.is_some() || !headless || idle_timer_test_secs.is_some(),
        chime_active: false,
    };
    if simulate {
        app.sm.handle_event(&ToggleSimulatedMedia, now());
    }
    app.position()?;
    app.sync_tray();
    app.hotkey();
    app.resume_today();
    app.resume_clipboard();
    app.schedule();
    let result = if let Some(path) = recording {
        audit::record(&mut app, &path)
    } else if let Some(scenario) = observe {
        audit::observe(app, &scenario)
    } else if let Some(dir) = snapshot_dir {
        audit::run_snapshot_suite(&mut app, &dir)
    } else if let Some(out) = perf_audit {
        audit::run_perf_audit(&mut app, &out)
    } else if compositor_proof {
        audit::run_compositor_proof(&mut app)
    } else if let Some(csv) = compositor_stress {
        audit::run_compositor_stress(&mut app, &csv)
    } else if motion_benchmark {
        let dir = benchmark_report_dir
            .unwrap_or_else(|| std::path::PathBuf::from("motion-benchmark-report"));
        audit::run_motion_benchmark(&mut app, benchmark_runs, benchmark_warmup_secs, &dir)
    } else if let Some(secs) = idle_timer_test_secs {
        APP.with(|a| a.replace(Some(app)));
        audit::run_idle_timer_test(hwnd, secs)
    } else if click_test {
        APP.with(|a| a.replace(Some(app)));
        let r = input::probe(hwnd);
        TARGET.store(0, Ordering::Release);
        let app = APP.with(|a| a.take());
        drop(app);
        return r;
    } else {
        if !headless {
            app.maybe_auto_check_updates();
        }
        APP.with(|a| a.replace(Some(app)));
        unsafe { pump(hwnd) }
    };
    TARGET.store(0, Ordering::Release);
    let app = APP.with(|a| a.take());
    drop(app);
    result
}

unsafe fn pump(hwnd: HWND) -> Result<(), String> {
    let hook_fg = SetWinEventHook(
        EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_FOREGROUND,
        None,
        Some(foreground),
        0,
        0,
        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
    );
    let hook_movesize = SetWinEventHook(
        EVENT_SYSTEM_MOVESIZEEND,
        EVENT_SYSTEM_MOVESIZEEND,
        None,
        Some(window_state_event),
        0,
        0,
        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
    );
    let hook_minimize = SetWinEventHook(
        EVENT_SYSTEM_MINIMIZESTART,
        EVENT_SYSTEM_MINIMIZEEND,
        None,
        Some(window_state_event),
        0,
        0,
        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
    );
    let hook_location = SetWinEventHook(
        EVENT_OBJECT_LOCATIONCHANGE,
        EVENT_OBJECT_LOCATIONCHANGE,
        None,
        Some(location_change_event),
        0,
        0,
        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
    );
    use windows::Win32::UI::Input::{
        RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_INPUTSINK, RIDEV_REMOVE,
    };
    let keyboard = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    };
    let size = std::mem::size_of::<RAWINPUTDEVICE>() as u32;
    let listening = RegisterRawInputDevices(&[keyboard], size).is_ok();
    let registered = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_ok();
    let _power_notifications: Vec<HPOWERNOTIFY> = [
        GUID_ACDC_POWER_SOURCE,
        windows::Win32::System::SystemServices::GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS,
        GUID_BATTERY_PERCENTAGE_REMAINING,
        GUID_CONSOLE_DISPLAY_STATE,
    ]
    .iter()
    .filter_map(|guid| {
        RegisterPowerSettingNotification(HANDLE(hwnd.0), guid, DEVICE_NOTIFY_WINDOW_HANDLE).ok()
    })
    .collect();
    post(FOREGROUND);
    let mut msg = MSG::default();
    let timer = crate::platform::display::WakeTimer::new();
    APP.with(|a| {
        let mut slot = a.borrow_mut();
        let app = slot.as_mut().unwrap();
        app.precise_wait = timer.is_some();
        if app.precise_wait {
            app.disarm_native_timer();
        }
    });
    let result = loop {
        if let Some(timer) = &timer {
            let mut quit = false;
            let mut drained = 0usize;
            while drained < 64 && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                drained += 1;
                if msg.message == WM_QUIT {
                    quit = true;
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if quit {
                break Ok(());
            }
            let t_now = now();
            let next = APP.with(|a| a.borrow().as_ref().unwrap().scheduler.next_deadline_ms());
            if next.is_some_and(|deadline| deadline <= t_now) {
                message(hwnd, WM_TIMER, WPARAM(SCHEDULER_TIMER), LPARAM(0));
                continue;
            }
            if drained > 0 {
                continue;
            }
            if let Err(err) = timer.wait(next.map(|deadline| deadline.saturating_sub(t_now).max(1)))
            {
                break Err(err.to_string());
            }
            continue;
        } else {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => break Err(windows::core::Error::from_thread().to_string()),
                0 => break Ok(()),
                _ => {}
            }
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    };
    if registered {
        let _ = WTSUnRegisterSessionNotification(hwnd);
    }
    if listening {
        let _ = RegisterRawInputDevices(
            &[RAWINPUTDEVICE {
                dwFlags: RIDEV_REMOVE,
                hwndTarget: HWND::default(),
                ..keyboard
            }],
            size,
        );
    }
    let _ = UnhookWinEvent(hook_location);
    let _ = UnhookWinEvent(hook_minimize);
    let _ = UnhookWinEvent(hook_movesize);
    let _ = UnhookWinEvent(hook_fg);
    let _ = UnregisterHotKey(Some(hwnd), 1);
    let _ = UnregisterHotKey(Some(hwnd), 2);
    result
}

pub(crate) fn message(hwnd: HWND, id: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    APP.with(|slot| {
        // Win32 can synchronously re-enter while presenting, capturing or changing focus.
        let Ok(mut guard) = slot.try_borrow_mut() else {
            if matches!(
                id,
                WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_CLOSE
            ) {
                post(id);
            }
            return None;
        };
        let app = guard.as_mut()?;
        if app.hwnd != hwnd {
            return None;
        }
        app.handle(id, w, l).map(LRESULT)
    })
}

impl App {
    fn sync_foreground_window_state(&mut self) {
        let cfg = &self.sm.state().config;
        WATCH_WINDOW_STATE.store(
            cfg.auto_hide_fullscreen || cfg.auto_hide_maximized,
            Ordering::Release,
        );
        // Focusing the island itself (e.g., TaskInput or NoteEditor) must not clear
        // active fullscreen/maximized suppression and strand the island open on Escape.
        if unsafe { GetForegroundWindow() } == self.hwnd
            && (self.sm.state().maximized_suppressed || self.sm.state().fullscreen_suppressed)
        {
            return;
        }
        let fg = query_foreground_window_state(self.hwnd, self.monitor.hmonitor());
        // Order events so transitioning between fullscreen and maximized never
        // briefly flashes the island visible when both toggles are enabled.
        if fg.fullscreen {
            self.dispatch(FullscreenChanged(true));
            self.dispatch(MaximizedChanged(false));
        } else {
            self.dispatch(MaximizedChanged(fg.maximized_on_island_monitor));
            self.dispatch(FullscreenChanged(false));
        }
    }
    fn uninstall_outside_click_hook(&mut self) {
        if !self.mouse_hook.0.is_null() {
            unsafe {
                let _ = UnhookWindowsHookEx(self.mouse_hook);
            }
            self.mouse_hook = HHOOK::default();
        }
    }
    fn sync_outside_click_hook(&mut self) {
        let s = self.sm.state();
        let need_hook = self.services.is_some()
            && s.config.open_mode == IslandOpenMode::Click
            && !s.panel_pinned
            && (s.panel_open || s.fullscreen_peeked);
        if need_hook && self.mouse_hook.0.is_null() {
            if let Ok(hook) =
                unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(outside_mouse_hook), None, 0) }
            {
                self.mouse_hook = hook;
            }
        } else if !need_hook {
            self.uninstall_outside_click_hook();
        }
    }
    fn geometry(&self) -> OverlayGeometry {
        let s = self.sm.state();
        compute_geometry_for_state_with_width(
            s,
            self.monitor.work_area,
            self.monitor.dpi_scale,
            estimate_compact_width_dip(s),
        )
    }
    fn position(&mut self) -> Result<(), String> {
        self.monitor = resolve_monitor(&self.sm.state().config.monitor_device);
        self.frame_clock
            .refresh_from_display(&self.monitor.device_name, self.monitor.dpi_scale);
        let g = self.geometry();
        self.overlay
            .set_canvas(g.surface_dip.width, g.surface_dip.height, g.dpi_scale)?;
        self.overlay.set_position_px(g.surface_px.x, g.surface_px.y);
        self.motion.snap_to(&g.metrics, g.shape, g.visible, now());
        self.ui_content_dirty = true;
        if !self.draw() {
            return Err("Failed to present overlay".into());
        }
        Ok(())
    }
    fn current_motion_state(&self) -> crate::core::motion::MotionState {
        let base = crate::core::motion::MotionState::from(self.sm.state());
        if self.center_visible() {
            base.with_control_center_page(self.control_center.panel.page as u8)
        } else {
            base
        }
    }
    fn draw(&mut self) -> bool {
        if self.batching {
            self.redraw |= self.frame_clock.request_render();
            return true;
        }
        let t_us = now_us();
        let t = crate::runtime::clock::us_to_ms(t_us);
        let cur_motion_state = self.current_motion_state();
        self.adaptive = self
            .adaptive
            .select(self.last_motion_state, cur_motion_state);
        self.last_motion_state = cur_motion_state;
        let g = self.geometry();
        let cur_target = self.motion.target_metrics();
        let eff_sh = if g.shape == OverlayShape::Notch && g.visible {
            g.metrics.shoulder
        } else {
            0.0
        };
        let eff_sh_h = if g.shape == OverlayShape::Notch && g.visible {
            g.metrics.shoulder_height
        } else {
            0.0
        };
        if (cur_target.width - g.metrics.width).abs() >= 0.01
            || (cur_target.height - g.metrics.height).abs() >= 0.01
            || (cur_target.corner_radius - g.metrics.corner_radius).abs() >= 0.01
            || (cur_target.shoulder - eff_sh).abs() >= 0.01
            || (cur_target.shoulder_height - eff_sh_h).abs() >= 0.01
            || (cur_target.top_gap - g.metrics.top_gap).abs() >= 0.01
        {
            let s = self.sm.state();
            self.motion.set_motion(self.adaptive);
            self.motion.retarget(
                &g.metrics,
                g.shape,
                g.visible,
                false,
                false,
                s.config.slow_motion,
                s.effective_reduced_motion(),
                t,
            );
        }
        let moving = !self.motion.is_settled(t);
        self.collapsing &= moving;
        let mut ui = widgets::snapshot_with_target(self.sm.state(), &g, &g, t);
        ui.motion_state = cur_motion_state;
        ui.is_scrubbing = self.is_scrubbing;
        if self.center_visible() {
            ui.control_center = Some(self.control_center.panel.view(self.sm.state()));
        }
        ui.pressed = self.pressed;
        if let Some(notes) = &mut ui.notes {
            notes.keyboard_focus = self.focus;
        }
        if let Some(d) = self.picker_drag.filter(|d| d.dragging && ui.mode_grid_open) {
            let positions = ui.grid_items.iter().map(|i| i.rect).collect::<Vec<_>>();
            let mut item = ui.grid_items.remove(d.from);
            item.rect.x = d.x - g.local_body.x - item.rect.w / 2.;
            item.rect.y = d.y - g.local_body.y - item.rect.h / 2.;
            for (idx, sibling) in ui.grid_items.iter_mut().enumerate() {
                sibling.rect = positions[idx + usize::from(idx >= d.to)];
            }
            ui.dragged_widget = Some((item.kind, if ui.reduced_motion { 0. } else { d.tilt }));
            ui.grid_items.push(item);
        }
        let mut focus = self.focus_rect(&g);
        if focus.width > 0.0 && focus.height > 0.0 {
            focus.x -= g.local_body.x;
            focus.y -= g.local_body.y;
        }
        ui.focus = focus;
        self.overlay.set_motion(self.adaptive);
        self.overlay.set_frame_time_us(t_us);
        self.overlay.apply(&ui);
        let s_peek = self.sm.state();
        self.overlay.set_smart_peek_bridge(
            s_peek.fullscreen_peeked
                && !matches!(
                    s_peek.visual_state,
                    VisualState::SmartPeek | VisualState::Hidden
                ),
        );
        self.ui_content_dirty = false;
        let ok = self.overlay.render_now();
        self.overlay.set_click_through_all(!g.visible);
        if !g.visible {
            self.overlay.hide_overlay();
        } else if self.services.is_some() && !self.overlay.is_shown() {
            self.overlay.show_overlay();
        }
        // Preserve commit 7437d57: reset frame_clock.render_pending in compositor mode
        // so timer-driven hover collapse always renders cleanly.
        self.frame_clock.suspend();
        let next_frame = None;
        self.arm_shell(ShellTaskId::Frame, next_frame);
        let recovery_deadline = self
            .overlay
            .next_recovery_delay_ms()
            .map(|delay_ms| t.saturating_add(delay_ms));
        self.arm_shell(ShellTaskId::Recovery, recovery_deadline);
        let settle_deadline = self
            .overlay
            .compositor_pending_settle_delay_ms()
            .map(|delay_ms| t.saturating_add(delay_ms));
        self.arm_shell(ShellTaskId::CompositorSettle, settle_deadline);
        ok
    }
    fn arm_shell(&mut self, id: ShellTaskId, at: Option<u64>) {
        if !self.native_timer_enabled {
            return;
        }
        let key = TaskKey::Shell(id);
        let changed = match at {
            Some(deadline) => self
                .scheduler
                .schedule(key, deadline, shell_task_priority(id)),
            None => self.scheduler.cancel(key),
        };
        if changed {
            self.rearm_scheduler(false);
        }
    }
    fn disarm_native_timer(&mut self) {
        if self.native_timer.is_armed() {
            let killed = unsafe { KillTimer(Some(self.hwnd), SCHEDULER_TIMER) }.is_ok();
            if killed {
                self.native_timer.on_disarm_succeeded();
                metrics::record_native_timer_cancel();
            } else {
                self.native_timer.on_disarm_failed();
                if self.native_timer.disarm_failures()
                    == crate::runtime::scheduler::MAX_NATIVE_TIMER_DISARM_RETRIES
                {
                    eprintln!("KillTimer failed three times, backing off stale timer");
                    // Replace the same HWND timer with the longest supported period.
                    unsafe {
                        SetTimer(Some(self.hwnd), SCHEDULER_TIMER, 0x7fff_ffff, None);
                    }
                }
            }
        }
    }
    fn rearm_scheduler(&mut self, fired_now: bool) {
        if self.precise_wait {
            return;
        }
        if !self.native_timer_enabled {
            return;
        }
        let deadline = self.scheduler.next_deadline_ms();
        match self.native_timer.plan_sync(deadline, fired_now) {
            NativeTimerAction::Noop => {}
            NativeTimerAction::Arm(at) => {
                let delay_ms = at.saturating_sub(now()).clamp(1, 0x7fff_ffff) as u32;
                let ok = unsafe { SetTimer(Some(self.hwnd), SCHEDULER_TIMER, delay_ms, None) != 0 };
                if ok {
                    self.native_timer.on_arm_succeeded(at);
                    metrics::record_native_timer_arm();
                } else {
                    self.native_timer.on_arm_failed();
                }
            }
            NativeTimerAction::Disarm => {
                self.disarm_native_timer();
            }
        }
    }
    fn schedule(&mut self) {
        if !self.native_timer_enabled {
            return;
        }
        let t = now();
        let s = self.sm.state();
        if let Some(sys) = &self.services {
            sys.device
                .set_device_panel_visible(is_widget_panel_visible(s, PanelTab::Device));
        }
        let expanded = s.visual_state == VisualState::Expanded;
        let guard = (expanded || s.fullscreen_peeked)
            && !s.panel_pinned
            && (s.config.open_mode == IslandOpenMode::Hover || (s.fullscreen_peeked && !expanded));
        let clock = expanded;
        let ctx = ScheduleContext {
            next_clock_ms: None,
            state_machine_deadline_ms: self.sm.next_deadline_ms(),
        };
        let mut changed = self.widgets.sync_schedules(s, t, ctx, &mut self.scheduler);
        let clock_key = TaskKey::Shell(ShellTaskId::Clock);
        changed |= match clock.then(|| {
            let lt = unsafe { GetLocalTime() };
            t + 60000 - lt.wSecond as u64 * 1000 - lt.wMilliseconds as u64
        }) {
            Some(deadline) => self.scheduler.schedule(
                clock_key,
                deadline,
                shell_task_priority(ShellTaskId::Clock),
            ),
            None => self.scheduler.cancel(clock_key),
        };
        let guard_key = TaskKey::Shell(ShellTaskId::Guard);
        if !guard || self.scheduler.deadline_ms(guard_key).is_none() {
            changed |= match guard.then_some(t + 40) {
                Some(deadline) => self.scheduler.schedule(
                    guard_key,
                    deadline,
                    shell_task_priority(ShellTaskId::Guard),
                ),
                None => self.scheduler.cancel(guard_key),
            };
        }
        for (id, deadline) in [
            (ShellTaskId::TodayBoundary, self.today_deadline(t)),
            (ShellTaskId::CalendarSync, self.calendar_sync_deadline()),
        ] {
            let key = TaskKey::Shell(id);
            changed |= match deadline {
                Some(at) => self.scheduler.schedule(key, at, shell_task_priority(id)),
                None => self.scheduler.cancel(key),
            };
        }
        if changed {
            self.rearm_scheduler(false);
        }
    }
    fn hotkey(&self) {
        if self.services.is_none() {
            return;
        }
        let cfg = &self.sm.state().config;
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), 1);
            if cfg.hotkey_enabled {
                let _ = RegisterHotKey(
                    Some(self.hwnd),
                    1,
                    MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                    b'I' as u32,
                );
            }
            let _ = UnregisterHotKey(Some(self.hwnd), 2);
            if (cfg.auto_hide_fullscreen || cfg.auto_hide_maximized)
                && cfg.fullscreen_style == FullscreenStyle::TotalHide
            {
                let _ = RegisterHotKey(Some(self.hwnd), 2, MOD_ALT | MOD_NOREPEAT, b'G' as u32);
            }
        }
    }
    fn sync_tray(&self) {
        let Some(sys) = &self.services else { return };
        let s = self.sm.state();
        let c = &s.config;
        let update_available_version = match self.updater.status() {
            UpdateStatus::Available(info) => Some(info.version),
            UpdateStatus::ReadOnlyDir { version, .. } => Some(version),
            _ => None,
        };
        sys.tray.set_language(c.language);
        let tooltip = match &update_available_version {
            Some(ver) => match c.language {
                Language::En => format!("Gogo · Update available (v{ver})"),
                Language::Id => format!("Gogo · Update tersedia (v{ver})"),
            },
            None => ui_strings(c.language).tray_tooltip.to_string(),
        };
        sys.tray.set_tooltip(&tooltip);
        sys.tray.set_menu_state(TrayMenuState {
            tray_paused: s.tray_paused,
            update_available_version,
        });
    }
    pub(crate) fn maybe_auto_check_updates(&mut self) {
        if self.services.is_none() {
            return;
        }
        if matches!(
            self.updater.status(),
            UpdateStatus::Checking
                | UpdateStatus::Available(_)
                | UpdateStatus::Downloading { .. }
                | UpdateStatus::ReadyToRestart { .. }
                | UpdateStatus::ReadOnlyDir { .. }
        ) {
            return;
        }
        let now_sec = unix_now_sec();
        let cfg = &self.sm.state().config;
        if should_auto_check_updates(
            cfg.auto_check_updates,
            cfg.last_update_check_sec,
            self.last_update_attempt_sec,
            now_sec,
        ) {
            self.last_update_attempt_sec = now_sec;
            self.updater.check_now();
        }
    }
    pub(super) fn sync_settings_window(&self) {
        if let Some(win) = &self.settings {
            win.apply(&widgets::settings_with_state(
                &self.sm.state().config,
                &self.updater.status(),
                self.today.settings_state(),
            ));
        }
    }
    fn open_settings_tab(&mut self, tab: SettingsTab) {
        self.maybe_auto_check_updates();
        if self.settings.is_none() {
            self.settings = SettingsHost::new(|a| {
                ACTIONS.with(|q| q.borrow_mut().push(a));
                post(SETTINGS);
            })
            .ok();
        }
        if let Some(win) = &mut self.settings {
            win.apply(&widgets::settings_with_state(
                &self.sm.state().config,
                &self.updater.status(),
                self.today.settings_state(),
            ));
            win.show_tab(tab);
            self.overlay.repair_z_order();
        }
    }
    fn dispatch(&mut self, event: AppEvent) {
        let t = now();
        let prev = self.sm.state().visual_state;
        let prior = self.current_motion_state();
        let previous_notice = self.sm.state().hud.clone();
        let note_was_editing = self.sm.state().notes.editing;
        let composer_was_open = self.sm.state().today_composer.is_open();
        let fx = self.sm.handle_event(&event, t);
        self.sync_center();
        if note_was_editing && (!self.sm.state().notes.editing || fx.open_settings || fx.exit) {
            self.stop_note_editor();
            self.ui_content_dirty = true;
        }
        if composer_was_open && !self.sm.state().today_composer.is_open() {
            self.pending_high_surrogate = None;
            self.restore_today_focus();
            self.ui_content_dirty = true;
        }
        if !self.sm.state().tasks.input_focused
            && !self.sm.state().notes.editing
            && !self.sm.state().today_composer.is_open()
        {
            self.pending_high_surrogate = None;
        }
        let next_motion_state = self.current_motion_state();
        self.adaptive = self.adaptive.select(prior, next_motion_state);
        self.last_motion_state = next_motion_state;
        if self.sm.state().hud != previous_notice && matches!(prev, VisualState::Hud) {
            self.pressed = HitZone::Outside;
            self.is_scrubbing = false;
        }
        if fx.visual_changed
            || fx.track_changed
            || fx.lyrics_changed
            || fx.device_changed
            || fx.hud_changed
            || fx.mode_changed
            || fx.tab_changed
            || fx.playback_ticked
        {
            metrics::record_widget_update();
        }
        let s = self.sm.state();
        if let Some(sys) = &self.services {
            if matches!(
                event,
                CycleMediaSession | SessionPrevClicked | SessionNextClicked
            ) {
                sys.media
                    .set_preferred_session(s.preferred_session_id.clone());
            }
            if matches!(event, ToggleSimulatedMedia) && s.media.is_none() {
                post(MEDIA);
            }
            let id = &fx.remote_session_id;
            if let Some(action) = fx.device_action {
                sys.device.action(action);
            }
            match fx.remote_cmd {
                RemoteCmd::PlayPause => sys.media.send_play_pause(id),
                RemoteCmd::Next => sys.media.send_next(id),
                RemoteCmd::Prev => sys.media.send_prev(id),
                RemoteCmd::SeekSec(sec) => sys.media.send_seek_sec(id, sec),
                RemoteCmd::ToggleMute => {
                    self.suppress_until = t + 300;
                    sys.device.toggle_mute();
                }
                RemoteCmd::SetVolumePct(v) => {
                    self.suppress_until = t + 300;
                    sys.device.set_volume_pct(v);
                }
                RemoteCmd::None => {}
            }
            if fx.cancel_lyrics_fetch {
                sys.lyrics.cancel_all();
            }
            if fx.request_lyrics_fetch {
                if let Some(m) = &s.media {
                    sys.lyrics.request_lyrics(m, fx.lyrics_allow_online);
                }
            }
            if fx.save_config {
                sys.writer.request_save(&s.config);
            }
            if fx.tasks_dirty {
                let items: Vec<crate::platform::tasks_store::PersistedTask> = s
                    .tasks
                    .items
                    .iter()
                    .map(|t| crate::platform::tasks_store::PersistedTask {
                        id: t.id,
                        title: t.title.clone(),
                        done: t.done,
                        due: t.due,
                    })
                    .collect();
                let _ = crate::platform::tasks_store::save_tasks(&items);
            }
            if fx.sync_tray || fx.save_config {
                self.sync_tray();
            }
            if fx.hotkey_changed {
                self.hotkey();
            }
        }
        if fx.open_settings && self.settings.is_none() {
            self.settings = SettingsHost::new(|a| {
                ACTIONS.with(|q| q.borrow_mut().push(a));
                post(SETTINGS);
            })
            .ok();
        }
        if let Some(win) = &mut self.settings {
            if fx.open_settings || fx.save_config {
                win.apply(&widgets::settings_with_state(
                    &s.config,
                    &self.updater.status(),
                    self.today.settings_state(),
                ));
            }
            if fx.open_settings {
                if s.panel_open && s.active_tab == PanelTab::Tasks {
                    win.show_tab(SettingsTab::Today);
                } else {
                    win.show();
                }
                self.overlay.repair_z_order();
            }
        }
        if fx.tab_changed || !s.panel_open {
            self.focus = HitZone::Outside;
            self.task_wheel_accum = 0;
        }
        if fx.monitor_changed || matches!(event, SetScale(_)) {
            let _ = self.position();
        } else if fx.visual_changed
            || fx.theme_changed
            || fx.track_changed
            || fx.tab_changed
            || fx.mode_changed
            || fx.grid_changed
            || fx.header_changed
            || fx.hover_changed
            || fx.lyrics_changed
            || fx.clock_changed
            || fx.hud_changed
            || fx.device_changed
            || fx.needs_redraw
            || (note_was_editing && !s.notes.editing)
            || (fx.playback_ticked && s.panel_open)
        {
            let g = self.geometry();
            let expanded = g.state == VisualState::Expanded;
            if prev != g.state {
                self.collapsing = prev == VisualState::Expanded;
            }
            if fx.visual_changed
                || fx.tab_changed
                || fx.track_changed
                || fx.theme_changed
                || fx.grid_changed
                || fx.lyrics_changed
                || fx.hud_changed
            {
                self.motion.set_motion(self.adaptive);
                self.motion.retarget(
                    &g.metrics,
                    g.shape,
                    g.visible,
                    expanded && prev != g.state,
                    !expanded && prev != g.state,
                    s.config.slow_motion,
                    fx.immediate || s.effective_reduced_motion(),
                    t,
                );
            }
            self.ui_content_dirty = true;
            self.draw();
            if self.sm.state().visual_state == VisualState::SmartPeek
                && prev != VisualState::SmartPeek
            {
                self.overlay.repair_z_order();
            }
        }
        if fx.open_settings
            || (prev != VisualState::Expanded
                && self.sm.state().visual_state == VisualState::Expanded)
        {
            self.maybe_auto_check_updates();
        }
        unsafe {
            if fx.take_focus {
                let fg = GetForegroundWindow();
                if fg != self.hwnd {
                    self.previous = fg;
                }
                let _ = SetForegroundWindow(self.hwnd);
            }
            if fx.restore_previous_focus && IsWindow(Some(self.previous)).as_bool() {
                let _ = SetForegroundWindow(std::mem::take(&mut self.previous));
            }
            if fx.exit {
                PostQuitMessage(0);
            }
        }
        if self.services.is_some() {
            let (timer_finished, is_break) = {
                let st = self.sm.state();
                (st.timer.finished, st.timer.mode == PomodoroMode::Break)
            };
            if fx.timer_finished {
                play_pomodoro_chime(is_break);
                self.chime_active = true;
                self.arm_shell(ShellTaskId::PomodoroChime, Some(t + 3_500));
            } else if !timer_finished && self.chime_active {
                self.chime_active = false;
                self.arm_shell(ShellTaskId::PomodoroChime, None);
                stop_pomodoro_chime();
            }
        }
        let keep_peek_expand_timer = self.sm.state().fullscreen_peeked
            && !self.sm.state().panel_open
            && self.sm.state().hover_inside;
        if matches!(event, SessionLockChanged(true) | ScreenOffChanged(true))
            || matches!(
                event,
                SetOpenMode(_)
                    | SetAutoHideFullscreen(_)
                    | SetAutoHideMaximized(_)
                    | ResetDefaults { .. }
            )
            || self.sm.state().config.open_mode == IslandOpenMode::Click
            || self.sm.state().panel_open
            || (self.sm.state().hover_inside && !keep_peek_expand_timer)
        {
            self.arm_shell(ShellTaskId::HoverOpen, None);
        }
        let cfg = &self.sm.state().config;
        WATCH_WINDOW_STATE.store(
            cfg.auto_hide_fullscreen || cfg.auto_hide_maximized,
            Ordering::Release,
        );
        if fx.monitor_changed
            || matches!(
                event,
                SetAutoHideFullscreen(_) | SetAutoHideMaximized(_) | ResetDefaults { .. }
            )
        {
            let before_sync = self.sm.state().visual_state;
            let fg = query_foreground_window_state(self.hwnd, self.monitor.hmonitor());
            if fg.fullscreen {
                let _ = self.sm.handle_event(&FullscreenChanged(true), t);
                let _ = self.sm.handle_event(&MaximizedChanged(false), t);
            } else {
                let _ = self
                    .sm
                    .handle_event(&MaximizedChanged(fg.maximized_on_island_monitor), t);
                let _ = self.sm.handle_event(&FullscreenChanged(false), t);
            }
            if self.sm.state().visual_state != before_sync {
                let g = self.geometry();
                self.motion.set_motion(self.adaptive);
                self.motion.retarget(
                    &g.metrics,
                    g.shape,
                    g.visible,
                    g.state == VisualState::Expanded && before_sync != g.state,
                    g.state != VisualState::Expanded && before_sync != g.state,
                    self.sm.state().config.slow_motion,
                    fx.immediate || self.sm.state().effective_reduced_motion(),
                    t,
                );
                self.ui_content_dirty = true;
                self.draw();
                if self.sm.state().visual_state == VisualState::SmartPeek {
                    self.overlay.repair_z_order();
                }
            }
        }
        self.sync_outside_click_hook();
        self.schedule();
    }
}

const UPDATE_CHECK_INTERVAL_SEC: u64 = 86_400;
const UPDATE_RETRY_BACKOFF_SEC: u64 = 3_600;

pub(crate) fn unix_now_sec() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn should_auto_check_updates(
    enabled: bool,
    last_success_sec: u64,
    last_attempt_sec: u64,
    now_sec: u64,
) -> bool {
    enabled
        && now_sec.saturating_sub(last_success_sec) >= UPDATE_CHECK_INTERVAL_SEC
        && now_sec.saturating_sub(last_attempt_sec) >= UPDATE_RETRY_BACKOFF_SEC
}

#[cfg(test)]
mod update_schedule_tests {
    use super::*;

    #[test]
    fn disabled_never_checks() {
        assert!(!should_auto_check_updates(false, 0, 0, 1_700_000_000));
    }

    #[test]
    fn first_run_checks_once() {
        assert!(should_auto_check_updates(true, 0, 0, 1_700_000_000));
    }

    #[test]
    fn skips_within_24_hours_and_checks_after() {
        let last = 1_700_000_000;
        assert!(!should_auto_check_updates(true, last, last, last + 86_399));
        assert!(should_auto_check_updates(true, last, last, last + 86_400));
    }

    #[test]
    fn failed_attempt_retries_after_one_hour_backoff() {
        let attempt = 1_700_000_000;
        assert!(!should_auto_check_updates(
            true,
            0,
            attempt,
            attempt + 3_599
        ));
        assert!(should_auto_check_updates(true, 0, attempt, attempt + 3_600));
    }
}
