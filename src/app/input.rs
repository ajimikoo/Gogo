use super::*;
use crate::shell::geometry::hit_test_local_dip_with;
use HitZone::*;

impl App {
    fn activate(&mut self, z: HitZone) {
        let s = self.sm.state();
        if z == HitZone::TimerToggle && s.timer.finished {
            self.sm.handle_event(&AppEvent::TimerReset, now());
        }
        let Some(event) = zone_activation_event(z, self.sm.state()) else {
            return;
        };
        self.dispatch(event);
    }

    pub(super) fn focus_rect(&self) -> RectDip {
        if self.focus == Outside {
            return RectDip::default();
        }
        let g = self.geometry();
        focus_rect(&g, self.sm.state(), self.focus).unwrap_or_default()
    }

    fn inside(&self, x: i32, y: i32) -> bool {
        let g = self.motion.live_contour_geometry(&self.geometry(), now());
        point_in_surface_contour(
            &g,
            (x - g.surface_px.x) as f32 / g.dpi_scale,
            (y - g.surface_px.y) as f32 / g.dpi_scale,
        )
    }

    fn hover(&mut self, inside: bool) {
        if self.pressed == Outside && self.sm.state().hover_inside != inside {
            self.dispatch(PointerHoverChanged(inside));
        }
    }

    fn mouse(&mut self, id: u32, w: WPARAM, l: LPARAM) {
        let g = self.geometry();
        let mut x = l.0 as i16 as i32;
        let mut y = (l.0 >> 16) as i16 as i32;
        if id == WM_MOUSEWHEEL {
            x -= g.surface_px.x;
            y -= g.surface_px.y;
        }
        let t = now();
        let live = self.motion.live_contour_geometry(&g, t);
        let (local_x, local_y) = (x as f32 / g.dpi_scale, y as f32 / g.dpi_scale);
        let inside = point_in_surface_contour(&live, local_x, local_y);
        if id == WM_MOUSEMOVE && inside && !self.sm.state().hover_inside {
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tracking);
            }
            self.hover(true);
            return;
        }
        let s = self.sm.state();
        let clickable = self.motion.controls_clickable(&g, t, s.panel_open);
        let zone = hit_test_local_dip_with(
            &g,
            local_x,
            local_y,
            s.active_tab,
            s.has_multi_sessions(),
            s.music_volume_open,
            Some(&live),
            clickable,
            s.mode_grid_open,
            s.grid_modes.len() as i32,
            s.media.is_some(),
        );
        self.hand = zone.is_control();
        match id {
            WM_MOUSEWHEEL => {
                let delta = (w.0 >> 16) as i16 as i32;
                if matches!(zone, DeviceMute | DeviceVolumeBar | MusicVolumeTrack) {
                    self.dispatch(DeviceVolumeDelta(
                        2 * delta.signum() * (delta.abs() / 120).max(1),
                    ));
                } else if !matches!(zone, Outside | SeekBar) && t - self.last_wheel >= 320 {
                    self.last_wheel = t;
                    self.dispatch(CycleModeStep(-delta.signum()));
                }
                return;
            }
            WM_LBUTTONDOWN if zone.is_control() => {
                self.pressed = zone;
                self.focus = Outside;
                unsafe {
                    SetCapture(self.hwnd);
                }
            }
            WM_LBUTTONDOWN => return,
            _ => {}
        }
        let pressed = self.pressed;
        if id == WM_LBUTTONUP {
            self.pressed = Outside;
            unsafe {
                if GetCapture() == self.hwnd {
                    let _ = ReleaseCapture();
                }
            }
        }
        match pressed {
            SeekBar | DeviceVolumeBar | MusicVolumeTrack => {
                if let Some(ev) = slider_event(&g, pressed, local_x) {
                    if id == WM_LBUTTONUP || pressed != SeekBar {
                        self.dispatch(ev);
                    } else {
                        self.sm.handle_event(&ev, t);
                        self.ui_content_dirty = true;
                        self.draw();
                    }
                }
            }
            z if id == WM_LBUTTONUP && z == zone => self.activate(z),
            _ => {}
        }
        if id == WM_LBUTTONUP && !inside {
            self.hover(false);
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) {
        let g = self.geometry();
        let s = self.sm.state();
        match key {
            VK_ESCAPE => self.dispatch(EscapePressed),
            VK_TAB => {
                let reverse = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                self.focus = step_focus(&g, s, self.focus, reverse);
                self.ui_content_dirty = true;
                self.draw();
            }
            VK_SPACE | VK_RETURN if self.focus.is_control() => self.activate(self.focus),
            VK_SPACE | VK_RETURN if s.active_tab == PanelTab::Music => {
                self.dispatch(PlayPauseClicked)
            }
            VK_LEFT | VK_RIGHT => {
                let dir = if key == VK_LEFT { -1 } else { 1 };
                match self.focus {
                    DeviceVolumeBar | MusicVolumeTrack => self.dispatch(DeviceVolumeDelta(dir * 2)),
                    SeekBar => {
                        if let Some(m) = &s.media {
                            self.dispatch(SeekRatio(
                                (m.position_sec as f32 + dir as f32 * 5.)
                                    / m.duration_sec.max(1) as f32,
                            ));
                        }
                    }
                    _ => self.dispatch(CycleModeStep(dir)),
                }
            }
            VK_1 => self.dispatch(SelectTab(PanelTab::Music)),
            VK_2 => self.dispatch(SelectTab(PanelTab::Time)),
            VK_3 => self.dispatch(SelectTab(PanelTab::Device)),
            VK_M => self.dispatch(CycleModeStep(1)),
            _ => {}
        }
    }

    fn timer(&mut self, id: usize) {
        if id != SCHEDULER_TIMER {
            return;
        }
        metrics::record_native_timer_delivery();
        let t = now();
        let due = self.scheduler.take_due(t);
        if due.is_empty() {
            metrics::record_empty_timer_delivery();
            self.rearm_scheduler(true);
            return;
        }
        metrics::record_scheduler_wakeup();
        self.batching = true;
        for task in due {
            metrics::record_scheduler_task_executed();
            match task.key {
                TaskKey::Shell(ShellTaskId::Frame) => {
                    self.draw();
                    if self.collapsing {
                        let (x, y) = cursor_pos();
                        let inside = self.inside(x, y);
                        if !self.sm.state().panel_pinned {
                            self.hover(inside);
                        }
                    }
                }
                TaskKey::Shell(ShellTaskId::Guard) => {
                    let (x, y) = cursor_pos();
                    let inside = self.inside(x, y);
                    if !self.sm.state().panel_pinned {
                        self.hover(inside);
                    }
                }
                TaskKey::Shell(ShellTaskId::Clock) => self.dispatch(clock()),
                TaskKey::Shell(ShellTaskId::StateMachineDeadline) => self.dispatch(TickTimers),
                TaskKey::Shell(ShellTaskId::Recovery) => {
                    self.draw();
                }
                TaskKey::Shell(ShellTaskId::CompositorSettle) => {
                    self.overlay.compositor_settle_region();
                }
                TaskKey::Widget {
                    widget_id,
                    local_id,
                } => {
                    let action =
                        self.widgets
                            .dispatch_due_task(widget_id, local_id, self.sm.state(), t);
                    match action {
                        Some(WidgetTaskAction::Dispatch(ev)) => self.dispatch(ev),
                        Some(WidgetTaskAction::Redraw) => {
                            self.ui_content_dirty = true;
                            self.draw();
                        }
                        Some(WidgetTaskAction::Handled) | None => {}
                    }
                }
            }
        }
        self.batching = false;
        if std::mem::take(&mut self.redraw) {
            self.draw();
        }
        self.schedule();
        self.rearm_scheduler(true);
    }
    fn system_update(&mut self) {
        self.dispatch(clock());
        self.dispatch(SetHighContrast(high_contrast()));
        self.dispatch(SetSystemReducedMotion(is_system_reduced_motion_active()));
        self.dispatch(FullscreenChanged(is_fullscreen_foreground(self.hwnd)));
    }
    pub(super) fn handle(&mut self, id: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
        match id {
            WM_NCHITTEST => {
                return Some(
                    if self.inside(l.0 as i16 as i32, (l.0 >> 16) as i16 as i32) {
                        HTCLIENT as isize
                    } else {
                        HTTRANSPARENT as isize
                    },
                )
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL => self.mouse(id, w, l),
            0x02a3 => self.hover(false),
            WM_CAPTURECHANGED => self.pressed = Outside,
            WM_SETCURSOR => unsafe {
                SetCursor(LoadCursorW(None, if self.hand { IDC_HAND } else { IDC_ARROW }).ok());
                return Some(1);
            },
            WM_TIMER => self.timer(w.0),
            WM_KEYDOWN => self.key(VIRTUAL_KEY(w.0 as u16)),
            WM_ACTIVATE if w.0 as u16 == 0 && self.sm.state().panel_pinned => {
                self.dispatch(ClickedOutside)
            }
            WM_HOTKEY if w.0 == 1 => self.dispatch(SummonFromKeyboard),
            WM_DPICHANGED | WM_DISPLAYCHANGE => {
                let _ = self.position();
            }
            WM_TIMECHANGE | WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => self.system_update(),
            WM_POWERBROADCAST | WM_WTSSESSION_CHANGE => {
                match (id, w.0 as u32) {
                    (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => {
                        self.frame_clock.suspend();
                        self.dispatch(SessionLockChanged(true));
                    }
                    (WM_POWERBROADCAST, PBT_APMSUSPEND) => {
                        self.frame_clock.suspend();
                        self.dispatch(ScreenOffChanged(true));
                    }
                    (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND)
                    | (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => {
                        self.suppress_until = now() + 1200;
                        self.frame_clock
                            .on_resume(&self.monitor.device_name, self.monitor.dpi_scale);
                        self.dispatch(if id == WM_POWERBROADCAST {
                            ScreenOffChanged(false)
                        } else {
                            SessionLockChanged(false)
                        });
                        if let Some(sys) = &self.services {
                            sys.media.request_refresh();
                            sys.device.refresh_audio_endpoint();
                            sys.device.refresh_power_and_brightness();
                        }
                        self.system_update();
                    }
                    _ => {
                        if let Some(sys) = &self.services {
                            sys.device.refresh_power_and_brightness();
                        }
                    }
                }
                return Some(1);
            }
            FOREGROUND => self.dispatch(FullscreenChanged(is_fullscreen_foreground(self.hwnd))),
            SETTINGS => {
                for a in ACTIONS.with(|q| q.take()) {
                    if a == SettingsAction::Close {
                        if let Some(win) = &mut self.settings {
                            win.hide();
                        }
                    } else if let Some(e) = widgets::setting_event(a, &self.sm.state().config) {
                        self.dispatch(e);
                    }
                }
            }
            MEDIA => {
                if !self.sm.state().media.as_ref().is_some_and(|m| m.simulated)
                    && self.pressed != SeekBar
                {
                    let snap = self.services.as_ref()?.media.latest_snapshot();
                    self.dispatch(RealMediaUpdated {
                        media: snap.media,
                        sessions: snap.sessions,
                    });
                }
            }
            DEVICE => self.dispatch(RealDeviceUpdated {
                device: self.services.as_ref()?.device.snapshot(),
                suppress_hud: now() < self.suppress_until,
            }),
            LYRICS => self.dispatch(LyricsUpdated(
                self.services.as_ref()?.lyrics.latest_result(),
            )),
            WM_QUERYENDSESSION => return Some(1),
            WM_ENDSESSION if w.0 != 0 => {
                if let Some(sys) = &self.services {
                    sys.writer.flush_and_stop();
                }
                self.dispatch(TrayQuit);
            }
            WM_CLOSE => self.dispatch(TrayQuit),
            _ if self.summon != 0 && id == self.summon => self.dispatch(SummonFromKeyboard),
            _ => {
                let tray = &mut self.services.as_mut()?.tray;
                if id != WM_TRAY_ICON && id != tray.taskbar_created_message() {
                    return None;
                }
                if let Some(cmd) = tray.handle_message(id, w, l) {
                    use TrayCommand as C;
                    let s = self.sm.state();
                    self.dispatch(match cmd {
                        C::ShowPanel => SummonFromKeyboard,
                        C::Settings => SettingsClicked,
                        C::ToggleSimulated => ToggleSimulatedMedia,
                        C::PlayPause => PlayPauseClicked,
                        C::NextTrack => NextTrackClicked,
                        C::ShapeNotch => SetShape(OverlayShape::Notch),
                        C::ShapeCapsule => SetShape(OverlayShape::Capsule),
                        C::ToggleHideWhenIdle => SetHideWhenIdle(!s.config.hide_when_idle),
                        C::TogglePauseDisplay => SetTrayPaused(!s.tray_paused),
                        C::ToggleSlowMotion => SetSlowMotion(!s.config.slow_motion),
                        C::ToggleLyrics => ToggleLyricsClicked,
                        C::Quit => TrayQuit,
                    });
                }
            }
        }
        Some(0)
    }
}
fn clock() -> AppEvent {
    let (hour, minute, text) = current_clock();
    ClockUpdated { hour, minute, text }
}

pub(super) fn probe(hwnd: HWND) -> Result<(), String> {
    let send = |id, x: f32, y: f32, dpi_scale: f32| {
        let px = (x * dpi_scale).round() as isize;
        let py = (y * dpi_scale).round() as isize;
        unsafe {
            SendMessageW(hwnd, id, Some(WPARAM(0)), Some(LPARAM(px | (py << 16))));
        }
    };
    let click_rect = |rect: RectDip, dpi: f32| {
        send(WM_LBUTTONDOWN, rect.center_x(), rect.center_y(), dpi);
        send(WM_LBUTTONUP, rect.center_x(), rect.center_y(), dpi);
    };
    let geom = || APP.with(|a| a.borrow().as_ref().unwrap().geometry());
    let check = |condition: fn(&AppState) -> bool, name: &str| {
        if APP.with(|a| condition(a.borrow().as_ref().unwrap().sm.state())) {
            Ok(())
        } else {
            Err(format!("click failed: {name}"))
        }
    };
    let g = geom();
    send(
        WM_MOUSEMOVE,
        g.local_body.center_x(),
        g.local_body.center_y(),
        g.dpi_scale,
    );
    check(|s| s.panel_open, "hover")?;

    let g = geom();
    if std::env::var_os("GOGO_RECEIVER_PROBE").is_some() {
        let motion_mode = std::env::var_os("GOGO_RECEIVER_MOTION").is_some();
        if motion_mode {
            // Start in Compact Music with real animations enabled for in-motion click-through probe.
            APP.with(|slot| {
                let mut app = slot.borrow_mut();
                let app = app.as_mut().unwrap();
                app.sm.handle_event(&SetReducedMotion(false), now());
                app.sm.handle_event(&PointerHoverChanged(false), now());
                app.sm.tick(now() + 120);
                let g = app.geometry();
                app.motion.snap_to(&g.metrics, g.shape, g.visible, now());
                let _ = app.draw();
                app.overlay.show_overlay();
            });
            let g_compact = geom();
            let screen_x =
                |x: f32| g_compact.surface_px.x + (x * g_compact.dpi_scale).round() as i32;
            let screen_y =
                |y: f32| g_compact.surface_px.y + (y * g_compact.dpi_scale).round() as i32;
            // Compute expanded geometry to give exact coordinates for active motion clicks.
            APP.with(|slot| {
                let mut app = slot.borrow_mut();
                let app = app.as_mut().unwrap();
                app.sm.handle_event(&PointerHoverChanged(true), now());
                let _ = app.draw();
            });
            let g_exp = geom();
            let exp_sx = |x: f32| g_exp.surface_px.x + (x * g_exp.dpi_scale).round() as i32;
            let exp_sy = |y: f32| g_exp.surface_px.y + (y * g_exp.dpi_scale).round() as i32;
            // Print: motion <hwnd> <outside_x> <outside_y> <shoulder_out_x> <shoulder_out_y> <inside_x> <inside_y> <vacated_x> <vacated_y>
            println!(
                "motion {} {} {} {} {} {} {} {} {}",
                hwnd.0 as usize,
                exp_sx(g_exp.local_body.x + 1.),
                exp_sy(g_exp.local_body.bottom() - 2.),
                exp_sx(g_exp.local_body.x - g_exp.metrics.shoulder - 8.),
                exp_sy(g_exp.local_body.y + 4.),
                exp_sx(g_exp.play_hit.center_x()),
                exp_sy(g_exp.play_hit.center_y()),
                screen_x(g_exp.local_body.x + 24.),
                screen_y(g_exp.local_body.bottom() - 24.),
            );
            // Pump 180ms while receiver tests active expansion, then trigger collapse.
            let t_exp = std::time::Instant::now();
            while t_exp.elapsed() < std::time::Duration::from_millis(320) {
                crate::render::pump_capture();
            }
            // Start animated collapse (200ms + deferred settle).
            APP.with(|slot| {
                let mut app = slot.borrow_mut();
                let app = app.as_mut().unwrap();
                let t = now();
                app.sm.handle_event(&PointerHoverChanged(false), t);
                app.sm.tick(t + 100);
                let _ = app.draw();
            });
            let t_col = std::time::Instant::now();
            let mut settled = false;
            while t_col.elapsed() < std::time::Duration::from_millis(650) {
                crate::render::pump_capture();
                if !settled && t_col.elapsed() >= std::time::Duration::from_millis(250) {
                    APP.with(|slot| {
                        if let Some(app) = slot.borrow_mut().as_mut() {
                            let _ = app.overlay.compositor_settle_region();
                        }
                    });
                    settled = true;
                }
            }
            return Ok(());
        }
        APP.with(|slot| {
            let mut app = slot.borrow_mut();
            let app = app.as_mut().unwrap();
            app.sm.handle_event(&SetReducedMotion(true), now());
            let g = app.geometry();
            app.motion.snap_to(&g.metrics, g.shape, g.visible, now());
            let _ = app.draw();
            app.overlay.show_overlay();
        });
        let g = geom();
        let screen_x = |x: f32| g.surface_px.x + (x * g.dpi_scale).round() as i32;
        let screen_y = |y: f32| g.surface_px.y + (y * g.dpi_scale).round() as i32;
        println!(
            "probe {} {} {} {} {}",
            hwnd.0 as usize,
            screen_x(g.local_body.x + 1.),
            screen_y(g.local_body.bottom() - 2.),
            screen_x(g.play_hit.center_x()),
            screen_y(g.play_hit.center_y())
        );
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(6) {
            crate::render::pump_capture();
            if APP.with(|a| {
                a.borrow()
                    .as_ref()
                    .unwrap()
                    .sm
                    .state()
                    .media
                    .as_ref()
                    .is_some_and(|m| !m.playing)
            }) {
                return Ok(());
            }
        }
        return Err("No external pause click received".into());
    }
    click_rect(g.play_hit, g.dpi_scale);
    check(|s| s.media.as_ref().is_some_and(|m| !m.playing), "pause")?;

    // Open Mode Grid via HeaderMode pill and pick Time (Focus).
    let g = geom();
    click_rect(g.header_mode_hit, g.dpi_scale);
    check(|s| s.mode_grid_open, "mode_grid_open")?;
    let g = geom();
    let time_idx = APP.with(|a| {
        a.borrow()
            .as_ref()
            .unwrap()
            .sm
            .state()
            .grid_modes
            .iter()
            .position(|m| *m == PanelMode::Focus)
            .expect("Focus mode registered in grid_modes")
    });
    click_rect(g.grid_cells[time_idx], g.dpi_scale);
    check(
        |s| s.active_tab == PanelTab::Time && !s.mode_grid_open,
        "time_tab",
    )?;

    let g = geom();
    click_rect(g.timer_plus, g.dpi_scale);
    click_rect(g.timer_toggle, g.dpi_scale);
    check(
        |s| s.timer.running && s.timer.configured_minutes() == 26,
        "timer",
    )?;

    let g = geom();
    click_rect(g.time_subtab_stopwatch, g.dpi_scale);
    let g = geom();
    click_rect(g.stopwatch_toggle, g.dpi_scale);
    check(|s| s.stopwatch.running, "stopwatch")?;

    // Switch to Device via Mode Grid.
    let g = geom();
    click_rect(g.header_mode_hit, g.dpi_scale);
    let g = geom();
    let dev_idx = APP.with(|a| {
        a.borrow()
            .as_ref()
            .unwrap()
            .sm
            .state()
            .grid_modes
            .iter()
            .position(|m| *m == PanelMode::Device)
            .expect("Device mode registered in grid_modes")
    });
    click_rect(g.grid_cells[dev_idx], g.dpi_scale);
    check(|s| s.active_tab == PanelTab::Device, "device")?;

    // Verify right-click directly on the island surface is ignored (no island context menu).
    let g = geom();
    send(
        WM_RBUTTONUP,
        g.local_body.center_x(),
        g.local_body.center_y(),
        g.dpi_scale,
    );
    check(
        |s| s.active_tab == PanelTab::Device && s.panel_open,
        "no_island_rclick_menu",
    )?;

    println!("overlay clicks passed");
    Ok(())
}
