use crate::{
    core::{
        layout::{
            CONTROL_CENTER_CONNECTED_HEIGHT_DIP, CONTROL_CENTER_CONNECTING_HEIGHT_DIP,
            CONTROL_CENTER_HEIGHT_DIP, CONTROL_CENTER_PASSWORD_HEIGHT_DIP,
            CONTROL_CENTER_TIMEOUT_HEIGHT_DIP,
        },
        model::{AppState, Language},
    },
    platform::control_center::{
        BluetoothDevice, Error, Network, Output, Power, RadioType, Security, Strength, Wifi,
    },
    ui::UiRect,
};

pub(crate) const LIST_ROWS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Home,
    Wifi,
    Password,
    Bluetooth,
    Nearby,
    Pair,
    Connected,
    Audio,
    Power,
}

impl Page {
    pub(crate) fn parent(self) -> Self {
        match self {
            Self::Password => Self::Wifi,
            Self::Pair => Self::Nearby,
            Self::Nearby | Self::Connected => Self::Bluetooth,
            _ => Self::Home,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    Back,
    Close,
    Picker,
    Wifi,
    Bluetooth,
    Audio,
    Volume,
    Muted,
    Brightness,
    Battery,
    Lock,
    Power,
    Headphones,
    Check,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Back,
    Close,
    Picker,
    Open(Page),
    Brightness,
    Volume,
    Mute,
    Scan,
    Disconnect,
    Radio(RadioType),
    Network(usize),
    Paired(usize),
    Nearby(usize),
    Pair,
    Password,
    Join,
    Output(usize),
    Power(usize),
    Refresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    Plain,
    Tile,
    Primary,
    Field,
    Slider(i32),
    Active,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item {
    pub rect: UiRect,
    pub icon: Option<Icon>,
    pub title: String,
    pub detail: String,
    pub end: String,
    pub style: Style,
    pub action: Option<Action>,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct View {
    pub title: String,
    pub summary: String,
    pub status: String,
    pub error: bool,
    pub items: Vec<Item>,
    pub hovered: Option<Action>,
    pub focused: Option<Action>,
    pub page: Page,
    pub max_scroll: usize,
    pub height: f32,
    pub status_y: f32,
}

impl View {
    pub(crate) fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.items.iter().rev().find_map(|item| {
            let r = item.rect;
            (!item.disabled && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h)
                .then_some(item.action)
                .flatten()
        })
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    pub page: Page,
    pub wifi: Wifi,
    pub bluetooth: Vec<BluetoothDevice>,
    pub nearby: Vec<BluetoothDevice>,
    pub outputs: Vec<Output>,
    pub power: Power,
    pub network: Option<Network>,
    pub pairing: Option<BluetoothDevice>,
    pub error: Option<Error>,
    pub busy: bool,
    pub scroll: usize,
    pub password_len: usize,
    pub brightness_preview: Option<i32>,
    pub hovered: Option<Action>,
    pub focused: Option<Action>,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> UiRect {
    UiRect { x, y, w, h }
}

pub(crate) fn slider_track(r: UiRect) -> UiRect {
    rect(r.x + 36., r.y + r.h / 2. - 4., r.w - 94., 8.)
}

pub(crate) fn slider_percent(r: UiRect, x: f32) -> i32 {
    let track = slider_track(r);
    (100. * ((x - track.x) / track.w).clamp(0., 1.)).round() as i32
}

fn item(r: UiRect, icon: impl Into<Option<Icon>>, title: impl Into<String>) -> Item {
    Item {
        rect: r,
        icon: icon.into(),
        title: title.into(),
        detail: String::new(),
        end: String::new(),
        style: Style::Plain,
        action: None,
        disabled: false,
    }
}

impl Item {
    fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }
    fn detail(mut self, text: impl Into<String>) -> Self {
        self.detail = text.into();
        self
    }
    fn end(mut self, text: impl Into<String>) -> Self {
        self.end = text.into();
        self
    }
    fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

type Tr = fn(&'static str, &'static str) -> &'static str;

fn tr(language: Language) -> Tr {
    if language == Language::Id {
        |_, id| id
    } else {
        |en, _| en
    }
}

fn name(value: &str, fallback: &'static str) -> String {
    let name: String = value
        .chars()
        .filter(|ch| {
            !ch.is_control() && !matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect();
    if name.trim().is_empty() {
        fallback.into()
    } else {
        name
    }
}

fn radio(status: Option<bool>, tr: Tr) -> &'static str {
    match status {
        Some(true) => tr("On", "Aktif"),
        Some(false) => tr("Off", "Nonaktif"),
        None => tr("Unavailable", "Tidak tersedia"),
    }
}

fn radio_action(status: Option<bool>, tr: Tr) -> &'static str {
    match status {
        Some(true) => tr("Turn off", "Matikan"),
        Some(false) => tr("Turn on", "Nyalakan"),
        None => tr("Unavailable", "Tidak tersedia"),
    }
}

fn strength(strength: Strength, custom: &str, tr: Tr) -> (&str, &'static str) {
    match strength {
        Strength::Efficiency => (
            tr("Best efficiency", "Efisiensi terbaik"),
            tr("Extend battery life", "Perpanjang daya baterai"),
        ),
        Strength::Balanced => (
            tr("Balanced", "Seimbang"),
            tr("Everyday performance", "Performa sehari-hari"),
        ),
        Strength::Performance => (
            tr("Best performance", "Performa terbaik"),
            tr("Prioritize responsiveness", "Utamakan respons cepat"),
        ),
        Strength::SaverPlan => (
            tr("Power saver plan", "Paket hemat daya"),
            tr("Reduce power use", "Kurangi penggunaan daya"),
        ),
        Strength::Custom => (custom, tr("Windows power plan", "Paket daya Windows")),
    }
}

fn error_text(error: Error, tr: Tr) -> &'static str {
    match error {
        Error::Unavailable => tr(
            "This control is unavailable.",
            "Kontrol ini tidak tersedia.",
        ),
        Error::Denied => tr("Windows denied access.", "Windows menolak akses."),
        Error::Location => tr(
            "Windows requires location access for Wi-Fi.",
            "Windows memerlukan akses lokasi untuk Wi-Fi.",
        ),
        Error::InvalidPassword => tr(
            "Enter a valid network password.",
            "Masukkan kata sandi jaringan yang valid.",
        ),
        Error::UnsupportedNetwork => tr(
            "This network requires a Windows profile.",
            "Jaringan ini memerlukan profil Windows.",
        ),
        Error::Canceled => tr("Canceled.", "Dibatalkan."),
        Error::TimedOut => tr("Timed out. Try again.", "Waktu habis. Coba lagi."),
        Error::Failed => tr(
            "Windows couldn’t complete the action. Try again.",
            "Windows gagal menyelesaikan tindakan. Coba lagi.",
        ),
    }
}

impl Panel {
    pub(crate) fn height_dip(&self) -> f32 {
        match self.page {
            Page::Password if self.busy => CONTROL_CENTER_CONNECTING_HEIGHT_DIP,
            Page::Password => CONTROL_CENTER_PASSWORD_HEIGHT_DIP,
            Page::Pair if self.error == Some(Error::TimedOut) => CONTROL_CENTER_TIMEOUT_HEIGHT_DIP,
            Page::Pair => CONTROL_CENTER_PASSWORD_HEIGHT_DIP,
            Page::Connected => CONTROL_CENTER_CONNECTED_HEIGHT_DIP,
            Page::Nearby
                if self.nearby.len() <= 2
                    && !(self.nearby.len() == 2 && (self.busy || self.error.is_some())) =>
            {
                CONTROL_CENTER_PASSWORD_HEIGHT_DIP
            }
            _ => CONTROL_CENTER_HEIGHT_DIP,
        }
    }

    pub(crate) fn view(&self, state: &AppState) -> View {
        let tr = tr(state.config.language);
        let height = self.height_dip();
        let status_y = match self.page {
            Page::Home => 274.,
            Page::Password => 128.,
            Page::Pair => 120.,
            _ => height - 56.,
        };
        let mut view = View {
            title: String::new(),
            summary: String::new(),
            status: String::new(),
            error: false,
            items: Vec::with_capacity(10),
            hovered: self.hovered,
            focused: self.focused,
            page: self.page,
            max_scroll: 0,
            height,
            status_y,
        };
        view.items
            .push(item(rect(384., 6., 32., 36.), Icon::Close, "").action(Action::Close));
        if self.page == Page::Home {
            self.home(&mut view, state, tr);
            return view;
        }
        view.items
            .push(item(rect(17., 6., 26., 36.), Icon::Back, "").action(Action::Back));
        match self.page {
            Page::Wifi => self.wifi(&mut view, state, tr),
            Page::Bluetooth | Page::Nearby => self.bluetooth(&mut view, state, tr),
            Page::Audio => self.audio(&mut view, state, tr),
            Page::Power => self.power(&mut view, tr),
            Page::Password => self.password(&mut view, tr),
            Page::Pair => self.pair(&mut view, tr),
            Page::Connected => self.connected(&mut view, tr),
            Page::Home => unreachable!(),
        }
        let inline_status = (self.page == Page::Password && self.busy)
            || (self.page == Page::Pair && self.error == Some(Error::TimedOut))
            || self.page == Page::Connected;
        if !inline_status {
            if let Some(error) = self.error {
                view.status = error_text(error, tr).into();
                view.error = true;
            } else if self.busy {
                view.status = tr("Waiting for Windows…", "Menunggu Windows…").into();
            }
        }
        view
    }

    fn battery(&self, state: &AppState, tr: Tr) -> String {
        let percent = self.power.battery.or_else(|| {
            state
                .device
                .has_battery
                .then_some(state.device.battery_pct.clamp(0, 100) as u8)
        });
        let Some(percent) = percent else {
            return tr("No battery reading", "Data baterai tidak tersedia").into();
        };
        if let Some(minutes) = self.power.remaining_minutes {
            let h = tr("h", "j");
            return if minutes >= 60 {
                format!("{percent}% · {}{h} {}m", minutes / 60, minutes % 60)
            } else {
                format!("{percent}% · {minutes}m")
            };
        }
        if self.power.charging || state.device.charging {
            format!("{percent}% · {}", tr("Charging", "Mengisi daya"))
        } else {
            format!("{percent}%")
        }
    }

    fn active_profile(&self, tr: Tr) -> &str {
        self.power
            .profiles
            .iter()
            .find(|p| Some(p.choice) == self.power.active)
            .map(|p| strength(p.strength, &p.name, tr).0)
            .unwrap_or_else(|| tr("Power mode", "Mode daya"))
    }

    fn home(&self, view: &mut View, state: &AppState, tr: Tr) {
        let device = &state.device;
        let id = state.config.language == Language::Id;
        use chrono::{Datelike, Local};
        let date = chrono::NaiveDate::parse_from_str(&state.today_date, "%Y-%m-%d")
            .unwrap_or_else(|_| Local::now().date_naive());
        let weekdays = if id {
            ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"]
        } else {
            ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        };
        let months = if id {
            [
                "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
            ]
        } else {
            [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ]
        };
        view.title.clone_from(&state.clock_text);
        let date = format!(
            "{}, {} {}",
            weekdays[date.weekday().num_days_from_monday() as usize],
            date.day(),
            months[date.month0() as usize]
        );
        view.items
            .push(item(rect(18., 6., 158., 36.), Icon::Picker, date).action(Action::Picker));
        let wifi = self
            .wifi
            .connected
            .as_ref()
            .map(|(_, ssid)| name(ssid, tr("Connected", "Terhubung")))
            .unwrap_or_else(|| radio(self.wifi.radio.or(device.wifi), tr).into());
        let bluetooth = self
            .bluetooth
            .iter()
            .find(|d| d.audio && d.connected)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| radio(device.bluetooth, tr).into());
        view.items.push(
            item(rect(22., 48., 188., 60.), Icon::Wifi, "Wi-Fi")
                .detail(wifi)
                .end("›")
                .style(Style::Tile)
                .action(Action::Open(Page::Wifi)),
        );
        view.items.push(
            item(rect(224., 48., 188., 60.), Icon::Bluetooth, "Bluetooth")
                .detail(bluetooth)
                .end("›")
                .style(Style::Tile)
                .action(Action::Open(Page::Bluetooth)),
        );
        for (y, icon, action, percent, supported) in [
            (
                120.,
                Icon::Brightness,
                Action::Brightness,
                self.brightness_preview.unwrap_or(device.brightness_pct),
                device.brightness_supported,
            ),
            (
                159.,
                if device.muted {
                    Icon::Muted
                } else {
                    Icon::Volume
                },
                Action::Volume,
                device.volume_pct,
                device.audio_available,
            ),
        ] {
            let label = if supported {
                format!("{percent}%")
            } else {
                "—".into()
            };
            view.items.push(
                item(rect(22., y, 390., 36.), icon, "")
                    .end(label)
                    .style(Style::Slider(if supported { percent } else { 0 }))
                    .action(action)
                    .disabled(!supported),
            );
        }
        // Volume glyph is an independent mute target; the rest of the row is the slider.
        view.items.push(
            item(rect(22., 159., 28., 36.), None, "")
                .action(Action::Mute)
                .disabled(!device.audio_available),
        );
        view.items.push(
            item(
                rect(22., 194., 390., 38.),
                Icon::Audio,
                name(&device.output_name, tr("Audio output", "Keluaran audio")),
            )
            .end("›")
            .action(Action::Open(Page::Audio)),
        );
        view.items.push(
            item(
                rect(22., 237., 390., 44.),
                Icon::Battery,
                self.battery(state, tr),
            )
            .end(format!("{}   ›", self.active_profile(tr)))
            .action(Action::Open(Page::Power)),
        );
        if self.error.is_some() {
            view.status = tr(
                "Some system controls are unavailable.",
                "Sebagian kontrol sistem tidak tersedia.",
            )
            .into();
        }
    }

    fn window(&self, view: &mut View, count: usize) -> std::ops::Range<usize> {
        view.max_scroll = count.saturating_sub(LIST_ROWS);
        let first = self.scroll.min(view.max_scroll);
        first..(first + LIST_ROWS).min(count)
    }

    fn list_row(&self, row: usize, icon: Icon, title: impl Into<String>) -> Item {
        item(rect(22., 77. + row as f32 * 44., 390., 42.), icon, title)
    }

    fn footer(&self, view: &mut View, label: &str, action: Action, right: bool, enabled: bool) {
        let x = if right { 224. } else { 22. };
        let y = view.height - 36.;
        view.items.push(
            item(rect(x, y, 188., 29.), None, label)
                .action(action)
                .disabled(self.busy || !enabled),
        );
    }

    fn wifi(&self, view: &mut View, state: &AppState, tr: Tr) {
        view.title = "Wi-Fi".into();
        let state = self.wifi.radio.or(state.device.wifi);
        view.summary = if let Some((_, ssid)) = &self.wifi.connected {
            name(ssid, tr("Connected", "Terhubung"))
        } else if state == Some(true) {
            tr("Not connected", "Belum terhubung").into()
        } else {
            radio(state, tr).into()
        };
        let disconnect = usize::from(self.wifi.connected.is_some());
        let count = self.wifi.networks.iter().filter(|n| !n.connected).count() + disconnect;
        let entries = self
            .wifi
            .networks
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.connected);
        let rows = self.window(view, count);
        if rows.start == 0 && disconnect != 0 {
            view.items.push(
                self.list_row(0, Icon::Wifi, &view.summary)
                    .detail(tr("Current network", "Jaringan saat ini"))
                    .end(tr("Disconnect", "Putuskan"))
                    .action(Action::Disconnect)
                    .disabled(self.busy),
            );
        }
        let skip = rows.start.saturating_sub(disconnect);
        let first_network_row = disconnect.saturating_sub(rows.start);
        for (row, (idx, network)) in (first_network_row..rows.len()).zip(entries.skip(skip)) {
            let kind = if network.saved {
                tr("Saved", "Tersimpan")
            } else {
                self.security(network.security, tr)
            };
            let signal = match network.signal {
                75.. => tr("Strong signal", "Sinyal kuat"),
                45.. => tr("Good signal", "Sinyal baik"),
                _ => tr("Weak signal", "Sinyal lemah"),
            };
            let end = if network.joinable {
                tr("Join", "Gabung")
            } else {
                tr("Needs profile", "Perlu profil")
            };
            view.items.push(
                self.list_row(
                    row,
                    if network.security == Security::Open || network.saved {
                        Icon::Wifi
                    } else {
                        Icon::Lock
                    },
                    name(&network.name, tr("Unnamed network", "Jaringan tanpa nama")),
                )
                .detail(format!("{kind} · {signal}"))
                .end(end)
                .action(Action::Network(idx))
                .disabled(self.busy || !network.joinable),
            );
        }
        if count == 0 && state == Some(true) && self.wifi.has_list && !self.busy {
            view.items.push(self.list_row(
                0,
                Icon::Wifi,
                tr("No networks found", "Jaringan tidak ditemukan"),
            ));
        }
        self.footer(
            view,
            if self.error.is_some() {
                tr("Retry scan", "Pindai ulang")
            } else {
                tr("Scan", "Pindai")
            },
            Action::Scan,
            false,
            state != Some(false),
        );
        self.footer(
            view,
            radio_action(state, tr),
            Action::Radio(RadioType::Wifi),
            true,
            state.is_some(),
        );
    }

    fn bluetooth(&self, view: &mut View, state: &AppState, tr: Tr) {
        let nearby = self.page == Page::Nearby;
        let devices = if nearby {
            &self.nearby
        } else {
            &self.bluetooth
        };
        view.title = if nearby {
            tr("Nearby devices", "Perangkat sekitar").into()
        } else {
            "Bluetooth".into()
        };
        view.summary = if nearby {
            tr(
                "Put your device in pairing mode.",
                "Masukkan perangkat ke mode penyandingan.",
            )
            .into()
        } else {
            devices
                .iter()
                .find(|d| d.audio && d.connected)
                .map(|d| d.name.clone())
                .unwrap_or_else(|| radio(state.device.bluetooth, tr).into())
        };
        for (row, idx) in self.window(view, devices.len()).enumerate() {
            let d = &devices[idx];
            let detail = if nearby {
                tr("Ready to pair", "Siap disandingkan")
            } else if d.connected {
                tr("Connected", "Terhubung")
            } else {
                tr("Paired", "Disandingkan")
            };
            let detail = if let Some(battery) = d.battery {
                format!("{detail} · {battery}%")
            } else {
                detail.into()
            };
            let end = if nearby {
                "›"
            } else if d.connected && d.can_switch {
                tr("Disconnect", "Putuskan")
            } else if d.can_switch {
                tr("Connect", "Hubungkan")
            } else {
                ""
            };
            view.items.push(
                self.list_row(
                    row,
                    if d.audio {
                        Icon::Headphones
                    } else {
                        Icon::Bluetooth
                    },
                    &d.name,
                )
                .detail(detail)
                .end(end)
                .action(if nearby {
                    Action::Nearby(idx)
                } else {
                    Action::Paired(idx)
                })
                .disabled(self.busy || (!nearby && !d.can_switch)),
            );
        }
        if devices.is_empty() && !self.busy && state.device.bluetooth == Some(true) {
            view.items.push(self.list_row(
                0,
                Icon::Bluetooth,
                if nearby {
                    tr("No devices found", "Perangkat tidak ditemukan")
                } else {
                    tr("No paired devices", "Belum ada perangkat tersanding")
                },
            ));
        }
        if nearby {
            self.footer(
                view,
                tr("Scan again", "Pindai lagi"),
                Action::Refresh,
                false,
                true,
            );
        } else {
            self.footer(
                view,
                tr("Find devices", "Cari perangkat"),
                Action::Open(Page::Nearby),
                false,
                state.device.bluetooth == Some(true),
            );
            self.footer(
                view,
                radio_action(state.device.bluetooth, tr),
                Action::Radio(RadioType::Bluetooth),
                true,
                state.device.bluetooth.is_some(),
            );
        }
    }

    fn audio(&self, view: &mut View, state: &AppState, tr: Tr) {
        view.title = tr("Audio output", "Keluaran audio").into();
        view.summary = name(
            &state.device.output_name,
            tr("No active audio output", "Tidak ada keluaran audio aktif"),
        );
        for (row, idx) in self.window(view, self.outputs.len()).enumerate() {
            let output = &self.outputs[idx];
            let title = name(&output.name, tr("Audio device", "Perangkat audio"));
            view.items.push(
                self.list_row(row, Icon::Audio, title)
                    .end(if output.active {
                        tr("Selected", "Dipilih")
                    } else {
                        tr("Select", "Pilih")
                    })
                    .style(if output.active {
                        Style::Active
                    } else {
                        Style::Plain
                    })
                    .action(Action::Output(idx))
                    .disabled(self.busy || output.active),
            );
        }
        self.footer(
            view,
            if state.device.muted {
                tr("Unmute", "Aktifkan suara")
            } else {
                tr("Mute", "Bisukan")
            },
            Action::Mute,
            false,
            state.device.audio_available,
        );
        self.footer(view, tr("Refresh", "Segarkan"), Action::Refresh, true, true);
    }

    fn power(&self, view: &mut View, tr: Tr) {
        view.title = tr("Power mode", "Mode daya").into();
        view.summary = self.active_profile(tr).into();
        for (row, idx) in self.window(view, self.power.profiles.len() + 1).enumerate() {
            if let Some(profile) = self.power.profiles.get(idx) {
                let (title, detail) = strength(profile.strength, &profile.name, tr);
                let active = self.power.active == Some(profile.choice);
                view.items.push(
                    self.list_row(row, Icon::Power, title)
                        .detail(detail)
                        .end(if active {
                            tr("Selected", "Dipilih")
                        } else {
                            tr("Select", "Pilih")
                        })
                        .style(if active { Style::Active } else { Style::Plain })
                        .action(Action::Power(idx))
                        .disabled(self.busy || active),
                );
            } else {
                let status = self
                    .power
                    .saver
                    .map_or(tr("Unavailable", "Tidak tersedia"), |on| {
                        radio(Some(on), tr)
                    });
                view.items.push(
                    self.list_row(row, Icon::Battery, tr("Energy saver", "Penghemat energi"))
                        .detail(tr("Managed by Windows", "Dikelola Windows"))
                        .end(status),
                );
            }
        }
        self.footer(view, tr("Refresh", "Segarkan"), Action::Refresh, true, true);
    }

    fn password(&self, view: &mut View, tr: Tr) {
        let Some(network) = &self.network else { return };
        view.title = name(&network.name, tr("Join Wi-Fi", "Gabung Wi-Fi"));
        if self.busy {
            view.items.push(
                item(
                    rect(22., 50., 256., 48.),
                    Icon::Wifi,
                    tr("Connecting…", "Menghubungkan…"),
                )
                .detail(tr(
                    "Checking network credentials",
                    "Memeriksa kredensial jaringan",
                )),
            );
            view.items.push(
                item(rect(290., 59., 122., 34.), None, tr("Cancel", "Batal"))
                    .style(Style::Primary)
                    .action(Action::Back),
            );
            return;
        }
        view.summary = self.security(network.security, tr).into();
        let text = if self.password_len > 0 {
            "•".repeat(self.password_len)
        } else {
            tr("Enter password", "Masukkan kata sandi").into()
        };
        view.items.push(
            item(rect(22., 84., 390., 40.), Icon::Lock, text)
                .style(Style::Field)
                .action(Action::Password)
                .disabled(self.busy),
        );
        view.items.push(
            item(rect(22., 156., 114., 34.), None, tr("Cancel", "Batal")).action(Action::Back),
        );
        view.items.push(
            item(rect(290., 156., 122., 34.), None, tr("Join", "Gabung"))
                .style(Style::Primary)
                .action(Action::Join)
                .disabled(self.busy || self.password_len < 8),
        );
    }

    fn pair(&self, view: &mut View, tr: Tr) {
        let Some(device) = &self.pairing else { return };
        if self.error == Some(Error::TimedOut) {
            view.title = tr("Pairing timed out", "Penyandingan habis waktu").into();
            view.items
                .push(item(rect(22., 51., 390., 22.), None, &device.name));
            view.items.push(item(
                rect(22., 77., 390., 22.),
                None,
                tr(
                    "Put the device back in pairing mode, then retry.",
                    "Masukkan kembali perangkat ke mode penyandingan, lalu coba lagi.",
                ),
            ));
            view.items.push(
                item(rect(22., 112., 114., 34.), None, tr("Cancel", "Batal")).action(Action::Back),
            );
            view.items.push(
                item(
                    rect(290., 112., 122., 34.),
                    None,
                    tr("Try again", "Coba lagi"),
                )
                .style(Style::Primary)
                .action(Action::Pair),
            );
            return;
        }
        view.title = tr("Pair device", "Sandingkan perangkat").into();
        view.items.push(
            item(
                rect(22., 60., 390., 48.),
                if device.audio {
                    Icon::Headphones
                } else {
                    Icon::Bluetooth
                },
                &device.name,
            )
            .detail(tr("Ready to pair", "Siap disandingkan")),
        );
        if !self.busy && self.error.is_none() {
            view.items.push(item(
                rect(22., 120., 390., 24.),
                None,
                tr(
                    "Windows will show any required confirmation.",
                    "Windows akan menampilkan konfirmasi jika diperlukan.",
                ),
            ));
        }
        view.items.push(
            item(rect(22., 156., 114., 34.), None, tr("Cancel", "Batal")).action(Action::Back),
        );
        view.items.push(
            item(
                rect(290., 156., 122., 34.),
                None,
                tr("Connect", "Hubungkan"),
            )
            .style(Style::Primary)
            .action(Action::Pair)
            .disabled(self.busy),
        );
    }

    fn connected(&self, view: &mut View, tr: Tr) {
        let Some(device) = &self.pairing else { return };
        view.title = tr("Device connected", "Perangkat terhubung").into();
        view.items.push(
            item(rect(22., 51., 256., 48.), Icon::Check, &device.name).detail(if device.audio {
                tr("Audio output ready", "Keluaran audio siap")
            } else {
                tr("Ready to use", "Siap digunakan")
            }),
        );
        view.items.push(
            item(rect(290., 59., 122., 34.), None, tr("Done", "Selesai"))
                .style(Style::Primary)
                .action(Action::Back),
        );
    }

    fn security(&self, security: Security, tr: Tr) -> &'static str {
        match security {
            Security::Open => tr("Open", "Terbuka"),
            Security::Wpa => "WPA Personal",
            Security::Wpa2 => "WPA2 Personal",
            Security::Wpa3 => "WPA3 Personal",
            Security::Other => tr("Secured", "Diamankan"),
        }
    }
}
