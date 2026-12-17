use super::*;
use HitZone::*;
use HitZone::{StopwatchReset, StopwatchToggle, TimerReset, TimerToggle};

fn controls(s: &AppState) -> Vec<(HitZone, RectDip)> {
    let mut zones = Vec::with_capacity(14);
    let mut add = |z, x, y, width, height| {
        zones.push((
            z,
            RectDip {
                x,
                y,
                width,
                height,
            },
        ))
    };
    add(TabMusic, 12., 2., 51., 28.);
    add(TabTime, 64., 2., 49., 28.);
    add(TabDevice, 114., 2., 68., 28.);
    add(HeaderPin, 325., 1., 28., 29.);
    add(HeaderSettings, 354., 1., 28., 29.);
    match s.active_tab {
        PanelTab::Music => {
            if let Some(m) = &s.media {
                let bottom = if s.lyrics_panel_open() { 244. } else { 182. };
                add(MusicLyric, 16., bottom - 43., 68., 34.);
                if m.can_prev {
                    add(Prev, 126., bottom - 43., 40., 36.);
                }
                if m.can_play_pause {
                    add(PlayPause, 175., bottom - 45., 42., 40.);
                }
                if m.can_next {
                    add(Next, 226., bottom - 43., 40., 36.);
                }
                if s.has_multi_sessions() {
                    add(SessionCycle, 306., bottom - 43., 70., 34.);
                }
                if m.can_seek && m.duration_sec > 0 {
                    add(SeekBar, 60., bottom - 73., 272., 26.);
                }
            }
        }
        PanelTab::Time => {
            add(TimeSubtabTimer, 16., 32., 92., 26.);
            add(TimeSubtabStopwatch, 112., 32., 92., 26.);
            if s.time_subtab_stopwatch {
                add(StopwatchToggle, 164., 94., 64., 28.);
                add(StopwatchReset, 324., 94., 52., 28.);
            } else if s.timer.finished {
                add(TimerReset, 108., 94., 82., 28.);
                add(TimerToggle, 202., 94., 82., 28.);
            } else {
                if !s.timer.running {
                    add(TimerMinus, 134., 94., 26., 28.);
                }
                add(TimerToggle, 164., 94., 64., 28.);
                if !s.timer.running {
                    add(TimerPlus, 230., 94., 26., 28.);
                }
                add(TimerReset, 324., 94., 52., 28.);
            }
        }
        PanelTab::Device if s.device.audio_available => {
            add(DeviceMute, 20., 37., 90., 28.);
            add(DeviceVolumeBar, 112., 38., 222., 26.);
        }
        _ => {}
    }
    zones
}

impl App {
    fn activate(&mut self, z: HitZone) {
        let event = match z {
            TabMusic => SelectTab(PanelTab::Music),
            TabTime => SelectTab(PanelTab::Time),
            TabDevice => SelectTab(PanelTab::Device),
            HeaderPin => TogglePinClicked,
            HeaderSettings => SettingsClicked,
            MusicLyric => ToggleLyricsClicked,
            SessionCycle => CycleMediaSession,
            PlayPause => PlayPauseClicked,
            Prev => PrevTrackClicked,
            Next => NextTrackClicked,
            DeviceMute => DeviceMuteToggleClicked,
            TimeSubtabTimer => TimeSelectStopwatch(false),
            TimeSubtabStopwatch => TimeSelectStopwatch(true),
            HitZone::TimerToggle => {
                if self.sm.state().timer.finished {
                    self.sm.handle_event(&AppEvent::TimerReset, now());
                }
                AppEvent::TimerToggle
            }
            HitZone::TimerReset => AppEvent::TimerReset,
            TimerMinus => TimerAddMinutes(-1),
            TimerPlus => TimerAddMinutes(1),
            HitZone::StopwatchToggle => AppEvent::StopwatchToggle,
            HitZone::StopwatchReset => AppEvent::StopwatchReset,
            _ => return,
        };
        self.dispatch(event);
    }
    pub(super) fn focus_rect(&self) -> RectDip {
        if self.focus == Outside {
            return RectDip::default();
        }
        controls(self.sm.state())
            .into_iter()
            .find(|(z, _)| *z == self.focus)
            .map(|(_, r)| r)
            .unwrap_or_default()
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
        let (x, y) = (x as f32 / g.dpi_scale, y as f32 / g.dpi_scale);
        let inside = point_in_surface_contour(&live, x, y);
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
        let f = (live.local_body.width / 392.).max(0.001);
        let x = (x - live.local_body.x) / f;
        let y = (y - live.local_body.y) / f;
        let zone = if inside
            && self
                .motion
                .controls_clickable(&g, t, self.sm.state().panel_open)
        {
            controls(self.sm.state())
                .into_iter()
                .find(|(_, r)| r.contains(x, y))
                .map_or(Body, |(z, _)| z)
        } else {
            Outside
        };
        self.hand = zone.is_control();
        match id {
            WM_MOUSEWHEEL => {
                let delta = (w.0 >> 16) as i16 as i32;
                if matches!(zone, DeviceMute | DeviceVolumeBar) {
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
            SeekBar => {
                let ev = SeekRatio(((x - 60.) / 272.).clamp(0., 1.));
                if id == WM_LBUTTONUP {
                    self.dispatch(ev);
                } else {
                    self.sm.handle_event(&ev, t);
                    self.draw();
                }
            }
            DeviceVolumeBar => self.dispatch(DeviceVolumeRatio(((x - 112.) / 222.).clamp(0., 1.))),
            z if id == WM_LBUTTONUP && z == zone => self.activate(z),
            _ => {}
        }
        if id == WM_LBUTTONUP && !inside {
            self.hover(false);
        }
    }
    fn key(&mut self, key: VIRTUAL_KEY) {
        let s = self.sm.state();
        match key {
            VK_ESCAPE => self.dispatch(EscapePressed),
            VK_TAB => {
                let order = controls(s);
                let reverse = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let n = order.len();
                let i = order.iter().position(|(z, _)| *z == self.focus);
                self.focus = order[if reverse {
                    (i.unwrap_or(0) + n - 1) % n
                } else {
                    (i.unwrap_or(n - 1) + 1) % n
                }]
                .0;
                self.draw();
            }
            VK_SPACE | VK_RETURN if self.focus.is_control() => self.activate(self.focus),
            VK_SPACE | VK_RETURN if s.active_tab == PanelTab::Music => {
                self.dispatch(PlayPauseClicked)
            }
            VK_LEFT | VK_RIGHT => {
                let dir = if key == VK_LEFT { -1 } else { 1 };
                match self.focus {
                    DeviceVolumeBar => self.dispatch(DeviceVolumeDelta(dir * 2)),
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
            VK_1 => self.activate(TabMusic),
            VK_2 => self.activate(TabTime),
            VK_3 => self.activate(TabDevice),
            VK_M => self.dispatch(CycleModeStep(1)),
            _ => {}
        }
    }
    fn timer(&mut self, id: usize) {
        if id >= self.timers.len() || self.timers[id] == 0 {
            return;
        }
        match id {
            FRAME | GUARD => {
                if id == FRAME {
                    self.arm(FRAME, None);
                    self.draw();
                }
                if self.collapsing || id == GUARD {
                    let (x, y) = cursor_pos();
                    let inside = self.inside(x, y);
                    if !self.sm.state().panel_pinned {
                        self.hover(inside);
                    }
                }
            }
            PLAYBACK => self.dispatch(PlaybackTick1s),
            WATCH => {
                self.draw();
            }
            _ => {
                self.arm(id, None);
                self.dispatch(match id {
                    CLOCK => clock(),
                    LYRIC => LyricTick,
                    _ => TickTimers,
                });
            }
        }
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
                        self.dispatch(SessionLockChanged(true))
                    }
                    (WM_POWERBROADCAST, PBT_APMSUSPEND) => self.dispatch(ScreenOffChanged(true)),
                    (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND)
                    | (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => {
                        self.suppress_until = now() + 1200;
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
    let send = |id, x: f32, y: f32| {
        let g = APP.with(|a| a.borrow().as_ref().unwrap().geometry());
        let px = ((g.local_body.x + x * g.metrics.width / 392.) * g.dpi_scale).round() as isize;
        let py = ((g.local_body.y + y * g.metrics.width / 392.) * g.dpi_scale).round() as isize;
        unsafe {
            SendMessageW(hwnd, id, Some(WPARAM(0)), Some(LPARAM(px | (py << 16))));
        }
    };
    let click = |x, y| {
        send(WM_LBUTTONDOWN, x, y);
        send(WM_LBUTTONUP, x, y);
    };
    let check = |condition: fn(&AppState) -> bool, name: &str| {
        if APP.with(|a| condition(a.borrow().as_ref().unwrap().sm.state())) {
            Ok(())
        } else {
            Err(format!("click failed: {name}"))
        }
    };
    send(WM_MOUSEMOVE, 196., 15.);
    check(|s| s.panel_open, "hover")?;
    click(196., 157.);
    check(|s| s.media.as_ref().is_some_and(|m| !m.playing), "pause")?;
    click(88., 15.);
    click(243., 108.);
    click(196., 108.);
    check(
        |s| s.timer.running && s.timer.configured_minutes() == 26,
        "timer",
    )?;
    click(156., 45.);
    click(196., 108.);
    check(|s| s.stopwatch.running, "stopwatch")?;
    click(146., 15.);
    check(|s| s.active_tab == PanelTab::Device, "device")?;
    println!("overlay clicks passed");
    Ok(())
}
