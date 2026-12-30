use super::*;
use crate::shell::geometry::hit_test_local_dip_with;
use HitZone::*;

impl App {
    fn activate(&mut self, z: HitZone) {
        let Some(event) = zone_activation_event(z, self.sm.state()) else {
            return;
        };
        let resume = matches!(z, LyricLine(_))
            && self
                .sm
                .state()
                .media
                .as_ref()
                .is_some_and(|m| !m.playing && m.can_play_pause);
        self.dispatch(event);
        if resume {
            self.dispatch(PlayPauseClicked);
        }
    }

    pub(super) fn focus_rect(&self, g: &OverlayGeometry) -> RectDip {
        if self.focus == Outside {
            return RectDip::default();
        }
        focus_rect(g, self.sm.state(), self.focus).unwrap_or_default()
    }

    fn peek_bridge_active(&self) -> bool {
        let s = self.sm.state();
        s.fullscreen_peeked
            && !matches!(s.visual_state, VisualState::Hidden | VisualState::SmartPeek)
    }

    fn inside(&self, x: i32, y: i32) -> bool {
        let g = self.motion.live_contour_geometry(&self.geometry(), now());
        crate::core::layout::point_in_surface_contour_with_peek_bridge(
            &g,
            (x - g.surface_px.x) as f32 / g.dpi_scale,
            (y - g.surface_px.y) as f32 / g.dpi_scale,
            self.peek_bridge_active(),
        )
    }

    fn hover(&mut self, inside: bool) {
        if !inside {
            self.arm_shell(ShellTaskId::HoverOpen, None);
        }
        if self.pressed == Outside
            && (self.sm.state().hover_inside != inside
                || (!inside && self.sm.state().hovered_zone != Outside))
        {
            if inside {
                self.arm_shell(ShellTaskId::HoverOpen, None);
            }
            self.dispatch(PointerHoverChanged(inside));
        }
    }

    fn mouse(&mut self, id: u32, w: WPARAM, l: LPARAM) {
        let g = self.geometry();
        let mut x = l.0 as i16 as i32;
        let mut y = (l.0 >> 16) as i16 as i32;
        if matches!(id, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
            x -= g.surface_px.x;
            y -= g.surface_px.y;
        }
        let t = now();
        let live = self.motion.live_contour_geometry(&g, t);
        let (local_x, local_y) = (x as f32 / g.dpi_scale, y as f32 / g.dpi_scale);
        let inside = crate::core::layout::point_in_surface_contour_with_peek_bridge(
            &live,
            local_x,
            local_y,
            self.peek_bridge_active(),
        );
        if id == WM_MOUSEMOVE && !inside && !self.center_visible() {
            self.arm_shell(ShellTaskId::HoverOpen, None);
            self.hover(false);
            return;
        }
        if id == WM_MOUSEMOVE && inside && !self.sm.state().hover_inside {
            let s = self.sm.state();
            let is_smart_peek = s.visual_state == VisualState::SmartPeek;
            let is_click_mode = s.config.open_mode == IslandOpenMode::Click;
            let delay_ms = s.config.hover_open_delay_ms;
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tracking);
            }
            if is_click_mode {
                let show_hand = !s.panel_open
                    && matches!(
                        s.visual_state,
                        VisualState::Idle | VisualState::CompactMusic | VisualState::SmartPeek
                    );
                self.arm_shell(ShellTaskId::HoverOpen, None);
                self.hand = show_hand;
                self.hover(true);
            } else if is_smart_peek {
                // Peek immediately on entering the top trigger zone, then re-arm HoverOpen
                // so staying inside smoothly glides Smart Peek -> Compact -> Expanded.
                self.hover(true);
                let s = self.sm.state();
                if s.fullscreen_peeked && !s.panel_open && s.hover_inside {
                    if self.services.is_some() && delay_ms > 0 {
                        self.arm_shell(ShellTaskId::HoverOpen, Some(t + delay_ms as u64));
                    } else if delay_ms == 0 {
                        self.dispatch(PointerHoverChanged(true));
                    }
                }
            } else if s.fullscreen_peeked && !s.panel_open {
                // Re-entering a peeked island during the brief post-collapse retract window
                // cancels retract immediately and glides straight back to Expanded.
                self.hover(true);
            } else {
                let use_hover_delay = self.services.is_some() && !s.panel_open && delay_ms > 0;
                if use_hover_delay {
                    if self
                        .scheduler
                        .deadline_ms(TaskKey::Shell(ShellTaskId::HoverOpen))
                        .is_none()
                    {
                        self.arm_shell(ShellTaskId::HoverOpen, Some(t + delay_ms as u64));
                    }
                } else {
                    self.hover(true);
                }
            }
            if !self.sm.state().panel_open && self.sm.state().visual_state != VisualState::Hud {
                return;
            }
        }
        let s = self.sm.state();
        let clickable = self.motion.controls_clickable(&g, t, s.panel_open);
        if self.center_mouse(
            id,
            w,
            (local_x - g.local_body.x) / g.ui_scale,
            (local_y - g.local_body.y) / g.ui_scale,
            inside,
            clickable,
        ) {
            return;
        }
        let s = self.sm.state();
        let zone = hit_test_local_dip_with(
            &g,
            local_x,
            local_y,
            s.active_tab,
            s.has_multi_sessions(),
            s.inline_volume(),
            Some(&live),
            clickable,
            s.mode_grid_open,
            s.grid_modes.len() as i32,
            s.media.is_some(),
        );
        let prev_zone = s.hovered_zone;
        let click_compact_target = s.config.open_mode == IslandOpenMode::Click
            && !s.panel_open
            && inside
            && !zone.is_control()
            && matches!(
                s.visual_state,
                VisualState::Idle | VisualState::CompactMusic | VisualState::SmartPeek
            );
        self.hand = zone.is_control() || click_compact_target;
        let hovered_changed = id == WM_MOUSEMOVE && zone != prev_zone;
        if hovered_changed {
            self.dispatch(PointerZoneChanged(zone));
        }
        let s = self.sm.state();
        match id {
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL if !s.panel_open => return,
            WM_MOUSEWHEEL => {
                let delta = (w.0 >> 16) as i16 as i32;
                if zone == DeviceBrightness {
                    self.dispatch(DeviceAction(crate::core::model::DeviceAction::Brightness(
                        (s.device.brightness_pct + 2 * delta.signum()).clamp(0, 100),
                    )));
                } else if matches!(zone, DeviceMute | DeviceVolumeBar | MusicVolumeTrack) {
                    self.dispatch(DeviceVolumeDelta(
                        2 * delta.signum() * (delta.abs() / 120).max(1),
                    ));
                } else if !matches!(zone, Outside | SeekBar)
                    && delta.abs() >= 12
                    && t - self.last_wheel >= 240
                {
                    self.last_wheel = t;
                    self.picker_wheel(-delta.signum());
                }
                return;
            }
            WM_MOUSEHWHEEL => {
                let delta = (w.0 >> 16) as i16 as i32;
                if !matches!(zone, Outside | SeekBar)
                    && delta.abs() >= 10
                    && t - self.last_wheel >= 280
                {
                    self.last_wheel = t;
                    let step = delta.signum();
                    self.picker_wheel(step);
                }
                return;
            }
            WM_LBUTTONDOWN => {
                if zone.is_control() {
                    if zone.is_grid_cell_zone() {
                        let from = zone.grid_cell_index() as usize;
                        self.picker_drag = Some(PickerDrag {
                            from,
                            to: from,
                            start: t,
                            last: t,
                            x: local_x,
                            y: local_y,
                            tilt: 0.,
                            dragging: false,
                        });
                    }
                    self.pressed = zone;
                    self.is_scrubbing = matches!(zone, SeekBar | MusicVolumeTrack);
                    self.compact_press = false;
                    self.focus = Outside;
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                } else if click_compact_target {
                    self.compact_press = true;
                    self.pressed = Outside;
                    self.is_scrubbing = false;
                    self.focus = Outside;
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                    return;
                } else {
                    return;
                }
            }
            WM_LBUTTONUP if self.compact_press => {
                self.compact_press = false;
                self.is_scrubbing = false;
                unsafe {
                    if GetCapture() == self.hwnd {
                        let _ = ReleaseCapture();
                    }
                }
                if inside
                    && !self.sm.state().panel_open
                    && self.sm.state().config.open_mode == IslandOpenMode::Click
                {
                    self.dispatch(CompactClicked);
                } else if !inside {
                    self.hover(false);
                }
                return;
            }
            _ => {}
        }
        let mode_grid_open = self.sm.state().mode_grid_open;
        if let Some(mut drag) = self.picker_drag.take().filter(|_| mode_grid_open) {
            if id == WM_MOUSEMOVE {
                let dx = local_x - drag.x;
                drag.dragging |= t - drag.start >= 135 || dx.hypot(local_y - drag.y) > 6.;
                if drag.dragging {
                    let count = (g.visible_grid_count.max(0) as usize).min(g.grid_cells.len());
                    drag.to = (0..count)
                        .min_by(|&a, &b| {
                            (local_x - g.grid_cells[a].center_x())
                                .abs()
                                .total_cmp(&(local_x - g.grid_cells[b].center_x()).abs())
                        })
                        .unwrap_or(drag.from);
                    drag.tilt = (dx / (t - drag.last).max(1) as f32 * 5.).clamp(-9., 9.);
                    drag.x = local_x;
                    drag.y = local_y;
                    drag.last = t;
                }
            }
            if id != WM_LBUTTONUP {
                self.picker_drag = Some(drag);
                if drag.dragging {
                    self.draw();
                    return;
                }
            } else if drag.dragging {
                self.pressed = Outside;
                self.is_scrubbing = false;
                unsafe {
                    let _ = ReleaseCapture();
                }
                if inside {
                    self.dispatch(MoveWidget(drag.from, drag.to));
                } else {
                    self.hover(false);
                }
                self.draw();
                return;
            }
        }
        let pressed = self.pressed;
        if id == WM_LBUTTONUP {
            self.pressed = Outside;
            self.is_scrubbing = false;
            unsafe {
                if GetCapture() == self.hwnd {
                    let _ = ReleaseCapture();
                }
            }
        }
        match pressed {
            SeekBar | DeviceBrightness | DeviceVolumeBar | MusicVolumeTrack => {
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
        if matches!(id, WM_LBUTTONDOWN | WM_LBUTTONUP) && pressed.is_control() {
            self.draw();
        }
        if id == WM_LBUTTONUP && !inside {
            self.hover(false);
        }
    }

    fn picker_wheel(&mut self, step: i32) {
        let s = self.sm.state();
        if !s.mode_grid_open {
            self.dispatch(CycleModeStep(step));
        } else if unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 {
            let from = s.grid_focus_idx;
            let to = (from + step).clamp(0, s.grid_modes.len() as i32 - 1);
            self.sm.state_mut().grid_keyboard_focus = true;
            self.dispatch(MoveWidget(from as usize, to as usize));
        } else {
            self.dispatch(GridNavigate(step));
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) {
        if self.center_key(key) {
            return;
        }
        let g = self.geometry();
        let s = self.sm.state();
        match key {
            VK_ESCAPE => self.dispatch(EscapePressed),
            VK_HOME | VK_END if self.focus == SeekBar => {
                self.dispatch(SeekRatio(if key == VK_HOME { 0. } else { 1. }))
            }
            VK_TAB => {
                let reverse = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                self.focus = step_focus(&g, s, self.focus, reverse);
                self.sm.state_mut().grid_keyboard_focus = false;
                self.ui_content_dirty = true;
                self.draw();
            }
            VK_SPACE | VK_RETURN
                if self.focus.is_control() && focus_rect(&g, s, self.focus).is_some() =>
            {
                self.activate(self.focus)
            }
            VK_SPACE | VK_RETURN if s.mode_grid_open => self.dispatch(GridConfirmFocused),
            VK_LEFT | VK_RIGHT
                if s.mode_grid_open && unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 =>
            {
                let from = if self.focus.is_grid_cell_zone() {
                    self.focus.grid_cell_index()
                } else {
                    s.grid_focus_idx
                };
                let step = if key == VK_LEFT { -1 } else { 1 };
                let to = (from + step).clamp(0, s.grid_modes.len() as i32 - 1);
                self.focus = Outside;
                self.dispatch(MoveWidget(from as usize, to as usize));
                self.sm.state_mut().grid_keyboard_focus = true;
                self.draw();
            }
            VK_LEFT | VK_RIGHT if s.mode_grid_open => {
                self.focus = Outside;
                self.dispatch(GridNavigate(if key == VK_LEFT { -1 } else { 1 }))
            }
            VK_SPACE | VK_RETURN if s.timer.finished => self.dispatch(AppEvent::PomodoroContinue),
            VK_SPACE | VK_RETURN if s.active_tab == PanelTab::Time => {
                self.dispatch(AppEvent::TimerToggle)
            }
            VK_SPACE | VK_RETURN if s.active_tab == PanelTab::Music && s.media.is_some() => {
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
                TaskKey::Shell(ShellTaskId::HoverOpen) => {
                    let s = self.sm.state();
                    if s.config.open_mode != IslandOpenMode::Hover {
                        continue;
                    }
                    let (x, y) = cursor_pos();
                    if self.pressed == Outside
                        && self.inside(x, y)
                        && (!s.hover_inside || (s.fullscreen_peeked && !s.panel_open))
                    {
                        self.dispatch(PointerHoverChanged(true));
                    }
                }
                TaskKey::Shell(ShellTaskId::Clock) => {
                    self.dispatch(DateUpdated(current_date()));
                    self.dispatch(clock());
                }
                TaskKey::Shell(ShellTaskId::StateMachineDeadline) => self.dispatch(TickTimers),
                TaskKey::Shell(ShellTaskId::Recovery) => {
                    self.draw();
                }
                TaskKey::Shell(ShellTaskId::CompositorSettle) => {
                    self.overlay.compositor_settle_region();
                }
                TaskKey::Shell(ShellTaskId::PomodoroChime) => {
                    let s = self.sm.state();
                    if self.services.is_some() && s.timer.finished && self.chime_active {
                        play_pomodoro_chime(s.timer.mode == PomodoroMode::Break);
                        self.arm_shell(ShellTaskId::PomodoroChime, Some(t + 3_500));
                    } else {
                        self.chime_active = false;
                        self.arm_shell(ShellTaskId::PomodoroChime, None);
                    }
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
        self.dispatch(DateUpdated(current_date()));
        self.dispatch(clock());
        self.dispatch(SetHighContrast(high_contrast()));
        self.dispatch(SetSystemReducedMotion(is_system_reduced_motion_active()));
        self.sync_foreground_window_state();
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
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                self.mouse(id, w, l)
            }
            0x02a3 => {
                // Avoid dropping hover during Smart Peek bridge transitions if a
                // shrinking region fires a spurious WM_MOUSELEAVE while the cursor
                // is still inside the island or top-edge trigger bridge.
                if self.peek_bridge_active() {
                    let (x, y) = cursor_pos();
                    if self.inside(x, y) {
                        return None;
                    }
                }
                self.arm_shell(ShellTaskId::HoverOpen, None);
                self.hover(false);
            }
            WM_CAPTURECHANGED => {
                self.center_capture_lost();
                let active = self.pressed.is_control();
                self.pressed = Outside;
                self.is_scrubbing = false;
                self.compact_press = false;
                if self.picker_drag.take().is_some() || active {
                    self.draw();
                }
            }
            WM_SETCURSOR => unsafe {
                let cursor = if self.control_center.panel.hovered
                    == Some(crate::ui::control_center::Action::Password)
                {
                    IDC_IBEAM
                } else if self.hand {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                SetCursor(LoadCursorW(None, cursor).ok());
                return Some(1);
            },
            WM_TIMER => self.timer(w.0),
            WM_KEYDOWN => self.key(VIRTUAL_KEY(w.0 as u16)),
            WM_CHAR => {
                if self.center_char(w.0) {
                    return Some(0);
                }
                return None;
            }
            WM_KILLFOCUS if self.center_visible() => self.center_lost_focus(),
            WM_ACTIVATE if w.0 as u16 == 0 => {
                if self.sm.state().panel_pinned && !self.center_pairing() {
                    self.dispatch(ClickedOutside);
                }
            }
            WM_HOTKEY if w.0 == 1 => self.dispatch(SummonFromKeyboard),
            WM_HOTKEY if w.0 == 2 => self.dispatch(ToggleFullscreenPeek),
            WM_DPICHANGED | WM_DISPLAYCHANGE => {
                let _ = self.position();
                self.sync_foreground_window_state();
            }
            WM_TIMECHANGE => {
                self.system_update();
            }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
                self.overlay.invalidate_system_prefs();
                self.system_update();
                self.draw();
            }
            WM_POWERBROADCAST | WM_WTSSESSION_CHANGE => {
                if id == WM_POWERBROADCAST {
                    self.center_power_changed();
                }
                match (id, w.0 as u32) {
                    (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => {
                        self.arm_shell(ShellTaskId::HoverOpen, None);
                        self.frame_clock.suspend();
                        self.dispatch(SessionLockChanged(true));
                    }
                    (WM_POWERBROADCAST, PBT_APMSUSPEND) => {
                        self.arm_shell(ShellTaskId::HoverOpen, None);
                        self.frame_clock.suspend();
                        self.dispatch(ScreenOffChanged(true));
                    }
                    (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND)
                    | (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => {
                        self.caps_down = false;
                        self.caps_on = unsafe { GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 };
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
                            sys.device.refresh_wireless();
                            sys.device.refresh_power_and_brightness();
                        }
                        self.system_update();
                        self.maybe_auto_check_updates();
                    }
                    _ => {
                        if let Some(sys) = &self.services {
                            sys.device.refresh_power_and_brightness();
                        }
                    }
                }
                return Some(1);
            }
            CONTROL_CENTER => self.center_message(),
            FOREGROUND => self.sync_foreground_window_state(),
            FOREGROUND_ACTIVATED => {
                self.sync_foreground_window_state();
                self.overlay.repair_z_order();
            }
            OUTSIDE_CLICK => {
                let x = l.0 as i16 as i32;
                let y = (l.0 >> 16) as i16 as i32;
                let s = self.sm.state();
                if s.config.open_mode == IslandOpenMode::Click
                    && !self.center_pairing()
                    && !s.panel_pinned
                    && (s.panel_open || s.fullscreen_peeked)
                    && !self.inside(x, y)
                {
                    self.dispatch(ClickedOutside);
                }
            }
            SETTINGS => {
                for a in ACTIONS.with(|q| q.take()) {
                    match a {
                        SettingsAction::Close => {
                            if let Some(win) = &mut self.settings {
                                win.hide();
                            }
                        }
                        SettingsAction::SetStartupEnabled(enabled) => {
                            let _ = set_startup_enabled(enabled);
                            self.sync_settings_window();
                        }
                        SettingsAction::CheckUpdate => {
                            // Manual check from About NEVER installs, restarts, or opens a link.
                            if !matches!(
                                self.updater.status(),
                                UpdateStatus::Checking | UpdateStatus::Downloading { .. }
                            ) {
                                self.updater.check_now();
                                self.dispatch(RecordUpdateCheck(unix_now_sec()));
                            }
                            self.sync_settings_window();
                        }
                        SettingsAction::ApplyUpdate => {
                            match self.updater.status() {
                                UpdateStatus::Available(_) => self.updater.install_available(),
                                UpdateStatus::ReadOnlyDir { html_url, .. } => {
                                    let url_w = windows::core::HSTRING::from(html_url);
                                    unsafe {
                                        let _ = windows::Win32::UI::Shell::ShellExecuteW(
                                            Some(self.hwnd),
                                            w!("open"),
                                            &url_w,
                                            windows::core::PCWSTR::null(),
                                            windows::core::PCWSTR::null(),
                                            SW_SHOWNORMAL,
                                        );
                                    }
                                }
                                _ => {}
                            }
                            self.sync_settings_window();
                        }
                        SettingsAction::OpenRepo => {
                            let url_w = windows::core::HSTRING::from(
                                "https://github.com/ajimikoo/GogoIsland",
                            );
                            unsafe {
                                let _ = windows::Win32::UI::Shell::ShellExecuteW(
                                    Some(self.hwnd),
                                    w!("open"),
                                    &url_w,
                                    windows::core::PCWSTR::null(),
                                    windows::core::PCWSTR::null(),
                                    SW_SHOWNORMAL,
                                );
                            }
                        }
                        SettingsAction::OpenChangelog => {
                            let url_w = windows::core::HSTRING::from(
                                "https://github.com/ajimikoo/GogoIsland/blob/main/CHANGELOG.md",
                            );
                            unsafe {
                                let _ = windows::Win32::UI::Shell::ShellExecuteW(
                                    Some(self.hwnd),
                                    w!("open"),
                                    &url_w,
                                    windows::core::PCWSTR::null(),
                                    windows::core::PCWSTR::null(),
                                    SW_SHOWNORMAL,
                                );
                            }
                        }
                        SettingsAction::MarkChangelogSeen => {
                            self.dispatch(MarkChangelogSeen(env!("CARGO_PKG_VERSION").to_string()));
                            self.sync_settings_window();
                        }
                        other => {
                            if matches!(other, SettingsAction::ResetDefaults) {
                                let _ = set_startup_enabled(true);
                            }
                            if let Some(e) = widgets::setting_event(other, &self.sm.state().config)
                            {
                                self.dispatch(e);
                            }
                        }
                    }
                }
            }
            UPDATE => {
                let status = self.updater.status();
                if matches!(
                    status,
                    UpdateStatus::UpToDate { .. }
                        | UpdateStatus::Available(_)
                        | UpdateStatus::ReadOnlyDir { .. }
                ) {
                    let now_sec = unix_now_sec();
                    if now_sec.saturating_sub(self.sm.state().config.last_update_check_sec) >= 60 {
                        self.dispatch(RecordUpdateCheck(now_sec));
                    }
                }
                self.sync_tray();
                self.sync_settings_window();
                if matches!(status, UpdateStatus::ReadyToRestart { .. }) {
                    unsafe {
                        PostQuitMessage(0);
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
            WM_INPUT => {
                use windows::Win32::UI::Input::{
                    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTHEADER, RID_INPUT,
                    RIM_TYPEKEYBOARD,
                };
                let mut raw = RAWINPUT::default();
                let mut size = std::mem::size_of::<RAWINPUT>() as u32;
                // Inspect only the Caps Lock transition. No key history or text translation.
                unsafe {
                    let read = GetRawInputData(
                        HRAWINPUT(l.0 as _),
                        RID_INPUT,
                        Some((&raw mut raw).cast()),
                        &mut size,
                        std::mem::size_of::<RAWINPUTHEADER>() as u32,
                    );
                    if read != u32::MAX && raw.header.dwType == RIM_TYPEKEYBOARD.0 {
                        let vkey = raw.data.keyboard.VKey;
                        let down = raw.data.keyboard.Flags & 1 == 0;
                        if vkey == VK_CAPITAL.0 {
                            if down && !self.caps_down {
                                self.caps_on = !self.caps_on;
                                self.dispatch(CapsLock(self.caps_on));
                            }
                            self.caps_down = down;
                        } else if vkey == VK_ESCAPE.0 && down {
                            let s = self.sm.state();
                            let has_persistent_hud =
                                s.hud.as_ref().is_some_and(|h| h.expires_ms == u64::MAX);
                            if s.config.open_mode == IslandOpenMode::Click
                                && (s.panel_open || s.fullscreen_peeked)
                                && !has_persistent_hud
                            {
                                let fg = GetForegroundWindow();
                                let mut fg_pid = 0u32;
                                GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                                if fg_pid
                                    != windows::Win32::System::Threading::GetCurrentProcessId()
                                {
                                    self.dispatch(EscapePressed);
                                }
                            }
                        }
                    }
                }
                return None;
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
                    match cmd {
                        C::ShowPanel => self.dispatch(SummonFromKeyboard),
                        C::Settings => self.dispatch(SettingsClicked),
                        C::CheckUpdate => {
                            self.updater.check_now();
                            self.open_settings_tab(SettingsTab::About);
                        }
                        C::Quit => self.dispatch(TrayQuit),
                    }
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
    if g.state == VisualState::CompactMusic {
        for id in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            send(
                id,
                g.local_body.right() - 26. * g.ui_scale,
                g.local_body.center_y(),
                g.dpi_scale,
            );
        }
        check(
            |s| !s.panel_open && s.signal() == crate::core::model::Signal::Wave,
            "compact click leaves music playing",
        )?;
    }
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

    // Switch to Fokus via Gogo v2 footer switcher, then return to Musik.
    let g = geom();
    click_rect(g.footer_switcher[1], g.dpi_scale);
    check(
        |s| s.active_tab == PanelTab::Time && !s.mode_grid_open,
        "footer_switcher_focus",
    )?;
    let g = geom();
    click_rect(g.footer_switcher[0], g.dpi_scale);
    check(
        |s| s.active_tab == PanelTab::Music && !s.mode_grid_open,
        "footer_switcher_music",
    )?;

    // Open Mode Grid (legacy picker) and verify drag reorder + selection.
    APP.with(|a| {
        a.borrow_mut().as_mut().unwrap().dispatch(ToggleModeGrid);
    });
    check(|s| s.mode_grid_open, "mode_grid_open")?;
    let g = geom();
    // Exercise the production capture, preview and drop path, then restore the order.
    for (from, to) in [(0, 1), (1, 0)] {
        let cell = g.grid_cells[from];
        let dest = g.grid_cells[to];
        send(
            WM_LBUTTONDOWN,
            cell.center_x(),
            cell.center_y(),
            g.dpi_scale,
        );
        std::thread::sleep(std::time::Duration::from_millis(190));
        send(WM_MOUSEMOVE, dest.center_x(), dest.center_y(), g.dpi_scale);
        send(WM_LBUTTONUP, dest.center_x(), dest.center_y(), g.dpi_scale);
        if !APP.with(|a| {
            a.borrow().as_ref().unwrap().sm.state().config.widget_order[to] == PanelTab::Music
        }) {
            return Err("picker drag failed".into());
        }
    }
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
    click_rect(g.timer_display_rect, g.dpi_scale);
    let g = geom();
    click_rect(g.presets[2], g.dpi_scale);
    click_rect(g.timer_toggle, g.dpi_scale);
    check(
        |s| s.timer.running && s.timer.configured_minutes() == 90 && s.timer.break_minutes == 20,
        "timer",
    )?;

    let g = geom();
    click_rect(g.timer_reset, g.dpi_scale);
    let g = geom();
    click_rect(g.pomodoro_modes[1], g.dpi_scale);
    let g = geom();
    click_rect(g.timer_toggle, g.dpi_scale);
    check(
        |s| {
            s.timer.running
                && s.timer.mode == PomodoroMode::Break
                && s.timer.configured_minutes() == 20
        },
        "break",
    )?;

    check(
        |s| {
            s.grid_modes.len() == 3
                && s.grid_modes.contains(&PanelMode::Music)
                && s.grid_modes.contains(&PanelMode::Focus)
                && s.grid_modes.last() == Some(&PanelMode::ControlCenter)
                && !s.grid_modes.contains(&PanelMode::Device)
        },
        "three default widgets",
    )?;
    // Verify right-click directly on the island surface is ignored (no island context menu).
    let g = geom();
    send(
        WM_RBUTTONUP,
        g.local_body.center_x(),
        g.local_body.center_y(),
        g.dpi_scale,
    );
    check(
        |s| s.active_tab == PanelTab::Time && s.panel_open,
        "no_island_rclick_menu",
    )?;
    APP.with(|a| {
        a.borrow_mut().as_mut().unwrap().dispatch(ToggleModeGrid);
    });
    check(
        |s| s.mode_grid_open && s.grid_modes.len() == 3,
        "three enabled widgets",
    )?;
    let g = geom();
    click_rect(g.grid_cells[2], g.dpi_scale);
    check(
        |s| s.active_mode == PanelMode::ControlCenter,
        "open Control Center from picker",
    )?;
    let g = geom();
    click_rect(
        RectDip {
            x: g.local_body.x + 384. * g.ui_scale,
            y: g.local_body.y + 6. * g.ui_scale,
            width: 32. * g.ui_scale,
            height: 36. * g.ui_scale,
        },
        g.dpi_scale,
    );
    check(
        |s| !s.panel_open && s.active_tab == PanelTab::Time,
        "close Control Center",
    )?;
    APP.with(|a| {
        let mut a = a.borrow_mut();
        let app = a.as_mut().unwrap();
        app.dispatch(SummonFromKeyboard);
    });

    // Exercise both actions with real window messages and an elapsed timer.
    for primary in [true, false] {
        APP.with(|slot| {
            let mut slot = slot.borrow_mut();
            let app = slot.as_mut().unwrap();
            app.sm.state_mut().timer.remaining_ms = 0;
            app.dispatch(TickTimers);
        });
        check(
            |s| s.visual_state == VisualState::Hud && s.timer.finished,
            "persistent completion",
        )?;
        let g = geom();
        click_rect(g.done_actions[usize::from(primary)], g.dpi_scale);
        if primary {
            check(
                |s| s.timer.running && s.timer.mode == PomodoroMode::Focus,
                "start focus",
            )?;
        } else {
            check(
                |s| !s.timer.running && !s.timer.finished && s.timer.sessions_done == 1,
                "skip break",
            )?;
        }
    }

    println!("overlay clicks passed");
    Ok(())
}
