//! Laguna settings. Win32 owns input, focus and accessibility. Direct2D and
//! DirectWrite paint the window and native owner-drawn buttons in logical DIPs.
mod anim;
mod paint;
mod preview;
mod reset;
mod theme;
use anim::{Channel, ControlAnimState, HOVER_DURATION, SELECT_DURATION, TOGGLE_DURATION};
use paint::Renderer;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;
use theme::SettingsPalette;

use crate::core::changelog::{applicable_changelog_releases, ChangelogRelease, EMBEDDED_CHANGELOG};
use crate::core::model::{
    FullscreenStyle, IslandOpenMode, PanelMode, PanelTab, DEFAULT_PICKER_ORDER,
    HOVER_DELAY_PRESETS_MS,
};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};

use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, RedrawWindow, PAINTSTRUCT, RDW_ALLCHILDREN,
    RDW_INVALIDATE, RDW_NOERASE, RDW_UPDATENOW,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED, WC_BUTTONW,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VK_END, VK_ESCAPE, VK_HOME, VK_NEXT, VK_PRIOR, VK_RETURN, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::*;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const ANIM_TIMER_ID: usize = 0x5345_5441;
const ANIM_INTERVAL_MS: u32 = 16;
const SETTINGS_STYLE: WINDOW_STYLE = WINDOW_STYLE(
    WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_CLIPCHILDREN.0,
);
const SETTINGS_CLASS: PCWSTR = w!("GogoIslandSettings");
const SETTINGS_TITLE: PCWSTR = w!("Gogo Settings");

// Logical DIP layout (matching the Settings v2 canonical mockup in Gogo.figcraft).
const LOGICAL_WIDTH: f32 = 850.0;
const LOGICAL_HEIGHT: f32 = 720.0;
const SIDEBAR_WIDTH: f32 = 198.0;
const CONTENT_PAD_X: f32 = 26.0;
const CONTENT_X: f32 = SIDEBAR_WIDTH + CONTENT_PAD_X;
const CONTENT_W: f32 = LOGICAL_WIDTH - CONTENT_X - CONTENT_PAD_X;
const CARD_PAD_X: f32 = 14.0;
const INNER_X: f32 = CONTENT_X + CARD_PAD_X;
const INNER_W: f32 = CONTENT_W - CARD_PAD_X * 2.0;

const IDI_APP_ICON: usize = 101;
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

// Sidebar IDs
const ID_TAB_APPEARANCE: i32 = 3100;
const ID_TAB_WIDGET: i32 = 3101;
const ID_TAB_BEHAVIOR: i32 = 3102;
const ID_TAB_ABOUT: i32 = 3103;
const ID_BTN_RELEASE: i32 = 3110;

// Tab 0: Appearance
const ID_SKIN_OLED: i32 = 3201;
const ID_SKIN_PAPER: i32 = 3203;
const ID_CARD_NOTCH: i32 = 3212;
const ID_CARD_CAPSULE: i32 = 3205;
const ID_SCALE_70: i32 = 3213;
const ID_SCALE_80: i32 = 3214;
const ID_SCALE_90: i32 = 3206;
const ID_SCALE_100: i32 = 3207;
const ID_SCALE_120: i32 = 3208;
const ID_BTN_MONITOR: i32 = 3401;
const ID_LANG_ID: i32 = 3209;
const ID_LANG_EN: i32 = 3210;
const ID_CHK_REDUCED: i32 = 3211;

// Tab 1: Widgets
const ID_WROW_0_UP: i32 = 3301;
const ID_WROW_0_DN: i32 = 3302;
const ID_WROW_1_UP: i32 = 3303;
const ID_WROW_1_DN: i32 = 3304;
const ID_WROW_2_UP: i32 = 3305;
const ID_WROW_2_DN: i32 = 3306;
const ID_WROW_0_TOG: i32 = 3320;
const ID_WROW_1_TOG: i32 = 3321;
const ID_WROW_2_TOG: i32 = 3322;
const WROW_UP_IDS: [i32; 3] = [ID_WROW_0_UP, ID_WROW_1_UP, ID_WROW_2_UP];
const WROW_DN_IDS: [i32; 3] = [ID_WROW_0_DN, ID_WROW_1_DN, ID_WROW_2_DN];
const WROW_TOG_IDS: [i32; 3] = [ID_WROW_0_TOG, ID_WROW_1_TOG, ID_WROW_2_TOG];

const ID_CHK_LYRICS: i32 = 3310;
const ID_CHK_LYRICS_ONLINE: i32 = 3311;

// Tab 2: Behavior
const ID_OPEN_HOVER: i32 = 3412;
const ID_OPEN_CLICK: i32 = 3413;
const ID_HOVER_DELAY_FAST: i32 = 3415;
const ID_HOVER_DELAY_NORMAL: i32 = 3416;
const ID_HOVER_DELAY_SLOW: i32 = 3417;
const HOVER_DELAY_IDS: [i32; 3] = [
    ID_HOVER_DELAY_FAST,
    ID_HOVER_DELAY_NORMAL,
    ID_HOVER_DELAY_SLOW,
];
const ID_CHK_HIDE_IDLE: i32 = 3409;
const ID_CHK_HOTKEY: i32 = 3410;
const ID_CHK_QUIET_FOCUS: i32 = 3411;
const ID_CHK_AUTO_HIDE_FS: i32 = 3499;
const ID_CHK_AUTO_HIDE_MAX: i32 = 3414;
const ID_FS_SMART_PEEK: i32 = 3406;
const ID_FS_TOTAL_HIDE: i32 = 3407;
const ID_CHK_STARTUP: i32 = 3408;

// Tab 3: About
const ID_BTN_CHECK_UPDATE: i32 = 3502;
const ID_CHK_AUTO_UPDATE: i32 = 3503;
const ID_BTN_REPO: i32 = 3504;
const ID_CHANGELOG_HDR_0: i32 = 3510;
const ID_CHANGELOG_HDR_1: i32 = 3511;
const ID_CHANGELOG_HDR_2: i32 = 3512;
const ID_BTN_CHANGELOG: i32 = 3513;

const CHANGELOG_MAX_RELEASES: usize = 3;

// Sidebar action
const ID_BTN_RESET: i32 = 3601;
// Two curated opaque surface materials: OLED (0) and Warm Paper (2).
// Values are the real `AppConfig` SurfaceSkin indices (0=AppleOled, 2=WarmPaper).
const SKIN_SLOTS: [(i32, i32); 2] = [(ID_SKIN_OLED, 0), (ID_SKIN_PAPER, 2)];

/// Maps any hover open delay in milliseconds onto the 3 exposed segmented presets.
fn hover_delay_preset_index(delay_ms: u32) -> usize {
    if delay_ms <= 80 {
        0
    } else if delay_ms <= 150 {
        1
    } else {
        2
    }
}

const WIDGET_CARD_TOP: f32 = 98.0;
const WIDGET_ROW_H: f32 = 54.0;

#[derive(Clone, Copy, Debug)]
struct WidgetSectionLayout {
    card_height: f32,
    footnote_y: f32,
    lyrics_head_y: f32,
    lyrics_card_top: f32,
    lyrics_divider_y: f32,
    lyrics_online_title_y: f32,
    lyrics_online_sub_y: f32,
    lyrics_toggle_cy: f32,
    lyrics_online_toggle_cy: f32,
    content_height: f32,
}

fn widget_section_layout(row_count: usize) -> WidgetSectionLayout {
    let card_height = WIDGET_ROW_H * row_count as f32;
    let footnote_y = WIDGET_CARD_TOP + card_height + 8.0;
    let lyrics_head_y = footnote_y + 40.0;
    let lyrics_card_top = lyrics_head_y + 22.0;
    let lyrics_divider_y = lyrics_card_top + 46.0;
    let lyrics_online_title_y = lyrics_divider_y + 10.0;
    let lyrics_online_sub_y = lyrics_online_title_y + 18.0;
    WidgetSectionLayout {
        card_height,
        footnote_y,
        lyrics_head_y,
        lyrics_card_top,
        lyrics_divider_y,
        lyrics_online_title_y,
        lyrics_online_sub_y,
        lyrics_toggle_cy: lyrics_card_top + 23.0,
        lyrics_online_toggle_cy: lyrics_divider_y + 25.0,
        content_height: lyrics_card_top + 98.0 + 20.0,
    }
}

/// Maps legacy frosted indices (1=Frost Dark, 3=Frost Light) onto the two active cards.
fn normalized_skin_index(skin: i32) -> i32 {
    match skin {
        2 | 3 => 2,
        _ => 0,
    }
}
thread_local! {
    static PENDING_HOST: Cell<isize> = const { Cell::new(0) };
}

static CLASS_REGISTRATION: OnceLock<Result<(), String>> = OnceLock::new();
static ORIG_BTN_PROC: OnceLock<WNDPROC> = OnceLock::new();

/// Active settings sidebar tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance = 0,
    Widget = 1,
    Behavior = 2,
    About = 3,
}

/// Restrained semantic tone for the About update status readout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatusTone {
    #[default]
    Neutral,
    Success,
    Warning,
    Error,
}

/// User intent emitted by the settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    SetShape(i32),
    SetSkin(i32),
    SetWidgetOrder([PanelTab; 3]),
    MoveWidgetOrder(usize, usize),
    SetWidgetEnabled(PanelMode, bool),
    SetScale(i32),
    SetLanguage(i32),
    SetHideWhenIdle(bool),
    SetQuietFocusMode(bool),
    SetReducedMotion(bool),
    SetHotkeyEnabled(bool),
    SetLyricsEnabled(bool),
    SetLyricsOnlineEnabled(bool),
    SetMonitorDevice(String),
    SetOpenMode(IslandOpenMode),
    SetHoverOpenDelayMs(u32),
    SetAutoHideFullscreen(bool),
    SetAutoHideMaximized(bool),
    SetFullscreenStyle(FullscreenStyle),
    SetStartupEnabled(bool),
    SetAutoCheckUpdates(bool),
    /// Manual release check from About. Must never install, restart, or open a browser.
    CheckUpdate,
    /// Actionable About release button (native install/restart or open read-only release page).
    ApplyUpdate,
    /// Open the GogoIsland source repository in the default browser.
    OpenRepo,
    /// Open the full CHANGELOG.md on GitHub in the default browser.
    OpenChangelog,
    /// Persist the installed version as seen so the About "New" badge clears.
    MarkChangelogSeen,
    ResetDefaults,
    Close,
}

/// Localized strings displayed by the settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsLabels {
    pub title_text: String,
    pub tab_appearance: String,
    pub tab_widget: String,
    pub tab_behavior: String,
    pub tab_about: String,
    pub sec_skin: String,
    pub skin_oled: String,
    pub skin_paper: String,
    pub sec_shape: String,
    pub shape_notch: String,
    pub shape_notch_sub: String,
    pub shape_capsule: String,
    pub shape_capsule_sub: String,
    pub sec_display_motion: String,
    pub sec_display_motion_sub: String,
    pub row_scale: String,
    pub row_scale_sub: String,
    pub scale_90: String,
    pub scale_100: String,
    pub scale_120: String,
    pub row_language: String,
    pub row_language_sub: String,
    pub lang_id: String,
    pub lang_en: String,
    pub row_reduced_motion: String,
    pub row_reduced_motion_sub: String,
    pub sec_widget_order: String,
    pub widget_order_hint: String,
    pub sec_lyrics: String,
    pub sec_lyrics_sub: String,
    pub row_lyrics_default: String,
    pub row_lyrics_default_sub: String,
    pub row_lyrics_online: String,
    pub row_lyrics_online_sub: String,
    pub sec_interaction: String,
    pub sec_interaction_sub: String,
    pub sec_monitor: String,
    pub sec_monitor_sub: String,
    pub monitor_auto: String,
    pub row_open_mode: String,
    pub row_open_mode_sub: String,
    pub open_mode_hover: String,
    pub open_mode_click: String,
    pub sec_focus_fullscreen: String,
    pub sec_focus_fullscreen_sub: String,
    pub row_auto_hide_fs: String,
    pub row_auto_hide_fs_sub: String,
    pub row_auto_hide_max: String,
    pub row_auto_hide_max_sub: String,
    pub row_fs_style: String,
    pub fs_smart_peek: String,
    pub fs_smart_peek_sub: String,
    pub fs_total_hide: String,
    pub fs_total_hide_sub: String,
    pub sec_system: String,
    pub row_startup: String,
    pub row_startup_sub: String,
    pub row_hide_idle: String,
    pub row_hide_idle_sub: String,
    pub row_hotkey: String,
    pub row_hotkey_sub: String,
    pub row_quiet_focus: String,
    pub row_quiet_focus_sub: String,
    pub about_desc: String,
    pub sec_updates: String,
    pub about_check_update: String,
    pub about_auto_check_update: String,
    pub about_auto_check_update_sub: String,
    pub about_update_title: String,
    pub sec_project_license: String,
    pub about_repo_label: String,
    pub about_repo_sub: String,
    pub about_license_label: String,
    pub about_license_sub: String,
    pub sec_whats_new: String,
    pub sec_whats_new_sub: String,
    pub whats_new_installed: String,
    pub whats_new_view_full: String,
    pub whats_new_no_preview: String,
    pub reset_button: String,
    pub close_button: String,
}

impl SettingsLabels {
    pub fn from_language(lang_code: i32) -> Self {
        if lang_code == 1 {
            Self {
                title_text: "Gogo Settings".into(),
                tab_appearance: "Appearance".into(),
                tab_widget: "Widgets".into(),
                tab_behavior: "Behavior".into(),
                tab_about: "About".into(),
                sec_skin: "Island Surface".into(),
                skin_oled: "OLED".into(),
                skin_paper: "Warm Paper".into(),
                sec_shape: "Island Shape".into(),
                shape_notch: "Notch".into(),
                shape_notch_sub: "Flush with the top edge".into(),
                shape_capsule: "Capsule".into(),
                shape_capsule_sub: "Floats below the edge".into(),
                sec_display_motion: "Display & Motion".into(),
                sec_display_motion_sub: "Scale, target screen, language, and animation preference."
                    .into(),
                row_scale: "Scale".into(),
                row_scale_sub: "Adjust overall island size on this monitor".into(),
                scale_90: "90%".into(),
                scale_100: "100%".into(),
                scale_120: "120%".into(),
                row_language: "Language".into(),
                row_language_sub: "Interface & settings language".into(),
                lang_id: "Indonesia".into(),
                lang_en: "English".into(),
                row_reduced_motion: "Reduce motion".into(),
                row_reduced_motion_sub: "Disable spring bounce & smooth transitions".into(),
                sec_widget_order: "Active Widget Order".into(),
                widget_order_hint: "Synced 2-way with the Expanded Widget Picker.".into(),
                sec_lyrics: "Music Lyrics".into(),
                sec_lyrics_sub: "Display synced lyrics alongside active media controls.".into(),
                row_lyrics_default: "Lyrics".into(),
                row_lyrics_default_sub: "Open Music Lyrics panel by default when expanded".into(),
                row_lyrics_online: "Online lyrics (lrclib.net)".into(),
                row_lyrics_online_sub: "Lookup when local embedded lyrics are unavailable".into(),
                sec_interaction: "Interaction".into(),
                sec_interaction_sub: "Choose how the island opens and responds to idle time.".into(),
                sec_monitor: "Monitor".into(),
                sec_monitor_sub: "Choose which display hosts the island".into(),
                monitor_auto: "Auto (Primary)".into(),
                row_open_mode: "Open island".into(),
                row_open_mode_sub: "Expand on pointer hover or only when clicked".into(),
                open_mode_hover: "Hover".into(),
                open_mode_click: "Click".into(),
                sec_focus_fullscreen: "Visibility".into(),
                sec_focus_fullscreen_sub: "Hide or quiet the island during focus, fullscreen, or maximized windows.".into(),
                row_auto_hide_fs: "Hide in fullscreen".into(),
                row_auto_hide_fs_sub: "Step aside automatically for fullscreen videos & games".into(),
                row_auto_hide_max: "Hide when maximized".into(),
                row_auto_hide_max_sub: "Step aside for maximized windows on the island monitor".into(),
                row_fs_style: "Hide style".into(),
                fs_smart_peek: "Smart Peek".into(),
                fs_smart_peek_sub: "Thin top edge handle · hover or click to peek".into(),
                fs_total_hide: "Total Hide".into(),
                fs_total_hide_sub: "0px hidden · press Alt + G to peek".into(),
                sec_system: "System".into(),
                row_startup: "Start with Windows".into(),
                row_startup_sub: "Launch Gogo quietly in the tray when you sign in".into(),
                row_hide_idle: "Hide when idle".into(),
                row_hide_idle_sub: "Tuck the island away when no media or timer is active".into(),
                row_hotkey: "Global hotkey (Alt + Shift + I)".into(),
                row_hotkey_sub: "Toggle peek or open the island from any app".into(),
                row_quiet_focus: "Quiet during Focus".into(),
                row_quiet_focus_sub: "Suppress non-urgent HUDs while Focus timer runs".into(),
                about_desc: "A focus companion & quick controls on top of Windows for daily study and productivity.".into(),
                sec_updates: "Updates".into(),
                about_check_update: "Check for Updates".into(),
                about_auto_check_update: "Auto-check every 24h".into(),
                about_auto_check_update_sub: "Check quietly when a newer version is published".into(),
                about_update_title: "Check for updates".into(),
                sec_project_license: "Project & License".into(),
                about_repo_label: "Source repository".into(),
                about_repo_sub: "Releases, changelog, and issue tracker".into(),
                about_license_label: "License".into(),
                about_license_sub: "GNU General Public License v3.0 only".into(),
                sec_whats_new: "What's New".into(),
                sec_whats_new_sub: "Installed release notes & recent updates".into(),
                whats_new_installed: "Installed".into(),
                whats_new_view_full: "View full changelog".into(),
                whats_new_no_preview: "No release notes were provided for this update.".into(),
                reset_button: "Reset Defaults".into(),
                close_button: "Close".into(),
            }
        } else {
            Self {
                title_text: "Pengaturan Gogo".into(),
                tab_appearance: "Tampilan".into(),
                tab_widget: "Widget".into(),
                tab_behavior: "Perilaku".into(),
                tab_about: "Tentang".into(),
                sec_skin: "Permukaan Island".into(),
                skin_oled: "OLED".into(),
                skin_paper: "Warm Paper".into(),
                sec_shape: "Bentuk Island".into(),
                shape_notch: "Notch".into(),
                shape_notch_sub: "Rata dengan tepi atas".into(),
                shape_capsule: "Capsule".into(),
                shape_capsule_sub: "Melayang di bawah tepi".into(),
                sec_display_motion: "Tampilan & Gerakan".into(),
                sec_display_motion_sub: "Skala, layar target, bahasa, dan preferensi animasi."
                    .into(),
                row_scale: "Skala".into(),
                row_scale_sub: "Sesuaikan ukuran island di monitor ini".into(),
                scale_90: "90%".into(),
                scale_100: "100%".into(),
                scale_120: "120%".into(),
                row_language: "Bahasa".into(),
                row_language_sub: "Bahasa antarmuka & pengaturan".into(),
                lang_id: "Indonesia".into(),
                lang_en: "English".into(),
                row_reduced_motion: "Kurangi gerakan".into(),
                row_reduced_motion_sub: "Matikan efek pegas & transisi halus".into(),
                sec_widget_order: "Urutan Widget Aktif".into(),
                widget_order_hint: "Tersinkron 2 arah dengan Widget Picker di panel Expanded."
                    .into(),
                sec_lyrics: "Lirik Musik".into(),
                sec_lyrics_sub: "Tampilkan lirik tersinkron bersama kontrol media aktif.".into(),
                row_lyrics_default: "Lirik".into(),
                row_lyrics_default_sub: "Buka panel lirik musik secara bawaan saat diperluas"
                    .into(),
                row_lyrics_online: "Lirik daring (lrclib.net)".into(),
                row_lyrics_online_sub: "Cari saat lirik lokal tidak tersedia".into(),
                sec_interaction: "Interaksi".into(),
                sec_interaction_sub: "Pilih cara island terbuka dan merespons saat diam."
                    .into(),
                sec_monitor: "Monitor".into(),
                sec_monitor_sub: "Pilih layar tempat island ditampilkan".into(),
                monitor_auto: "Otomatis (Utama)".into(),
                row_open_mode: "Buka island".into(),
                row_open_mode_sub: "Perluas saat hover kursor atau hanya saat diklik".into(),
                open_mode_hover: "Hover".into(),
                open_mode_click: "Klik".into(),
                sec_focus_fullscreen: "Visibilitas".into(),
                sec_focus_fullscreen_sub:
                    "Sembunyikan atau tenangkan island saat fokus, layar penuh, atau jendela dimaksimalkan.".into(),
                row_auto_hide_fs: "Sembunyikan saat layar penuh".into(),
                row_auto_hide_fs_sub: "Menyingkir otomatis saat video & game layar penuh".into(),
                row_auto_hide_max: "Sembunyikan saat dimaksimalkan".into(),
                row_auto_hide_max_sub: "Menyingkir untuk jendela maksimal di monitor island".into(),
                row_fs_style: "Gaya sembunyi".into(),
                fs_smart_peek: "Smart Peek".into(),
                fs_smart_peek_sub: "Garis tipis di tepi atas · hover atau klik untuk mengintip"
                    .into(),
                fs_total_hide: "Sembunyi Total".into(),
                fs_total_hide_sub: "0px tersembunyi · tekan Alt + G untuk mengintip".into(),
                sec_system: "Sistem".into(),
                row_startup: "Mulai saat Windows menyala".into(),
                row_startup_sub: "Jalankan Gogo di tray saat masuk Windows".into(),
                row_hide_idle: "Sembunyikan saat diam".into(),
                row_hide_idle_sub: "Sembunyikan island saat tidak ada media atau timer aktif"
                    .into(),
                row_hotkey: "Pintasan global (Alt + Shift + I)".into(),
                row_hotkey_sub: "Buka atau intip island dari aplikasi mana saja".into(),
                row_quiet_focus: "Hening saat Fokus".into(),
                row_quiet_focus_sub: "Sembunyikan HUD ringan saat timer Fokus berjalan".into(),
                about_desc: "Teman fokus & kontrol cepat di atas layar Windows untuk belajar dan produktivitas harian.".into(),
                sec_updates: "Pembaruan".into(),
                about_check_update: "Cek pembaruan".into(),
                about_auto_check_update: "Cek otomatis setiap 24 jam".into(),
                about_auto_check_update_sub: "Periksa secara senyap saat versi baru tersedia".into(),
                about_update_title: "Periksa pembaruan".into(),
                sec_project_license: "Proyek & Lisensi".into(),
                about_repo_label: "Repositori sumber".into(),
                about_repo_sub: "Rilis, catatan perubahan, dan pelacak isu".into(),
                about_license_label: "Lisensi".into(),
                about_license_sub: "GNU General Public License v3.0 only".into(),
                sec_whats_new: "Yang Baru".into(),
                sec_whats_new_sub: "Catatan rilis terpasang & pembaruan terbaru".into(),
                whats_new_installed: "Terpasang".into(),
                whats_new_view_full: "Lihat changelog lengkap".into(),
                whats_new_no_preview: "Tidak ada catatan rilis untuk pembaruan ini.".into(),
                reset_button: "Reset Default".into(),
                close_button: "Tutup".into(),
            }
        }
    }
}

/// Snapshot of user settings applied to the settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsState {
    pub shape: i32,
    pub skin: i32,
    pub widget_order: [PanelTab; 3],
    pub picker_order: Vec<PanelMode>,
    pub disabled_widgets: Vec<PanelMode>,
    pub scale: i32,
    pub language: i32,
    pub hide_when_idle: bool,
    pub quiet_focus_mode: bool,
    pub reduced_motion: bool,
    pub hotkey_enabled: bool,
    pub lyrics_enabled: bool,
    pub lyrics_online_enabled: bool,
    pub monitor_device: String,
    pub monitors: Vec<(String, String)>,
    pub open_mode: IslandOpenMode,
    pub hover_open_delay_ms: u32,
    pub auto_hide_fullscreen: bool,
    pub auto_hide_maximized: bool,
    pub fullscreen_style: FullscreenStyle,
    pub startup_enabled: bool,
    pub auto_check_updates: bool,
    pub update_status_text: String,
    pub update_status_tone: UpdateStatusTone,
    pub update_button_text: String,
    pub update_button_enabled: bool,
    pub sidebar_update_text: String,
    pub sidebar_update_enabled: bool,
    pub has_new_changelog: bool,
    pub available_update_version: Option<String>,
    pub available_update_notes: Option<String>,
    pub labels: SettingsLabels,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            shape: 0,
            skin: 0,
            widget_order: [PanelTab::Music, PanelTab::Time, PanelTab::Device],
            picker_order: DEFAULT_PICKER_ORDER.to_vec(),
            disabled_widgets: Vec::new(),
            scale: 2,
            language: 0,
            hide_when_idle: false,
            quiet_focus_mode: false,
            reduced_motion: false,
            hotkey_enabled: false,
            lyrics_enabled: false,
            lyrics_online_enabled: true,
            monitor_device: String::new(),
            monitors: Vec::new(),
            open_mode: IslandOpenMode::Hover,
            hover_open_delay_ms: HOVER_DELAY_PRESETS_MS[0],
            auto_hide_fullscreen: true,
            auto_hide_maximized: false,
            fullscreen_style: FullscreenStyle::SmartPeek,
            startup_enabled: true,
            auto_check_updates: true,
            update_status_text: "Belum diperiksa pada sesi ini.".into(),
            update_status_tone: UpdateStatusTone::Neutral,
            update_button_text: "Cek pembaruan".into(),
            update_button_enabled: true,
            sidebar_update_text: "Belum diperiksa".into(),
            sidebar_update_enabled: false,
            has_new_changelog: false,
            available_update_version: None,
            available_update_notes: None,
            labels: SettingsLabels::from_language(0),
        }
    }
}

/// Swap a widget at `idx` with `idx - 1` (`up == true`) or `idx + 1` (`up == false`).
pub fn swap_widget_order(mut order: [PanelTab; 3], idx: usize, up: bool) -> Option<[PanelTab; 3]> {
    if idx >= 2 {
        return None;
    }
    let target = if up {
        idx.checked_sub(1)?
    } else if idx + 1 < 2 {
        idx + 1
    } else {
        return None;
    };
    order.swap(idx, target);
    Some(order)
}

/// Advance the selected target monitor through `["" (Auto), monitors[0], ...]`.
pub fn next_monitor_device(current: &str, monitors: &[(String, String)]) -> String {
    if monitors.is_empty() {
        return String::new();
    }
    if current.is_empty() {
        return monitors[0].0.clone();
    }
    match monitors.iter().position(|(dev, _)| dev == current) {
        Some(idx) if idx + 1 < monitors.len() => monitors[idx + 1].0.clone(),
        _ => String::new(),
    }
}

fn current_monitor_label(state: &SettingsState) -> String {
    if state.monitor_device.is_empty() {
        return state.labels.monitor_auto.clone();
    }
    state
        .monitors
        .iter()
        .find(|(dev, _)| dev == &state.monitor_device)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| state.labels.monitor_auto.clone())
}

#[derive(Clone, Copy, Debug)]
struct LayoutRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl LayoutRect {
    const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}

fn estimate_wrapped_lines(text: &str, max_chars_per_line: usize) -> usize {
    let cap = max_chars_per_line.max(12);
    let mut lines = 0usize;
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cur_len = 0usize;
        lines += 1;
        for word in trimmed.split_whitespace() {
            let wlen = word.chars().count();
            if cur_len == 0 {
                if wlen > cap {
                    let extra = (wlen - 1) / cap;
                    lines += extra;
                    cur_len = wlen - extra * cap;
                } else {
                    cur_len = wlen;
                }
            } else if cur_len + 1 + wlen <= cap {
                cur_len += 1 + wlen;
            } else {
                lines += 1;
                cur_len = wlen.min(cap);
            }
        }
    }
    lines.max(1)
}

#[derive(Clone, Debug)]
struct AboutEntryLayout {
    y: f32,
    h: f32,
}

#[derive(Clone, Debug)]
struct AboutReleaseLayout {
    header_y: f32,
    header_h: f32,
    body_top: f32,
    body_bottom: f32,
    expanded: bool,
    entries: Vec<AboutEntryLayout>,
}

#[derive(Clone, Debug)]
struct AboutLayout {
    whats_new_sec_y: f32,
    preview_top: Option<f32>,
    preview_bottom: Option<f32>,
    card_top: f32,
    card_bottom: f32,
    releases: Vec<AboutReleaseLayout>,
    link_row_y: f32,
    link_btn_y: f32,
    project_sec_y: f32,
    project_card_top: f32,
    project_card_bottom: f32,
    btn_repo_y: f32,
    content_height: f32,
}

fn compute_about_layout(
    releases: &[ChangelogRelease],
    expanded_mask: &[bool; CHANGELOG_MAX_RELEASES],
    update_preview_text: Option<&str>,
) -> AboutLayout {
    let whats_new_sec_y = 304.0;
    let card_top = whats_new_sec_y + 22.0;
    let mut y = card_top;

    let (preview_top, preview_bottom) = if let Some(text) = update_preview_text {
        let lines = estimate_wrapped_lines(text, 78);
        let h = 14.0 + 22.0 + 6.0 + lines as f32 * 17.5 + 14.0;
        let top = y;
        let bot = top + h;
        y = bot;
        (Some(top), Some(bot))
    } else {
        (None, None)
    };

    let mut release_layouts = Vec::with_capacity(releases.len());
    for (idx, rel) in releases.iter().enumerate().take(CHANGELOG_MAX_RELEASES) {
        let header_y = y;
        let header_h = 42.0;
        y += header_h;
        let expanded = expanded_mask[idx];
        let body_top = y;
        let mut entries = Vec::new();
        if expanded {
            y += 6.0;
            let count = rel.entries.len();
            for (eidx, entry) in rel.entries.iter().enumerate() {
                let lines = estimate_wrapped_lines(&entry.text, 78);
                let eh = (lines as f32 * 16.5 + 1.5).max(18.0);
                entries.push(AboutEntryLayout { y, h: eh });
                y += eh + if eidx + 1 < count { 5.0 } else { 0.0 };
            }
            if count == 0 {
                entries.push(AboutEntryLayout { y, h: 18.0 });
                y += 18.0;
            }
            y += 10.0;
        }
        release_layouts.push(AboutReleaseLayout {
            header_y,
            header_h,
            body_top,
            body_bottom: y,
            expanded,
            entries,
        });
    }

    let link_row_y = y;
    let link_btn_y = y + 3.0;
    let card_bottom = y + 40.0;

    let project_sec_y = card_bottom + 28.0;
    let project_card_top = project_sec_y + 22.0;
    let project_card_bottom = project_card_top + 88.0;
    let btn_repo_y = project_card_top + 8.0;
    let content_height = project_card_bottom + 24.0;

    AboutLayout {
        whats_new_sec_y,
        preview_top,
        preview_bottom,
        card_top,
        card_bottom,
        releases: release_layouts,
        link_row_y,
        link_btn_y,
        project_sec_y,
        project_card_top,
        project_card_bottom,
        btn_repo_y,
        content_height,
    }
}

const NAV: &[i32] = &[
    ID_TAB_APPEARANCE,
    ID_TAB_WIDGET,
    ID_TAB_BEHAVIOR,
    ID_TAB_ABOUT,
];
const SCALE_IDS: [i32; 5] = [
    ID_SCALE_70,
    ID_SCALE_80,
    ID_SCALE_90,
    ID_SCALE_100,
    ID_SCALE_120,
];
const PAGES: [&[i32]; 4] = [
    &[
        ID_SKIN_OLED,
        ID_SKIN_PAPER,
        ID_CARD_NOTCH,
        ID_CARD_CAPSULE,
        ID_SCALE_70,
        ID_SCALE_80,
        ID_SCALE_90,
        ID_SCALE_100,
        ID_SCALE_120,
        ID_BTN_MONITOR,
        ID_LANG_ID,
        ID_LANG_EN,
        ID_CHK_REDUCED,
    ],
    &[
        ID_WROW_0_UP,
        ID_WROW_0_DN,
        ID_WROW_0_TOG,
        ID_WROW_1_UP,
        ID_WROW_1_DN,
        ID_WROW_1_TOG,
        ID_WROW_2_UP,
        ID_WROW_2_DN,
        ID_WROW_2_TOG,
        ID_CHK_LYRICS,
        ID_CHK_LYRICS_ONLINE,
    ],
    &[
        ID_OPEN_HOVER,
        ID_OPEN_CLICK,
        ID_HOVER_DELAY_FAST,
        ID_HOVER_DELAY_NORMAL,
        ID_HOVER_DELAY_SLOW,
        ID_CHK_HOTKEY,
        ID_CHK_HIDE_IDLE,
        ID_CHK_AUTO_HIDE_MAX,
        ID_CHK_AUTO_HIDE_FS,
        ID_FS_SMART_PEEK,
        ID_FS_TOTAL_HIDE,
        ID_CHK_QUIET_FOCUS,
        ID_CHK_STARTUP,
    ],
    &[
        ID_BTN_RELEASE,
        ID_BTN_CHECK_UPDATE,
        ID_CHK_AUTO_UPDATE,
        ID_CHANGELOG_HDR_0,
        ID_CHANGELOG_HDR_1,
        ID_CHANGELOG_HDR_2,
        ID_BTN_CHANGELOG,
        ID_BTN_REPO,
    ],
];
fn controls() -> impl Iterator<Item = i32> {
    NAV.iter()
        .chain(PAGES.iter().flat_map(|p| p.iter()))
        .copied()
        .chain([ID_BTN_RESET])
}
fn fixed(id: i32) -> bool {
    NAV.contains(&id) || id == ID_BTN_RESET
}
fn segment(id: i32) -> Option<(usize, usize, f32, f32)> {
    // Returns (segment_index, count, row_center_y, button_width).
    for (ids, y, w) in [
        (&[ID_CARD_NOTCH, ID_CARD_CAPSULE][..], 406., 82.),
        (&SCALE_IDS[..], 450., 50.),
        (&[ID_LANG_ID, ID_LANG_EN], 584., 82.),
        (&[ID_OPEN_HOVER, ID_OPEN_CLICK], 120., 73.),
        (&HOVER_DELAY_IDS[..], 164., 64.),
        (&[ID_FS_SMART_PEEK, ID_FS_TOTAL_HIDE], 436., 89.),
    ] {
        if let Some(i) = ids.iter().position(|v| *v == id) {
            return Some((i, ids.len(), y, w));
        }
    }
    None
}
const SEG_GAP: f32 = 2.0;
const SEG_PAD: f32 = 2.0;
const SEG_H: f32 = 22.0;
const RIGHT: f32 = INNER_X + INNER_W;
fn segment_track_rect(n: usize, y: f32, w: f32) -> LayoutRect {
    let total_w = SEG_PAD * 2.0 + n as f32 * w + (n.saturating_sub(1)) as f32 * SEG_GAP;
    LayoutRect::new(RIGHT - total_w, y - 13.0, total_w, 26.0)
}
fn control_rect_dip(id: i32) -> Option<LayoutRect> {
    let r = LayoutRect::new;
    if let Some(i) = NAV.iter().position(|v| *v == id) {
        return Some(r(12., 96. + 36. * i as f32, 174., 32.));
    }
    if let Some(i) = SKIN_SLOTS.iter().position(|v| v.0 == id) {
        // Button includes 4px padding around the 292x72 desktop crop for the 2px active ring + 3px gap.
        return Some(r(220. + i as f32 * 308., 244., 300., 106.));
    }
    if let Some((i, n, y, w)) = segment(id) {
        let track = segment_track_rect(n, y, w);
        return Some(r(
            track.x + SEG_PAD + i as f32 * (w + SEG_GAP),
            track.y + SEG_PAD,
            w,
            SEG_H,
        ));
    }
    if let Some(i) = WROW_UP_IDS.iter().position(|v| *v == id) {
        let row_y = 98. + i as f32 * 54.;
        return Some(r(RIGHT - 96., row_y + 15., 22., 24.));
    }
    if let Some(i) = WROW_DN_IDS.iter().position(|v| *v == id) {
        let row_y = 98. + i as f32 * 54.;
        return Some(r(RIGHT - 70., row_y + 15., 22., 24.));
    }
    if let Some(i) = WROW_TOG_IDS.iter().position(|v| *v == id) {
        let row_y = 98. + i as f32 * 54.;
        return Some(r(RIGHT - 40., row_y + 16., 40., 22.));
    }
    let toggle = |cy: f32| r(RIGHT - 40., cy - 11., 40., 22.);
    Some(match id {
        ID_BTN_RESET => r(12., LOGICAL_HEIGHT - 50., 174., 34.),
        ID_BTN_MONITOR => r(RIGHT - 186., 527., 186., 26.),
        ID_CHK_REDUCED => toggle(628.),
        ID_CHK_LYRICS => toggle(widget_section_layout(DEFAULT_PICKER_ORDER.len()).lyrics_toggle_cy),
        ID_CHK_LYRICS_ONLINE => {
            toggle(widget_section_layout(DEFAULT_PICKER_ORDER.len()).lyrics_online_toggle_cy)
        }
        ID_CHK_HOTKEY => toggle(210.),
        ID_CHK_HIDE_IDLE => toggle(304.),
        ID_CHK_AUTO_HIDE_MAX => toggle(348.),
        ID_CHK_AUTO_HIDE_FS => toggle(392.),
        ID_CHK_QUIET_FOCUS => toggle(550.),
        ID_CHK_STARTUP => toggle(594.),
        ID_BTN_RELEASE => r(538., 196., 132., 28.),
        ID_BTN_CHECK_UPDATE => r(678., 196., 132., 28.),
        ID_CHK_AUTO_UPDATE => toggle(254.),
        _ => return None,
    })
}
struct WindowHost {
    hwnd: Cell<HWND>,
    height: Cell<f32>,
    renderer: RefCell<Option<Renderer>>,
    wave: RefCell<Option<preview::Wave>>,
    anim: RefCell<ControlAnimState>,
    anim_timer_active: Cell<bool>,
    anim_initialized: Cell<bool>,
    wallpaper_pixels: RefCell<Option<(String, Option<preview::WallpaperPixels>)>>,
    wallpaper_gen: Cell<u64>,
    fetching_wallpaper: Cell<bool>,
    deferred_repaints: RefCell<Vec<HWND>>,
    on_action: Box<dyn Fn(SettingsAction)>,
    dpi_scale: Cell<f32>,
    app_icon_title_lg: Cell<HICON>,
    app_icon_title_sm: Cell<HICON>,
    active_tab: Cell<SettingsTab>,
    scroll_y: Cell<f32>,
    thumb_grab: Cell<Option<f32>>,
    keyboard_focus: Cell<bool>,
    hovered_id: Cell<i32>,
    suppress_events: Cell<bool>,
    light_theme: Cell<bool>,
    state: RefCell<SettingsState>,
    changelog_releases: Vec<ChangelogRelease>,
    changelog_expanded: RefCell<[bool; CHANGELOG_MAX_RELEASES]>,
}
impl WindowHost {
    fn button(&self, id: i32) -> HWND {
        unsafe { GetDlgItem(Some(self.hwnd.get()), id).unwrap_or_default() }
    }
    fn emit(&self, action: SettingsAction) {
        if !self.suppress_events.get() {
            (self.on_action)(action);
        }
    }

    fn s(&self, v: f32) -> i32 {
        (v * self.dpi_scale.get()).round() as i32
    }

    fn about_preview_text<'a>(&self, state: &'a SettingsState) -> Option<&'a str> {
        state.available_update_version.as_ref()?;
        Some(
            state
                .available_update_notes
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(state.labels.whats_new_no_preview.as_str()),
        )
    }

    fn about_layout(&self) -> AboutLayout {
        let state = self.state.borrow();
        let expanded = *self.changelog_expanded.borrow();
        let preview = self.about_preview_text(&state);
        compute_about_layout(&self.changelog_releases, &expanded, preview)
    }

    fn palette(&self) -> &'static SettingsPalette {
        SettingsPalette::for_light(self.light_theme.get())
    }

    fn apply_theme(&self, hwnd: HWND, light: bool) {
        self.light_theme.set(light);
        let dark = i32::from(!light);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    fn max_scroll_for_tab(&self, tab: SettingsTab) -> f32 {
        let h = match tab {
            SettingsTab::Appearance => 692.,
            SettingsTab::Widget => {
                widget_section_layout(self.state.borrow().picker_order.len()).content_height
            }
            SettingsTab::Behavior => 640.,
            SettingsTab::About => self.about_layout().content_height,
        };
        (h - self.height.get()).max(0.)
    }
    fn control_rect_for_host(&self, id: i32) -> Option<LayoutRect> {
        match id {
            ID_CHANGELOG_HDR_0..=ID_CHANGELOG_HDR_2 => {
                let idx = (id - ID_CHANGELOG_HDR_0) as usize;
                let layout = self.about_layout();
                let rel = layout.releases.get(idx)?;
                Some(LayoutRect::new(
                    CONTENT_X + 4.0,
                    rel.header_y + 1.0,
                    CONTENT_W - 8.0,
                    rel.header_h - 2.0,
                ))
            }
            ID_BTN_CHANGELOG => {
                let layout = self.about_layout();
                Some(LayoutRect::new(
                    CONTENT_X + 4.0,
                    layout.link_btn_y,
                    CONTENT_W - 8.0,
                    34.0,
                ))
            }
            ID_BTN_REPO => {
                let layout = self.about_layout();
                Some(LayoutRect::new(
                    RIGHT - 110.0,
                    layout.btn_repo_y,
                    110.0,
                    28.0,
                ))
            }
            ID_CHK_LYRICS => {
                let wl = widget_section_layout(self.state.borrow().picker_order.len());
                Some(LayoutRect::new(
                    RIGHT - 40.,
                    wl.lyrics_toggle_cy - 11.,
                    40.,
                    22.,
                ))
            }
            ID_CHK_LYRICS_ONLINE => {
                let wl = widget_section_layout(self.state.borrow().picker_order.len());
                Some(LayoutRect::new(
                    RIGHT - 40.,
                    wl.lyrics_online_toggle_cy - 11.,
                    40.,
                    22.,
                ))
            }
            ID_BTN_RESET => Some(LayoutRect::new(12., self.height.get() - 50., 174., 34.)),
            ID_BTN_RELEASE if !self.state.borrow().sidebar_update_enabled => None,
            ID_WROW_0_UP | ID_WROW_2_DN => None,
            _ => control_rect_dip(id),
        }
    }

    fn input_mode(&self, keyboard: bool) {
        if self.keyboard_focus.replace(keyboard) != keyboard {
            unsafe {
                let focus = windows::Win32::UI::Input::KeyboardAndMouse::GetFocus();
                if !focus.0.is_null() && GetParent(focus).ok() == Some(self.hwnd.get()) {
                    let _ = InvalidateRect(Some(focus), None, false);
                }
            }
        }
    }
    fn position_active_tab_controls(&self, hwnd: HWND) {
        let active = PAGES[self.active_tab.get() as usize];
        for id in controls() {
            let ctrl = self.button(id);
            if ctrl.0.is_null() {
                continue;
            }
            let rect = if fixed(id) || active.contains(&id) {
                self.control_rect_for_host(id)
            } else {
                None
            };
            unsafe {
                if let Some(r) = rect {
                    let y = r.y - if fixed(id) { 0. } else { self.scroll_y.get() };
                    let _ = SetWindowPos(
                        ctrl,
                        None,
                        self.s(r.x),
                        self.s(y),
                        self.s(r.w),
                        self.s(r.h),
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS,
                    );
                } else {
                    let _ = ShowWindow(ctrl, SW_HIDE);
                }
            }
        }
        unsafe {
            // WS_CLIPCHILDREN excludes the button surfaces from parent painting.
            let _ = RedrawWindow(
                Some(hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_NOERASE,
            );
        }
    }
    fn scrollbar(&self) -> Option<(f32, f32, f32)> {
        let max = self.max_scroll_for_tab(self.active_tab.get());
        let height = self.height.get();
        let track = height - 16.;
        if max <= 0. || track <= 28. {
            return None;
        }
        let len = (track * height / (height + max)).max(28.);
        let ratio = (track - len) / max;
        Some((8. + ratio * self.scroll_y.get(), len, ratio))
    }

    fn set_scroll_y(&self, hwnd: HWND, next_y: f32) {
        let max_s = self.max_scroll_for_tab(self.active_tab.get());
        let clamped = next_y.clamp(0.0, max_s);
        if (clamped - self.scroll_y.get()).abs() < 0.01 {
            return;
        }
        self.scroll_y.set(clamped);
        self.position_active_tab_controls(hwnd);
    }

    fn scroll_control_into_view(&self, hwnd: HWND, ctrl: HWND) {
        let max_s = self.max_scroll_for_tab(self.active_tab.get());
        if max_s <= 0.0 || ctrl.0.is_null() {
            return;
        }

        let id = unsafe { GetWindowLongPtrW(ctrl, GWLP_USERDATA) } as i32;
        if fixed(id) {
            return;
        }
        let Some(r) = self.control_rect_for_host(id) else {
            return;
        };
        let cur = self.scroll_y.get();
        let pad = 16.0;
        if r.y - pad < cur {
            self.set_scroll_y(hwnd, r.y - pad);
        } else if r.y + r.h + pad > cur + self.height.get() {
            self.set_scroll_y(hwnd, r.y + r.h + pad - self.height.get());
        }
    }

    fn sync_anim_timer(&self, hwnd: HWND) {
        let need = self.anim.borrow().has_active() && !hwnd.0.is_null();
        if need && !self.anim_timer_active.get() {
            unsafe {
                if SetTimer(Some(hwnd), ANIM_TIMER_ID, ANIM_INTERVAL_MS, None) != 0 {
                    self.anim_timer_active.set(true);
                }
            }
        } else if !need && self.anim_timer_active.get() {
            self.stop_anim_timer(hwnd);
        }
    }

    fn stop_anim_timer(&self, hwnd: HWND) {
        if self.anim_timer_active.replace(false) && !hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(Some(hwnd), ANIM_TIMER_ID);
            }
        }
    }

    fn step_animations(&self, hwnd: HWND) {
        let dirty = self.anim.borrow_mut().step(Instant::now());
        for id in dirty {
            let ctrl = self.button(id);
            if !ctrl.0.is_null() {
                unsafe {
                    let _ = InvalidateRect(Some(ctrl), None, false);
                }
            }
        }
        self.sync_anim_timer(hwnd);
    }

    fn control_selected(tab: SettingsTab, state: &SettingsState, id: i32) -> Option<bool> {
        if let Some((_, index)) = SKIN_SLOTS.iter().find(|v| v.0 == id) {
            return Some(*index == normalized_skin_index(state.skin));
        }
        if NAV.contains(&id) {
            return Some(NAV[tab as usize] == id);
        }
        if let Some((i, _, _, _)) = segment(id) {
            return Some(match id {
                ID_CARD_NOTCH | ID_CARD_CAPSULE => state.shape == i as i32,
                ID_LANG_ID | ID_LANG_EN => state.language == i as i32,
                ID_OPEN_HOVER | ID_OPEN_CLICK => {
                    (state.open_mode == IslandOpenMode::Click) == (i == 1)
                }
                ID_HOVER_DELAY_FAST | ID_HOVER_DELAY_NORMAL | ID_HOVER_DELAY_SLOW => {
                    hover_delay_preset_index(state.hover_open_delay_ms) == i
                }
                ID_FS_SMART_PEEK | ID_FS_TOTAL_HIDE => {
                    (state.fullscreen_style == FullscreenStyle::TotalHide) == (i == 1)
                }
                _ => state.scale == i as i32,
            });
        }
        None
    }

    fn control_toggle(state: &SettingsState, id: i32) -> Option<bool> {
        if let Some(i) = WROW_TOG_IDS.iter().position(|v| *v == id) {
            let mode = state.picker_order.get(i).copied()?;
            return Some(!state.disabled_widgets.contains(&mode));
        }
        Some(match id {
            ID_CHK_REDUCED => state.reduced_motion,
            ID_CHK_LYRICS => state.lyrics_enabled,
            ID_CHK_LYRICS_ONLINE => state.lyrics_online_enabled,
            ID_CHK_HOTKEY => state.hotkey_enabled,
            ID_CHK_HIDE_IDLE => state.hide_when_idle,
            ID_CHK_AUTO_HIDE_MAX => state.auto_hide_maximized,
            ID_CHK_AUTO_HIDE_FS => state.auto_hide_fullscreen,
            ID_CHK_QUIET_FOCUS => state.quiet_focus_mode,
            ID_CHK_STARTUP => state.startup_enabled,
            ID_CHK_AUTO_UPDATE => state.auto_check_updates,
            _ => return None,
        })
    }

    fn sync_control_targets(&self, hwnd: HWND, state: &SettingsState, snap: bool) {
        let now = Instant::now();
        let tab = self.active_tab.get();
        let reduced = snap || state.reduced_motion || !unsafe { IsWindowVisible(hwnd).as_bool() };
        let mut anim = self.anim.borrow_mut();
        for id in controls() {
            if let Some(on) = Self::control_toggle(state, id) {
                let target = if on { 1.0 } else { 0.0 };
                if reduced {
                    anim.snap(id, Channel::Toggle, target);
                } else {
                    anim.set_target(id, Channel::Toggle, target, TOGGLE_DURATION, now, false);
                }
            }
            if let Some(sel) = Self::control_selected(tab, state, id) {
                let target = if sel { 1.0 } else { 0.0 };
                if reduced {
                    anim.snap(id, Channel::Select, target);
                } else {
                    anim.set_target(id, Channel::Select, target, SELECT_DURATION, now, false);
                }
            }
            if reduced {
                let hover = if self.hovered_id.get() == id {
                    1.0
                } else {
                    0.0
                };
                anim.snap(id, Channel::Hover, hover);
            }
        }
        let dirty = if reduced {
            anim.finish_all()
        } else {
            Vec::new()
        };
        drop(anim);
        for id in dirty {
            let ctrl = self.button(id);
            if !ctrl.0.is_null() {
                unsafe {
                    let _ = InvalidateRect(Some(ctrl), None, false);
                }
            }
        }
        self.sync_anim_timer(hwnd);
    }

    /// Loads monitor wallpaper pixels strictly outside `WM_PAINT` and `BeginDraw()`.
    fn ensure_wallpaper_loaded(&self, device: &str, force: bool) {
        if self.fetching_wallpaper.get() {
            return;
        }
        if !force
            && self
                .wallpaper_pixels
                .borrow()
                .as_ref()
                .is_some_and(|(d, _)| d == device)
        {
            return;
        }
        self.fetching_wallpaper.set(true);
        let pixels = unsafe { preview::load_wallpaper_pixels(device).ok() };
        *self.wallpaper_pixels.borrow_mut() = Some((device.to_owned(), pixels));
        self.wallpaper_gen
            .set(self.wallpaper_gen.get().wrapping_add(1));
        self.fetching_wallpaper.set(false);
    }

    fn set_active_tab(&self, hwnd: HWND, tab: SettingsTab) {
        self.active_tab.set(tab);
        self.scroll_y.set(0.0);
        let prev_hover = self.hovered_id.replace(0);
        if prev_hover != 0 {
            self.anim.borrow_mut().snap(prev_hover, Channel::Hover, 0.0);
        }
        let state = self.state.borrow().clone();
        self.sync_control_targets(hwnd, &state, !self.anim_initialized.get());

        self.position_active_tab_controls(hwnd);
        if tab == SettingsTab::About && self.state.borrow().has_new_changelog {
            self.emit(SettingsAction::MarkChangelogSeen);
        }
    }
    fn apply_dpi(&self, hwnd: HWND, new_dpi: u32, suggested: Option<RECT>) {
        let mut scale = (new_dpi.max(96) as f32) / 96.0;
        let suggested = suggested.map(|mut rc| {
            use windows::Win32::Graphics::Gdi::{
                GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
            };
            unsafe {
                let monitor = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(monitor, &mut info).as_bool() {
                    let work = info.rcWork;
                    let mut chrome = RECT::default();
                    let _ = AdjustWindowRectExForDpi(
                        &mut chrome,
                        SETTINGS_STYLE,
                        false,
                        WINDOW_EX_STYLE(0),
                        new_dpi,
                    );
                    let border = chrome.right - chrome.left;
                    scale =
                        scale.min((work.right - work.left - border).max(1) as f32 / LOGICAL_WIDTH);
                    let width = (LOGICAL_WIDTH * scale).round() as i32 + border;
                    let height = ((LOGICAL_HEIGHT * scale).round() as i32 + chrome.bottom
                        - chrome.top)
                        .min(work.bottom - work.top);
                    rc.left = rc.left.min(work.right - width).max(work.left);
                    rc.top = rc.top.min(work.bottom - height).max(work.top);
                    rc.right = rc.left + width;
                    rc.bottom = rc.top + height;
                }
            }
            rc
        });
        self.dpi_scale.set(scale);

        if let Some(rc) = suggested {
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    rc.left,
                    rc.top,
                    rc.right - rc.left,
                    rc.bottom - rc.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }

        self.resize(hwnd);
    }
    fn resize(&self, hwnd: HWND) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut rc);
        }
        if rc.bottom <= 0 {
            self.wave.borrow_mut().take();
            return;
        }
        self.height.set(rc.bottom as f32 / self.dpi_scale.get());
        self.scroll_y.set(
            self.scroll_y
                .get()
                .min(self.max_scroll_for_tab(self.active_tab.get())),
        );
        self.position_active_tab_controls(hwnd);
    }
    fn apply_state(&self, hwnd: HWND, state: &SettingsState) {
        let monitor_changed = self.state.borrow().monitor_device != state.monitor_device;
        let first_apply = !self.anim_initialized.replace(true);
        *self.state.borrow_mut() = state.clone();
        self.suppress_events.set(true);

        let l = &state.labels;
        set_text(hwnd, &l.title_text);

        let enabled_widget_count = state
            .picker_order
            .iter()
            .filter(|m| !state.disabled_widgets.contains(m))
            .count();
        let music_enabled = !state.disabled_widgets.contains(&PanelMode::Music);
        for id in controls() {
            let btn = self.button(id);
            let enabled = match id {
                ID_BTN_CHECK_UPDATE => state.update_button_enabled,
                ID_BTN_RELEASE => state.sidebar_update_enabled,
                id if HOVER_DELAY_IDS.contains(&id) => state.open_mode == IslandOpenMode::Hover,
                ID_FS_SMART_PEEK | ID_FS_TOTAL_HIDE => {
                    state.auto_hide_fullscreen || state.auto_hide_maximized
                }
                ID_CHK_LYRICS | ID_CHK_LYRICS_ONLINE => music_enabled,
                id if WROW_TOG_IDS.contains(&id) => {
                    let i = WROW_TOG_IDS.iter().position(|v| *v == id).unwrap();
                    let mode = state.picker_order[i];
                    let is_on = !state.disabled_widgets.contains(&mode);
                    !(is_on && enabled_widget_count <= 1)
                }
                id if WROW_UP_IDS.contains(&id) => id != ID_WROW_0_UP,
                id if WROW_DN_IDS.contains(&id) => id != ID_WROW_2_DN,
                _ => true,
            };
            set_text(btn, &paint::caption(self, state, id));
            unsafe {
                let _ = EnableWindow(btn, enabled);
                let _ = InvalidateRect(Some(btn), None, false);
            }
        }
        self.sync_control_targets(hwnd, state, first_apply);
        if monitor_changed {
            self.ensure_wallpaper_loaded(&state.monitor_device, true);
        }
        self.suppress_events.set(false);
        self.resize(hwnd);
    }
    fn set_hovered(&self, hwnd: HWND, id: i32) {
        let prev = self.hovered_id.replace(id);
        if prev != id {
            let now = Instant::now();
            let reduced =
                self.state.borrow().reduced_motion || !unsafe { IsWindowVisible(hwnd).as_bool() };
            let mut anim = self.anim.borrow_mut();
            for (target, val) in [(prev, 0.0), (id, 1.0)] {
                if target != 0 {
                    anim.set_target(target, Channel::Hover, val, HOVER_DURATION, now, reduced);
                }
            }
            drop(anim);
            self.sync_anim_timer(hwnd);
            for target in [prev, id] {
                if target != 0 {
                    let ctrl = unsafe { GetDlgItem(Some(hwnd), target) }.unwrap_or_default();
                    if !ctrl.0.is_null() {
                        unsafe {
                            let _ = InvalidateRect(Some(ctrl), None, false);
                        }
                    }
                }
            }
        }
    }

    fn open_monitor_menu(&self, hwnd: HWND) {
        let state = self.state.borrow().clone();
        if state.monitors.is_empty() {
            return;
        }
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let auto_flags = if state.monitor_device.is_empty() {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let auto_w = HSTRING::from(state.labels.monitor_auto.as_str());
            let _ = AppendMenuW(menu, auto_flags, 1, &auto_w);

            for (idx, (dev, label)) in state.monitors.iter().enumerate() {
                let flags = if &state.monitor_device == dev {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                let label_w = HSTRING::from(label.as_str());
                let _ = AppendMenuW(menu, flags, idx + 2, &label_w);
            }

            let mut rc = RECT::default();
            let _ = GetWindowRect(self.button(ID_BTN_MONITOR), &mut rc);
            let _ = SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RIGHTBUTTON,
                rc.left,
                rc.bottom + self.s(4.0),
                None,
                hwnd,
                None,
            );
            let _ = DestroyMenu(menu);

            let picked = cmd.0 as usize;
            if picked == 1 {
                self.emit(SettingsAction::SetMonitorDevice(String::new()));
            } else if picked >= 2 {
                if let Some((dev, _)) = state.monitors.get(picked - 2) {
                    self.emit(SettingsAction::SetMonitorDevice(dev.clone()));
                }
            }
        }
    }
}

impl Drop for WindowHost {
    fn drop(&mut self) {
        self.stop_anim_timer(self.hwnd.get());
        self.anim.borrow_mut().clear_tracks();
        unsafe {
            for icon_cell in [&self.app_icon_title_lg, &self.app_icon_title_sm] {
                let icon = icon_cell.replace(HICON::default());
                if !icon.0.is_null() {
                    let _ = DestroyIcon(icon);
                }
            }
        }
    }
}

pub struct SettingsHost {
    hwnd: HWND,
    visible: bool,
    host: Rc<WindowHost>,
}

impl SettingsHost {
    pub fn new(on_action: impl Fn(SettingsAction) + 'static) -> Result<Self, String> {
        ensure_class_registered()?;
        let hinst = module_hinstance();
        let dpi = unsafe { GetDpiForSystem() }.max(96);
        let dpi_scale = dpi as f32 / 96.0;
        let s = |v: f32| -> i32 { (v * dpi_scale).round() as i32 };

        let style = SETTINGS_STYLE;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: s(LOGICAL_WIDTH),
            bottom: s(LOGICAL_HEIGHT),
        };
        unsafe {
            let _ = AdjustWindowRectExForDpi(&mut rect, style, false, WINDOW_EX_STYLE(0), dpi);
        }
        let mut win_w = rect.right - rect.left;
        let win_h = rect.bottom - rect.top;

        let mut work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work as *mut RECT as *mut _),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
        let available_width = (work.right - work.left).max(1);
        let chrome_width = win_w - s(LOGICAL_WIDTH);
        win_w = win_w.min(available_width);
        let dpi_scale = dpi_scale.min((win_w - chrome_width).max(1) as f32 / LOGICAL_WIDTH);
        let win_h = win_h.min(work.bottom - work.top);
        let win_x = work.left + ((work.right - work.left) - win_w) / 2;
        let win_y = (work.top + ((work.bottom - work.top) - win_h) / 2).max(work.top);

        let cx_lg = unsafe { GetSystemMetrics(SM_CXICON) }.max(32);
        let cx_sm = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
        let app_icon_title_lg = load_app_icon(hinst, cx_lg);
        let app_icon_title_sm = load_app_icon(hinst, cx_sm);

        let light_theme = theme::detect_windows_light_theme();
        let host = Rc::new(WindowHost {
            on_action: Box::new(on_action),
            dpi_scale: Cell::new(dpi_scale),

            hwnd: Cell::new(HWND::default()),
            height: Cell::new(LOGICAL_HEIGHT),
            renderer: RefCell::new(None),
            wave: RefCell::new(None),
            anim: RefCell::new(ControlAnimState::default()),
            anim_timer_active: Cell::new(false),
            anim_initialized: Cell::new(false),
            wallpaper_pixels: RefCell::new(None),
            wallpaper_gen: Cell::new(0),
            fetching_wallpaper: Cell::new(false),
            deferred_repaints: RefCell::new(Vec::new()),
            app_icon_title_lg: Cell::new(app_icon_title_lg),
            app_icon_title_sm: Cell::new(app_icon_title_sm),
            active_tab: Cell::new(SettingsTab::Appearance),
            scroll_y: Cell::new(0.0),
            thumb_grab: Cell::new(None),
            keyboard_focus: Cell::new(false),
            hovered_id: Cell::new(0),
            suppress_events: Cell::new(false),
            light_theme: Cell::new(light_theme),
            state: RefCell::new(SettingsState::default()),
            changelog_releases: applicable_changelog_releases(
                EMBEDDED_CHANGELOG,
                APP_VERSION,
                CHANGELOG_MAX_RELEASES,
            ),
            changelog_expanded: RefCell::new([true, false, false]),
        });
        let raw_host = Rc::as_ptr(&host) as isize;
        PENDING_HOST.with(|p| p.set(raw_host));
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                SETTINGS_CLASS,
                SETTINGS_TITLE,
                style,
                win_x,
                win_y,
                win_w,
                win_h,
                None,
                None,
                Some(hinst),
                None,
            )
        }
        .map_err(|e| format!("CreateWindowExW(settings) failed: {e}"))?;
        PENDING_HOST.with(|p| p.set(0));

        let dark: i32 = i32::from(!light_theme);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            if !app_icon_title_lg.0.is_null() {
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_BIG as usize)),
                    Some(LPARAM(app_icon_title_lg.0 as isize)),
                );
            }
            if !app_icon_title_sm.0.is_null() {
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(ICON_SMALL as usize)),
                    Some(LPARAM(app_icon_title_sm.0 as isize)),
                );
            }
        }

        host.hwnd.set(hwnd);
        for id in controls() {
            let ctrl = create_owner_btn(hwnd, hinst, id);
            if ctrl.0.is_null() {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return Err(format!("Could not create settings control {id}"));
            }
        }
        let default_state = SettingsState::default();
        host.apply_state(hwnd, &default_state);
        host.set_active_tab(hwnd, SettingsTab::Appearance);

        Ok(Self {
            hwnd,
            visible: false,
            host,
        })
    }

    pub fn apply(&self, state: &SettingsState) {
        self.host.apply_state(self.hwnd, state);
    }

    pub fn show(&mut self) {
        self.visible = true;
        let device = self.host.state.borrow().monitor_device.clone();
        self.host.ensure_wallpaper_loaded(&device, false);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNORMAL);
            let _ = RedrawWindow(
                Some(self.hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW | RDW_NOERASE,
            );
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn show_tab(&mut self, tab: SettingsTab) {
        self.host.set_active_tab(self.hwnd, tab);
        self.show();
    }

    pub fn hide(&mut self) {
        self.visible = false;
        self.host.stop_anim_timer(self.hwnd);
        self.host.anim.borrow_mut().clear_tracks();
        self.host.wave.borrow_mut().take();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }
}

impl Drop for SettingsHost {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            self.host.stop_anim_timer(self.hwnd);
            self.host.anim.borrow_mut().clear_tracks();
            unsafe {
                self.host.wave.borrow_mut().take();
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

fn ensure_class_registered() -> Result<(), String> {
    CLASS_REGISTRATION
        .get_or_init(|| unsafe {
            let hinst = module_hinstance();
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            let h_icon = load_app_icon(hinst, GetSystemMetrics(SM_CXICON).max(32));
            let h_icon_sm = load_app_icon(hinst, GetSystemMetrics(SM_CXSMICON).max(16));
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(settings_wnd_proc),
                hInstance: hinst,
                hIcon: h_icon,
                hIconSm: h_icon_sm,
                hCursor: cursor,

                lpszClassName: SETTINGS_CLASS,
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 {
                return Err("RegisterClassExW(GogoIslandSettings) failed".into());
            }
            Ok(())
        })
        .clone()
}

fn module_hinstance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None).unwrap_or(HMODULE::default()).into() }
}

fn load_app_icon(hinst: HINSTANCE, px: i32) -> HICON {
    unsafe {
        LoadImageW(
            Some(hinst),
            PCWSTR(IDI_APP_ICON as *const u16),
            IMAGE_ICON,
            px,
            px,
            LR_DEFAULTCOLOR,
        )
        .map(|h| HICON(h.0))
        .unwrap_or_default()
    }
}

fn set_text(hwnd: HWND, text: &str) {
    let h = HSTRING::from(text);
    unsafe {
        let _ = SetWindowTextW(hwnd, &h);
    }
}

fn create_owner_btn(parent: HWND, hinst: HINSTANCE, id: i32) -> HWND {
    let style = WS_CHILD | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32);
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            WC_BUTTONW,
            w!(""),
            style,
            0,
            0,
            1,
            1,
            Some(parent),
            Some(HMENU(id as isize as *mut _)),
            Some(hinst),
            None,
        )
    }
    .unwrap_or_default();
    if !hwnd.0.is_null() {
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, id as isize);
            let prev =
                SetWindowLongPtrW(hwnd, GWLP_WNDPROC, btn_subclass_proc as *const () as isize);
            let _ = ORIG_BTN_PROC.get_or_init(|| {
                std::mem::transmute::<
                    isize,
                    Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
                >(prev)
            });
        }
    }
    hwnd
}

unsafe extern "system" fn btn_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let id = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as i32;
    let parent = GetParent(hwnd).unwrap_or_default();
    let host_ptr = if parent.0.is_null() {
        std::ptr::null()
    } else {
        GetWindowLongPtrW(parent, GWLP_USERDATA) as *const WindowHost
    };

    if let Some(host) = host_ptr.as_ref() {
        match msg {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => host.input_mode(false),
            WM_KEYDOWN => host.input_mode(true),
            _ => {}
        }
    }
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            if !host_ptr.is_null() {
                let host = &*host_ptr;
                if host.hovered_id.get() != id {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    host.set_hovered(parent, id);
                }
            }
        }
        WM_MOUSELEAVE_MSG => {
            if !host_ptr.is_null() {
                let host = &*host_ptr;
                if host.hovered_id.get() == id {
                    host.set_hovered(parent, 0);
                }
            }
        }
        WM_SETCURSOR => {
            let enabled =
                windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(hwnd).as_bool();
            SetCursor(LoadCursorW(None, if enabled { IDC_HAND } else { IDC_ARROW }).ok());
            return LRESULT(1);
        }
        WM_KEYDOWN if wparam.0 == VK_RETURN.0 as usize => {
            // BM_CLICK synthesizes mouse messages and hides keyboard focus.
            if windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(hwnd).as_bool() {
                return SendMessageW(
                    parent,
                    WM_COMMAND,
                    Some(WPARAM(GetDlgCtrlID(hwnd) as usize)),
                    Some(LPARAM(hwnd.0 as isize)),
                );
            }
            return LRESULT(0);
        }
        WM_KEYDOWN if page_key(wparam).is_some() => {
            return SendMessageW(parent, msg, Some(wparam), Some(lparam))
        }
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            if !host_ptr.is_null() {
                (*host_ptr).emit(SettingsAction::Close);
                return LRESULT(0);
            }
        }
        WM_MOUSEWHEEL if !parent.0.is_null() => {
            return SendMessageW(parent, WM_MOUSEWHEEL, Some(wparam), Some(lparam));
        }
        WM_KEYDOWN if wparam.0 == VK_TAB.0 as usize && !parent.0.is_null() => {
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            if let Ok(next) = GetNextDlgTabItem(parent, Some(hwnd), shift) {
                if !next.0.is_null() {
                    if !host_ptr.is_null() {
                        (*host_ptr).scroll_control_into_view(parent, next);
                    }
                    let _ = SetFocus(Some(next));
                }
            }
            return LRESULT(0);
        }
        _ => {}
    }

    if let Some(orig) = ORIG_BTN_PROC.get().copied().flatten() {
        CallWindowProcW(Some(orig), hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

fn page_key(key: WPARAM) -> Option<f32> {
    match key.0 as u16 {
        v if v == VK_PRIOR.0 => Some(-1.),
        v if v == VK_NEXT.0 => Some(1.),
        v if v == VK_HOME.0 => Some(f32::NEG_INFINITY),
        v if v == VK_END.0 => Some(f32::INFINITY),
        _ => None,
    }
}
// =============================================================================
// Main window procedure
// =============================================================================

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let host_ptr = PENDING_HOST.with(|p| p.get());
        if host_ptr != 0 {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, host_ptr);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let host_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowHost;
    if host_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let host = &*host_ptr;

    match msg {
        WM_LBUTTONDOWN => host.input_mode(false),
        WM_KEYDOWN => host.input_mode(true),
        _ => {}
    }
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_CTLCOLORBTN => LRESULT(
            windows::Win32::Graphics::Gdi::GetStockObject(windows::Win32::Graphics::Gdi::NULL_BRUSH)
                .0 as isize,
        ),
        WM_LBUTTONDOWN if lparam.0 as i16 as i32 >= host.s(LOGICAL_WIDTH - 16.) => {
            if let Some((top, len, ratio)) = host.scrollbar() {
                let y = (lparam.0 >> 16) as i16 as f32 / host.dpi_scale.get();
                let offset = if (top..=top + len).contains(&y) {
                    y - top
                } else {
                    len / 2.
                };
                host.thumb_grab.set(Some(offset));
                let _ = SetCapture(hwnd);
                host.set_scroll_y(hwnd, (y - offset - 8.) / ratio);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE if host.thumb_grab.get().is_some() => {
            if let (Some(offset), Some((_, _, ratio))) = (host.thumb_grab.get(), host.scrollbar()) {
                let y = (lparam.0 >> 16) as i16 as f32 / host.dpi_scale.get();
                host.set_scroll_y(hwnd, (y - offset - 8.) / ratio);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP if host.thumb_grab.take().is_some() => {
            let _ = ReleaseCapture();
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            host.thumb_grab.set(None);
            LRESULT(0)
        }
        WM_SIZE if !host.hwnd.get().0.is_null() => {
            host.resize(hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
            if let Ok(mut renderer) = host.renderer.try_borrow_mut() {
                renderer.take();
            }
            if msg == WM_SETTINGCHANGE {
                let is_color_set = if lparam.0 != 0 {
                    PCWSTR(lparam.0 as *const u16)
                        .to_string()
                        .is_ok_and(|s| s == "ImmersiveColorSet")
                } else {
                    false
                };
                if is_color_set || wparam.0 == 0 {
                    let next_light = theme::detect_windows_light_theme();
                    if next_light != host.light_theme.get() {
                        host.apply_theme(hwnd, next_light);
                    }
                }
            }
            if msg == WM_DISPLAYCHANGE
                || wparam.0 == 0
                || wparam.0 == SPI_SETDESKWALLPAPER.0 as usize
            {
                let device = host.state.borrow().monitor_device.clone();
                host.ensure_wallpaper_loaded(&device, true);
            }
            let _ = RedrawWindow(
                Some(hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_NOERASE,
            );
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == ANIM_TIMER_ID => {
            host.step_animations(hwnd);
            LRESULT(0)
        }
        WM_KEYDOWN if page_key(wparam).is_some() => {
            host.set_scroll_y(
                hwnd,
                host.scroll_y.get() + page_key(wparam).unwrap() * (host.height.get() - 48.).max(1.),
            );
            LRESULT(0)
        }
        WM_TIMECHANGE => {
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            paint::draw(host, dc, rc, None);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DRAWITEM => {
            let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
            paint::draw(host, dis.hDC, dis.rcItem, Some(dis));
            LRESULT(1)
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as u32;
            let suggested = if lparam.0 != 0 {
                Some(*(lparam.0 as *const RECT))
            } else {
                None
            };
            host.apply_dpi(hwnd, new_dpi, suggested);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let max_s = host.max_scroll_for_tab(host.active_tab.get());
            if max_s > 0.0 {
                let delta = (wparam.0 >> 16) as i16 as f32;
                let step = -(delta / 120.0) * 36.0;
                host.set_scroll_y(hwnd, host.scroll_y.get() + step);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if code == BN_CLICKED {
                match id {
                    ID_TAB_APPEARANCE => host.set_active_tab(hwnd, SettingsTab::Appearance),
                    ID_TAB_WIDGET => host.set_active_tab(hwnd, SettingsTab::Widget),
                    ID_TAB_BEHAVIOR => host.set_active_tab(hwnd, SettingsTab::Behavior),
                    ID_TAB_ABOUT => host.set_active_tab(hwnd, SettingsTab::About),
                    ID_BTN_RELEASE
                        if host.active_tab.get() == SettingsTab::About
                            && host.state.borrow().sidebar_update_enabled =>
                    {
                        host.emit(SettingsAction::ApplyUpdate)
                    }
                    ID_SKIN_OLED => host.emit(SettingsAction::SetSkin(0)),
                    ID_SKIN_PAPER => host.emit(SettingsAction::SetSkin(2)),
                    ID_CARD_NOTCH => host.emit(SettingsAction::SetShape(0)),
                    ID_CARD_CAPSULE => host.emit(SettingsAction::SetShape(1)),
                    id if SCALE_IDS.contains(&id) => host.emit(SettingsAction::SetScale(
                        SCALE_IDS.iter().position(|v| *v == id).unwrap() as i32,
                    )),
                    ID_BTN_MONITOR => host.open_monitor_menu(hwnd),
                    ID_LANG_ID => host.emit(SettingsAction::SetLanguage(0)),
                    ID_LANG_EN => host.emit(SettingsAction::SetLanguage(1)),
                    ID_CHK_REDUCED => {
                        let next = !host.state.borrow().reduced_motion;
                        host.emit(SettingsAction::SetReducedMotion(next));
                    }
                    id if WROW_UP_IDS.contains(&id) => {
                        let idx = WROW_UP_IDS.iter().position(|v| *v == id).unwrap();
                        if idx > 0 {
                            host.emit(SettingsAction::MoveWidgetOrder(idx, idx - 1));
                        }
                    }
                    id if WROW_DN_IDS.contains(&id) => {
                        let idx = WROW_DN_IDS.iter().position(|v| *v == id).unwrap();
                        if idx + 1 < WROW_DN_IDS.len() {
                            host.emit(SettingsAction::MoveWidgetOrder(idx, idx + 1));
                        }
                    }
                    id if WROW_TOG_IDS.contains(&id) => {
                        let idx = WROW_TOG_IDS.iter().position(|v| *v == id).unwrap();
                        let (mode, next_enabled, enabled_count) = {
                            let st = host.state.borrow();
                            let mode = st.picker_order[idx];
                            let currently_on = !st.disabled_widgets.contains(&mode);
                            let count = st
                                .picker_order
                                .iter()
                                .filter(|m| !st.disabled_widgets.contains(m))
                                .count();
                            (mode, !currently_on, count)
                        };
                        if next_enabled || enabled_count > 1 {
                            host.emit(SettingsAction::SetWidgetEnabled(mode, next_enabled));
                        }
                    }
                    ID_CHK_LYRICS => {
                        let next = !host.state.borrow().lyrics_enabled;
                        host.emit(SettingsAction::SetLyricsEnabled(next));
                    }
                    ID_CHK_LYRICS_ONLINE => {
                        let next = !host.state.borrow().lyrics_online_enabled;
                        host.emit(SettingsAction::SetLyricsOnlineEnabled(next));
                    }
                    ID_OPEN_HOVER => host.emit(SettingsAction::SetOpenMode(IslandOpenMode::Hover)),
                    ID_OPEN_CLICK => host.emit(SettingsAction::SetOpenMode(IslandOpenMode::Click)),
                    id if HOVER_DELAY_IDS.contains(&id) => {
                        if host.state.borrow().open_mode == IslandOpenMode::Hover {
                            let idx = HOVER_DELAY_IDS.iter().position(|v| *v == id).unwrap();
                            host.emit(SettingsAction::SetHoverOpenDelayMs(
                                HOVER_DELAY_PRESETS_MS[idx],
                            ));
                        }
                    }
                    ID_CHK_HIDE_IDLE => {
                        let next = !host.state.borrow().hide_when_idle;
                        host.emit(SettingsAction::SetHideWhenIdle(next));
                    }
                    ID_CHK_HOTKEY => {
                        let next = !host.state.borrow().hotkey_enabled;
                        host.emit(SettingsAction::SetHotkeyEnabled(next));
                    }
                    ID_CHK_QUIET_FOCUS => {
                        let next = !host.state.borrow().quiet_focus_mode;
                        host.emit(SettingsAction::SetQuietFocusMode(next));
                    }
                    ID_CHK_AUTO_HIDE_FS => {
                        let next = !host.state.borrow().auto_hide_fullscreen;
                        host.emit(SettingsAction::SetAutoHideFullscreen(next));
                    }
                    ID_CHK_AUTO_HIDE_MAX => {
                        let next = !host.state.borrow().auto_hide_maximized;
                        host.emit(SettingsAction::SetAutoHideMaximized(next));
                    }
                    ID_FS_SMART_PEEK => {
                        let st = host.state.borrow();
                        if st.auto_hide_fullscreen || st.auto_hide_maximized {
                            drop(st);
                            host.emit(SettingsAction::SetFullscreenStyle(
                                FullscreenStyle::SmartPeek,
                            ));
                        }
                    }
                    ID_FS_TOTAL_HIDE => {
                        let st = host.state.borrow();
                        if st.auto_hide_fullscreen || st.auto_hide_maximized {
                            drop(st);
                            host.emit(SettingsAction::SetFullscreenStyle(
                                FullscreenStyle::TotalHide,
                            ));
                        }
                    }
                    ID_CHK_STARTUP => {
                        let next = !host.state.borrow().startup_enabled;
                        host.emit(SettingsAction::SetStartupEnabled(next));
                    }
                    ID_BTN_CHECK_UPDATE => host.emit(SettingsAction::CheckUpdate),
                    ID_CHK_AUTO_UPDATE => {
                        let next = !host.state.borrow().auto_check_updates;
                        host.emit(SettingsAction::SetAutoCheckUpdates(next));
                    }
                    ID_CHANGELOG_HDR_0..=ID_CHANGELOG_HDR_2 => {
                        let idx = (id - ID_CHANGELOG_HDR_0) as usize;
                        {
                            let mut expanded = host.changelog_expanded.borrow_mut();
                            expanded[idx] = !expanded[idx];
                        }
                        let max_s = host.max_scroll_for_tab(SettingsTab::About);
                        if host.scroll_y.get() > max_s {
                            host.scroll_y.set(max_s);
                        }
                        host.position_active_tab_controls(hwnd);
                    }
                    ID_BTN_CHANGELOG => host.emit(SettingsAction::OpenChangelog),
                    ID_BTN_REPO => host.emit(SettingsAction::OpenRepo),
                    ID_BTN_RESET => {
                        let english = host.state.borrow().language == 1;
                        if reset::confirm(hwnd, english) {
                            host.emit(SettingsAction::ResetDefaults);
                        }
                    }

                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            host.emit(SettingsAction::Close);
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == VK_TAB.0 as usize => {
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            if let Ok(next) = GetNextDlgTabItem(hwnd, None, shift) {
                if !next.0.is_null() {
                    host.scroll_control_into_view(hwnd, next);
                    let _ = SetFocus(Some(next));
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            host.emit(SettingsAction::Close);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::theme::rgb_to_colorref;
    use super::*;

    #[test]
    fn settings_labels_cover_both_languages_without_technical_or_telemetry_clutter() {
        for lang in [0, 1] {
            let l = SettingsLabels::from_language(lang);
            assert!(!l.tab_appearance.is_empty());
            assert!(!l.tab_widget.is_empty());
            assert!(!l.tab_behavior.is_empty());
            assert!(!l.tab_about.is_empty());
            assert_eq!(l.skin_oled, "OLED");
            assert_eq!(l.skin_paper, "Warm Paper");
            assert!(!l.skin_oled.to_ascii_lowercase().contains("apple"));

            // Ensure real registered hotkeys are documented accurately.
            assert!(l.row_hotkey.contains("Alt + Shift + I"));
            assert!(l.fs_total_hide_sub.contains("Alt + G"));

            // No VRAM/CPU/RAM/Direct2D/telemetry bragging clutter in About or labels.
            let combined = format!(
                "{} {} {} {}",
                l.about_desc,
                l.about_update_title,
                l.about_auto_check_update_sub,
                l.about_license_sub
            )
            .to_ascii_lowercase();
            for banned in [
                "vram",
                "direct2d",
                "ram",
                "cpu",
                "telemetry",
                "telemetri",
                "phone home",
            ] {
                assert!(
                    !combined.contains(banned),
                    "unexpected term `{banned}` in lang={lang}"
                );
            }
        }
    }

    #[test]
    fn skin_slots_expose_only_oled_and_warm_paper_with_real_enum_indices() {
        assert_eq!(SKIN_SLOTS, [(ID_SKIN_OLED, 0), (ID_SKIN_PAPER, 2)]);
        assert_eq!(normalized_skin_index(0), 0);
        assert_eq!(normalized_skin_index(1), 0);
        assert_eq!(normalized_skin_index(2), 2);
        assert_eq!(normalized_skin_index(3), 2);
        let oled = control_rect_dip(ID_SKIN_OLED).unwrap();
        let paper = control_rect_dip(ID_SKIN_PAPER).unwrap();
        assert!((oled.w - paper.w).abs() < 0.01);
        // Inner 292x72 crop sits 4px inside the padded 300x106 button rect.
        assert!((oled.x + 4.0 - CONTENT_X).abs() < 0.01);
        assert!((paper.x + paper.w - 4.0 - (CONTENT_X + CONTENT_W)).abs() < 0.01);
    }

    #[test]
    fn swap_widget_order_moves_and_respects_bounds() {
        let base = [PanelTab::Music, PanelTab::Time, PanelTab::Device];
        assert_eq!(swap_widget_order(base, 0, true), None);
        assert_eq!(swap_widget_order(base, 2, false), None);
        assert_eq!(
            swap_widget_order(base, 1, true),
            Some([PanelTab::Time, PanelTab::Music, PanelTab::Device])
        );
        assert_eq!(swap_widget_order(base, 1, false), None);
    }

    #[test]
    fn next_monitor_device_cycles_auto_and_detected_monitors() {
        let mons = vec![
            ("\\\\.\\DISPLAY1".into(), "Display 1 (Primary)".into()),
            ("\\\\.\\DISPLAY2".into(), "Display 2".into()),
        ];
        assert_eq!(next_monitor_device("", &mons), "\\\\.\\DISPLAY1");
        assert_eq!(
            next_monitor_device("\\\\.\\DISPLAY1", &mons),
            "\\\\.\\DISPLAY2"
        );
        assert_eq!(next_monitor_device("\\\\.\\DISPLAY2", &mons), "");
        assert_eq!(next_monitor_device("", &[]), "");
    }

    #[test]
    fn default_settings_state_matches_expected_defaults() {
        let s = SettingsState::default();
        assert_eq!(s.scale, 2);
        assert!(!s.hotkey_enabled);
        assert!(s.startup_enabled);
        assert_eq!(
            s.widget_order,
            [PanelTab::Music, PanelTab::Time, PanelTab::Device]
        );
        assert_eq!(s.open_mode, IslandOpenMode::Hover);
        assert_eq!(s.hover_open_delay_ms, 60);
        assert!(s.auto_hide_fullscreen);
        assert!(!s.auto_hide_maximized);
        assert_eq!(s.fullscreen_style, FullscreenStyle::SmartPeek);
        assert!(!s.lyrics_enabled);
        assert!(s.lyrics_online_enabled);
        assert!(!s.quiet_focus_mode);
        assert!(s.auto_check_updates);
        assert!(s.update_button_enabled);
        assert!(!s.sidebar_update_enabled);
        assert_eq!(s.sidebar_update_text, "Belum diperiksa");
    }

    #[test]
    fn every_interactive_control_has_valid_non_overlapping_layout_coords() {
        let fixed_ids = NAV.iter().copied().chain([ID_BTN_RESET]);
        let tab_groups = [
            SettingsTab::Appearance,
            SettingsTab::Widget,
            SettingsTab::Behavior,
            SettingsTab::About,
        ]
        .into_iter()
        .zip(PAGES);

        for id in fixed_ids {
            let r = control_rect_dip(id).expect("layout rect must exist");
            assert!(r.x >= 0.0 && r.y >= 0.0, "negative origin for id={id}");
            assert!(r.w > 0.0 && r.h > 0.0, "empty size for id={id}");
            assert!(
                r.x + r.w <= LOGICAL_WIDTH + 0.5 && r.y + r.h <= LOGICAL_HEIGHT + 0.5,
                "fixed control id={id} overflows logical window bounds"
            );
        }

        for (tab, ids) in tab_groups {
            let max_y = 725.;
            let rects: Vec<(i32, LayoutRect)> = ids
                .iter()
                .filter(|&&id| !matches!(id, ID_CHANGELOG_HDR_0..=ID_BTN_CHANGELOG | ID_BTN_REPO))
                .map(|&id| (id, control_rect_dip(id).expect("missing control placement")))
                .collect();
            for (id, r) in &rects {
                assert!(
                    r.x >= SIDEBAR_WIDTH && r.y >= 0.0,
                    "tab control id={id} enters sidebar or top edge"
                );
                assert!(r.w > 0.0 && r.h > 0.0, "empty size for id={id}");
                assert!(
                    r.x + r.w <= LOGICAL_WIDTH + 0.5 && r.y + r.h <= max_y + 0.5,
                    "tab control id={id} overflows scrollable bounds (max_y={max_y})"
                );
            }
            for i in 0..rects.len() {
                for j in (i + 1)..rects.len() {
                    let (id_a, a) = &rects[i];
                    let (id_b, b) = &rects[j];
                    let overlap_x = a.x < b.x + b.w && b.x < a.x + a.w;
                    let overlap_y = a.y < b.y + b.h && b.y < a.y + a.h;
                    assert!(
                        !(overlap_x && overlap_y),
                        "controls id={id_a} and id={id_b} overlap on {tab:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn native_controls_send_distinct_check_install_and_scale_actions() {
        let actions = Rc::new(RefCell::new(Vec::new()));
        let out = actions.clone();
        let settings = SettingsHost::new(move |a| out.borrow_mut().push(a)).unwrap();
        let h = &settings.host;
        let shown =
            |id| unsafe { GetWindowLongPtrW(h.button(id), GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 };
        let press = |id| unsafe {
            let _ = SendMessageW(
                h.button(id),
                WM_KEYDOWN,
                Some(WPARAM(VK_RETURN.0 as usize)),
                None,
            );
        };
        for (i, id) in SCALE_IDS.into_iter().enumerate() {
            assert!(shown(id));
            press(id);
            assert_eq!(
                actions.borrow_mut().pop(),
                Some(SettingsAction::SetScale(i as i32))
            );
        }
        press(ID_TAB_ABOUT);
        assert!(h.keyboard_focus.get());
        unsafe {
            let tab = h.button(ID_TAB_ABOUT);
            let _ = SendMessageW(tab, WM_LBUTTONDOWN, None, None);
            let _ = SendMessageW(tab, WM_LBUTTONUP, None, None);
        }
        assert!(!h.keyboard_focus.get());
        assert!(shown(ID_BTN_CHECK_UPDATE));
        assert!(!shown(ID_BTN_RELEASE));
        assert!(!shown(ID_SCALE_70));
        settings.apply(&SettingsState {
            available_update_version: Some("1.2.3".into()),
            sidebar_update_enabled: true,
            ..Default::default()
        });
        assert!(shown(ID_BTN_RELEASE));
        press(ID_BTN_CHECK_UPDATE);
        press(ID_BTN_RELEASE);
        assert_eq!(
            *actions.borrow(),
            [SettingsAction::CheckUpdate, SettingsAction::ApplyUpdate]
        );
        h.set_scroll_y(settings.hwnd, f32::INFINITY);
        if let Some((top, len, _)) = h.scrollbar() {
            assert!((top + len - (h.height.get() - 8.)).abs() < 0.01);
        }
        press(ID_TAB_WIDGET);
        assert!(!shown(ID_BTN_RELEASE));
        assert!(shown(ID_BTN_RESET));
        assert!(shown(ID_WROW_0_DN));
    }

    #[test]
    fn direct2d_paints_all_pages_into_a_memory_bitmap() {
        use windows::Win32::Graphics::Gdi::{
            CreateBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetPixel, SelectObject,
        };
        let settings = SettingsHost::new(|_| {}).unwrap();
        let h = &settings.host;
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap = CreateBitmap(850, 720, 1, 32, None);
            let old = SelectObject(dc, bitmap.into());
            h.dpi_scale.set(1.);
            let rc = RECT {
                left: 0,
                top: 0,
                right: 850,
                bottom: 720,
            };
            for tab in [
                SettingsTab::Appearance,
                SettingsTab::Widget,
                SettingsTab::Behavior,
                SettingsTab::About,
            ] {
                let pal = h.palette();
                h.set_active_tab(settings.hwnd, tab);
                paint::draw(h, dc, rc, None);
                assert!(h.renderer.borrow().is_some());
                assert_eq!(GetPixel(dc, 10, 10), COLORREF(rgb_to_colorref(pal.sidebar)));
                assert_eq!(GetPixel(dc, 210, 10), COLORREF(rgb_to_colorref(pal.canvas)));
                // Sample the blue mascot above its eyes.
                let mark = GetPixel(dc, 35, 30).0;
                assert!(mark & 0xff < 0x30 && (mark >> 16) & 0xff > 0xd0);
                let wordmark_expected = if pal.is_light { 0x141110 } else { 0xffffff };
                assert_eq!(GetPixel(dc, 57, 37), COLORREF(wordmark_expected));
                if tab == SettingsTab::About {
                    // Scaled equivalent of sidebar (57, 37) -> solid stem of first 'g' in 136px logo.
                    assert_eq!(
                        GetPixel(dc, CONTENT_X as i32 + 48, 94),
                        COLORREF(wordmark_expected)
                    );
                }
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
        }
    }

    #[test]
    fn reentrant_drawitem_never_leaves_stale_pixels_and_queues_repaint() {
        use windows::Win32::Graphics::Gdi::{
            CreateBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject, FillRect,
            GetPixel, SelectObject,
        };
        let settings = SettingsHost::new(|_| {}).unwrap();
        let h = &settings.host;
        h.dpi_scale.set(1.0);
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap = CreateBitmap(200, 80, 1, 32, None);
            let old = SelectObject(dc, bitmap.into());
            let sentinel = COLORREF(0x00ff_00ff);
            let sentinel_brush = CreateSolidBrush(sentinel);
            for id in [
                ID_TAB_APPEARANCE,
                ID_TAB_WIDGET,
                ID_TAB_BEHAVIOR,
                ID_TAB_ABOUT,
                ID_SKIN_PAPER,
            ] {
                let rc = RECT {
                    left: 0,
                    top: 0,
                    right: 161,
                    bottom: 40,
                };
                let _ = FillRect(dc, &rc, sentinel_brush);
                let dis = DRAWITEMSTRUCT {
                    CtlID: id as u32,
                    hwndItem: h.button(id),
                    hDC: dc,
                    rcItem: rc,
                    ..Default::default()
                };
                // Simulate an outer WM_PAINT holding `h.renderer` during a re-entrant WM_DRAWITEM.
                let guard = h.renderer.borrow_mut();
                paint::draw(h, dc, rc, Some(&dis));
                drop(guard);
                assert_ne!(
                    GetPixel(dc, 80, 20),
                    sentinel,
                    "button {id} retained stale sentinel pixels on re-entrant WM_DRAWITEM"
                );
                assert!(
                    h.deferred_repaints.borrow().contains(&h.button(id)),
                    "button {id} must be queued for real D2D repaint after re-entrancy"
                );
            }
            // Normal draw drains deferred_repaints and paints real opaque content with no hover.
            let rc = RECT {
                left: 0,
                top: 0,
                right: 161,
                bottom: 66,
            };
            let _ = FillRect(dc, &rc, sentinel_brush);
            let dis = DRAWITEMSTRUCT {
                CtlID: ID_SKIN_PAPER as u32,
                hwndItem: h.button(ID_SKIN_PAPER),
                hDC: dc,
                rcItem: rc,
                ..Default::default()
            };
            paint::draw(h, dc, rc, Some(&dis));
            assert!(h.deferred_repaints.borrow().is_empty());
            assert_ne!(GetPixel(dc, 80, 23), sentinel);
            let _ = DeleteObject(sentinel_brush.into());
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
        }
    }

    #[test]
    fn initial_appearance_controls_paint_opaque_without_hover() {
        use windows::Win32::Graphics::Gdi::{
            CreateBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject, FillRect,
            GetPixel, SelectObject,
        };
        let settings = SettingsHost::new(|_| {}).unwrap();
        let h = &settings.host;
        h.dpi_scale.set(1.0);
        unsafe {
            let dc = CreateCompatibleDC(None);
            let sentinel = COLORREF(0x00ff_00ff);
            let sentinel_brush = CreateSolidBrush(sentinel);
            for id in NAV
                .iter()
                .copied()
                .chain(PAGES[0].iter().copied())
                .chain([ID_BTN_RESET])
            {
                let lr = control_rect_dip(id).unwrap();
                let w = lr.w.round() as i32;
                let ht = lr.h.round() as i32;
                let bitmap = CreateBitmap(w, ht, 1, 32, None);
                let old = SelectObject(dc, bitmap.into());
                let rc = RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: ht,
                };
                let _ = FillRect(dc, &rc, sentinel_brush);
                let dis = DRAWITEMSTRUCT {
                    CtlID: id as u32,
                    hwndItem: h.button(id),
                    hDC: dc,
                    rcItem: rc,
                    ..Default::default()
                };
                paint::draw(h, dc, rc, Some(&dis));
                for (px, py) in [(2, 2), (w / 2, ht / 2), (w - 3, ht - 3)] {
                    assert_ne!(
                        GetPixel(dc, px, py),
                        sentinel,
                        "control {id} left unpainted pixel at ({px}, {py}) on initial draw"
                    );
                }
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DeleteObject(sentinel_brush.into());
            let _ = DeleteDC(dc);
        }
    }

    #[test]
    fn scale_buttons_follow_production_order() {
        use crate::core::model::PanelScale;
        assert_eq!(
            PanelScale::ALL.map(|s| (s.factor() * 100.).round() as u32),
            [70, 80, 90, 100, 120]
        );
        assert!(SCALE_IDS
            .windows(2)
            .all(|p| control_rect_dip(p[0]).unwrap().x < control_rect_dip(p[1]).unwrap().x));
    }
    #[test]
    fn behavior_labels_cover_open_mode_and_maximized_hide_in_both_languages() {
        for lang in [0, 1] {
            let l = SettingsLabels::from_language(lang);
            assert!(!l.row_open_mode.is_empty());
            assert!(!l.row_open_mode_sub.is_empty());
            assert!(!l.open_mode_hover.is_empty());
            assert!(!l.open_mode_click.is_empty());
            assert!(!l.row_auto_hide_max.is_empty());
            assert!(!l.row_auto_hide_max_sub.is_empty());
            assert!(!l.sec_focus_fullscreen.is_empty());
            assert!(!l.row_fs_style.is_empty());
        }
    }

    #[test]
    fn about_whats_new_layout_orders_sections_and_expands_without_overlap() {
        let releases = applicable_changelog_releases(EMBEDDED_CHANGELOG, "0.3.6", 3);
        assert_eq!(releases.len(), 3);

        let collapsed = compute_about_layout(&releases, &[false, false, false], None);
        assert!(collapsed.whats_new_sec_y >= 300.0);
        assert!(collapsed.card_top > collapsed.whats_new_sec_y);
        assert!(collapsed.card_bottom > collapsed.link_row_y);
        assert!(collapsed.project_sec_y > collapsed.card_bottom);
        assert!(collapsed.project_card_top > collapsed.project_sec_y);
        assert!(collapsed.btn_repo_y >= collapsed.project_card_top);

        let with_preview = compute_about_layout(
            &releases,
            &[true, true, true],
            Some("• First update bullet\n• Second update bullet with extra detail"),
        );
        assert_eq!(with_preview.preview_top, Some(with_preview.card_top));
        assert!(with_preview.preview_bottom.unwrap() <= with_preview.releases[0].header_y);
        assert!(with_preview.content_height > collapsed.content_height);
        assert!(with_preview.content_height > LOGICAL_HEIGHT);
        assert!(with_preview.project_sec_y > with_preview.card_bottom);
        assert!(with_preview.releases.iter().all(|r| r.expanded));
        for pair in with_preview.releases.windows(2) {
            assert!(pair[0].body_bottom <= pair[1].header_y);
        }
        assert!(with_preview.releases.last().unwrap().body_bottom <= with_preview.link_row_y);
    }

    #[test]
    fn whats_new_labels_cover_both_languages() {
        for lang in [0, 1] {
            let l = SettingsLabels::from_language(lang);
            assert!(!l.sec_whats_new.is_empty());
            assert!(!l.sec_whats_new_sub.is_empty());
            assert!(!l.whats_new_installed.is_empty());
            assert!(!l.whats_new_view_full.is_empty());
            assert!(!l.whats_new_no_preview.is_empty());
            assert!(!l.whats_new_view_full.contains('→'));
        }
    }

    #[test]
    fn sidebar_order_has_four_tabs() {
        assert_eq!(
            NAV,
            &[
                ID_TAB_APPEARANCE,
                ID_TAB_WIDGET,
                ID_TAB_BEHAVIOR,
                ID_TAB_ABOUT,
            ]
        );
        assert_eq!(SettingsTab::Appearance as usize, 0);
        assert_eq!(SettingsTab::Widget as usize, 1);
        assert_eq!(SettingsTab::Behavior as usize, 2);
        assert_eq!(SettingsTab::About as usize, 3);
        let en = SettingsLabels::from_language(1);
        assert_eq!(
            [
                en.tab_appearance.as_str(),
                en.tab_widget.as_str(),
                en.tab_behavior.as_str(),
                en.tab_about.as_str(),
            ],
            ["Appearance", "Widgets", "Behavior", "About"]
        );
        let id = SettingsLabels::from_language(0);
        assert_eq!(
            [
                id.tab_appearance.as_str(),
                id.tab_widget.as_str(),
                id.tab_behavior.as_str(),
                id.tab_about.as_str(),
            ],
            ["Tampilan", "Widget", "Perilaku", "Tentang"]
        );
    }

    #[test]
    fn widgets_tab_toggles_reorders_and_dims_lyrics_when_music_off() {
        use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

        let actions = Rc::new(RefCell::new(Vec::new()));
        let out = actions.clone();
        let mut settings = SettingsHost::new(move |a| out.borrow_mut().push(a)).unwrap();
        let h = Rc::clone(&settings.host);
        let shown =
            |id| unsafe { GetWindowLongPtrW(h.button(id), GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 };
        let enabled = |id| unsafe { IsWindowEnabled(h.button(id)).as_bool() };
        let press = |id| unsafe {
            let _ = SendMessageW(
                h.button(id),
                WM_KEYDOWN,
                Some(WPARAM(VK_RETURN.0 as usize)),
                None,
            );
        };

        settings.show_tab(SettingsTab::Widget);
        // Row 0 hides Up, Row 2 hides Down.
        assert!(!shown(ID_WROW_0_UP));
        assert!(shown(ID_WROW_0_DN));
        assert!(shown(ID_WROW_2_UP));
        assert!(!shown(ID_WROW_2_DN));
        assert!(enabled(ID_CHK_LYRICS));
        assert!(enabled(ID_CHK_LYRICS_ONLINE));

        press(ID_WROW_0_DN);
        press(ID_WROW_2_UP);
        press(ID_WROW_0_TOG);
        assert_eq!(
            *actions.borrow(),
            [
                SettingsAction::MoveWidgetOrder(0, 1),
                SettingsAction::MoveWidgetOrder(2, 1),
                SettingsAction::SetWidgetEnabled(PanelMode::Music, false),
            ]
        );

        // When Music is disabled, both lyrics toggles are disabled.
        settings.apply(&SettingsState {
            disabled_widgets: vec![PanelMode::Music],
            ..Default::default()
        });
        assert!(!enabled(ID_CHK_LYRICS));
        assert!(!enabled(ID_CHK_LYRICS_ONLINE));

        // When only Focus remains enabled, Focus toggle is disabled so last widget cannot turn off.
        settings.apply(&SettingsState {
            disabled_widgets: vec![PanelMode::Music, PanelMode::ControlCenter],
            ..Default::default()
        });
        assert!(!enabled(ID_WROW_1_TOG));
        assert!(enabled(ID_WROW_0_TOG));
        assert!(enabled(ID_WROW_2_TOG));
    }

    #[test]
    fn behavior_hover_delay_controls_enable_disable_and_emit_presets() {
        use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;

        assert_eq!(hover_delay_preset_index(0), 0);
        assert_eq!(hover_delay_preset_index(60), 0);
        assert_eq!(hover_delay_preset_index(80), 0);
        assert_eq!(hover_delay_preset_index(81), 1);
        assert_eq!(hover_delay_preset_index(100), 1);
        assert_eq!(hover_delay_preset_index(150), 1);
        assert_eq!(hover_delay_preset_index(151), 2);
        assert_eq!(hover_delay_preset_index(200), 2);
        assert_eq!(hover_delay_preset_index(290), 2);

        let actions = Rc::new(RefCell::new(Vec::new()));
        let out = actions.clone();
        let mut settings = SettingsHost::new(move |a| out.borrow_mut().push(a)).unwrap();
        let h = Rc::clone(&settings.host);
        let enabled = |id| unsafe { IsWindowEnabled(h.button(id)).as_bool() };
        let press = |id| unsafe {
            let _ = SendMessageW(
                h.button(id),
                WM_KEYDOWN,
                Some(WPARAM(VK_RETURN.0 as usize)),
                None,
            );
        };

        settings.show_tab(SettingsTab::Behavior);
        for id in HOVER_DELAY_IDS {
            assert!(
                enabled(id),
                "hover delay id={id} should be enabled in Hover mode"
            );
            press(id);
        }
        assert_eq!(
            *actions.borrow(),
            [
                SettingsAction::SetHoverOpenDelayMs(60),
                SettingsAction::SetHoverOpenDelayMs(100),
                SettingsAction::SetHoverOpenDelayMs(200),
            ]
        );

        // Switching to Click disables all three hover delay segments and blocks emission.
        actions.borrow_mut().clear();
        settings.apply(&SettingsState {
            open_mode: IslandOpenMode::Click,
            hover_open_delay_ms: 100,
            ..Default::default()
        });
        for id in HOVER_DELAY_IDS {
            assert!(
                !enabled(id),
                "hover delay id={id} should be disabled in Click mode"
            );
            press(id);
        }
        assert!(actions.borrow().is_empty());

        // Selection reflects hover_open_delay_ms thresholds accurately.
        for (ms, expected_idx) in [(60, 0), (80, 0), (81, 1), (100, 1), (150, 1), (200, 2)] {
            let st = SettingsState {
                open_mode: IslandOpenMode::Hover,
                hover_open_delay_ms: ms,
                ..Default::default()
            };
            for (i, id) in HOVER_DELAY_IDS.into_iter().enumerate() {
                assert_eq!(
                    WindowHost::control_selected(SettingsTab::Behavior, &st, id),
                    Some(i == expected_idx),
                    "delay={ms} id={id}"
                );
            }
        }
    }

    #[test]
    fn dark_and_light_theme_palettes_paint_distinct_surfaces() {
        use windows::Win32::Graphics::Gdi::{
            CreateBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetPixel, SelectObject,
        };
        let settings = SettingsHost::new(|_| {}).unwrap();
        let h = &settings.host;
        h.dpi_scale.set(1.0);
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap = CreateBitmap(850, 720, 1, 32, None);
            let old = SelectObject(dc, bitmap.into());
            let rc = RECT {
                left: 0,
                top: 0,
                right: 850,
                bottom: 720,
            };
            h.set_active_tab(settings.hwnd, SettingsTab::Appearance);
            for light in [false, true] {
                h.apply_theme(settings.hwnd, light);
                let pal = SettingsPalette::for_light(light);
                paint::draw(h, dc, rc, None);
                assert_eq!(GetPixel(dc, 10, 10), COLORREF(rgb_to_colorref(pal.sidebar)));
                assert_eq!(GetPixel(dc, 210, 10), COLORREF(rgb_to_colorref(pal.canvas)));
                assert_eq!(
                    GetPixel(dc, CONTENT_X as i32 + 10, 396),
                    COLORREF(rgb_to_colorref(pal.card))
                );
                let wordmark_expected = if light { 0x141110 } else { 0xffffff };
                assert_eq!(GetPixel(dc, 57, 37), COLORREF(wordmark_expected));
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
        }
    }
}
