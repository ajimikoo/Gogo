use crate::model::AppLanguage;

#[derive(Debug, Clone, Copy)]
pub struct UiStrings {
    pub tab_music: &'static str,
    pub tab_time: &'static str,
    pub tab_device: &'static str,
    pub simulated_badge: &'static str,
    pub no_media_prompt: &'static str,
    pub m0_time_notice: &'static str,
    pub m0_device_notice: &'static str,
    pub hud_volume_label: &'static str,
    pub tray_toggle_panel: &'static str,
    pub tray_shape_notch: &'static str,
    pub tray_shape_capsule: &'static str,
    pub tray_hide_when_idle: &'static str,
    pub tray_scale_small: &'static str,
    pub tray_scale_standard: &'static str,
    pub tray_scale_large: &'static str,
    pub tray_sim_media_toggle: &'static str,
    pub tray_sim_play_pause: &'static str,
    pub tray_pause_display: &'static str,
    pub tray_exit: &'static str,
}

const ID_STRINGS: UiStrings = UiStrings {
    tab_music: "Musik",
    tab_time: "Waktu",
    tab_device: "Perangkat",
    simulated_badge: "Simulasi lokal",
    no_media_prompt: "Putar musik dari aplikasi favoritmu",
    m0_time_notice: "Timer & Stopwatch dijadwalkan untuk M3 (belum aktif di v0.0.1).",
    m0_device_notice: "Audio, baterai & kecerahan nyata masuk M2 (v0.0.1 menampilkan info layar saja).",
    hud_volume_label: "Volume (Simulasi)",
    tray_toggle_panel: "Buka / Tutup Panel",
    tray_shape_notch: "Bentuk: Notch (Bawaan)",
    tray_shape_capsule: "Bentuk: Capsule",
    tray_hide_when_idle: "Sembunyikan saat diam",
    tray_scale_small: "Ukuran: Kecil (90%)",
    tray_scale_standard: "Ukuran: Standar (100%)",
    tray_scale_large: "Ukuran: Besar (115%)",
    tray_sim_media_toggle: "Simulasi Lagu Lokal (Pasang)",
    tray_sim_play_pause: "Putar / Jeda Simulasi",
    tray_pause_display: "Jeda Tampilan",
    tray_exit: "Keluar",
};

const EN_STRINGS: UiStrings = UiStrings {
    tab_music: "Music",
    tab_time: "Time",
    tab_device: "Device",
    simulated_badge: "Local simulation",
    no_media_prompt: "Play music in your favorite app",
    m0_time_notice: "Timer & Stopwatch are scheduled for M3 (not active in v0.0.1).",
    m0_device_notice: "Live audio, battery & brightness land in M2 (v0.0.1 shows display info only).",
    hud_volume_label: "Volume (Simulated)",
    tray_toggle_panel: "Open / Close Panel",
    tray_shape_notch: "Shape: Notch (Default)",
    tray_shape_capsule: "Shape: Capsule",
    tray_hide_when_idle: "Hide when idle",
    tray_scale_small: "Size: Small (90%)",
    tray_scale_standard: "Size: Standard (100%)",
    tray_scale_large: "Size: Large (115%)",
    tray_sim_media_toggle: "Simulate Local Track (Pasang)",
    tray_sim_play_pause: "Play / Pause Simulation",
    tray_pause_display: "Pause Overlay",
    tray_exit: "Exit",
};

pub fn strings(lang: AppLanguage) -> &'static UiStrings {
    match lang {
        AppLanguage::Indonesian => &ID_STRINGS,
        AppLanguage::English => &EN_STRINGS,
    }
}
