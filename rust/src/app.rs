use crate::{
    core::{
        i18n::ui_strings,
        layout::*,
        lyrics::project_position_ms,
        model::{AppEvent::*, *},
        motion::ShellMotionModel,
        state_machine::StateMachine,
    },
    platform::{
        device::DeviceBridge, gsmtc::GsmtcBridge, lyrics_bridge::LyricsBridge, settings_store::*,
        single_instance::*, tray::*, win_util::*,
    },
    ui::*,
};
use std::{
    cell::RefCell,
    sync::atomic::{AtomicIsize, Ordering},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::{
        RemoteDesktop::*,
        SystemInformation::{GetLocalTime, GetTickCount64},
    },
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

mod input;
mod widgets;

const MEDIA: u32 = WM_APP + 22;
const DEVICE: u32 = WM_APP + 23;
const LYRICS: u32 = WM_APP + 24;
const FOREGROUND: u32 = WM_APP + 20;
const SETTINGS: u32 = WM_APP + 25;
const FRAME: usize = 1;
const DEADLINE: usize = 2;
const GUARD: usize = 3;
const CLOCK: usize = 4;
const PLAYBACK: usize = 5;
const LYRIC: usize = 6;
const WATCH: usize = 7;
static TARGET: AtomicIsize = AtomicIsize::new(0);
thread_local! {
    static APP:RefCell<Option<App>>=const { RefCell::new(None) };
    static ACTIONS:RefCell<Vec<SettingsAction>>=const { RefCell::new(Vec::new()) };
}
fn now() -> u64 {
    unsafe { GetTickCount64() }
}
fn post(id: u32) {
    let raw = TARGET.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as _)), id, WPARAM(0), LPARAM(0));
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
    post(FOREGROUND);
}

struct Services {
    tray: TrayManager,
    writer: AsyncSettingsWriter,
    device: DeviceBridge,
    media: GsmtcBridge,
    lyrics: LyricsBridge,
}
struct App {
    hwnd: HWND,
    sm: StateMachine,
    motion: ShellMotionModel,
    monitor: MonitorInfo,
    services: Option<Services>,
    settings: Option<SettingsHost>,
    overlay: OverlayHost,
    previous: HWND,
    pressed: HitZone,
    focus: HitZone,
    hand: bool,
    last_wheel: u64,
    suppress_until: u64,
    summon: u32,
    collapsing: bool,
    timers: [u64; 8],
}

pub fn run() -> Result<(), String> {
    set_dpi_awareness();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let probe = args.iter().any(|a| a == "--click-test");
    let _guard = if !probe {
        let Some(lock) = SingleInstance::acquire() else {
            return Ok(());
        };
        Some(lock)
    } else {
        None
    };
    let path = default_settings_path();
    let mut s = AppState::default();
    if !probe {
        s.config.language = detect_system_language();
        s.config = load_config_from_path(&path, &s.config);
        s.system_reduced_motion = is_system_reduced_motion_active();
        s.high_contrast = high_contrast();
    }
    let mut simulate = probe;
    for arg in args {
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
    s.config.reduced_motion |= probe;
    (s.clock_hour, s.clock_minute, s.clock_text) = current_clock();
    let monitor = resolve_monitor(&s.config.monitor_device);
    let overlay = OverlayHost::new()?;
    let hwnd = overlay.hwnd();
    TARGET.store(hwnd.0 as isize, Ordering::Release);
    let services = (!probe).then(|| Services {
        tray: TrayManager::new(hwnd, WM_TRAY_ICON),
        writer: AsyncSettingsWriter::new(path, 250),
        device: DeviceBridge::new(|| post(DEVICE)),
        media: GsmtcBridge::new(|| post(MEDIA)),
        lyrics: LyricsBridge::new(|| post(LYRICS)),
    });
    let mut app = App {
        hwnd,
        sm: StateMachine::new(s),
        motion: Default::default(),
        monitor,
        services,
        overlay,
        previous: HWND::default(),
        settings: None,
        pressed: HitZone::Outside,
        focus: HitZone::Outside,
        hand: false,
        last_wheel: 0,
        suppress_until: now() + 1500,
        summon: registered_summon_message(),
        collapsing: false,
        timers: [0; 8],
    };
    if simulate {
        app.sm.handle_event(&ToggleSimulatedMedia, now());
    }
    app.position()?;
    app.sync_tray();
    app.hotkey();
    app.schedule();
    APP.with(|a| a.replace(Some(app)));
    let result = if probe {
        input::probe(hwnd)
    } else {
        unsafe { pump(hwnd) }
    };
    TARGET.store(0, Ordering::Release);
    let app = APP.with(|a| a.take());
    drop(app);
    result
}

unsafe fn pump(hwnd: HWND) -> Result<(), String> {
    let hook = SetWinEventHook(
        EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_FOREGROUND,
        None,
        Some(foreground),
        0,
        0,
        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
    );
    let registered = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_ok();
    post(FOREGROUND);
    let mut msg = MSG::default();
    let result = loop {
        match GetMessageW(&mut msg, None, 0, 0).0 {
            -1 => break Err(windows::core::Error::from_thread().to_string()),
            0 => break Ok(()),
            _ => {}
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    };
    if registered {
        let _ = WTSUnRegisterSessionNotification(hwnd);
    }
    let _ = UnhookWinEvent(hook);
    let _ = UnregisterHotKey(Some(hwnd), 1);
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
    fn geometry(&self) -> OverlayGeometry {
        compute_geometry_for_state(
            self.sm.state(),
            self.monitor.work_area,
            self.monitor.dpi_scale,
        )
    }
    fn position(&mut self) -> Result<(), String> {
        self.monitor = resolve_monitor(&self.sm.state().config.monitor_device);
        let g = self.geometry();
        self.overlay
            .set_canvas(g.surface_dip.width, g.surface_dip.height, g.dpi_scale)?;
        self.overlay.set_position_px(g.surface_px.x, g.surface_px.y);
        self.motion.snap_to(&g.metrics, g.shape, g.visible, now());
        if !self.draw() {
            return Err("Failed to present overlay".into());
        }
        Ok(())
    }
    fn draw(&mut self) -> bool {
        let t = now();
        let g = self.geometry();
        let moving = !self.motion.is_settled(t);
        let live = if moving {
            self.motion.live_contour_geometry(&g, t)
        } else {
            g
        };
        self.collapsing &= moving;
        let mut ui = widgets::snapshot(self.sm.state(), &live, t);
        ui.focus = self.focus_rect();
        self.overlay.apply(&ui);
        let ok = self.overlay.render_now();
        self.overlay
            .set_click_through_all(self.collapsing || !live.visible);
        if !live.visible {
            self.overlay.hide_overlay();
        } else if self.services.is_some() && !self.overlay.is_shown() {
            self.overlay.show_overlay();
        }
        self.arm(FRAME, moving.then_some(t + 10));
        ok
    }
    fn arm(&mut self, id: usize, at: Option<u64>) {
        if self.services.is_none() || self.timers[id] == at.unwrap_or(0) {
            return;
        }
        self.timers[id] = at.unwrap_or(0);
        unsafe {
            if let Some(at) = at {
                SetTimer(
                    Some(self.hwnd),
                    id,
                    at.saturating_sub(now()).clamp(10, 0x7fffffff) as u32,
                    None,
                );
            } else {
                let _ = KillTimer(Some(self.hwnd), id);
            }
        }
    }
    fn schedule(&mut self) {
        let t = now();
        let s = self.sm.state();
        let expanded = s.visual_state == VisualState::Expanded;
        let music = expanded && s.active_tab == PanelTab::Music;
        let time =
            (expanded || s.visual_state == VisualState::Idle) && s.active_tab == PanelTab::Time;
        let watch = time
            && s.stopwatch.running
            && (s.time_subtab_stopwatch || (!expanded && !s.timer.running));
        let mut deadline = self.sm.next_deadline_ms();
        if time && s.timer.running && !watch {
            let next = t + 1 + s.timer.remaining_at(t).saturating_sub(1) % 1000;
            deadline = Some(deadline.unwrap_or(next).min(next));
        }
        let guard = expanded && !s.panel_pinned;
        let clock = expanded || (s.visual_state == VisualState::Idle && !s.config.show_mascot);
        let playing = s.media.as_ref().filter(|m| m.playing && m.duration_sec > 0);
        let lyric = playing
            .filter(|_| {
                s.config.lyrics_enabled && (music || s.visual_state == VisualState::CompactMusic)
            })
            .and_then(|m| {
                let pos = project_position_ms(m, t);
                s.lyrics
                    .lines
                    .iter()
                    .find(|x| x.time_ms as u64 > pos)
                    .map(|x| t + x.time_ms as u64 - pos + 8)
            });
        let playback = music && playing.is_some();
        self.arm(DEADLINE, deadline);
        self.arm(LYRIC, lyric);
        self.arm(
            CLOCK,
            clock.then(|| {
                let lt = unsafe { GetLocalTime() };
                t + 60000 - lt.wSecond as u64 * 1000 - lt.wMilliseconds as u64
            }),
        );
        for (id, active, delay) in [
            (PLAYBACK, playback, 1000),
            (WATCH, watch, 100),
            (GUARD, guard, 40),
        ] {
            if !active || self.timers[id] == 0 {
                self.arm(id, active.then_some(t + delay));
            }
        }
    }
    fn hotkey(&self) {
        if self.services.is_none() {
            return;
        }
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), 1);
            if self.sm.state().config.hotkey_enabled {
                let _ = RegisterHotKey(
                    Some(self.hwnd),
                    1,
                    MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                    b'I' as u32,
                );
            }
        }
    }
    fn sync_tray(&self) {
        let Some(sys) = &self.services else { return };
        let s = self.sm.state();
        let c = &s.config;
        sys.tray.set_language(c.language);
        sys.tray.set_tooltip(ui_strings(c.language).tray_tooltip);
        sys.tray.set_menu_state(TrayMenuState {
            shape_notch: c.shape == OverlayShape::Notch,
            hide_when_idle: c.hide_when_idle,
            tray_paused: s.tray_paused,
            slow_motion: c.slow_motion,
            simulated_active: s.media.as_ref().is_some_and(|m| m.simulated),
            lyrics_enabled: c.lyrics_enabled,
        });
    }
    fn dispatch(&mut self, event: AppEvent) {
        let t = now();
        let prev = self.sm.state().visual_state;
        let fx = self.sm.handle_event(&event, t);
        let s = self.sm.state();
        if let Some(sys) = &self.services {
            if matches!(
                event,
                CycleMediaSession | SessionPrevClicked | SessionNextClicked
            ) {
                sys.media
                    .set_preferred_session(s.selected_session_id.clone());
            }
            if matches!(event, ToggleSimulatedMedia) && s.media.is_none() {
                post(MEDIA);
            }
            let id = &fx.remote_session_id;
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
                win.apply(&widgets::settings(&s.config));
            }
            if fx.open_settings {
                win.show();
            }
        }
        if fx.tab_changed || !s.panel_open {
            self.focus = HitZone::Outside;
        }
        if fx.monitor_changed || matches!(event, SetScale(_)) {
            let _ = self.position();
        } else if fx.visual_changed
            || fx.theme_changed
            || fx.track_changed
            || fx.tab_changed
            || fx.mode_changed
            || fx.header_changed
            || fx.lyrics_changed
            || fx.clock_changed
            || fx.hud_changed
            || fx.device_changed
            || (fx.playback_ticked && s.panel_open)
        {
            let g = self.geometry();
            let expanded = g.state == VisualState::Expanded;
            if prev != g.state {
                self.collapsing = prev == VisualState::Expanded;
            }
            if fx.visual_changed || fx.tab_changed || fx.track_changed || fx.theme_changed {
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
            self.draw();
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
        self.schedule();
    }
}
