//! Native Win32 dark-mode settings window for GogoIsland (zero external UI runtime).
//!
//! Modern 4-tab sidebar layout (`Tampilan`, `Widget`, `Perilaku`, `Tentang`) built purely
//! with Win32 owner-drawn controls (zero legacy Windows comboboxes), `DWMWA_USE_IMMERSIVE_DARK_MODE`,
//! Laguna-themed dark surfaces, surface-skin cards with material dots, Notch/Capsule shape cards,
//! segmented scale/language/hover-speed pills, monitor selector pill, fullscreen mode cards,
//! and a 2-way synced widget reorder list.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::OnceLock;

use crate::core::model::{FullscreenStyle, PanelTab, HOVER_DELAY_PRESETS_MS};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, Ellipse, FillRect,
    GetStockObject, InvalidateRect, Rectangle, RoundRect, SelectObject, SetBkColor, SetBkMode,
    SetDCBrushColor, SetTextColor, UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DC_BRUSH,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, FF_SWISS, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT, NULL_PEN,
    OUT_DEFAULT_PRECIS, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED, WC_BUTTONW, WC_STATICW};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, DrawIconEx, GetWindowLongPtrW,
    LoadCursorW, LoadImageW, RegisterClassExW, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowTextW, ShowWindow, SystemParametersInfoW, BM_GETCHECK, BM_SETCHECK,
    BN_CLICKED, BS_AUTOCHECKBOX, BS_OWNERDRAW, BS_PUSHBUTTON, DI_NORMAL, GWLP_USERDATA, HICON,
    HMENU, IDC_ARROW, IMAGE_ICON, LR_DEFAULTCOLOR, SPI_GETWORKAREA, SW_HIDE, SW_SHOW,
    SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_KEYDOWN, WM_NCCREATE, WM_PAINT,
    WM_SETFONT, WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
    WS_TABSTOP, WS_VISIBLE,
};

const SETTINGS_CLASS: PCWSTR = w!("GogoIslandSettings");
const SETTINGS_TITLE: PCWSTR = w!("GogoIsland Settings");
const LOGICAL_WIDTH: f32 = 640.0;
const LOGICAL_HEIGHT: f32 = 500.0;
const SIDEBAR_WIDTH: f32 = 164.0;

const IDI_APP_ICON: usize = 101;
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

const BST_UNCHECKED: usize = 0;
const BST_CHECKED: usize = 1;

// Sidebar tab IDs
const ID_TAB_APPEARANCE: i32 = 3100;
const ID_TAB_WIDGET: i32 = 3101;
const ID_TAB_BEHAVIOR: i32 = 3102;
const ID_TAB_ABOUT: i32 = 3103;

// Tab 0: Tampilan
const ID_SKIN_OLED: i32 = 3201;
const ID_SKIN_GLASS: i32 = 3202;
const ID_SKIN_LIGHT: i32 = 3204;
const ID_SKIN_PAPER: i32 = 3203;
const ID_CARD_NOTCH: i32 = 3212;
const ID_CARD_CAPSULE: i32 = 3205;
const ID_SCALE_90: i32 = 3206;
const ID_SCALE_100: i32 = 3207;
const ID_SCALE_115: i32 = 3208;
const ID_LANG_ID: i32 = 3209;
const ID_LANG_EN: i32 = 3210;
const ID_CHK_REDUCED: i32 = 3211;

// Tab 1: Widget
const ID_WROW_0_UP: i32 = 3301;
const ID_WROW_0_DN: i32 = 3302;
const ID_WROW_1_UP: i32 = 3303;
const ID_WROW_1_DN: i32 = 3304;
const ID_CHK_LYRICS: i32 = 3310;
const ID_CHK_LYRICS_ONLINE: i32 = 3311;

// Tab 2: Perilaku
const ID_BTN_MONITOR: i32 = 3401;
const ID_HOVER_100: i32 = 3402;
const ID_HOVER_170: i32 = 3403;
const ID_HOVER_280: i32 = 3404;
const ID_CHK_AUTO_HIDE_FS: i32 = 3405;
const ID_FS_SMART_PEEK: i32 = 3406;
const ID_FS_TOTAL_HIDE: i32 = 3407;
const ID_CHK_STARTUP: i32 = 3408;
const ID_CHK_HIDE_IDLE: i32 = 3409;
const ID_CHK_HOTKEY: i32 = 3410;

// Tab 3: Tentang
const ID_ABOUT_LOGO: i32 = 3501;
const ID_BTN_CHECK_UPDATE: i32 = 3502;
const ID_CHK_AUTO_UPDATE: i32 = 3503;

// Footer
const ID_BTN_RESET: i32 = 3601;
const ID_BTN_CLOSE: i32 = 3602;

// Laguna Dark Palette (Win32 COLORREF is 0x00BBGGRR)
const COLOR_BG: COLORREF = COLORREF(0x0017_110E); // #0E1117
const COLOR_SIDEBAR_BG: COLORREF = COLORREF(0x001E_1713); // #13171E
const COLOR_CARD_BG: COLORREF = COLORREF(0x002B_211B); // #1B212B
const COLOR_CARD_HOVER: COLORREF = COLORREF(0x0037_2A22); // #222A37
const COLOR_CARD_BORDER: COLORREF = COLORREF(0x004D_3D32); // #323D4D
const COLOR_DIVIDER: COLORREF = COLORREF(0x0035_2B24); // #242B35
const COLOR_ACCENT_LAGUNA: COLORREF = COLORREF(0x00FF_840A); // #0A84FF
const COLOR_ACCENT_SOFT: COLORREF = COLORREF(0x0046_2A13); // #132A46
const COLOR_TEXT_PRIMARY: COLORREF = COLORREF(0x00F7_F5F5); // #F5F5F7
const COLOR_TEXT_MUTED: COLORREF = COLORREF(0x00C4_B3A4); // #A4B3C4
const COLOR_PREVIEW_SCREEN: COLORREF = COLORREF(0x0056_3E2D); // #2D3E56

// Surface material dot colors (0x00BBGGRR)
const COLOR_DOT_OLED: COLORREF = COLORREF(0x0000_0000); // #000000
const COLOR_DOT_GLASS: COLORREF = COLORREF(0x0034_2620); // #202634
const COLOR_DOT_PAPER: COLORREF = COLORREF(0x00F2_F6F7); // #F7F6F2

thread_local! {
    static PENDING_HOST: Cell<isize> = const { Cell::new(0) };
}

static CLASS_REGISTRATION: OnceLock<Result<(), String>> = OnceLock::new();

/// Active settings sidebar tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance = 0,
    Widget = 1,
    Behavior = 2,
    About = 3,
}

/// User intent emitted by the settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    SetShape(i32),
    SetSkin(i32),
    SetWidgetOrder([PanelTab; 3]),
    SetScale(i32),
    SetLanguage(i32),
    SetHideWhenIdle(bool),
    SetReducedMotion(bool),
    SetHotkeyEnabled(bool),
    SetLyricsEnabled(bool),
    SetLyricsOnlineEnabled(bool),
    SetMonitorDevice(String),
    SetHoverOpenDelayMs(u32),
    SetAutoHideFullscreen(bool),
    SetFullscreenStyle(FullscreenStyle),
    SetStartupEnabled(bool),
    SetAutoCheckUpdates(bool),
    CheckUpdate,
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
    pub skin_glass: String,
    pub skin_paper: String,
    pub sec_shape: String,
    pub shape_notch: String,
    pub shape_capsule: String,
    pub row_scale: String,
    pub scale_90: String,
    pub scale_100: String,
    pub scale_115: String,
    pub row_language: String,
    pub lang_id: String,
    pub lang_en: String,
    pub row_reduced_motion: String,
    pub sec_widget_order: String,
    pub widget_order_hint: String,
    pub sec_lyrics: String,
    pub row_lyrics_default: String,
    pub row_lyrics_online: String,
    pub sec_monitor: String,
    pub monitor_auto: String,
    pub sec_hover_speed: String,
    pub sec_fullscreen: String,
    pub row_auto_hide_fs: String,
    pub fs_smart_peek: String,
    pub fs_smart_peek_sub: String,
    pub fs_total_hide: String,
    pub fs_total_hide_sub: String,
    pub sec_system: String,
    pub row_startup: String,
    pub row_hide_idle: String,
    pub row_hotkey: String,
    pub about_desc: String,
    pub about_check_update: String,
    pub about_auto_check_update: String,
    pub about_update_title: String,
    pub about_update_body: String,
    pub reset_button: String,
    pub close_button: String,
}

impl SettingsLabels {
    pub fn from_language(lang_code: i32) -> Self {
        if lang_code == 1 {
            Self {
                title_text: "GogoIsland Settings".into(),
                tab_appearance: "Appearance".into(),
                tab_widget: "Widgets".into(),
                tab_behavior: "Behavior".into(),
                tab_about: "About".into(),
                sec_skin: "Island Surface".into(),
                skin_oled: "Apple OLED".into(),
                skin_glass: "Frost Dark".into(),
                skin_paper: "Warm Paper".into(),
                sec_shape: "Island Shape".into(),
                shape_notch: "Notch".into(),
                shape_capsule: "Capsule".into(),
                row_scale: "Scale".into(),
                scale_90: "90%".into(),
                scale_100: "100%".into(),
                scale_115: "115%".into(),
                row_language: "Language".into(),
                lang_id: "Indonesia".into(),
                lang_en: "English".into(),
                row_reduced_motion: "Reduce motion animations".into(),
                sec_widget_order: "Active Widget Order".into(),
                widget_order_hint: "Synced 2-way with the Expanded Widget Picker.".into(),
                sec_lyrics: "Music Lyrics".into(),
                row_lyrics_default: "Open Music Lyrics by default".into(),
                row_lyrics_online: "Allow online lyrics lookup (lrclib.net)".into(),
                sec_monitor: "Target Monitor".into(),
                monitor_auto: "Auto (Primary Monitor)".into(),
                sec_hover_speed: "Hover Open Speed".into(),
                sec_fullscreen: "Fullscreen".into(),
                row_auto_hide_fs: "Hide automatically during fullscreen".into(),
                fs_smart_peek: "Smart Peek".into(),
                fs_smart_peek_sub: "Thin top edge handle · hover to peek".into(),
                fs_total_hide: "Total Hide".into(),
                fs_total_hide_sub: "0px hidden · press Alt + G to peek".into(),
                sec_system: "System".into(),
                row_startup: "Launch when Windows starts".into(),
                row_hide_idle: "Hide island when idle".into(),
                row_hotkey: "Global shortcut (Ctrl + Alt + I)".into(),
                about_desc: "A focus companion & quick controls on top of Windows for daily study and productivity.".into(),
                about_check_update: "Check for Updates".into(),
                about_auto_check_update: "Check for updates automatically (once daily on launch)".into(),
                about_update_title: "GogoIsland Updates".into(),
                about_update_body: format!(
                    "You are running GogoIsland v{APP_VERSION}.\n\nGogoIsland has zero telemetry and does not phone home automatically. Visit the GitHub Releases page (ajimikoo/GogoIsland) to check for newer releases."
                ),
                reset_button: "Reset Defaults".into(),
                close_button: "Close".into(),
            }
        } else {
            Self {
                title_text: "Pengaturan GogoIsland".into(),
                tab_appearance: "Tampilan".into(),
                tab_widget: "Widget".into(),
                tab_behavior: "Perilaku".into(),
                tab_about: "Tentang".into(),
                sec_skin: "Permukaan Island".into(),
                skin_oled: "Apple OLED".into(),
                skin_glass: "Frost Dark".into(),
                skin_paper: "Warm Paper".into(),
                sec_shape: "Bentuk Island".into(),
                shape_notch: "Notch".into(),
                shape_capsule: "Capsule".into(),
                row_scale: "Skala".into(),
                scale_90: "90%".into(),
                scale_100: "100%".into(),
                scale_115: "115%".into(),
                row_language: "Bahasa".into(),
                lang_id: "Indonesia".into(),
                lang_en: "English".into(),
                row_reduced_motion: "Kurangi animasi gerakan".into(),
                sec_widget_order: "Urutan Widget".into(),
                widget_order_hint: "Tersinkron 2 arah dengan Widget Picker di panel Expanded.".into(),
                sec_lyrics: "Lirik Music".into(),
                row_lyrics_default: "Lirik Music Default Terbuka".into(),
                row_lyrics_online: "Izinkan pencarian lirik daring (lrclib.net)".into(),
                sec_monitor: "Monitor Target".into(),
                monitor_auto: "Otomatis (Monitor Utama)".into(),
                sec_hover_speed: "Kecepatan Hover Buka".into(),
                sec_fullscreen: "Mode Layar Penuh".into(),
                row_auto_hide_fs: "Sembunyikan saat Fullscreen".into(),
                fs_smart_peek: "Smart Peek".into(),
                fs_smart_peek_sub: "Garis tipis di tepi atas · hover untuk mengintip".into(),
                fs_total_hide: "Sembunyi Total".into(),
                fs_total_hide_sub: "0px tersembunyi · tekan Alt + G untuk mengintip".into(),
                sec_system: "Sistem".into(),
                row_startup: "Mulai saat Windows Menyala".into(),
                row_hide_idle: "Sembunyikan saat idle".into(),
                row_hotkey: "Pintasan global (Ctrl + Alt + I)".into(),
                about_desc: "Teman fokus & kontrol cepat di atas layar Windows untuk belajar dan produktivitas harian.".into(),
                about_check_update: "Cek Update".into(),
                about_auto_check_update: "Cek update otomatis (1× sehari saat dibuka)".into(),
                about_update_title: "Pembaruan GogoIsland".into(),
                about_update_body: format!(
                    "Versi terpasang: GogoIsland v{APP_VERSION}.\n\nGogoIsland tidak mengirim telemetri dan tidak mengecek jaringan otomatis. Kunjungi halaman Releases GitHub (ajimikoo/GogoIsland) untuk melihat versi terbaru."
                ),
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
    pub scale: i32,
    pub language: i32,
    pub hide_when_idle: bool,
    pub reduced_motion: bool,
    pub hotkey_enabled: bool,
    pub lyrics_enabled: bool,
    pub lyrics_online_enabled: bool,
    pub monitor_device: String,
    pub monitors: Vec<(String, String)>,
    pub hover_open_delay_ms: u32,
    pub auto_hide_fullscreen: bool,
    pub fullscreen_style: FullscreenStyle,
    pub startup_enabled: bool,
    pub auto_check_updates: bool,
    pub update_status_text: String,
    pub update_button_text: String,
    pub update_button_enabled: bool,
    pub labels: SettingsLabels,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            shape: 0,
            skin: 0,
            widget_order: [PanelTab::Music, PanelTab::Time, PanelTab::Device],
            scale: 1,
            language: 0,
            hide_when_idle: false,
            reduced_motion: false,
            hotkey_enabled: true,
            lyrics_enabled: false,
            lyrics_online_enabled: true,
            monitor_device: String::new(),
            monitors: Vec::new(),
            hover_open_delay_ms: 170,
            auto_hide_fullscreen: true,
            fullscreen_style: FullscreenStyle::SmartPeek,
            startup_enabled: false,
            auto_check_updates: true,
            update_status_text: String::new(),
            update_button_text: String::new(),
            update_button_enabled: true,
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

fn widget_display_name(tab: PanelTab, english: bool) -> &'static str {
    match tab {
        PanelTab::Music => {
            if english {
                "Music"
            } else {
                "Musik"
            }
        }
        PanelTab::Time => "Pomodoro",
        PanelTab::Device => {
            if english {
                "Device"
            } else {
                "Perangkat"
            }
        }
    }
}

struct WindowHost {
    on_action: Box<dyn Fn(SettingsAction)>,
    dpi_scale: f32,
    bg_brush: HBRUSH,
    sidebar_brush: HBRUSH,
    font_title: HFONT,
    font_section: HFONT,
    font_body: HFONT,
    font_small: HFONT,
    app_icon: HICON,
    active_tab: Cell<SettingsTab>,
    suppress_events: Cell<bool>,
    state: std::cell::RefCell<SettingsState>,

    // Sidebar
    btn_tabs: [HWND; 4],

    // Tab 0: Tampilan
    lbl_sec_skin: HWND,
    btn_skin: [HWND; 4],
    lbl_sec_shape: HWND,
    btn_notch: HWND,
    btn_capsule: HWND,
    lbl_scale: HWND,
    btn_scale: [HWND; 3],
    lbl_lang: HWND,
    btn_lang: [HWND; 2],
    chk_reduced: HWND,

    // Tab 1: Widget
    lbl_sec_widget: HWND,
    lbl_widget_hint: HWND,
    lbl_wrow: [HWND; 2],
    btn_wup: [HWND; 2],
    btn_wdn: [HWND; 2],
    lbl_sec_lyrics: HWND,
    chk_lyrics: HWND,
    chk_lyrics_online: HWND,

    // Tab 2: Perilaku
    lbl_sec_monitor: HWND,
    btn_monitor: HWND,
    lbl_sec_hover: HWND,
    btn_hover: [HWND; 3],
    lbl_sec_fs: HWND,
    chk_auto_hide_fs: HWND,
    btn_fs_smart: HWND,
    btn_fs_total: HWND,
    lbl_sec_system: HWND,
    chk_startup: HWND,
    chk_hide_idle: HWND,
    chk_hotkey: HWND,

    // Tab 3: Tentang
    card_about_logo: HWND,
    lbl_about_title: HWND,
    lbl_about_version: HWND,
    lbl_about_desc: HWND,
    btn_check_update: HWND,
    lbl_update_status: HWND,
    chk_auto_update: HWND,

    // Footer
    btn_reset: HWND,
    btn_close: HWND,
}

impl WindowHost {
    fn emit(&self, action: SettingsAction) {
        if !self.suppress_events.get() {
            (self.on_action)(action);
        }
    }

    fn tab_controls(&self, tab: SettingsTab) -> Vec<HWND> {
        match tab {
            SettingsTab::Appearance => vec![
                self.lbl_sec_skin,
                self.btn_skin[0],
                self.btn_skin[1],
                self.btn_skin[2],
                self.btn_skin[3],
                self.lbl_sec_shape,
                self.btn_notch,
                self.btn_capsule,
                self.lbl_scale,
                self.btn_scale[0],
                self.btn_scale[1],
                self.btn_scale[2],
                self.lbl_lang,
                self.btn_lang[0],
                self.btn_lang[1],
                self.chk_reduced,
            ],
            SettingsTab::Widget => vec![
                self.lbl_sec_widget,
                self.lbl_widget_hint,
                self.lbl_wrow[0],
                self.lbl_wrow[1],
                self.btn_wup[0],
                self.btn_wup[1],
                self.btn_wdn[0],
                self.btn_wdn[1],
                self.lbl_sec_lyrics,
                self.chk_lyrics,
                self.chk_lyrics_online,
            ],
            SettingsTab::Behavior => vec![
                self.lbl_sec_monitor,
                self.btn_monitor,
                self.lbl_sec_hover,
                self.btn_hover[0],
                self.btn_hover[1],
                self.btn_hover[2],
                self.lbl_sec_fs,
                self.chk_auto_hide_fs,
                self.btn_fs_smart,
                self.btn_fs_total,
                self.lbl_sec_system,
                self.chk_startup,
                self.chk_hide_idle,
                self.chk_hotkey,
            ],
            SettingsTab::About => vec![
                self.card_about_logo,
                self.lbl_about_title,
                self.lbl_about_version,
                self.lbl_about_desc,
                self.btn_check_update,
                self.lbl_update_status,
                self.chk_auto_update,
            ],
        }
    }

    fn set_active_tab(&self, hwnd: HWND, tab: SettingsTab) {
        self.active_tab.set(tab);
        for candidate in [
            SettingsTab::Appearance,
            SettingsTab::Widget,
            SettingsTab::Behavior,
            SettingsTab::About,
        ] {
            let cmd = if candidate == tab { SW_SHOW } else { SW_HIDE };
            for child in self.tab_controls(candidate) {
                if !child.0.is_null() {
                    unsafe {
                        let _ = ShowWindow(child, cmd);
                    }
                }
            }
        }
        for &btn in &self.btn_tabs {
            if !btn.0.is_null() {
                unsafe {
                    let _ = InvalidateRect(Some(btn), None, false);
                }
            }
        }
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
    }

    fn sync_widget_rows(&self, state: &SettingsState) {
        let english = state.language == 1;
        for i in 0..2 {
            let name = widget_display_name(state.widget_order[i], english);
            set_text(self.lbl_wrow[i], &format!("{}.  {name}", i + 1));
            unsafe {
                let _ = EnableWindow(self.btn_wup[i], i > 0);
                let _ = EnableWindow(self.btn_wdn[i], i < 1);
            }
        }
    }

    fn apply_state(&self, hwnd: HWND, state: &SettingsState) {
        *self.state.borrow_mut() = state.clone();
        self.suppress_events.set(true);

        let l = &state.labels;
        set_text(hwnd, &l.title_text);

        // Tab 0
        set_text(self.lbl_sec_skin, &l.sec_skin);
        set_text(self.lbl_sec_shape, &l.sec_shape);
        set_text(self.lbl_scale, &l.row_scale);
        set_text(self.lbl_lang, &l.row_language);
        set_text(self.chk_reduced, &l.row_reduced_motion);
        set_checked(self.chk_reduced, state.reduced_motion);

        // Tab 1
        set_text(self.lbl_sec_widget, &l.sec_widget_order);
        set_text(self.lbl_widget_hint, &l.widget_order_hint);
        self.sync_widget_rows(state);
        set_text(self.lbl_sec_lyrics, &l.sec_lyrics);
        set_text(self.chk_lyrics, &l.row_lyrics_default);
        set_checked(self.chk_lyrics, state.lyrics_enabled);
        set_text(self.chk_lyrics_online, &l.row_lyrics_online);
        set_checked(self.chk_lyrics_online, state.lyrics_online_enabled);

        // Tab 2
        set_text(self.lbl_sec_monitor, &l.sec_monitor);
        set_text(self.lbl_sec_hover, &l.sec_hover_speed);
        set_text(self.lbl_sec_fs, &l.sec_fullscreen);
        set_text(self.chk_auto_hide_fs, &l.row_auto_hide_fs);
        set_checked(self.chk_auto_hide_fs, state.auto_hide_fullscreen);
        unsafe {
            let _ = EnableWindow(self.btn_fs_smart, state.auto_hide_fullscreen);
            let _ = EnableWindow(self.btn_fs_total, state.auto_hide_fullscreen);
        }
        set_text(self.lbl_sec_system, &l.sec_system);
        set_text(self.chk_startup, &l.row_startup);
        set_checked(self.chk_startup, state.startup_enabled);
        set_text(self.chk_hide_idle, &l.row_hide_idle);
        set_checked(self.chk_hide_idle, state.hide_when_idle);
        set_text(self.chk_hotkey, &l.row_hotkey);
        set_checked(self.chk_hotkey, state.hotkey_enabled);

        // Tab 3
        set_text(self.lbl_about_title, "GogoIsland");
        set_text(self.lbl_about_version, &format!("v{APP_VERSION}"));
        set_text(self.lbl_about_desc, &l.about_desc);
        let btn_label = if state.update_button_text.is_empty() {
            l.about_check_update.as_str()
        } else {
            state.update_button_text.as_str()
        };
        set_text(self.btn_check_update, btn_label);
        unsafe {
            let _ = EnableWindow(self.btn_check_update, state.update_button_enabled);
        }
        set_text(self.lbl_update_status, &state.update_status_text);
        set_text(self.chk_auto_update, &l.about_auto_check_update);
        set_checked(self.chk_auto_update, state.auto_check_updates);

        // Footer
        set_text(self.btn_reset, &l.reset_button);
        set_text(self.btn_close, &l.close_button);

        self.suppress_events.set(false);

        // Repaint all owner-drawn controls
        for btn in [
            self.btn_tabs[0],
            self.btn_tabs[1],
            self.btn_tabs[2],
            self.btn_tabs[3],
            self.btn_skin[0],
            self.btn_skin[1],
            self.btn_skin[2],
            self.btn_skin[3],
            self.btn_notch,
            self.btn_capsule,
            self.btn_scale[0],
            self.btn_scale[1],
            self.btn_scale[2],
            self.btn_lang[0],
            self.btn_lang[1],
            self.btn_monitor,
            self.btn_hover[0],
            self.btn_hover[1],
            self.btn_hover[2],
            self.btn_fs_smart,
            self.btn_fs_total,
            self.card_about_logo,
        ] {
            if !btn.0.is_null() {
                unsafe {
                    let _ = InvalidateRect(Some(btn), None, false);
                }
            }
        }
    }
}

impl Drop for WindowHost {
    fn drop(&mut self) {
        unsafe {
            if !self.bg_brush.0.is_null() {
                let _ = DeleteObject(self.bg_brush.into());
            }
            if !self.sidebar_brush.0.is_null() {
                let _ = DeleteObject(self.sidebar_brush.into());
            }
            for f in [
                self.font_title,
                self.font_section,
                self.font_body,
                self.font_small,
            ] {
                if !f.0.is_null() {
                    let _ = DeleteObject(f.into());
                }
            }
            if !self.app_icon.0.is_null() {
                let _ = DestroyIcon(self.app_icon);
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

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: s(LOGICAL_WIDTH),
            bottom: s(LOGICAL_HEIGHT),
        };
        unsafe {
            let _ = AdjustWindowRectExForDpi(&mut rect, style, false, WINDOW_EX_STYLE(0), dpi);
        }
        let win_w = rect.right - rect.left;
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
        let win_x = work.left + ((work.right - work.left) - win_w) / 2;
        let win_y = work.top + ((work.bottom - work.top) - win_h) / 2;

        let bg_brush = unsafe { CreateSolidBrush(COLOR_BG) };
        let sidebar_brush = unsafe { CreateSolidBrush(COLOR_SIDEBAR_BG) };
        let font_title = create_ui_font(dpi_scale, 17.0, FW_BOLD.0 as i32);
        let font_section = create_ui_font(dpi_scale, 14.0, FW_SEMIBOLD.0 as i32);
        let font_body = create_ui_font(dpi_scale, 12.0, FW_NORMAL.0 as i32);
        let font_small = create_ui_font(dpi_scale, 11.0, FW_NORMAL.0 as i32);
        let app_icon = load_app_icon(hinst, s(52.0));

        let mut host = Rc::new(WindowHost {
            on_action: Box::new(on_action),
            dpi_scale,
            bg_brush,
            sidebar_brush,
            font_title,
            font_section,
            font_body,
            font_small,
            app_icon,
            active_tab: Cell::new(SettingsTab::Appearance),
            suppress_events: Cell::new(false),
            state: std::cell::RefCell::new(SettingsState::default()),
            btn_tabs: [HWND::default(); 4],
            lbl_sec_skin: HWND::default(),
            btn_skin: [HWND::default(); 4],
            lbl_sec_shape: HWND::default(),
            btn_notch: HWND::default(),
            btn_capsule: HWND::default(),
            lbl_scale: HWND::default(),
            btn_scale: [HWND::default(); 3],
            lbl_lang: HWND::default(),
            btn_lang: [HWND::default(); 2],
            chk_reduced: HWND::default(),
            lbl_sec_widget: HWND::default(),
            lbl_widget_hint: HWND::default(),
            lbl_wrow: [HWND::default(); 2],
            btn_wup: [HWND::default(); 2],
            btn_wdn: [HWND::default(); 2],
            lbl_sec_lyrics: HWND::default(),
            chk_lyrics: HWND::default(),
            chk_lyrics_online: HWND::default(),
            lbl_sec_monitor: HWND::default(),
            btn_monitor: HWND::default(),
            lbl_sec_hover: HWND::default(),
            btn_hover: [HWND::default(); 3],
            lbl_sec_fs: HWND::default(),
            chk_auto_hide_fs: HWND::default(),
            btn_fs_smart: HWND::default(),
            btn_fs_total: HWND::default(),
            lbl_sec_system: HWND::default(),
            chk_startup: HWND::default(),
            chk_hide_idle: HWND::default(),
            chk_hotkey: HWND::default(),
            card_about_logo: HWND::default(),
            lbl_about_title: HWND::default(),
            lbl_about_version: HWND::default(),
            lbl_about_desc: HWND::default(),
            btn_check_update: HWND::default(),
            lbl_update_status: HWND::default(),
            chk_auto_update: HWND::default(),
            btn_reset: HWND::default(),
            btn_close: HWND::default(),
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

        let dark: i32 = 1;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
        }

        if let Some(h) = Rc::get_mut(&mut host) {
            // Sidebar tabs (left 164 DIP)
            let tab_ids = [
                ID_TAB_APPEARANCE,
                ID_TAB_WIDGET,
                ID_TAB_BEHAVIOR,
                ID_TAB_ABOUT,
            ];
            for (i, &id) in tab_ids.iter().enumerate() {
                h.btn_tabs[i] = create_owner_btn(
                    hwnd,
                    hinst,
                    id,
                    s(12.0),
                    s(20.0 + i as f32 * 44.0),
                    s(SIDEBAR_WIDTH - 24.0),
                    s(36.0),
                    h.font_body,
                );
            }

            let cx = SIDEBAR_WIDTH + 24.0;
            let cw = LOGICAL_WIDTH - cx - 24.0; // 428 DIP

            // --- Tab 0: Tampilan ---
            h.lbl_sec_skin =
                create_static(hwnd, hinst, cx, 20.0, cw, 20.0, dpi_scale, h.font_section);
            let skin_gap = 10.0;
            let skin_w = (cw - skin_gap * 3.0) / 4.0;
            let skin_ids = [ID_SKIN_OLED, ID_SKIN_GLASS, ID_SKIN_PAPER, ID_SKIN_LIGHT];
            for (i, &id) in skin_ids.iter().enumerate() {
                h.btn_skin[i] = create_owner_btn(
                    hwnd,
                    hinst,
                    id,
                    s(cx + i as f32 * (skin_w + skin_gap)),
                    s(46.0),
                    s(skin_w),
                    s(64.0),
                    h.font_body,
                );
            }

            h.lbl_sec_shape =
                create_static(hwnd, hinst, cx, 126.0, cw, 20.0, dpi_scale, h.font_section);
            let card_gap = 12.0;
            let card_w = (cw - card_gap) / 2.0;
            h.btn_notch = create_owner_btn(
                hwnd,
                hinst,
                ID_CARD_NOTCH,
                s(cx),
                s(152.0),
                s(card_w),
                s(88.0),
                h.font_body,
            );
            h.btn_capsule = create_owner_btn(
                hwnd,
                hinst,
                ID_CARD_CAPSULE,
                s(cx + card_w + card_gap),
                s(152.0),
                s(card_w),
                s(88.0),
                h.font_body,
            );

            // Owner-drawn segmented Scale pills (90% / 100% / 115%)
            h.lbl_scale =
                create_static(hwnd, hinst, cx, 260.0, 110.0, 22.0, dpi_scale, h.font_body);
            let seg_x = cx + 116.0;
            let seg_w = cw - 116.0;
            let sc_gap = 8.0;
            let sc_w = (seg_w - sc_gap * 2.0) / 3.0;
            for (i, &id) in [ID_SCALE_90, ID_SCALE_100, ID_SCALE_115].iter().enumerate() {
                h.btn_scale[i] = create_owner_btn(
                    hwnd,
                    hinst,
                    id,
                    s(seg_x + i as f32 * (sc_w + sc_gap)),
                    s(254.0),
                    s(sc_w),
                    s(32.0),
                    h.font_body,
                );
            }

            // Owner-drawn segmented Language pills (Indonesia / English)
            h.lbl_lang = create_static(hwnd, hinst, cx, 304.0, 110.0, 22.0, dpi_scale, h.font_body);
            let lg_w = (seg_w - sc_gap) / 2.0;
            for (i, &id) in [ID_LANG_ID, ID_LANG_EN].iter().enumerate() {
                h.btn_lang[i] = create_owner_btn(
                    hwnd,
                    hinst,
                    id,
                    s(seg_x + i as f32 * (lg_w + sc_gap)),
                    s(298.0),
                    s(lg_w),
                    s(32.0),
                    h.font_body,
                );
            }

            h.chk_reduced = create_checkbox(
                hwnd,
                hinst,
                ID_CHK_REDUCED,
                cx,
                346.0,
                cw,
                24.0,
                dpi_scale,
                h.font_body,
            );

            // --- Tab 1: Widget ---
            h.lbl_sec_widget =
                create_static(hwnd, hinst, cx, 20.0, cw, 20.0, dpi_scale, h.font_section);
            h.lbl_widget_hint =
                create_static(hwnd, hinst, cx, 42.0, cw, 20.0, dpi_scale, h.font_small);
            let up_ids = [ID_WROW_0_UP, ID_WROW_1_UP];
            let dn_ids = [ID_WROW_0_DN, ID_WROW_1_DN];
            for i in 0..2 {
                let y = 74.0 + i as f32 * 44.0;
                h.lbl_wrow[i] = create_static(
                    hwnd,
                    hinst,
                    cx + 8.0,
                    y + 6.0,
                    cw - 110.0,
                    24.0,
                    dpi_scale,
                    h.font_body,
                );
                h.btn_wup[i] = create_button(
                    hwnd,
                    hinst,
                    up_ids[i],
                    "↑",
                    cx + cw - 86.0,
                    y,
                    38.0,
                    30.0,
                    dpi_scale,
                    h.font_body,
                );
                h.btn_wdn[i] = create_button(
                    hwnd,
                    hinst,
                    dn_ids[i],
                    "↓",
                    cx + cw - 42.0,
                    y,
                    38.0,
                    30.0,
                    dpi_scale,
                    h.font_body,
                );
            }
            h.lbl_sec_lyrics =
                create_static(hwnd, hinst, cx, 224.0, cw, 20.0, dpi_scale, h.font_section);
            h.chk_lyrics = create_checkbox(
                hwnd,
                hinst,
                ID_CHK_LYRICS,
                cx,
                252.0,
                cw,
                24.0,
                dpi_scale,
                h.font_body,
            );
            h.chk_lyrics_online = create_checkbox(
                hwnd,
                hinst,
                ID_CHK_LYRICS_ONLINE,
                cx,
                284.0,
                cw,
                24.0,
                dpi_scale,
                h.font_body,
            );

            // --- Tab 2: Perilaku ---
            h.lbl_sec_monitor =
                create_static(hwnd, hinst, cx, 20.0, cw, 20.0, dpi_scale, h.font_section);
            h.btn_monitor = create_owner_btn(
                hwnd,
                hinst,
                ID_BTN_MONITOR,
                s(cx),
                s(46.0),
                s(cw),
                s(34.0),
                h.font_body,
            );

            h.lbl_sec_hover =
                create_static(hwnd, hinst, cx, 94.0, cw, 20.0, dpi_scale, h.font_section);
            let pill_gap = 10.0;
            let pill_w = (cw - pill_gap * 2.0) / 3.0;
            let hover_ids = [ID_HOVER_100, ID_HOVER_170, ID_HOVER_280];
            for (i, &id) in hover_ids.iter().enumerate() {
                h.btn_hover[i] = create_owner_btn(
                    hwnd,
                    hinst,
                    id,
                    s(cx + i as f32 * (pill_w + pill_gap)),
                    s(120.0),
                    s(pill_w),
                    s(34.0),
                    h.font_body,
                );
            }

            h.lbl_sec_fs =
                create_static(hwnd, hinst, cx, 168.0, cw, 20.0, dpi_scale, h.font_section);
            h.chk_auto_hide_fs = create_checkbox(
                hwnd,
                hinst,
                ID_CHK_AUTO_HIDE_FS,
                cx,
                194.0,
                cw,
                24.0,
                dpi_scale,
                h.font_body,
            );
            h.btn_fs_smart = create_owner_btn(
                hwnd,
                hinst,
                ID_FS_SMART_PEEK,
                s(cx),
                s(226.0),
                s(card_w),
                s(62.0),
                h.font_body,
            );
            h.btn_fs_total = create_owner_btn(
                hwnd,
                hinst,
                ID_FS_TOTAL_HIDE,
                s(cx + card_w + card_gap),
                s(226.0),
                s(card_w),
                s(62.0),
                h.font_body,
            );

            h.lbl_sec_system =
                create_static(hwnd, hinst, cx, 306.0, cw, 20.0, dpi_scale, h.font_section);
            h.chk_startup = create_checkbox(
                hwnd,
                hinst,
                ID_CHK_STARTUP,
                cx,
                332.0,
                cw,
                24.0,
                dpi_scale,
                h.font_body,
            );
            h.chk_hide_idle = create_checkbox(
                hwnd,
                hinst,
                ID_CHK_HIDE_IDLE,
                cx,
                362.0,
                cw,
                24.0,
                dpi_scale,
                h.font_body,
            );
            h.chk_hotkey = create_checkbox(
                hwnd,
                hinst,
                ID_CHK_HOTKEY,
                cx,
                392.0,
                cw,
                24.0,
                dpi_scale,
                h.font_body,
            );

            // --- Tab 3: Tentang ---
            h.card_about_logo = create_owner_btn(
                hwnd,
                hinst,
                ID_ABOUT_LOGO,
                s(cx),
                s(28.0),
                s(68.0),
                s(68.0),
                h.font_title,
            );
            h.lbl_about_title = create_static(
                hwnd,
                hinst,
                cx + 84.0,
                34.0,
                cw - 84.0,
                26.0,
                dpi_scale,
                h.font_title,
            );
            h.lbl_about_version = create_static(
                hwnd,
                hinst,
                cx + 84.0,
                64.0,
                cw - 84.0,
                22.0,
                dpi_scale,
                h.font_small,
            );
            h.lbl_about_desc =
                create_static(hwnd, hinst, cx, 118.0, cw, 64.0, dpi_scale, h.font_body);
            h.btn_check_update = create_button(
                hwnd,
                hinst,
                ID_BTN_CHECK_UPDATE,
                "Cek Update",
                cx,
                196.0,
                210.0,
                34.0,
                dpi_scale,
                h.font_body,
            );
            h.lbl_update_status =
                create_static(hwnd, hinst, cx, 240.0, cw, 64.0, dpi_scale, h.font_small);
            h.chk_auto_update = create_checkbox(
                hwnd,
                hinst,
                ID_CHK_AUTO_UPDATE,
                cx,
                312.0,
                cw,
                24.0,
                dpi_scale,
                h.font_body,
            );

            // Footer buttons
            h.btn_reset = create_button(
                hwnd,
                hinst,
                ID_BTN_RESET,
                "Reset Default",
                cx,
                LOGICAL_HEIGHT - 48.0,
                124.0,
                32.0,
                dpi_scale,
                h.font_body,
            );
            h.btn_close = create_button(
                hwnd,
                hinst,
                ID_BTN_CLOSE,
                "Tutup",
                LOGICAL_WIDTH - 24.0 - 96.0,
                LOGICAL_HEIGHT - 48.0,
                96.0,
                32.0,
                dpi_scale,
                h.font_body,
            );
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
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNORMAL);
            let _ = UpdateWindow(self.hwnd);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn show_tab(&mut self, tab: SettingsTab) {
        self.host.set_active_tab(self.hwnd, tab);
        self.show();
    }

    pub fn hide(&mut self) {
        self.visible = false;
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
            unsafe {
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
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(settings_wnd_proc),
                hInstance: hinst,
                hCursor: cursor,
                hbrBackground: CreateSolidBrush(COLOR_BG),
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

fn create_ui_font(dpi_scale: f32, pt_px: f32, weight: i32) -> HFONT {
    let height = -(pt_px * dpi_scale).round() as i32;
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
            w!("Segoe UI"),
        )
    }
}

fn set_font(hwnd: HWND, font: HFONT) {
    unsafe {
        let _ = SendMessageW(
            hwnd,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
    }
}

fn set_text(hwnd: HWND, text: &str) {
    let h = HSTRING::from(text);
    unsafe {
        let _ = SetWindowTextW(hwnd, &h);
    }
}

fn set_checked(hwnd: HWND, checked: bool) {
    unsafe {
        let _ = SendMessageW(
            hwnd,
            BM_SETCHECK,
            Some(WPARAM(if checked { BST_CHECKED } else { BST_UNCHECKED })),
            Some(LPARAM(0)),
        );
    }
}

fn is_checked(hwnd: HWND) -> bool {
    unsafe {
        SendMessageW(hwnd, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 as usize == BST_CHECKED
    }
}

#[allow(clippy::too_many_arguments)]
fn create_static(
    parent: HWND,
    hinst: HINSTANCE,
    x: f32,
    y: f32,
    w_dip: f32,
    h_dip: f32,
    dpi_scale: f32,
    font: HFONT,
) -> HWND {
    let s = |v: f32| (v * dpi_scale).round() as i32;
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            WC_STATICW,
            w!(""),
            WS_CHILD | WS_VISIBLE,
            s(x),
            s(y),
            s(w_dip),
            s(h_dip),
            Some(parent),
            None,
            Some(hinst),
            None,
        )
    }
    .unwrap_or_default();
    set_font(hwnd, font);
    hwnd
}

#[allow(clippy::too_many_arguments)]
fn create_checkbox(
    parent: HWND,
    hinst: HINSTANCE,
    id: i32,
    x: f32,
    y: f32,
    w_dip: f32,
    h_dip: f32,
    dpi_scale: f32,
    font: HFONT,
) -> HWND {
    let s = |v: f32| (v * dpi_scale).round() as i32;
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            WC_BUTTONW,
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            s(x),
            s(y),
            s(w_dip),
            s(h_dip),
            Some(parent),
            Some(HMENU(id as isize as *mut _)),
            Some(hinst),
            None,
        )
    }
    .unwrap_or_default();
    set_font(hwnd, font);
    hwnd
}

#[allow(clippy::too_many_arguments)]
fn create_button(
    parent: HWND,
    hinst: HINSTANCE,
    id: i32,
    label: &str,
    x: f32,
    y: f32,
    w_dip: f32,
    h_dip: f32,
    dpi_scale: f32,
    font: HFONT,
) -> HWND {
    let s = |v: f32| (v * dpi_scale).round() as i32;
    let text = HSTRING::from(label);
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            WC_BUTTONW,
            &text,
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
            s(x),
            s(y),
            s(w_dip),
            s(h_dip),
            Some(parent),
            Some(HMENU(id as isize as *mut _)),
            Some(hinst),
            None,
        )
    }
    .unwrap_or_default();
    set_font(hwnd, font);
    hwnd
}

#[allow(clippy::too_many_arguments)]
fn create_owner_btn(
    parent: HWND,
    hinst: HINSTANCE,
    id: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    font: HFONT,
) -> HWND {
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            WC_BUTTONW,
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            x,
            y,
            w,
            h,
            Some(parent),
            Some(HMENU(id as isize as *mut _)),
            Some(hinst),
            None,
        )
    }
    .unwrap_or_default();
    set_font(hwnd, font);
    hwnd
}

unsafe fn draw_rounded_card(
    hdc: HDC,
    rc: RECT,
    fill: COLORREF,
    border: COLORREF,
    border_px: i32,
    radius: i32,
) {
    let brush = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID, border_px, border);
    let old_b = SelectObject(hdc, brush.into());
    let old_p = SelectObject(hdc, pen.into());
    let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius, radius);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    let _ = DeleteObject(brush.into());
    let _ = DeleteObject(pen.into());
}

unsafe fn draw_text_in_rect(
    hdc: HDC,
    font: HFONT,
    color: COLORREF,
    text: &str,
    mut rc: RECT,
    flags: u32,
) {
    let old_f = SelectObject(hdc, font.into());
    SetBkMode(hdc, TRANSPARENT);
    SetTextColor(hdc, color);
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let _ = DrawTextW(
        hdc,
        &mut wide,
        &mut rc,
        windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT(flags),
    );
    SelectObject(hdc, old_f);
}

unsafe fn draw_segmented_pill(
    host: &WindowHost,
    hdc: HDC,
    rc: RECT,
    label: &str,
    selected: bool,
    pressed: bool,
) {
    let s = |v: f32| (v * host.dpi_scale).round() as i32;
    let fill = if selected {
        COLOR_ACCENT_SOFT
    } else if pressed {
        COLOR_CARD_HOVER
    } else {
        COLOR_CARD_BG
    };
    let border = if selected {
        COLOR_ACCENT_LAGUNA
    } else {
        COLOR_CARD_BORDER
    };
    let _ = FillRect(hdc, &rc, host.bg_brush);
    draw_rounded_card(
        hdc,
        rc,
        fill,
        border,
        if selected { s(1.5).max(1) } else { 1 },
        s(10.0),
    );
    draw_text_in_rect(
        hdc,
        if selected {
            host.font_section
        } else {
            host.font_body
        },
        if selected {
            COLOR_TEXT_PRIMARY
        } else {
            COLOR_TEXT_MUTED
        },
        label,
        rc,
        (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
    );
}

unsafe fn paint_owner_item(host: &WindowHost, dis: &DRAWITEMSTRUCT) {
    let hdc = dis.hDC;
    let rc = dis.rcItem;
    let id = dis.CtlID as i32;
    let pressed = (dis.itemState.0 & ODS_SELECTED.0) != 0;
    let state = host.state.borrow();
    let d = host.dpi_scale;
    let s = |v: f32| (v * d).round() as i32;

    match id {
        ID_TAB_APPEARANCE | ID_TAB_WIDGET | ID_TAB_BEHAVIOR | ID_TAB_ABOUT => {
            let tab = match id {
                ID_TAB_APPEARANCE => SettingsTab::Appearance,
                ID_TAB_WIDGET => SettingsTab::Widget,
                ID_TAB_BEHAVIOR => SettingsTab::Behavior,
                _ => SettingsTab::About,
            };
            let active = host.active_tab.get() == tab;
            let fill = if active {
                COLOR_ACCENT_SOFT
            } else if pressed {
                COLOR_CARD_HOVER
            } else {
                COLOR_SIDEBAR_BG
            };
            let border = if active { COLOR_ACCENT_LAGUNA } else { fill };
            let _ = FillRect(hdc, &rc, host.sidebar_brush);
            draw_rounded_card(
                hdc,
                rc,
                fill,
                border,
                if active { s(1.5).max(1) } else { 1 },
                s(10.0),
            );
            let label = match tab {
                SettingsTab::Appearance => &state.labels.tab_appearance,
                SettingsTab::Widget => &state.labels.tab_widget,
                SettingsTab::Behavior => &state.labels.tab_behavior,
                SettingsTab::About => &state.labels.tab_about,
            };
            let text_rc = RECT {
                left: rc.left + s(14.0),
                top: rc.top,
                right: rc.right - s(8.0),
                bottom: rc.bottom,
            };
            draw_text_in_rect(
                hdc,
                if active {
                    host.font_section
                } else {
                    host.font_body
                },
                if active {
                    COLOR_TEXT_PRIMARY
                } else {
                    COLOR_TEXT_MUTED
                },
                label,
                text_rc,
                (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
            );
        }
        ID_SKIN_OLED | ID_SKIN_GLASS | ID_SKIN_PAPER | ID_SKIN_LIGHT => {
            let idx = (id - ID_SKIN_OLED).clamp(0, 3);
            let selected = state.skin == idx;
            let fill = if pressed {
                COLOR_CARD_HOVER
            } else {
                COLOR_CARD_BG
            };
            let border = if selected {
                COLOR_ACCENT_LAGUNA
            } else {
                COLOR_CARD_BORDER
            };
            let _ = FillRect(hdc, &rc, host.bg_brush);
            draw_rounded_card(
                hdc,
                rc,
                fill,
                border,
                if selected { s(2.0).max(2) } else { 1 },
                s(12.0),
            );
            let dot_color = match idx {
                0 => COLOR_DOT_OLED,
                1 => COLOR_DOT_GLASS,
                _ => COLOR_DOT_PAPER,
            };
            let cx = (rc.left + rc.right) / 2;
            let cy = rc.top + s(24.0);
            let r = s(10.0);
            let dot_b = CreateSolidBrush(dot_color);
            let dot_p = CreatePen(PS_SOLID, 1, COLOR_CARD_BORDER);
            let old_b = SelectObject(hdc, dot_b.into());
            let old_p = SelectObject(hdc, dot_p.into());
            let _ = Ellipse(hdc, cx - r, cy - r, cx + r, cy + r);
            SelectObject(hdc, old_b);
            SelectObject(hdc, old_p);
            let _ = DeleteObject(dot_b.into());
            let _ = DeleteObject(dot_p.into());

            let label = match idx {
                0 => &state.labels.skin_oled,
                1 => &state.labels.skin_glass,
                2 => &state.labels.skin_paper,
                _ => "Frost Light",
            };
            let text_rc = RECT {
                left: rc.left + s(6.0),
                top: rc.top + s(40.0),
                right: rc.right - s(6.0),
                bottom: rc.bottom - s(4.0),
            };
            draw_text_in_rect(
                hdc,
                if selected {
                    host.font_section
                } else {
                    host.font_small
                },
                if selected {
                    COLOR_TEXT_PRIMARY
                } else {
                    COLOR_TEXT_MUTED
                },
                label,
                text_rc,
                (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
            );
        }
        ID_CARD_NOTCH | ID_CARD_CAPSULE => {
            let is_capsule = id == ID_CARD_CAPSULE;
            let selected = (state.shape == 1) == is_capsule;
            let fill = if pressed {
                COLOR_CARD_HOVER
            } else {
                COLOR_CARD_BG
            };
            let border = if selected {
                COLOR_ACCENT_LAGUNA
            } else {
                COLOR_CARD_BORDER
            };
            let _ = FillRect(hdc, &rc, host.bg_brush);
            draw_rounded_card(
                hdc,
                rc,
                fill,
                border,
                if selected { s(2.0).max(2) } else { 1 },
                s(12.0),
            );
            let pad = s(14.0);
            let scr = RECT {
                left: rc.left + pad,
                top: rc.top + s(12.0),
                right: rc.right - pad,
                bottom: rc.top + s(54.0),
            };
            draw_rounded_card(hdc, scr, COLOR_PREVIEW_SCREEN, COLOR_CARD_BORDER, 1, s(8.0));
            let island_w = s(56.0);
            let island_h = s(14.0);
            let ix = (scr.left + scr.right - island_w) / 2;
            let iy = if is_capsule {
                scr.top + s(5.0)
            } else {
                scr.top
            };
            let island_b = CreateSolidBrush(COLORREF(0x0000_0000));
            let old_b = SelectObject(hdc, island_b.into());
            let old_p = SelectObject(hdc, GetStockObject(NULL_PEN));
            if is_capsule {
                let _ = RoundRect(
                    hdc,
                    ix,
                    iy,
                    ix + island_w,
                    iy + island_h,
                    island_h,
                    island_h,
                );
            } else {
                let _ = Rectangle(hdc, ix, iy, ix + island_w, iy + island_h / 2);
                let _ = RoundRect(hdc, ix, iy, ix + island_w, iy + island_h, s(10.0), s(10.0));
            }
            SelectObject(hdc, old_b);
            SelectObject(hdc, old_p);
            let _ = DeleteObject(island_b.into());

            let label = if is_capsule {
                &state.labels.shape_capsule
            } else {
                &state.labels.shape_notch
            };
            let text_rc = RECT {
                left: rc.left + s(8.0),
                top: rc.top + s(58.0),
                right: rc.right - s(8.0),
                bottom: rc.bottom - s(6.0),
            };
            draw_text_in_rect(
                hdc,
                if selected {
                    host.font_section
                } else {
                    host.font_body
                },
                if selected {
                    COLOR_TEXT_PRIMARY
                } else {
                    COLOR_TEXT_MUTED
                },
                label,
                text_rc,
                (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
            );
        }
        ID_SCALE_90 | ID_SCALE_100 | ID_SCALE_115 => {
            let idx = (id - ID_SCALE_90).clamp(0, 2);
            let label = match idx {
                0 => &state.labels.scale_90,
                1 => &state.labels.scale_100,
                _ => &state.labels.scale_115,
            };
            draw_segmented_pill(host, hdc, rc, label, state.scale == idx, pressed);
        }
        ID_LANG_ID | ID_LANG_EN => {
            let idx = (id - ID_LANG_ID).clamp(0, 1);
            let label = if idx == 1 {
                &state.labels.lang_en
            } else {
                &state.labels.lang_id
            };
            draw_segmented_pill(host, hdc, rc, label, state.language == idx, pressed);
        }
        ID_BTN_MONITOR => {
            let fill = if pressed {
                COLOR_CARD_HOVER
            } else {
                COLOR_CARD_BG
            };
            let _ = FillRect(hdc, &rc, host.bg_brush);
            draw_rounded_card(hdc, rc, fill, COLOR_CARD_BORDER, 1, s(10.0));
            let label = current_monitor_label(&state);
            let left_rc = RECT {
                left: rc.left + s(12.0),
                top: rc.top,
                right: rc.right - s(36.0),
                bottom: rc.bottom,
            };
            let right_rc = RECT {
                left: rc.right - s(32.0),
                top: rc.top,
                right: rc.right - s(12.0),
                bottom: rc.bottom,
            };
            draw_text_in_rect(
                hdc,
                host.font_body,
                COLOR_TEXT_PRIMARY,
                &label,
                left_rc,
                (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
            );
            draw_text_in_rect(
                hdc,
                host.font_body,
                COLOR_TEXT_MUTED,
                "▾",
                right_rc,
                (DT_RIGHT | DT_VCENTER | DT_SINGLELINE).0,
            );
        }
        ID_HOVER_100 | ID_HOVER_170 | ID_HOVER_280 => {
            let idx = (id - ID_HOVER_100).clamp(0, 2) as usize;
            let ms = HOVER_DELAY_PRESETS_MS[idx];
            draw_segmented_pill(
                host,
                hdc,
                rc,
                &format!("{ms} ms"),
                state.hover_open_delay_ms == ms,
                pressed,
            );
        }
        ID_FS_SMART_PEEK | ID_FS_TOTAL_HIDE => {
            let is_total = id == ID_FS_TOTAL_HIDE;
            let selected = (state.fullscreen_style == FullscreenStyle::TotalHide) == is_total;
            let enabled = state.auto_hide_fullscreen;
            let fill = if !enabled {
                COLOR_SIDEBAR_BG
            } else if selected {
                COLOR_ACCENT_SOFT
            } else if pressed {
                COLOR_CARD_HOVER
            } else {
                COLOR_CARD_BG
            };
            let border = if selected && enabled {
                COLOR_ACCENT_LAGUNA
            } else {
                COLOR_CARD_BORDER
            };
            let _ = FillRect(hdc, &rc, host.bg_brush);
            draw_rounded_card(
                hdc,
                rc,
                fill,
                border,
                if selected && enabled {
                    s(1.5).max(1)
                } else {
                    1
                },
                s(12.0),
            );
            let title = if is_total {
                &state.labels.fs_total_hide
            } else {
                &state.labels.fs_smart_peek
            };
            let sub = if is_total {
                &state.labels.fs_total_hide_sub
            } else {
                &state.labels.fs_smart_peek_sub
            };
            let title_rc = RECT {
                left: rc.left + s(12.0),
                top: rc.top + s(10.0),
                right: rc.right - s(10.0),
                bottom: rc.top + s(30.0),
            };
            let sub_rc = RECT {
                left: rc.left + s(12.0),
                top: rc.top + s(32.0),
                right: rc.right - s(10.0),
                bottom: rc.bottom - s(6.0),
            };
            draw_text_in_rect(
                hdc,
                host.font_section,
                if enabled {
                    COLOR_TEXT_PRIMARY
                } else {
                    COLOR_TEXT_MUTED
                },
                title,
                title_rc,
                (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
            );
            draw_text_in_rect(
                hdc,
                host.font_small,
                COLOR_TEXT_MUTED,
                sub,
                sub_rc,
                (DT_LEFT | DT_WORDBREAK).0,
            );
        }
        ID_ABOUT_LOGO => {
            let _ = FillRect(hdc, &rc, host.bg_brush);
            draw_rounded_card(hdc, rc, COLOR_CARD_BG, COLOR_CARD_BORDER, 1, s(16.0));
            if !host.app_icon.0.is_null() {
                let icon_sz = s(48.0);
                let ix = rc.left + (rc.right - rc.left - icon_sz) / 2;
                let iy = rc.top + (rc.bottom - rc.top - icon_sz) / 2;
                let _ = DrawIconEx(
                    hdc,
                    ix,
                    iy,
                    host.app_icon,
                    icon_sz,
                    icon_sz,
                    0,
                    None,
                    DI_NORMAL,
                );
            } else {
                let pill = RECT {
                    left: rc.left + s(12.0),
                    top: rc.top + s(20.0),
                    right: rc.right - s(12.0),
                    bottom: rc.bottom - s(20.0),
                };
                draw_rounded_card(
                    hdc,
                    pill,
                    COLORREF(0x0009_0909),
                    COLOR_ACCENT_LAGUNA,
                    1,
                    s(14.0),
                );
                let eye_b = CreateSolidBrush(COLOR_ACCENT_LAGUNA);
                let old_b = SelectObject(hdc, eye_b.into());
                let old_p = SelectObject(hdc, GetStockObject(NULL_PEN));
                let cy = (pill.top + pill.bottom) / 2;
                let cx = (pill.left + pill.right) / 2;
                let er = s(4.0);
                let _ = Ellipse(hdc, cx - s(9.0) - er, cy - er, cx - s(9.0) + er, cy + er);
                let _ = Ellipse(hdc, cx + s(9.0) - er, cy - er, cx + s(9.0) + er, cy + er);
                SelectObject(hdc, old_b);
                SelectObject(hdc, old_p);
                let _ = DeleteObject(eye_b.into());
            }
        }
        _ => {}
    }
}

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
        WM_PAINT => {
            use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let s = |v: f32| (v * host.dpi_scale).round() as i32;
            let sb_w = s(SIDEBAR_WIDTH);
            let full_h = s(LOGICAL_HEIGHT);
            let full_w = s(LOGICAL_WIDTH);
            let sb_rc = RECT {
                left: 0,
                top: 0,
                right: sb_w,
                bottom: full_h,
            };
            let _ = FillRect(hdc, &sb_rc, host.sidebar_brush);
            let div_brush = CreateSolidBrush(COLOR_DIVIDER);
            let div_rc = RECT {
                left: sb_w,
                top: 0,
                right: sb_w + 1,
                bottom: full_h,
            };
            let _ = FillRect(hdc, &div_rc, div_brush);
            let foot_rc = RECT {
                left: sb_w + 1,
                top: full_h - s(60.0),
                right: full_w,
                bottom: full_h - s(60.0) + 1,
            };
            let _ = FillRect(hdc, &foot_rc, div_brush);
            let _ = DeleteObject(div_brush.into());
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut _);
            let ctrl = HWND(lparam.0 as *mut _);
            let is_muted = ctrl == host.lbl_widget_hint || ctrl == host.lbl_about_version;
            SetTextColor(
                hdc,
                if is_muted {
                    COLOR_TEXT_MUTED
                } else {
                    COLOR_TEXT_PRIMARY
                },
            );
            SetBkColor(hdc, COLOR_BG);
            SetDCBrushColor(hdc, COLOR_BG);
            LRESULT(GetStockObject(DC_BRUSH).0 as isize)
        }
        WM_DRAWITEM => {
            let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
            paint_owner_item(host, dis);
            LRESULT(1)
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
                    ID_SKIN_OLED => host.emit(SettingsAction::SetSkin(0)),
                    ID_SKIN_GLASS => host.emit(SettingsAction::SetSkin(1)),
                    ID_SKIN_LIGHT => host.emit(SettingsAction::SetSkin(3)),
                    ID_SKIN_PAPER => host.emit(SettingsAction::SetSkin(2)),
                    ID_CARD_NOTCH => host.emit(SettingsAction::SetShape(0)),
                    ID_CARD_CAPSULE => host.emit(SettingsAction::SetShape(1)),
                    ID_SCALE_90 => host.emit(SettingsAction::SetScale(0)),
                    ID_SCALE_100 => host.emit(SettingsAction::SetScale(1)),
                    ID_SCALE_115 => host.emit(SettingsAction::SetScale(2)),
                    ID_LANG_ID => host.emit(SettingsAction::SetLanguage(0)),
                    ID_LANG_EN => host.emit(SettingsAction::SetLanguage(1)),
                    ID_CHK_REDUCED => host.emit(SettingsAction::SetReducedMotion(is_checked(
                        host.chk_reduced,
                    ))),
                    ID_WROW_0_UP | ID_WROW_1_UP => {
                        let idx = ((id - ID_WROW_0_UP) / 2) as usize;
                        let cur = host.state.borrow().widget_order;
                        if let Some(next) = swap_widget_order(cur, idx, true) {
                            host.emit(SettingsAction::SetWidgetOrder(next));
                        }
                    }
                    ID_WROW_0_DN | ID_WROW_1_DN => {
                        let idx = ((id - ID_WROW_0_DN) / 2) as usize;
                        let cur = host.state.borrow().widget_order;
                        if let Some(next) = swap_widget_order(cur, idx, false) {
                            host.emit(SettingsAction::SetWidgetOrder(next));
                        }
                    }
                    ID_CHK_LYRICS => host.emit(SettingsAction::SetLyricsEnabled(is_checked(
                        host.chk_lyrics,
                    ))),
                    ID_CHK_LYRICS_ONLINE => host.emit(SettingsAction::SetLyricsOnlineEnabled(
                        is_checked(host.chk_lyrics_online),
                    )),
                    ID_BTN_MONITOR => {
                        let next = {
                            let st = host.state.borrow();
                            next_monitor_device(&st.monitor_device, &st.monitors)
                        };
                        host.emit(SettingsAction::SetMonitorDevice(next));
                    }
                    ID_HOVER_100 => host.emit(SettingsAction::SetHoverOpenDelayMs(
                        HOVER_DELAY_PRESETS_MS[0],
                    )),
                    ID_HOVER_170 => host.emit(SettingsAction::SetHoverOpenDelayMs(
                        HOVER_DELAY_PRESETS_MS[1],
                    )),
                    ID_HOVER_280 => host.emit(SettingsAction::SetHoverOpenDelayMs(
                        HOVER_DELAY_PRESETS_MS[2],
                    )),
                    ID_CHK_AUTO_HIDE_FS => host.emit(SettingsAction::SetAutoHideFullscreen(
                        is_checked(host.chk_auto_hide_fs),
                    )),
                    ID_FS_SMART_PEEK => host.emit(SettingsAction::SetFullscreenStyle(
                        FullscreenStyle::SmartPeek,
                    )),
                    ID_FS_TOTAL_HIDE => host.emit(SettingsAction::SetFullscreenStyle(
                        FullscreenStyle::TotalHide,
                    )),
                    ID_CHK_STARTUP => host.emit(SettingsAction::SetStartupEnabled(is_checked(
                        host.chk_startup,
                    ))),
                    ID_CHK_HIDE_IDLE => host.emit(SettingsAction::SetHideWhenIdle(is_checked(
                        host.chk_hide_idle,
                    ))),
                    ID_CHK_HOTKEY => host.emit(SettingsAction::SetHotkeyEnabled(is_checked(
                        host.chk_hotkey,
                    ))),
                    ID_BTN_CHECK_UPDATE => host.emit(SettingsAction::CheckUpdate),
                    ID_CHK_AUTO_UPDATE => host.emit(SettingsAction::SetAutoCheckUpdates(
                        is_checked(host.chk_auto_update),
                    )),
                    ID_BTN_RESET => host.emit(SettingsAction::ResetDefaults),
                    ID_BTN_CLOSE => host.emit(SettingsAction::Close),
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            host.emit(SettingsAction::Close);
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
    use super::*;

    #[test]
    fn settings_labels_cover_both_languages_without_technical_jargon() {
        for lang in [0, 1] {
            let l = SettingsLabels::from_language(lang);
            assert!(!l.tab_appearance.is_empty());
            assert!(!l.tab_widget.is_empty());
            assert!(!l.tab_behavior.is_empty());
            assert!(!l.tab_about.is_empty());
            let lower_desc = l.about_desc.to_ascii_lowercase();
            assert!(!lower_desc.contains("vram"));
            assert!(!lower_desc.contains("direct2d"));
            assert!(!lower_desc.contains("ram"));
            assert!(!lower_desc.contains("cpu"));
        }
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
    fn default_settings_state_matches_fase4_defaults() {
        let s = SettingsState::default();
        assert_eq!(
            s.widget_order,
            [PanelTab::Music, PanelTab::Time, PanelTab::Device]
        );
        assert_eq!(s.hover_open_delay_ms, 170);
        assert!(s.auto_hide_fullscreen);
        assert_eq!(s.fullscreen_style, FullscreenStyle::SmartPeek);
        assert!(!s.lyrics_enabled);
    }
}
