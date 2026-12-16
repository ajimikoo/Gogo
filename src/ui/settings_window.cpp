#include "settings_window.hpp"

#include <dwmapi.h>

#ifndef DWMWA_USE_IMMERSIVE_DARK_MODE
#define DWMWA_USE_IMMERSIVE_DARK_MODE 20
#endif

namespace gogo::ui {
namespace {

enum CtrlId : int {
    ID_CARD_NOTCH = 3001,
    ID_CARD_CAPSULE = 3002,
    ID_CHK_HIDE_IDLE = 3003,
    ID_CMB_SCALE = 3004,
    ID_CMB_MONITOR = 3005,
    ID_CMB_LANG = 3006,
    ID_CHK_HUD_VOL = 3007,
    ID_CHK_HUD_BRIGHT = 3008,
    ID_CHK_BATTERY = 3009,
    ID_CHK_REDUCED = 3010,
    ID_CHK_HOTKEY = 3011,
    ID_CHK_SIM_MEDIA = 3012,
    ID_BTN_RESET = 3013,
    ID_CHK_MASCOT = 3014,
    ID_CHK_LYRICS_ONLINE = 3015,
};

constexpr COLORREF kBgColor = RGB(17, 21, 31);
constexpr COLORREF kCardBg = RGB(26, 34, 49);
constexpr COLORREF kCardBorderIdle = RGB(61, 75, 96);
constexpr COLORREF kAccentBlue = RGB(5, 206, 236);
constexpr COLORREF kTextWhite = RGB(245, 245, 247);
constexpr COLORREF kTextMuted = RGB(179, 193, 214);

} // namespace

SettingsWindow::SettingsWindow(HINSTANCE hinst, HWND parent, DispatchFn on_event)
    : hinst_(hinst), parent_(parent), on_event_(std::move(on_event)) {
    bg_brush_ = CreateSolidBrush(kBgColor);
    font_regular_ = CreateFontW(-14, 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
        DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
        DEFAULT_PITCH | FF_SWISS, L"Segoe UI");
    font_bold_ = CreateFontW(-14, 0, 0, 0, FW_SEMIBOLD, FALSE, FALSE, FALSE,
        DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
        DEFAULT_PITCH | FF_SWISS, L"Segoe UI");

    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = wnd_proc;
    wc.hInstance = hinst_;
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.hbrBackground = bg_brush_;
    wc.hIcon = LoadIconW(hinst_, MAKEINTRESOURCEW(101));
    wc.lpszClassName = L"GogoIslandSettingsClass";
    RegisterClassExW(&wc);
}

SettingsWindow::~SettingsWindow() {
    close();
    if (bg_brush_) DeleteObject(bg_brush_);
    if (font_regular_) DeleteObject(font_regular_);
    if (font_bold_) DeleteObject(font_bold_);
}

void SettingsWindow::open_or_focus(const core::AppState& state) {
    cached_state_ = state;
    if (hwnd_ && IsWindow(hwnd_)) {
        sync_from_state(state);
        ShowWindow(hwnd_, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd_);
        return;
    }

    const int win_w = 430;
    const int win_h = 574;
    const RECT wa = platform::query_monitor_info_by_device(parent_, state.config.monitor_device).mon_rect;
    const int x = wa.left + ((wa.right - wa.left) - win_w) / 2;
    const int y = wa.top + ((wa.bottom - wa.top) - win_h) / 2;

    hwnd_ = CreateWindowExW(
        0,
        L"GogoIslandSettingsClass",
        L"GogoIsland Settings",
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
        x, y, win_w, win_h,
        nullptr, nullptr, hinst_, this);

    if (!hwnd_) return;

    BOOL dark = TRUE;
    DwmSetWindowAttribute(hwnd_, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark, sizeof(dark));

    build_controls();
    sync_from_state(state);
    ShowWindow(hwnd_, SW_SHOWNORMAL);
    UpdateWindow(hwnd_);
    SetForegroundWindow(hwnd_);
}

void SettingsWindow::close() {
    if (hwnd_ && IsWindow(hwnd_)) {
        DestroyWindow(hwnd_);
        hwnd_ = nullptr;
    }
}

void SettingsWindow::build_controls() {
    auto mk = [&](const wchar_t* cls, const wchar_t* txt, DWORD style, int x, int y, int w, int h, int id, bool bold = false) {
        HWND c = CreateWindowExW(0, cls, txt, WS_CHILD | WS_VISIBLE | style,
            x, y, w, h, hwnd_, reinterpret_cast<HMENU>(static_cast<INT_PTR>(id)), hinst_, nullptr);
        SendMessageW(c, WM_SETFONT, reinterpret_cast<WPARAM>(bold ? font_bold_ : font_regular_), TRUE);
        return c;
    };

    card_notch_ = mk(L"BUTTON", L"Notch", BS_OWNERDRAW | WS_TABSTOP, 20, 16, 180, 96, ID_CARD_NOTCH, true);
    card_capsule_ = mk(L"BUTTON", L"Capsule", BS_OWNERDRAW | WS_TABSTOP, 214, 16, 180, 96, ID_CARD_CAPSULE, true);

    chk_hide_idle_ = mk(L"BUTTON", L"", BS_AUTOCHECKBOX | WS_TABSTOP, 22, 126, 370, 24, ID_CHK_HIDE_IDLE);

    lbl_scale_ = mk(L"STATIC", L"", 0, 22, 162, 140, 22, 0);
    cmb_scale_ = mk(L"COMBOBOX", L"", CBS_DROPDOWNLIST | WS_TABSTOP, 174, 158, 220, 120, ID_CMB_SCALE);

    lbl_monitor_ = mk(L"STATIC", L"", 0, 22, 198, 140, 22, 0);
    cmb_monitor_ = mk(L"COMBOBOX", L"", CBS_DROPDOWNLIST | WS_TABSTOP, 174, 194, 220, 140, ID_CMB_MONITOR);

    lbl_lang_ = mk(L"STATIC", L"", 0, 22, 234, 140, 22, 0);
    cmb_lang_ = mk(L"COMBOBOX", L"", CBS_DROPDOWNLIST | WS_TABSTOP, 174, 230, 220, 100, ID_CMB_LANG);

    chk_hud_vol_ = mk(L"BUTTON", L"", BS_AUTOCHECKBOX | WS_TABSTOP, 22, 274, 370, 24, ID_CHK_HUD_VOL);
    chk_hud_bright_ = mk(L"BUTTON", L"", BS_AUTOCHECKBOX | WS_TABSTOP, 22, 304, 370, 24, ID_CHK_HUD_BRIGHT);
    chk_battery_ = mk(L"BUTTON", L"", BS_AUTOCHECKBOX | WS_TABSTOP, 22, 334, 370, 24, ID_CHK_BATTERY);
    chk_reduced_ = mk(L"BUTTON", L"", BS_AUTOCHECKBOX | WS_TABSTOP, 22, 364, 370, 24, ID_CHK_REDUCED);
    chk_hotkey_ = mk(L"BUTTON", L"", BS_AUTOCHECKBOX | WS_TABSTOP, 22, 394, 370, 24, ID_CHK_HOTKEY);
    chk_lyrics_online_ = mk(L"BUTTON", L"", BS_AUTOCHECKBOX | WS_TABSTOP, 22, 424, 370, 24, ID_CHK_LYRICS_ONLINE);
    chk_sim_media_ = mk(L"BUTTON", L"", BS_AUTOCHECKBOX | WS_TABSTOP, 22, 454, 370, 24, ID_CHK_SIM_MEDIA);

    chk_mascot_ = mk(L"BUTTON", L"", BS_AUTOCHECKBOX | WS_TABSTOP, 214, 494, 186, 24, ID_CHK_MASCOT);
    btn_reset_ = mk(L"BUTTON", L"", BS_PUSHBUTTON | WS_TABSTOP, 22, 490, 180, 32, ID_BTN_RESET, true);
}

void SettingsWindow::apply_labels(const core::AppState& state) {
    const bool id = (state.config.language == core::Language::Id);
    SetWindowTextW(hwnd_, id ? L"Pengaturan GogoIsland" : L"GogoIsland Settings");
    SetWindowTextW(chk_hide_idle_, id ? L"Sembunyikan saat diam (tanpa media)" : L"Hide when idle (no active media)");
    SetWindowTextW(lbl_scale_, id ? L"Ukuran overlay:" : L"Overlay scale:");
    SetWindowTextW(lbl_monitor_, id ? L"Monitor target:" : L"Target monitor:");
    SetWindowTextW(lbl_lang_, id ? L"Bahasa antarmuka:" : L"Language:");
    SetWindowTextW(chk_hud_vol_, id ? L"Tampilkan HUD Volume & Bisu" : L"Show Volume & Mute HUD");
    SetWindowTextW(chk_hud_bright_, id ? L"Tampilkan HUD Kecerahan (bila didukung)" : L"Show Brightness HUD (when supported)");
    SetWindowTextW(chk_mascot_, id ? L"Gogo saat diam (ganti jam)" : L"Gogo instead of clock");
    SetWindowTextW(chk_battery_, id ? L"Tampilkan indikator baterai (laptop)" : L"Show battery summary (laptops)");
    SetWindowTextW(chk_reduced_, id ? L"Kurangi gerakan (matikan pegas)" : L"Reduced motion (instant switch)");
    SetWindowTextW(chk_hotkey_, id ? L"Pintasan global Alt+Shift+I (buka/tutup)" : L"Global hotkey Alt+Shift+I (toggle panel)");
    SetWindowTextW(chk_lyrics_online_, id ? L"Lirik daring lrclib.net (kirim judul, artis, durasi)" : L"Online lyrics lrclib.net (sends title, artist, duration)");
    SetWindowTextW(chk_sim_media_, id ? L"Simulasi musik lokal (uji offline)" : L"Simulate local music (offline QA)");
    SetWindowTextW(btn_reset_, id ? L"Reset ke Bawaan" : L"Reset to Defaults");
}

void SettingsWindow::sync_from_state(const core::AppState& state) {
    cached_state_ = state;
    if (!hwnd_ || !IsWindow(hwnd_)) return;

    updating_ui_ = true;
    apply_labels(state);

    const bool id = (state.config.language == core::Language::Id);
    SendMessageW(cmb_scale_, CB_RESETCONTENT, 0, 0);
    SendMessageW(cmb_scale_, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(id ? L"Kecil (90%)" : L"Small (90%)"));
    SendMessageW(cmb_scale_, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(id ? L"Standar (100%)" : L"Standard (100%)"));
    SendMessageW(cmb_scale_, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(id ? L"Besar (115%)" : L"Large (115%)"));
    const int sc_idx = (state.config.scale == core::PanelScale::Small) ? 0
        : (state.config.scale == core::PanelScale::Large) ? 2 : 1;
    SendMessageW(cmb_scale_, CB_SETCURSEL, sc_idx, 0);

    monitors_ = platform::enumerate_monitors();
    SendMessageW(cmb_monitor_, CB_RESETCONTENT, 0, 0);
    SendMessageW(cmb_monitor_, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(id ? L"Otomatis (Monitor Utama)" : L"Automatic (Primary)"));
    int mon_sel = 0;
    for (size_t i = 0; i < monitors_.size(); ++i) {
        SendMessageW(cmb_monitor_, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(monitors_[i].friendly_label.c_str()));
        if (!state.config.monitor_device.empty() && monitors_[i].device_name == state.config.monitor_device) {
            mon_sel = static_cast<int>(i + 1);
        }
    }
    SendMessageW(cmb_monitor_, CB_SETCURSEL, mon_sel, 0);

    SendMessageW(cmb_lang_, CB_RESETCONTENT, 0, 0);
    SendMessageW(cmb_lang_, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"Bahasa Indonesia"));
    SendMessageW(cmb_lang_, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"English"));
    SendMessageW(cmb_lang_, CB_SETCURSEL, (state.config.language == core::Language::En) ? 1 : 0, 0);

    auto set_chk = [](HWND c, bool v) {
        SendMessageW(c, BM_SETCHECK, v ? BST_CHECKED : BST_UNCHECKED, 0);
    };
    set_chk(chk_hide_idle_, state.config.hide_when_idle);
    set_chk(chk_hud_vol_, state.config.hud_volume_enabled);
    set_chk(chk_hud_bright_, state.config.hud_brightness_enabled);
    set_chk(chk_mascot_, state.config.show_mascot);
    set_chk(chk_battery_, state.config.show_battery);
    set_chk(chk_reduced_, state.config.reduced_motion);
    set_chk(chk_hotkey_, state.config.hotkey_enabled);
    set_chk(chk_lyrics_online_, state.config.lyrics_online_enabled);
    set_chk(chk_sim_media_, state.media.has_value() && state.media->simulated);

    InvalidateRect(card_notch_, nullptr, FALSE);
    InvalidateRect(card_capsule_, nullptr, FALSE);
    updating_ui_ = false;
}

void SettingsWindow::draw_shape_card(const DRAWITEMSTRUCT* dis, bool is_capsule, bool selected) const {
    HDC dc = dis->hDC;
    RECT rc = dis->rcItem;

    HBRUSH card_br = CreateSolidBrush(kCardBg);
    HPEN border_pen = CreatePen(PS_SOLID, selected ? 2 : 1, selected ? kAccentBlue : kCardBorderIdle);
    HGDIOBJ old_br = SelectObject(dc, card_br);
    HGDIOBJ old_pen = SelectObject(dc, border_pen);
    RoundRect(dc, rc.left + 1, rc.top + 1, rc.right - 1, rc.bottom - 1, 14, 14);
    SelectObject(dc, old_br);
    SelectObject(dc, old_pen);
    DeleteObject(card_br);
    DeleteObject(border_pen);

    // Mini screen header preview
    const int cx = (rc.left + rc.right) / 2;
    HBRUSH scr_br = CreateSolidBrush(RGB(52, 72, 104));
    HGDIOBJ old_sbr = SelectObject(dc, scr_br);
    HPEN null_pen = static_cast<HPEN>(GetStockObject(NULL_PEN));
    HGDIOBJ old_spen = SelectObject(dc, null_pen);
    RoundRect(dc, cx - 58, rc.top + 14, cx + 58, rc.top + 56, 8, 8);
    SelectObject(dc, old_sbr);
    DeleteObject(scr_br);

    // Black Notch or Capsule pill preview
    HBRUSH black_br = CreateSolidBrush(RGB(0, 0, 0));
    SelectObject(dc, black_br);
    if (is_capsule) {
        RoundRect(dc, cx - 34, rc.top + 20, cx + 34, rc.top + 36, 16, 16);
    } else {
        Rectangle(dc, cx - 36, rc.top + 14, cx + 36, rc.top + 24);
        RoundRect(dc, cx - 36, rc.top + 14, cx + 36, rc.top + 26, 8, 8);
    }
    if (cached_state_.config.show_mascot) {
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SetDCBrushColor(dc, kAccentBlue);
        const int y = rc.top + (is_capsule ? 28 : 20);
        for (int dx : {-4, 4}) RoundRect(dc, cx + dx - 1, y - 3, cx + dx + 2, y + 3, 3, 3);
    }
    SelectObject(dc, old_sbr);
    SelectObject(dc, old_spen);
    DeleteObject(black_br);

    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, selected ? kTextWhite : kTextMuted);
    HGDIOBJ old_f = SelectObject(dc, font_bold_);
    RECT trc{rc.left, rc.top + 64, rc.right, rc.bottom - 8};
    const wchar_t* title = is_capsule
        ? L"Capsule"
        : ((cached_state_.config.language == core::Language::Id) ? L"Notch (Bawaan)" : L"Notch (Default)");
    DrawTextW(dc, title, -1, &trc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(dc, old_f);
}

LRESULT CALLBACK SettingsWindow::wnd_proc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam) {
    auto* self = reinterpret_cast<SettingsWindow*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (msg == WM_NCCREATE) {
        auto* cs = reinterpret_cast<CREATESTRUCTW*>(lparam);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(cs->lpCreateParams));
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if (!self) {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    switch (msg) {
        case WM_CTLCOLORSTATIC:
        case WM_CTLCOLORBTN: {
            HDC hdc = reinterpret_cast<HDC>(wparam);
            SetTextColor(hdc, kTextWhite);
            SetBkColor(hdc, kBgColor);
            return reinterpret_cast<LRESULT>(self->bg_brush_);
        }

        case WM_DRAWITEM: {
            const auto* dis = reinterpret_cast<const DRAWITEMSTRUCT*>(lparam);
            if (dis && dis->CtlID == ID_CARD_NOTCH) {
                self->draw_shape_card(dis, false, self->cached_state_.config.shape == core::OverlayShape::Notch);
                return TRUE;
            }
            if (dis && dis->CtlID == ID_CARD_CAPSULE) {
                self->draw_shape_card(dis, true, self->cached_state_.config.shape == core::OverlayShape::Capsule);
                return TRUE;
            }
            break;
        }

        case WM_COMMAND: {
            if (self->updating_ui_) break;
            const int id = LOWORD(wparam);
            const int code = HIWORD(wparam);
            auto checked = [&](HWND c) { return SendMessageW(c, BM_GETCHECK, 0, 0) == BST_CHECKED; };

            if (id == ID_CARD_NOTCH && code == BN_CLICKED && self->on_event_) {
                self->on_event_(core::AppEvent{.type = core::EventType::SetShape, .shape = core::OverlayShape::Notch});
            } else if (id == ID_CARD_CAPSULE && code == BN_CLICKED && self->on_event_) {
                self->on_event_(core::AppEvent{.type = core::EventType::SetShape, .shape = core::OverlayShape::Capsule});
            } else if (id == ID_CHK_HIDE_IDLE && code == BN_CLICKED && self->on_event_) {
                self->on_event_(core::AppEvent{.type = core::EventType::SetHideWhenIdle, .flag = checked(self->chk_hide_idle_)});
            } else if (id == ID_CMB_SCALE && code == CBN_SELCHANGE && self->on_event_) {
                const LRESULT idx = SendMessageW(self->cmb_scale_, CB_GETCURSEL, 0, 0);
                const auto sc = (idx == 0) ? core::PanelScale::Small
                    : (idx == 2) ? core::PanelScale::Large : core::PanelScale::Standard;
                self->on_event_(core::AppEvent{.type = core::EventType::SetScale, .scale = sc});
            } else if (id == ID_CMB_MONITOR && code == CBN_SELCHANGE && self->on_event_) {
                const LRESULT idx = SendMessageW(self->cmb_monitor_, CB_GETCURSEL, 0, 0);
                std::wstring dev;
                if (idx > 0 && static_cast<size_t>(idx - 1) < self->monitors_.size()) {
                    dev = self->monitors_[static_cast<size_t>(idx - 1)].device_name;
                }
                self->on_event_(core::AppEvent{.type = core::EventType::SetMonitorDevice, .text = dev});
            } else if (id == ID_CMB_LANG && code == CBN_SELCHANGE && self->on_event_) {
                const LRESULT idx = SendMessageW(self->cmb_lang_, CB_GETCURSEL, 0, 0);
                const auto lang = (idx == 1) ? core::Language::En : core::Language::Id;
                self->on_event_(core::AppEvent{.type = core::EventType::SetLanguage, .language = lang});
            } else if (id == ID_CHK_HUD_VOL && code == BN_CLICKED && self->on_event_) {
                self->on_event_(core::AppEvent{.type = core::EventType::SetHudVolumeEnabled, .flag = checked(self->chk_hud_vol_)});
            } else if (id == ID_CHK_HUD_BRIGHT && code == BN_CLICKED && self->on_event_) {
                self->on_event_(core::AppEvent{.type = core::EventType::SetHudBrightnessEnabled, .flag = checked(self->chk_hud_bright_)});
            } else if (id == ID_CHK_MASCOT && code == BN_CLICKED && self->on_event_) {
                self->on_event_(core::AppEvent{.type = core::EventType::SetShowMascot, .flag = checked(self->chk_mascot_)});
            } else if (id == ID_CHK_BATTERY && code == BN_CLICKED && self->on_event_) {
                self->on_event_(core::AppEvent{.type = core::EventType::SetShowBattery, .flag = checked(self->chk_battery_)});
            } else if (id == ID_CHK_REDUCED && code == BN_CLICKED && self->on_event_) {
                self->on_event_(core::AppEvent{.type = core::EventType::SetReducedMotion, .flag = checked(self->chk_reduced_)});
            } else if (id == ID_CHK_HOTKEY && code == BN_CLICKED && self->on_event_) {
                self->on_event_(core::AppEvent{.type = core::EventType::SetHotkeyEnabled, .flag = checked(self->chk_hotkey_)});
            } else if (id == ID_CHK_LYRICS_ONLINE && code == BN_CLICKED && self->on_event_) {
                self->on_event_(core::AppEvent{.type = core::EventType::SetLyricsOnlineEnabled, .flag = checked(self->chk_lyrics_online_)});
            } else if (id == ID_CHK_SIM_MEDIA && code == BN_CLICKED && self->on_event_) {
                self->on_event_(core::AppEvent{.type = core::EventType::ToggleSimulatedMedia});
            } else if (id == ID_BTN_RESET && code == BN_CLICKED && self->on_event_) {
                const bool is_id = (self->cached_state_.config.language == core::Language::Id);
                const int ans = MessageBoxW(
                    hwnd,
                    is_id ? L"Kembalikan seluruh pengaturan ke nilai bawaan?" : L"Restore all settings to defaults?",
                    is_id ? L"Reset Pengaturan" : L"Reset Settings",
                    MB_YESNO | MB_ICONQUESTION);
                if (ans == IDYES) {
                    self->on_event_(core::AppEvent{
                        .type = core::EventType::ResetDefaults,
                        .language = self->cached_state_.config.language,
                    });
                }
            }
            return 0;
        }

        case WM_CLOSE:
            DestroyWindow(hwnd);
            return 0;

        case WM_DESTROY:
            self->hwnd_ = nullptr;
            return 0;
    }
    return DefWindowProcW(hwnd, msg, wparam, lparam);
}

} // namespace gogo::ui
