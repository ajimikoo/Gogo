use super::*;
use crate::{
    platform::control_center::{Data, Error, RadioType, Reply, Request, Secret, Security, Worker},
    ui::control_center::{slider_percent, Action, Page, Panel, Style},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Completion {
    #[default]
    Stay,
    Joined,
    Paired,
}

#[derive(Default)]
pub(super) struct Host {
    pub(super) panel: Panel,
    visible: bool,
    worker: Option<Worker>,
    serial: u64,
    pending: Option<(u64, Page, Completion)>,
    initial: [Option<u64>; 3],
    password: Secret,
    pressed: Option<Action>,
    slider: Option<(Action, i32)>,
    wheel: i32,
}

impl Host {
    fn go(&mut self, page: Page) {
        self.panel.page = page;
        self.panel.scroll = 0;
        self.panel.hovered = None;
        self.panel.focused = None;
        self.panel.error = None;
        self.panel.busy = false;
        self.pressed = None;
        self.wheel = 0;
        self.password = Secret::default();
        self.panel.password_len = 0;
        if page != Page::Password {
            self.panel.network = None;
        }
        if !matches!(page, Page::Pair | Page::Connected) {
            self.panel.pairing = None;
        }
    }

    fn send(&mut self, request: Request) -> Option<u64> {
        let worker = self.worker.as_ref()?;
        self.serial = self.serial.wrapping_add(1);
        worker.request(self.serial, request).then_some(self.serial)
    }

    fn request(&mut self, request: Request, completion: Completion) {
        if let Some(serial) = self.send(request) {
            self.pending = Some((serial, self.panel.page, completion));
            self.panel.busy = true;
            self.panel.error = None;
        } else {
            self.panel.error = Some(Error::Unavailable);
        }
    }

    fn apply_reply(&mut self, reply: Reply) -> bool {
        let initial = self
            .initial
            .iter_mut()
            .find(|serial| **serial == Some(reply.serial));
        let completion = if let Some(serial) = initial {
            *serial = None;
            None
        } else if let Some((_, page, completion)) = self.pending.filter(|p| p.0 == reply.serial) {
            self.pending = None;
            (page == self.panel.page).then_some(completion)
        } else {
            return false;
        };
        if !self.visible {
            return false;
        }
        let initial = completion.is_none();
        if !initial {
            self.panel.busy = false;
            self.panel.error = reply.error;
        }
        if let Some(data) = reply.data {
            match data {
                Data::Power(power) => self.panel.power = power,
                Data::Wifi(wifi) => self.panel.wifi = wifi,
                Data::Audio(outputs) => self.panel.outputs = outputs,
                Data::Bluetooth(devices, true) => self.panel.nearby = devices,
                Data::Bluetooth(devices, false) => self.panel.bluetooth = devices,
            }
        }
        if reply.error.is_none() {
            match completion {
                Some(Completion::Joined) => self.go(Page::Wifi),
                Some(Completion::Paired) => self.go(Page::Connected),
                _ => {}
            }
        }
        true
    }
}

impl App {
    pub(super) fn center_visible(&self) -> bool {
        is_widget_panel_visible(self.sm.state(), PanelTab::ControlCenter)
    }

    pub(super) fn sync_center(&mut self) {
        let visible = self.center_visible();
        if self.control_center.visible == visible {
            return;
        }
        self.control_center.visible = visible;
        if !visible {
            if let Some(worker) = &self.control_center.worker {
                worker.invalidate();
            }
            self.control_center.go(Page::Home);
            self.control_center.initial = [None; 3];
            self.control_center.pending = None;
            self.control_center.slider = None;
            self.control_center.panel = Panel::default();
            self.sm.state_mut().control_center_height_dip =
                crate::core::layout::CONTROL_CENTER_HEIGHT_DIP;
            self.hand = false;
            if unsafe { GetCapture() } == self.hwnd {
                let _ = unsafe { ReleaseCapture() };
            }
            return;
        }
        self.control_center.go(Page::Home);
        self.sm.state_mut().control_center_height_dip = self.control_center.panel.height_dip();
        if let Some(services) = &self.services {
            services.device.refresh_power_and_brightness();
            services.device.refresh_audio_endpoint();
            services.device.refresh_wireless();
            if self.control_center.worker.is_none() {
                self.control_center.worker = Worker::start(|| post(CONTROL_CENTER));
            }
            self.control_center.initial = [
                self.control_center.send(Request::Power),
                self.control_center.send(Request::WifiStatus),
                self.control_center.send(Request::BluetoothList(false)),
            ];
        }
    }

    pub(super) fn center_message(&mut self) {
        let mut changed = false;
        while let Some(reply) = self
            .control_center
            .worker
            .as_ref()
            .and_then(|w| w.replies.try_recv().ok())
        {
            changed |= self.control_center.apply_reply(reply);
        }
        if changed {
            if let Some(services) = &self.services {
                services.device.refresh_audio_endpoint();
                services.device.refresh_wireless();
            }
            self.center_redraw();
        }
    }

    pub(super) fn center_power_changed(&mut self) {
        if self.center_visible()
            && !self.control_center.panel.busy
            && self.control_center.initial[0].is_none()
        {
            self.control_center.initial[0] = self.control_center.send(Request::Power);
        }
    }

    pub(super) fn center_capture_lost(&mut self) {
        self.control_center.pressed = None;
        self.control_center.slider = None;
        self.control_center.panel.brightness_preview = None;
    }

    fn center_redraw(&mut self) {
        self.sm.state_mut().control_center_height_dip = self.control_center.panel.height_dip();
        self.ui_content_dirty = true;
        self.draw();
    }

    fn center_page(&mut self, page: Page, refresh: bool) {
        self.control_center.go(page);
        if refresh {
            self.center_refresh();
        }
    }

    fn center_refresh(&mut self) {
        let request = match self.control_center.panel.page {
            Page::Wifi => Request::WifiScan,
            Page::Bluetooth => Request::BluetoothList(false),
            Page::Nearby => Request::BluetoothList(true),
            Page::Audio => Request::Audio,
            Page::Power => Request::Power,
            _ => return,
        };
        self.control_center.request(request, Completion::Stay);
    }

    fn center_action(&mut self, action: Action) {
        use Action::*;
        if self.control_center.panel.busy && !matches!(action, Back | Close | Picker) {
            return;
        }
        match action {
            Close => {
                self.dispatch(EscapePressed);
                return;
            }
            Back => {
                let page = self.control_center.panel.page.parent();
                self.center_page(page, false);
            }
            Picker => {
                self.dispatch(ToggleModeGrid);
                return;
            }
            Open(page) => self.center_page(page, true),
            Refresh | Scan => self.center_refresh(),
            Mute => self.dispatch(DeviceMuteToggleClicked),
            Disconnect => {
                if let Some((interface, _)) = &self.control_center.panel.wifi.connected {
                    self.control_center
                        .request(Request::WifiDisconnect(*interface), Completion::Stay);
                }
            }
            Radio(kind) => {
                let state = &self.sm.state().device;
                let current = match kind {
                    RadioType::Wifi => self.control_center.panel.wifi.radio.or(state.wifi),
                    RadioType::Bluetooth => state.bluetooth,
                };
                if let Some(current) = current {
                    self.control_center
                        .request(Request::Radio(kind, !current), Completion::Stay);
                }
            }
            Network(idx) => {
                if let Some(network) = self.control_center.panel.wifi.networks.get(idx).cloned() {
                    if !network.joinable {
                        return;
                    }
                    if network.saved || network.security == Security::Open {
                        self.control_center.request(
                            Request::WifiJoin(Box::new(network), Secret::default()),
                            Completion::Stay,
                        );
                    } else {
                        self.center_page(Page::Password, false);
                        self.control_center.panel.network = Some(network);
                        self.control_center.panel.focused = Some(Password);
                        self.center_focus_window();
                    }
                }
            }
            Password => {
                self.control_center.panel.focused = Some(Password);
                self.center_focus_window();
            }
            Join => {
                if let Some(network) = self.control_center.panel.network.clone() {
                    let password = std::mem::take(&mut self.control_center.password);
                    self.control_center.panel.password_len = 0;
                    self.control_center.request(
                        Request::WifiJoin(Box::new(network), password),
                        Completion::Joined,
                    );
                }
            }
            Paired(idx) => {
                if let Some(device) = self.control_center.panel.bluetooth.get(idx).cloned() {
                    self.control_center.request(
                        Request::BluetoothConnect(device.clone(), !device.connected),
                        Completion::Stay,
                    );
                }
            }
            Nearby(idx) => {
                if let Some(device) = self.control_center.panel.nearby.get(idx).cloned() {
                    self.center_page(Page::Pair, false);
                    self.control_center.panel.pairing = Some(device);
                }
            }
            Pair => {
                if let Some(device) = self.control_center.panel.pairing.clone() {
                    self.control_center
                        .request(Request::BluetoothPair(device), Completion::Paired);
                }
            }
            Output(idx) => {
                if let Some(output) = self.control_center.panel.outputs.get(idx) {
                    self.control_center
                        .request(Request::AudioSelect(output.id.clone()), Completion::Stay);
                }
            }
            Power(idx) => {
                if let Some(profile) = self.control_center.panel.power.profiles.get(idx) {
                    self.control_center
                        .request(Request::SelectPower(profile.choice), Completion::Stay);
                }
            }
            Brightness | Volume => {}
        }
        self.center_redraw();
    }

    fn center_focus_window(&self) {
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    fn center_slider(&mut self, action: Action, percent: i32) {
        let percent = percent.clamp(0, 100);
        let device = &self.sm.state().device;
        match action {
            Action::Volume if device.audio_available => {
                self.dispatch(DeviceVolumeRatio(percent as f32 / 100.))
            }
            Action::Brightness if device.brightness_supported => {
                if self.control_center.slider.is_some() {
                    self.control_center.panel.brightness_preview = Some(percent);
                }
                self.dispatch(DeviceAction(crate::core::model::DeviceAction::Brightness(
                    percent,
                )));
            }
            _ => {}
        }
    }

    pub(super) fn center_mouse(
        &mut self,
        message: u32,
        w: WPARAM,
        x: f32,
        y: f32,
        inside: bool,
        clickable: bool,
    ) -> bool {
        if !self.center_visible() {
            return false;
        }
        let state = self.sm.state();
        let view = self.control_center.panel.view(state);
        let action = (inside && clickable).then(|| view.hit(x, y)).flatten();
        self.hand = action.is_some();
        let slider = self.control_center.slider.map(|(action, _)| action);
        if let Some(slider) = slider {
            if matches!(message, WM_MOUSEMOVE | WM_LBUTTONUP) {
                if let Some(item) = view.items.iter().find(|item| item.action == Some(slider)) {
                    let percent = slider_percent(item.rect, x);
                    if self.control_center.slider != Some((slider, percent)) {
                        self.control_center.slider = Some((slider, percent));
                        self.center_slider(slider, percent);
                    }
                }
                if message == WM_LBUTTONUP {
                    self.center_capture_lost();
                    let _ = unsafe { ReleaseCapture() };
                }
                self.center_redraw();
                return true;
            }
        }
        match message {
            WM_MOUSEMOVE => {
                if self.control_center.panel.hovered != action {
                    self.control_center.panel.hovered = action;
                    self.center_redraw();
                }
            }
            WM_LBUTTONDOWN => {
                self.control_center.pressed = action;
                self.control_center.panel.focused = None;
                if let Some(action) = action {
                    self.center_focus_window();
                    if let Some(item) = view.items.iter().find(|item| item.action == Some(action)) {
                        if matches!(item.style, Style::Slider(_)) {
                            let percent = slider_percent(item.rect, x);
                            self.control_center.slider = Some((action, percent));
                            unsafe { SetCapture(self.hwnd) };
                            self.center_slider(action, percent);
                        }
                    }
                    self.center_redraw();
                }
            }
            WM_LBUTTONUP => {
                let pressed = self.control_center.pressed.take();
                if let Some(action) = action.filter(|action| Some(*action) == pressed) {
                    self.center_action(action);
                }
            }
            WM_MOUSEWHEEL if inside => {
                let delta = (w.0 >> 16) as i16 as i32;
                if let Some(action @ (Action::Volume | Action::Brightness)) = action {
                    let current = if action == Action::Volume {
                        state.device.volume_pct
                    } else {
                        self.control_center
                            .panel
                            .brightness_preview
                            .unwrap_or(state.device.brightness_pct)
                    };
                    self.center_slider(action, current + 2 * delta.signum());
                } else {
                    self.control_center.wheel += delta;
                    let steps = self.control_center.wheel / 120;
                    self.control_center.wheel %= 120;
                    if steps != 0 {
                        self.center_scroll(-steps, view.max_scroll);
                    }
                }
            }
            _ => (),
        }
        true
    }

    fn center_scroll(&mut self, delta: i32, limit: usize) {
        let start = self.control_center.panel.scroll as i32;
        self.control_center.panel.scroll = (start + delta).clamp(0, limit as i32) as usize;
        self.control_center.panel.hovered = None;
        self.control_center.panel.focused = None;
        if self.control_center.panel.scroll as i32 != start {
            self.center_redraw();
        }
    }

    pub(super) fn center_key(&mut self, key: VIRTUAL_KEY) -> bool {
        if !self.center_visible() {
            return false;
        }
        let state = self.sm.state();
        let view = self.control_center.panel.view(state);
        let focus = self.control_center.panel.focused.filter(|action| {
            view.items
                .iter()
                .any(|item| !item.disabled && item.action == Some(*action))
        });
        match key {
            VK_ESCAPE => {
                self.center_action(if view.page == Page::Home {
                    Action::Close
                } else {
                    Action::Back
                });
            }
            VK_TAB | VK_UP | VK_DOWN => {
                let reverse = key == VK_UP
                    || (key == VK_TAB && unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
                let controls: Vec<_> = view
                    .items
                    .iter()
                    .filter(|i| !i.disabled)
                    .filter_map(|i| i.action)
                    .collect();
                if !controls.is_empty() {
                    let idx = controls.iter().position(|a| Some(*a) == focus);
                    let idx = match idx {
                        Some(i) if reverse => (i + controls.len() - 1) % controls.len(),
                        Some(i) => (i + 1) % controls.len(),
                        None if reverse => controls.len() - 1,
                        None => 0,
                    };
                    self.control_center.panel.focused = Some(controls[idx]);
                    self.center_redraw();
                }
            }
            VK_PRIOR | VK_NEXT => {
                self.center_scroll(if key == VK_PRIOR { -4 } else { 4 }, view.max_scroll)
            }
            VK_RETURN if view.page == Page::Password && focus == Some(Action::Password) => {
                if self.control_center.panel.password_len >= 8 {
                    self.center_action(Action::Join);
                }
            }
            VK_RETURN | VK_SPACE if focus != Some(Action::Password) => {
                if let Some(action) = focus {
                    self.center_action(action);
                }
            }
            VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
                if let Some(action @ (Action::Brightness | Action::Volume)) = focus {
                    let value = if action == Action::Brightness {
                        state.device.brightness_pct
                    } else {
                        state.device.volume_pct
                    };
                    let adjusted = match key {
                        VK_HOME => 0,
                        VK_END => 100,
                        VK_LEFT => value - 2,
                        _ => value + 2,
                    };
                    self.center_slider(action, adjusted);
                }
            }
            _ => {}
        }
        true
    }

    pub(super) fn center_char(&mut self, unit: usize) -> bool {
        if !self.center_visible() || self.control_center.panel.page != Page::Password {
            return false;
        }
        let host = &mut self.control_center;
        if host.panel.focused == Some(Action::Password) && !host.panel.busy {
            match unit {
                8 => host.password.pop(),
                32..=126 if host.password.len() < 64 => host.password.push(unit as u16),
                _ => return true,
            }
            host.panel.password_len = host.password.len();
            self.center_redraw();
        }
        true
    }

    pub(super) fn center_pairing(&self) -> bool {
        self.center_visible()
            && self.control_center.panel.page == Page::Pair
            && self.control_center.panel.busy
    }

    pub(super) fn center_lost_focus(&mut self) {
        if self.control_center.panel.page == Page::Password && !self.control_center.panel.busy {
            self.control_center.password = Secret::default();
            self.control_center.panel.password_len = 0;
            self.center_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        platform::control_center::{BluetoothDevice, Network, Output, PowerChoice, Strength, Wifi},
        shell::geometry::WorkAreaDip,
        ui::control_center::Icon,
    };

    fn panels() -> (AppState, Panel) {
        let state = AppState {
            active_tab: PanelTab::ControlCenter,
            active_mode: PanelMode::ControlCenter,
            visual_state: VisualState::Expanded,
            panel_open: true,
            clock_text: "09:53".into(),
            today_date: "2026-12-21".into(),
            config: AppConfig {
                shape: OverlayShape::Capsule,
                scale: PanelScale::Standard,
                language: Language::En,
                reduced_motion: true,
                ..Default::default()
            },
            device: DeviceStatus {
                wifi: Some(true),
                bluetooth: Some(true),
                audio_available: true,
                output_name: "Studio headphones".into(),
                volume_pct: 45,
                brightness_supported: true,
                brightness_pct: 75,
                has_battery: true,
                battery_pct: 82,
                ..Default::default()
            },
            ..Default::default()
        };
        let network = Network::fixture("Guest House", Security::Wpa2, false);
        let device = BluetoothDevice::fixture("Wireless keyboard", false, false);
        let mut panel = Panel {
            wifi: Wifi {
                radio: Some(true),
                connected: Some((windows::core::GUID::zeroed(), "Studio Wi-Fi".into())),
                networks: vec![
                    Network::fixture("Library", Security::Wpa2, true),
                    network.clone(),
                ],
                has_list: true,
            },
            bluetooth: vec![BluetoothDevice::fixture("Studio headphones", true, true)],
            nearby: vec![device.clone()],
            outputs: vec![Output {
                id: "mock-output".into(),
                name: "Studio headphones".into(),
                active: true,
            }],
            network: Some(network),
            pairing: Some(device),
            ..Default::default()
        };
        panel.power.battery = Some(82);
        panel.power.remaining_minutes = Some(320);
        panel.power.saver = Some(false);
        let modes = [
            (Strength::Efficiency, false),
            (Strength::Balanced, true),
            (Strength::Performance, false),
        ];
        for (index, (strength, active)) in modes.into_iter().enumerate() {
            let choice = PowerChoice::Mode(windows::core::GUID::from_u128(index as u128));
            if active {
                panel.power.active = Some(choice);
            }
            panel
                .power
                .profiles
                .push(crate::platform::control_center::Profile {
                    choice,
                    strength,
                    name: String::new(),
                });
        }
        (state, panel)
    }

    #[test]
    fn home_projects_real_state_and_the_slider_hit_region_is_inline() {
        let (state, panel) = panels();
        let view = panel.view(&state);
        assert_eq!(view.hit(204., 137.), Some(Action::Brightness));
        assert_eq!(view.hit(26., 175.), Some(Action::Mute));
        assert_eq!(view.hit(204., 175.), Some(Action::Volume));
        let brightness = view
            .items
            .iter()
            .find(|item| item.icon == Some(Icon::Brightness))
            .unwrap();
        assert_eq!(brightness.style, Style::Slider(75));
        assert_eq!(slider_percent(brightness.rect, 58.), 0);
        assert_eq!(slider_percent(brightness.rect, 354.), 100);
        assert!(view.items.iter().any(|i| i.title == "82% · 5h 20m"));
        assert_eq!(view.height, 294.);
    }

    #[test]
    fn password_view_only_receives_a_mask_and_errors_expose_a_retry() {
        let (state, mut panel) = panels();
        panel.page = Page::Password;
        panel.password_len = 11;
        panel.error = Some(Error::Failed);
        let view = panel.view(&state);
        assert_eq!(view.height, 212.);
        assert_eq!(view.status_y, 128.);
        assert_eq!(view.hit(350., 173.), Some(Action::Join));
        assert_eq!(view.hit(60., 173.), Some(Action::Back));
        assert!(view.error);
        assert!(view.items.iter().any(|i| i.title == "•".repeat(11)));
        panel.busy = true;
        let connecting = panel.view(&state);
        assert_eq!(connecting.height, 126.);
        assert_eq!(connecting.hit(350., 76.), Some(Action::Back));
        assert_eq!(connecting.hit(350., 173.), None);
        assert!(connecting.status.is_empty());
    }

    #[test]
    fn adaptive_heights_align_hits_for_pair_timeout_connected_and_nearby() {
        let (state, mut panel) = panels();

        panel.page = Page::Nearby;
        assert_eq!(panel.nearby.len(), 1);
        let nearby = panel.view(&state);
        assert_eq!(nearby.height, 212.);
        assert_eq!(nearby.hit(100., 190.), Some(Action::Refresh));
        panel
            .nearby
            .push(BluetoothDevice::fixture("Mouse", false, false));
        assert_eq!(panel.view(&state).height, 212.);
        panel
            .nearby
            .push(BluetoothDevice::fixture("Speaker", true, false));
        let nearby_tall = panel.view(&state);
        assert_eq!(nearby_tall.height, 294.);
        assert_eq!(nearby_tall.hit(100., 272.), Some(Action::Refresh));

        panel.page = Page::Pair;
        panel.error = None;
        panel.busy = false;
        let pair = panel.view(&state);
        assert_eq!(pair.height, 212.);
        assert_eq!(pair.hit(350., 173.), Some(Action::Pair));
        assert_eq!(pair.hit(60., 173.), Some(Action::Back));

        panel.error = Some(Error::TimedOut);
        let timeout = panel.view(&state);
        assert_eq!(timeout.height, 168.);
        assert_eq!(timeout.hit(350., 129.), Some(Action::Pair));
        assert_eq!(timeout.hit(60., 129.), Some(Action::Back));
        assert!(timeout.status.is_empty());

        panel.error = None;
        panel.page = Page::Connected;
        let connected = panel.view(&state);
        assert_eq!(connected.height, 122.);
        assert_eq!(connected.hit(350., 76.), Some(Action::Back));
    }

    #[test]
    #[ignore = "requires a Windows composition device for native captures"]
    fn renders_control_center_fixture() {
        let (mut state, mut panel) = panels();
        let mut host = crate::render::Backend::new().unwrap();
        let directory =
            std::env::var_os("GOGO_CONTROL_CENTER_CAPTURE_DIR").map(std::path::PathBuf::from);
        for (name, page, busy, error) in [
            ("home", Page::Home, false, None),
            ("wifi", Page::Wifi, false, None),
            ("password", Page::Password, false, None),
            ("wifi-connecting", Page::Password, true, None),
            ("bluetooth", Page::Bluetooth, false, None),
            ("nearby", Page::Nearby, false, None),
            ("pair", Page::Pair, false, None),
            ("pair-timeout", Page::Pair, false, Some(Error::TimedOut)),
            ("connected", Page::Connected, false, None),
            ("audio", Page::Audio, false, None),
            ("power", Page::Power, false, None),
        ] {
            panel.page = page;
            panel.busy = busy;
            panel.error = error;
            state.control_center_height_dip = panel.height_dip();
            let g = crate::shell::geometry::compute_geometry_for_state(
                &state,
                WorkAreaDip::default(),
                1.,
            );
            host.set_canvas(g.surface_dip.width, g.surface_dip.height, g.dpi_scale)
                .unwrap();
            let mut ui = widgets::snapshot_with_target(&state, &g, &g, now());
            ui.control_center = Some(panel.view(&state));
            assert!(!ui.control_center.as_ref().unwrap().items.is_empty());
            host.apply(&ui);
            assert!(host.render_now(), "{name}");
            if let Some(directory) = &directory {
                crate::ui::snapshot::save_overlay_png(
                    &host,
                    &g,
                    &directory.join(format!("{name}.png")),
                )
                .unwrap();
            }
        }
    }
}
