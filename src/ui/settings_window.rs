//! Native Win32 dark-mode settings window for GogoIsland (zero external UI runtime).
//!
//! Uses standard Win32 controls (`WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX`)
//! with `DWMWA_USE_IMMERSIVE_DARK_MODE`, Laguna-themed dark surfaces, and owner-drawn
//! Notch / Capsule shape selector cards. All settings state lives in Rust; user
//! interactions are emitted through `on_action` as [`SettingsAction`].

use std::cell::Cell;
use std::rc::Rc;
use std::sync::OnceLock;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, GetStockObject,
    InvalidateRect, Rectangle, RoundRect, SelectObject, SetBkColor, SetBkMode, SetDCBrushColor,
    SetTextColor, UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DC_BRUSH, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, HBRUSH,
    HDC, HFONT, NULL_PEN, OUT_DEFAULT_PRECIS, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_SELECTED, WC_BUTTONW, WC_COMBOBOXW, WC_STATICW,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW,
    RegisterClassExW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowTextW,
    ShowWindow, SystemParametersInfoW, BM_GETCHECK, BM_SETCHECK, BN_CLICKED, BS_AUTOCHECKBOX,
    BS_OWNERDRAW, BS_PUSHBUTTON, CBN_SELCHANGE, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL,
    CB_RESETCONTENT, CB_SETCURSEL, GWLP_USERDATA, HMENU, IDC_ARROW, SPI_GETWORKAREA, SW_HIDE,
    SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_KEYDOWN, WM_NCCREATE,
    WM_SETFONT, WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
    WS_TABSTOP, WS_VISIBLE,
};

const SETTINGS_CLASS: PCWSTR = w!("GogoIslandSettings");
const SETTINGS_TITLE: PCWSTR = w!("GogoIsland Settings");
const LOGICAL_WIDTH: f32 = 436.0;
const LOGICAL_HEIGHT: f32 = 572.0;

const BST_UNCHECKED: usize = 0;
const BST_CHECKED: usize = 1;

const ID_CARD_NOTCH: i32 = 3001;
const ID_CARD_CAPSULE: i32 = 3002;
const ID_CMB_SCALE: i32 = 3003;
const ID_CMB_LANG: i32 = 3004;
const ID_CHK_HIDE_IDLE: i32 = 3005;
const ID_CHK_REDUCED: i32 = 3006;
const ID_CHK_MASCOT: i32 = 3007;
const ID_CHK_BATTERY: i32 = 3008;
const ID_CHK_HOTKEY: i32 = 3009;
const ID_CHK_LYRICS: i32 = 3010;
const ID_CHK_LYRICS_ONLINE: i32 = 3011;
const ID_BTN_RESET: i32 = 3012;
const ID_BTN_CLOSE: i32 = 3013;

const COLOR_BG: COLORREF = COLORREF(0x001F_1511); // #11151F
const COLOR_CARD_BG: COLORREF = COLORREF(0x0031_221A); // #1A2231
const COLOR_CARD_BORDER: COLORREF = COLORREF(0x0060_4B3D); // #3D4B60
const COLOR_ACCENT_LAGUNA: COLORREF = COLORREF(0x00EC_CE05); // #05CEEC
const COLOR_TEXT_PRIMARY: COLORREF = COLORREF(0x00F7_F5F5); // #F5F5F7
const COLOR_TEXT_MUTED: COLORREF = COLORREF(0x00D6_C1B3); // #B3C1D6
const COLOR_PREVIEW_SCREEN: COLORREF = COLORREF(0x0068_4834); // #344868

thread_local! {
    static PENDING_HOST: Cell<isize> = const { Cell::new(0) };
}

static CLASS_REGISTRATION: OnceLock<Result<(), String>> = OnceLock::new();

/// User intent emitted by the settings window.
///
/// Encoding of integer arguments:
/// - `SetShape(0)` = Notch, `SetShape(1)` = Capsule.
/// - `SetScale(0)` = 90 %, `SetScale(1)` = 100 %, `SetScale(2)` = 115 %.
/// - `SetLanguage(0)` = Indonesia, `SetLanguage(1)` = English.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    SetShape(i32),
    SetScale(i32),
    SetHideWhenIdle(bool),
    SetLanguage(i32),
    SetReducedMotion(bool),
    SetShowMascot(bool),
    SetShowBattery(bool),
    SetHotkeyEnabled(bool),
    SetLyricsEnabled(bool),
    SetLyricsOnlineEnabled(bool),
    ResetDefaults,
    Close,
}

/// Localized strings displayed by the settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsLabels {
    pub title_text: String,
    pub subtitle_text: String,
    pub sec_appearance: String,
    pub sec_behavior: String,
    pub sec_widget: String,
    pub row_shape: String,
    pub shape_notch_option: String,
    pub shape_capsule_option: String,
    pub row_scale: String,
    pub scale_90_option: String,
    pub scale_100_option: String,
    pub scale_115_option: String,
    pub row_language: String,
    pub lang_id_option: String,
    pub lang_en_option: String,
    pub row_hide_when_idle: String,
    pub row_reduced_motion: String,
    pub row_show_mascot: String,
    pub row_show_battery: String,
    pub row_hotkey: String,
    pub row_lyrics_enabled: String,
    pub row_lyrics_online: String,
    pub privacy_hint: String,
    pub reset_text: String,
    pub close_text: String,
}

impl SettingsLabels {
    pub fn indonesian() -> Self {
        Self {
            title_text: "GogoIsland Settings".into(),
            subtitle_text: "Atur tampilan dan perilaku island".into(),
            sec_appearance: "TAMPILAN".into(),
            sec_behavior: "PERILAKU".into(),
            sec_widget: "WIDGET".into(),
            row_shape: "Bentuk".into(),
            shape_notch_option: "Notch".into(),
            shape_capsule_option: "Capsule".into(),
            row_scale: "Skala panel".into(),
            scale_90_option: "90%".into(),
            scale_100_option: "100%".into(),
            scale_115_option: "115%".into(),
            row_language: "Bahasa".into(),
            lang_id_option: "Indonesia".into(),
            lang_en_option: "English".into(),
            row_hide_when_idle: "Sembunyikan saat diam".into(),
            row_reduced_motion: "Kurangi animasi".into(),
            row_show_mascot: "Tampilkan maskot Gogo".into(),
            row_show_battery: "Tampilkan baterai".into(),
            row_hotkey: "Pintasan papan ketik (Alt+Shift+I)".into(),
            row_lyrics_enabled: "Tampilkan lirik".into(),
            row_lyrics_online: "Cari lirik daring (lrclib.net)".into(),
            privacy_hint: "Lirik daring diambil dari lrclib.net hanya saat Anda mengaktifkannya."
                .into(),
            reset_text: "Atur ulang bawaan".into(),
            close_text: "Tutup".into(),
        }
    }

    pub fn english() -> Self {
        Self {
            title_text: "GogoIsland Settings".into(),
            subtitle_text: "Tune the island's look and behavior".into(),
            sec_appearance: "APPEARANCE".into(),
            sec_behavior: "BEHAVIOR".into(),
            sec_widget: "WIDGET".into(),
            row_shape: "Shape".into(),
            shape_notch_option: "Notch".into(),
            shape_capsule_option: "Capsule".into(),
            row_scale: "Panel scale".into(),
            scale_90_option: "90%".into(),
            scale_100_option: "100%".into(),
            scale_115_option: "115%".into(),
            row_language: "Language".into(),
            lang_id_option: "Indonesia".into(),
            lang_en_option: "English".into(),
            row_hide_when_idle: "Hide when idle".into(),
            row_reduced_motion: "Reduce motion".into(),
            row_show_mascot: "Show Gogo mascot".into(),
            row_show_battery: "Show battery".into(),
            row_hotkey: "Keyboard shortcut (Alt+Shift+I)".into(),
            row_lyrics_enabled: "Show lyrics".into(),
            row_lyrics_online: "Look up lyrics online (lrclib.net)".into(),
            privacy_hint: "Online lyrics are fetched from lrclib.net only while you keep this on."
                .into(),
            reset_text: "Reset to defaults".into(),
            close_text: "Close".into(),
        }
    }

    pub fn from_language(language: i32) -> Self {
        if language == 1 {
            Self::english()
        } else {
            Self::indonesian()
        }
    }
}

impl Default for SettingsLabels {
    fn default() -> Self {
        Self::indonesian()
    }
}

/// Complete state snapshot rendered by the settings window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsState {
    /// 0 Notch, 1 Capsule.
    pub shape: i32,
    /// 0 = 90 %, 1 = 100 %, 2 = 115 %.
    pub scale: i32,
    /// 0 Indonesia, 1 English.
    pub language: i32,
    pub hide_when_idle: bool,
    pub reduced_motion: bool,
    pub show_mascot: bool,
    pub show_battery: bool,
    pub hotkey_enabled: bool,
    pub lyrics_enabled: bool,
    pub lyrics_online_enabled: bool,
    pub labels: SettingsLabels,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            shape: 0,
            scale: 1,
            language: 0,
            hide_when_idle: false,
            reduced_motion: false,
            show_mascot: true,
            show_battery: true,
            hotkey_enabled: false,
            lyrics_enabled: false,
            lyrics_online_enabled: false,
            labels: SettingsLabels::indonesian(),
        }
    }
}

#[derive(Default)]
struct Controls {
    card_notch: HWND,
    card_capsule: HWND,
    lbl_scale: HWND,
    cmb_scale: HWND,
    lbl_lang: HWND,
    cmb_lang: HWND,
    chk_hide_idle: HWND,
    chk_reduced: HWND,
    chk_mascot: HWND,
    chk_battery: HWND,
    chk_hotkey: HWND,
    chk_lyrics: HWND,
    chk_lyrics_online: HWND,
    lbl_privacy: HWND,
    btn_reset: HWND,
    btn_close: HWND,
}

struct SettingsHostInner {
    hwnd: HWND,
    controls: Controls,
    state: SettingsState,
    dpi_scale: f32,
    bg_brush: HBRUSH,
    font_regular: HFONT,
    font_bold: HFONT,
    font_small: HFONT,
    on_action: Rc<dyn Fn(SettingsAction)>,
    shown: bool,
    syncing: bool,
}

impl SettingsHostInner {
    fn px(&self, dip: f32) -> i32 {
        (dip * self.dpi_scale).round() as i32
    }

    fn emit(&self, action: SettingsAction) {
        if !self.syncing {
            (self.on_action)(action);
        }
    }

    fn hide_native(&mut self) {
        if !self.hwnd.0.is_null() {
            // SAFETY: valid owned HWND.
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.shown = false;
    }

    fn close_requested(&mut self) {
        self.emit(SettingsAction::Close);
        self.hide_native();
    }

    unsafe fn build_controls(&mut self, hinstance: HINSTANCE) {
        let parent = self.hwnd;
        let dpi_scale = self.dpi_scale;
        let px = move |dip: f32| (dip * dpi_scale).round() as i32;
        let mk = |cls: PCWSTR,
                  txt: PCWSTR,
                  style: u32,
                  x: f32,
                  y: f32,
                  w: f32,
                  h: f32,
                  id: i32,
                  font: HFONT|
         -> HWND {
            let ctrl = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                cls,
                txt,
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                px(x),
                px(y),
                px(w),
                px(h),
                Some(parent),
                Some(HMENU(id as isize as *mut std::ffi::c_void)),
                Some(hinstance),
                None,
            )
            .unwrap_or_default();
            if !ctrl.0.is_null() {
                SendMessageW(
                    ctrl,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
            ctrl
        };

        let f_reg = self.font_regular;
        let f_bold = self.font_bold;
        let f_small = self.font_small;

        self.controls.card_notch = mk(
            WC_BUTTONW,
            w!("Notch"),
            BS_OWNERDRAW as u32 | WS_TABSTOP.0,
            20.0,
            18.0,
            190.0,
            96.0,
            ID_CARD_NOTCH,
            f_bold,
        );
        self.controls.card_capsule = mk(
            WC_BUTTONW,
            w!("Capsule"),
            BS_OWNERDRAW as u32 | WS_TABSTOP.0,
            226.0,
            18.0,
            190.0,
            96.0,
            ID_CARD_CAPSULE,
            f_bold,
        );

        self.controls.lbl_scale = mk(WC_STATICW, w!(""), 0, 22.0, 134.0, 150.0, 22.0, 0, f_reg);
        self.controls.cmb_scale = mk(
            WC_COMBOBOXW,
            w!(""),
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0,
            182.0,
            130.0,
            234.0,
            140.0,
            ID_CMB_SCALE,
            f_reg,
        );

        self.controls.lbl_lang = mk(WC_STATICW, w!(""), 0, 22.0, 170.0, 150.0, 22.0, 0, f_reg);
        self.controls.cmb_lang = mk(
            WC_COMBOBOXW,
            w!(""),
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0,
            182.0,
            166.0,
            234.0,
            120.0,
            ID_CMB_LANG,
            f_reg,
        );

        let chk = BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0;
        self.controls.chk_hide_idle = mk(
            WC_BUTTONW,
            w!(""),
            chk,
            22.0,
            212.0,
            394.0,
            24.0,
            ID_CHK_HIDE_IDLE,
            f_reg,
        );
        self.controls.chk_reduced = mk(
            WC_BUTTONW,
            w!(""),
            chk,
            22.0,
            244.0,
            394.0,
            24.0,
            ID_CHK_REDUCED,
            f_reg,
        );
        self.controls.chk_mascot = mk(
            WC_BUTTONW,
            w!(""),
            chk,
            22.0,
            276.0,
            394.0,
            24.0,
            ID_CHK_MASCOT,
            f_reg,
        );
        self.controls.chk_battery = mk(
            WC_BUTTONW,
            w!(""),
            chk,
            22.0,
            308.0,
            394.0,
            24.0,
            ID_CHK_BATTERY,
            f_reg,
        );
        self.controls.chk_hotkey = mk(
            WC_BUTTONW,
            w!(""),
            chk,
            22.0,
            340.0,
            394.0,
            24.0,
            ID_CHK_HOTKEY,
            f_reg,
        );
        self.controls.chk_lyrics = mk(
            WC_BUTTONW,
            w!(""),
            chk,
            22.0,
            372.0,
            394.0,
            24.0,
            ID_CHK_LYRICS,
            f_reg,
        );
        self.controls.chk_lyrics_online = mk(
            WC_BUTTONW,
            w!(""),
            chk,
            22.0,
            404.0,
            394.0,
            24.0,
            ID_CHK_LYRICS_ONLINE,
            f_reg,
        );

        self.controls.lbl_privacy = mk(WC_STATICW, w!(""), 0, 22.0, 438.0, 394.0, 36.0, 0, f_small);

        self.controls.btn_reset = mk(
            WC_BUTTONW,
            w!(""),
            BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
            22.0,
            492.0,
            190.0,
            34.0,
            ID_BTN_RESET,
            f_bold,
        );
        self.controls.btn_close = mk(
            WC_BUTTONW,
            w!(""),
            BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
            226.0,
            492.0,
            190.0,
            34.0,
            ID_BTN_CLOSE,
            f_bold,
        );
    }

    unsafe fn sync_controls(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        self.syncing = true;
        let s = &self.state;
        let l = &s.labels;

        let set_text = |hwnd: HWND, text: &str| {
            if !hwnd.0.is_null() {
                let wide = HSTRING::from(text);
                let _ = SetWindowTextW(hwnd, &wide);
            }
        };

        set_text(self.hwnd, &l.title_text);
        set_text(self.controls.lbl_scale, &l.row_scale);
        set_text(self.controls.lbl_lang, &l.row_language);
        set_text(self.controls.chk_hide_idle, &l.row_hide_when_idle);
        set_text(self.controls.chk_reduced, &l.row_reduced_motion);
        set_text(self.controls.chk_mascot, &l.row_show_mascot);
        set_text(self.controls.chk_battery, &l.row_show_battery);
        set_text(self.controls.chk_hotkey, &l.row_hotkey);
        set_text(self.controls.chk_lyrics, &l.row_lyrics_enabled);
        set_text(self.controls.chk_lyrics_online, &l.row_lyrics_online);
        set_text(self.controls.lbl_privacy, &l.privacy_hint);
        set_text(self.controls.btn_reset, &l.reset_text);
        set_text(self.controls.btn_close, &l.close_text);

        let fill_combo = |hwnd: HWND, items: &[&str], selected: i32| {
            if hwnd.0.is_null() {
                return;
            }
            SendMessageW(hwnd, CB_RESETCONTENT, None, None);
            for item in items {
                let wide = HSTRING::from(*item);
                SendMessageW(
                    hwnd,
                    CB_ADDSTRING,
                    None,
                    Some(LPARAM(wide.as_ptr() as isize)),
                );
            }
            SendMessageW(
                hwnd,
                CB_SETCURSEL,
                Some(WPARAM(selected.max(0) as usize)),
                None,
            );
        };

        fill_combo(
            self.controls.cmb_scale,
            &[
                l.scale_90_option.as_str(),
                l.scale_100_option.as_str(),
                l.scale_115_option.as_str(),
            ],
            s.scale.clamp(0, 2),
        );
        fill_combo(
            self.controls.cmb_lang,
            &[l.lang_id_option.as_str(), l.lang_en_option.as_str()],
            s.language.clamp(0, 1),
        );

        let set_chk = |hwnd: HWND, checked: bool| {
            if !hwnd.0.is_null() {
                SendMessageW(
                    hwnd,
                    BM_SETCHECK,
                    Some(WPARAM(if checked { BST_CHECKED } else { BST_UNCHECKED })),
                    None,
                );
            }
        };
        set_chk(self.controls.chk_hide_idle, s.hide_when_idle);
        set_chk(self.controls.chk_reduced, s.reduced_motion);
        set_chk(self.controls.chk_mascot, s.show_mascot);
        set_chk(self.controls.chk_battery, s.show_battery);
        set_chk(self.controls.chk_hotkey, s.hotkey_enabled);
        set_chk(self.controls.chk_lyrics, s.lyrics_enabled);
        set_chk(self.controls.chk_lyrics_online, s.lyrics_online_enabled);

        if !self.controls.card_notch.0.is_null() {
            let _ = InvalidateRect(Some(self.controls.card_notch), None, false);
        }
        if !self.controls.card_capsule.0.is_null() {
            let _ = InvalidateRect(Some(self.controls.card_capsule), None, false);
        }
        self.syncing = false;
    }

    unsafe fn draw_shape_card(&self, dis: &DRAWITEMSTRUCT, is_capsule: bool) {
        let dc = dis.hDC;
        let rc = dis.rcItem;
        let selected = if is_capsule {
            self.state.shape == 1
        } else {
            self.state.shape == 0
        };
        let pressed = (dis.itemState.0 & ODS_SELECTED.0) != 0;

        let card_br = CreateSolidBrush(COLOR_CARD_BG);
        let border_color = if selected || pressed {
            COLOR_ACCENT_LAGUNA
        } else {
            COLOR_CARD_BORDER
        };
        let border_pen = CreatePen(PS_SOLID, if selected { 2 } else { 1 }, border_color);
        let old_br = SelectObject(dc, card_br.into());
        let old_pen = SelectObject(dc, border_pen.into());
        let _ = RoundRect(
            dc,
            rc.left + 1,
            rc.top + 1,
            rc.right - 1,
            rc.bottom - 1,
            self.px(14.0),
            self.px(14.0),
        );
        SelectObject(dc, old_br);
        SelectObject(dc, old_pen);
        let _ = DeleteObject(card_br.into());
        let _ = DeleteObject(border_pen.into());

        // Mini monitor header preview
        let cx = (rc.left + rc.right) / 2;
        let scr_br = CreateSolidBrush(COLOR_PREVIEW_SCREEN);
        let old_sbr = SelectObject(dc, scr_br.into());
        let old_spen = SelectObject(dc, GetStockObject(NULL_PEN));
        let _ = RoundRect(
            dc,
            cx - self.px(56.0),
            rc.top + self.px(12.0),
            cx + self.px(56.0),
            rc.top + self.px(52.0),
            self.px(8.0),
            self.px(8.0),
        );
        SelectObject(dc, old_sbr);
        let _ = DeleteObject(scr_br.into());

        // Black Notch or Capsule pill preview
        let black_br = CreateSolidBrush(COLORREF(0x0000_0000));
        let old_bbr = SelectObject(dc, black_br.into());
        if is_capsule {
            let _ = RoundRect(
                dc,
                cx - self.px(32.0),
                rc.top + self.px(18.0),
                cx + self.px(32.0),
                rc.top + self.px(34.0),
                self.px(16.0),
                self.px(16.0),
            );
        } else {
            let _ = Rectangle(
                dc,
                cx - self.px(34.0),
                rc.top + self.px(12.0),
                cx + self.px(34.0),
                rc.top + self.px(22.0),
            );
            let _ = RoundRect(
                dc,
                cx - self.px(34.0),
                rc.top + self.px(12.0),
                cx + self.px(34.0),
                rc.top + self.px(26.0),
                self.px(8.0),
                self.px(8.0),
            );
        }
        SelectObject(dc, old_bbr);
        let _ = DeleteObject(black_br.into());

        if self.state.show_mascot {
            let old_mbr = SelectObject(dc, GetStockObject(DC_BRUSH));
            SetDCBrushColor(dc, COLOR_ACCENT_LAGUNA);
            let eye_y = rc.top + self.px(if is_capsule { 26.0 } else { 19.0 });
            for dx in [-4.0f32, 4.0] {
                let ex = cx + self.px(dx);
                let _ = RoundRect(
                    dc,
                    ex - self.px(1.5),
                    eye_y - self.px(3.0),
                    ex + self.px(1.5),
                    eye_y + self.px(3.0),
                    self.px(3.0),
                    self.px(3.0),
                );
            }
            SelectObject(dc, old_mbr);
        }
        SelectObject(dc, old_spen);

        let label = if is_capsule {
            self.state.labels.shape_capsule_option.as_str()
        } else {
            self.state.labels.shape_notch_option.as_str()
        };
        let mut wide: Vec<u16> = label.encode_utf16().collect();
        let mut text_rc = RECT {
            left: rc.left,
            top: rc.top + self.px(56.0),
            right: rc.right,
            bottom: rc.bottom - self.px(6.0),
        };
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(
            dc,
            if selected {
                COLOR_ACCENT_LAGUNA
            } else {
                COLOR_TEXT_PRIMARY
            },
        );
        let old_font = SelectObject(dc, self.font_bold.into());
        DrawTextW(
            dc,
            &mut wide,
            &mut text_rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SelectObject(dc, old_font);
    }

    unsafe fn handle_command(&mut self, wparam: WPARAM, lparam: LPARAM) -> bool {
        if self.syncing {
            return false;
        }
        let id = (wparam.0 & 0xFFFF) as i32;
        let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
        let ctrl = HWND(lparam.0 as *mut std::ffi::c_void);
        let is_checked =
            |h: HWND| SendMessageW(h, BM_GETCHECK, None, None).0 == BST_CHECKED as isize;

        match id {
            ID_CARD_NOTCH if code == BN_CLICKED => {
                self.state.shape = 0;
                self.emit(SettingsAction::SetShape(0));
                true
            }
            ID_CARD_CAPSULE if code == BN_CLICKED => {
                self.state.shape = 1;
                self.emit(SettingsAction::SetShape(1));
                true
            }
            ID_CMB_SCALE if code == CBN_SELCHANGE => {
                let sel = SendMessageW(ctrl, CB_GETCURSEL, None, None).0 as i32;
                if (0..=2).contains(&sel) {
                    self.emit(SettingsAction::SetScale(sel));
                }
                true
            }
            ID_CMB_LANG if code == CBN_SELCHANGE => {
                let sel = SendMessageW(ctrl, CB_GETCURSEL, None, None).0 as i32;
                if (0..=1).contains(&sel) {
                    self.emit(SettingsAction::SetLanguage(sel));
                }
                true
            }
            ID_CHK_HIDE_IDLE if code == BN_CLICKED => {
                self.emit(SettingsAction::SetHideWhenIdle(is_checked(ctrl)));
                true
            }
            ID_CHK_REDUCED if code == BN_CLICKED => {
                self.emit(SettingsAction::SetReducedMotion(is_checked(ctrl)));
                true
            }
            ID_CHK_MASCOT if code == BN_CLICKED => {
                self.emit(SettingsAction::SetShowMascot(is_checked(ctrl)));
                true
            }
            ID_CHK_BATTERY if code == BN_CLICKED => {
                self.emit(SettingsAction::SetShowBattery(is_checked(ctrl)));
                true
            }
            ID_CHK_HOTKEY if code == BN_CLICKED => {
                self.emit(SettingsAction::SetHotkeyEnabled(is_checked(ctrl)));
                true
            }
            ID_CHK_LYRICS if code == BN_CLICKED => {
                self.emit(SettingsAction::SetLyricsEnabled(is_checked(ctrl)));
                true
            }
            ID_CHK_LYRICS_ONLINE if code == BN_CLICKED => {
                self.emit(SettingsAction::SetLyricsOnlineEnabled(is_checked(ctrl)));
                true
            }
            ID_BTN_RESET if code == BN_CLICKED => {
                self.emit(SettingsAction::ResetDefaults);
                true
            }
            ID_BTN_CLOSE if code == BN_CLICKED => {
                self.close_requested();
                true
            }
            _ => false,
        }
    }

    pub fn handle_message(
        &mut self,
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        self.hwnd = hwnd;
        match msg {
            WM_CLOSE => {
                self.close_requested();
                Some(LRESULT(0))
            }
            WM_KEYDOWN => {
                if wparam.0 == VK_ESCAPE.0 as usize {
                    self.close_requested();
                    Some(LRESULT(0))
                } else {
                    None
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let hdc = HDC(wparam.0 as *mut std::ffi::c_void);
                let ctrl = HWND(lparam.0 as *mut std::ffi::c_void);
                // SAFETY: valid HDC supplied by Windows for WM_CTLCOLOR*.
                unsafe {
                    SetBkColor(hdc, COLOR_BG);
                    let color = if ctrl == self.controls.lbl_privacy {
                        COLOR_TEXT_MUTED
                    } else {
                        COLOR_TEXT_PRIMARY
                    };
                    SetTextColor(hdc, color);
                }
                Some(LRESULT(self.bg_brush.0 as isize))
            }
            WM_DRAWITEM => {
                if lparam.0 != 0 {
                    // SAFETY: Windows passes a valid DRAWITEMSTRUCT pointer for WM_DRAWITEM.
                    let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
                    if dis.CtlID == ID_CARD_NOTCH as u32 {
                        unsafe { self.draw_shape_card(dis, false) };
                        return Some(LRESULT(1));
                    }
                    if dis.CtlID == ID_CARD_CAPSULE as u32 {
                        unsafe { self.draw_shape_card(dis, true) };
                        return Some(LRESULT(1));
                    }
                }
                None
            }
            WM_COMMAND => {
                if unsafe { self.handle_command(wparam, lparam) } {
                    Some(LRESULT(0))
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

impl Drop for SettingsHostInner {
    fn drop(&mut self) {
        // SAFETY: resources are owned exclusively by SettingsHostInner and released once.
        unsafe {
            if !self.hwnd.0.is_null() {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
                self.hwnd = HWND::default();
            }
            if !self.bg_brush.0.is_null() {
                let _ = DeleteObject(self.bg_brush.into());
            }
            if !self.font_regular.0.is_null() {
                let _ = DeleteObject(self.font_regular.into());
            }
            if !self.font_bold.0.is_null() {
                let _ = DeleteObject(self.font_bold.into());
            }
            if !self.font_small.0.is_null() {
                let _ = DeleteObject(self.font_small.into());
            }
        }
    }
}

fn register_settings_class(bg_brush: HBRUSH) -> Result<(), String> {
    CLASS_REGISTRATION
        .get_or_init(|| {
            // SAFETY: constant window class registered once per process.
            unsafe {
                let hmodule: HMODULE = GetModuleHandleW(None)
                    .map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
                let hinstance = HINSTANCE(hmodule.0);
                let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style: Default::default(),
                    lpfnWndProc: Some(settings_wndproc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinstance,
                    hIcon: Default::default(),
                    hCursor: cursor,
                    hbrBackground: bg_brush,
                    lpszMenuName: PCWSTR::null(),
                    lpszClassName: SETTINGS_CLASS,
                    hIconSm: Default::default(),
                };
                let atom = RegisterClassExW(&wc);
                if atom == 0 {
                    let err = windows::core::Error::from_thread();
                    if err.code().0 != 0 && (err.code().0 & 0xFFFF) != 1410 {
                        return Err(format!(
                            "RegisterClassExW(GogoIslandSettings) failed: {err}"
                        ));
                    }
                }
                Ok(())
            }
        })
        .clone()
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let existing = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        if existing == 0 {
            let pending = PENDING_HOST.with(|cell| {
                let value = cell.get();
                cell.set(0);
                value
            });
            if pending != 0 {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, pending);
            }
        }
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr != 0 {
        // SAFETY: pointer is owned by SettingsHost's Box and cleared in Drop before freeing.
        let inner = &mut *(ptr as *mut SettingsHostInner);
        if let Some(res) = inner.handle_message(hwnd, msg, wparam, lparam) {
            return res;
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Owns the native Win32 settings window.
pub struct SettingsHost {
    inner: Box<SettingsHostInner>,
}

impl SettingsHost {
    /// Create the (hidden) native settings window and wire its action callback.
    pub fn new(on_action: impl Fn(SettingsAction) + 'static) -> Result<Self, String> {
        let dpi = unsafe { GetDpiForSystem() };
        let dpi = if dpi == 0 { 96 } else { dpi };
        let dpi_scale = dpi as f32 / 96.0;

        // SAFETY: GDI brush and fonts are owned by SettingsHostInner and deleted in Drop.
        let (bg_brush, font_regular, font_bold, font_small) = unsafe {
            let bg = CreateSolidBrush(COLOR_BG);
            let f_reg = CreateFontW(
                -(14.0 * dpi_scale).round() as i32,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                w!("Segoe UI"),
            );
            let f_bold = CreateFontW(
                -(14.0 * dpi_scale).round() as i32,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                w!("Segoe UI"),
            );
            let f_small = CreateFontW(
                -(12.0 * dpi_scale).round() as i32,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                w!("Segoe UI"),
            );
            (bg, f_reg, f_bold, f_small)
        };

        register_settings_class(bg_brush)?;

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let client_w = (LOGICAL_WIDTH * dpi_scale).round().max(1.0) as i32;
        let client_h = (LOGICAL_HEIGHT * dpi_scale).round().max(1.0) as i32;
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: client_w,
            bottom: client_h,
        };
        let _ =
            unsafe { AdjustWindowRectExForDpi(&mut frame, style, false, WINDOW_EX_STYLE(0), dpi) };
        let win_w = (frame.right - frame.left).max(1);
        let win_h = (frame.bottom - frame.top).max(1);

        let mut work = RECT::default();
        let work_ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work as *mut RECT as *mut std::ffi::c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        }
        .is_ok();
        if !work_ok || work.right <= work.left || work.bottom <= work.top {
            work = RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            };
        }
        let x = work.left + ((work.right - work.left) - win_w) / 2;
        let y = work.top + ((work.bottom - work.top) - win_h) / 2;

        let hmodule: HMODULE = unsafe { GetModuleHandleW(None) }
            .map_err(|err| format!("GetModuleHandleW failed: {err}"))?;
        let hinstance = HINSTANCE(hmodule.0);

        let mut inner = Box::new(SettingsHostInner {
            hwnd: HWND::default(),
            controls: Controls::default(),
            state: SettingsState::default(),
            dpi_scale,
            bg_brush,
            font_regular,
            font_bold,
            font_small,
            on_action: Rc::new(on_action),
            shown: false,
            syncing: false,
        });

        let ptr = (&mut *inner as *mut SettingsHostInner) as isize;
        PENDING_HOST.with(|cell| cell.set(ptr));

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                SETTINGS_CLASS,
                SETTINGS_TITLE,
                style,
                x,
                y,
                win_w,
                win_h,
                None,
                None,
                Some(hinstance),
                None,
            )
        };
        PENDING_HOST.with(|cell| cell.set(0));
        let hwnd = match hwnd {
            Ok(hwnd) => hwnd,
            Err(err) => return Err(format!("CreateWindowExW(GogoIslandSettings) failed: {err}")),
        };

        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const std::ffi::c_void,
                std::mem::size_of::<i32>() as u32,
            );
        }
        inner.hwnd = hwnd;
        unsafe {
            inner.build_controls(hinstance);
            inner.sync_controls();
        }

        Ok(SettingsHost { inner })
    }

    /// Push a settings state snapshot into the native Win32 controls.
    pub fn apply(&mut self, state: &SettingsState) {
        self.inner.state = state.clone();
        // SAFETY: inner.hwnd is owned and alive on the UI thread.
        unsafe {
            self.inner.sync_controls();
        }
    }

    /// Show (or bring to foreground) the settings window.
    pub fn show(&mut self) {
        if !self.inner.hwnd.0.is_null() {
            // SAFETY: owned HWND.
            unsafe {
                let _ = ShowWindow(self.inner.hwnd, SW_SHOWNORMAL);
                let _ = SetForegroundWindow(self.inner.hwnd);
                let _ = UpdateWindow(self.inner.hwnd);
            }
        }
        self.inner.shown = true;
    }

    /// Hide the settings window without destroying it.
    pub fn hide(&mut self) {
        self.inner.hide_native();
    }

    /// Returns true if the settings window is currently shown.
    pub fn is_shown(&self) -> bool {
        self.inner.shown
    }
}
