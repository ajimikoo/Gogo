#include "tray_icon.hpp"
#include "core/i18n.hpp"

#include <shellapi.h>

namespace gogo::ui {

namespace {

constexpr UINT IDI_TRAY_ICON = 103;
constexpr UINT IDI_MONO_ICON = 102;

enum TrayCmd : UINT {
    CMD_TOGGLE_PANEL = 2001,
    CMD_OPEN_SETTINGS = 2002,
    CMD_TOGGLE_SIM = 2003,
    CMD_PLAY_PAUSE = 2004,
    CMD_NEXT_TRACK = 2005,
    CMD_SHAPE_NOTCH = 2006,
    CMD_SHAPE_CAPSULE = 2007,
    CMD_HIDE_IDLE = 2008,
    CMD_SCALE_SMALL = 2009,
    CMD_SCALE_STD = 2010,
    CMD_SCALE_LARGE = 2011,
    CMD_PAUSE_DISPLAY = 2012,
    CMD_SLOW_MOTION = 2013,
    CMD_QUIT = 2099,
};

} // namespace

TrayManager::TrayManager(HWND hwnd, HINSTANCE hinst)
    : hwnd_(hwnd), hinst_(hinst) {
    taskbar_created_msg_ = RegisterWindowMessageW(L"TaskbarCreated");
}

TrayManager::~TrayManager() {
    remove();
}

void TrayManager::add_or_update(const core::AppState& state) {
    NOTIFYICONDATAW nid{};
    nid.cbSize = sizeof(nid);
    nid.hWnd = hwnd_;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY_ICON;

    const UINT icon_id = state.high_contrast ? IDI_MONO_ICON : IDI_TRAY_ICON;
    nid.hIcon = static_cast<HICON>(LoadImageW(
        hinst_,
        MAKEINTRESOURCEW(icon_id),
        IMAGE_ICON,
        GetSystemMetrics(SM_CXSMICON),
        GetSystemMetrics(SM_CYSMICON),
        LR_DEFAULTCOLOR));

    const auto& str = core::ui_strings(state.config.language);
    wcscpy_s(nid.szTip, str.tray_tooltip);

    if (Shell_NotifyIconW(added_ ? NIM_MODIFY : NIM_ADD, &nid)) {
        added_ = true;
    } else if (!added_) {
        if (Shell_NotifyIconW(NIM_ADD, &nid)) {
            added_ = true;
        }
    }
    if (nid.hIcon) {
        DestroyIcon(nid.hIcon);
    }
}

void TrayManager::show_first_run_hint(const core::AppState& state) {
    if (!added_) return;
    const auto& s = core::ui_strings(state.config.language);
    NOTIFYICONDATAW nid{};
    nid.cbSize = sizeof(nid);
    nid.hWnd = hwnd_;
    nid.uID = 1;
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND;
    wcscpy_s(nid.szInfoTitle, s.first_run_title);
    wcscpy_s(nid.szInfo, s.first_run_body);
    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

void TrayManager::handle_taskbar_created(const core::AppState& state) {
    added_ = false;
    add_or_update(state);
}

void TrayManager::remove() {
    if (!added_) return;
    NOTIFYICONDATAW nid{};
    nid.cbSize = sizeof(nid);
    nid.hWnd = hwnd_;
    nid.uID = 1;
    Shell_NotifyIconW(NIM_DELETE, &nid);
    added_ = false;
}

TrayMenuResult TrayManager::show_context_menu(const core::AppState& state) {
    const auto& s = core::ui_strings(state.config.language);
    TrayMenuResult res{};
    HMENU menu = CreatePopupMenu();
    if (!menu) return res;

    AppendMenuW(menu, MF_STRING, CMD_TOGGLE_PANEL, s.tray_show_panel);
    AppendMenuW(menu, MF_STRING, CMD_OPEN_SETTINGS, s.tray_settings);
    AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
    const bool sim_active = state.media.has_value() && state.media->simulated;
    AppendMenuW(menu, MF_STRING | (sim_active ? MF_CHECKED : 0), CMD_TOGGLE_SIM, s.tray_toggle_sim);
    if (state.media.has_value()) {
        AppendMenuW(menu, MF_STRING, CMD_PLAY_PAUSE, s.tray_play_pause);
        AppendMenuW(menu, MF_STRING, CMD_NEXT_TRACK, s.tray_next_track);
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(menu, MF_STRING | (state.config.shape == core::OverlayShape::Notch ? MF_CHECKED : 0), CMD_SHAPE_NOTCH, s.tray_shape_notch);
    AppendMenuW(menu, MF_STRING | (state.config.shape == core::OverlayShape::Capsule ? MF_CHECKED : 0), CMD_SHAPE_CAPSULE, s.tray_shape_capsule);
    AppendMenuW(menu, MF_STRING | (state.config.hide_when_idle ? MF_CHECKED : 0), CMD_HIDE_IDLE, s.tray_hide_when_idle);
    AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(menu, MF_STRING | (state.config.scale == core::PanelScale::Small ? MF_CHECKED : 0), CMD_SCALE_SMALL, L"90%");
    AppendMenuW(menu, MF_STRING | (state.config.scale == core::PanelScale::Standard ? MF_CHECKED : 0), CMD_SCALE_STD, L"100%");
    AppendMenuW(menu, MF_STRING | (state.config.scale == core::PanelScale::Large ? MF_CHECKED : 0), CMD_SCALE_LARGE, L"115%");
    AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(menu, MF_STRING | (state.tray_paused ? MF_CHECKED : 0), CMD_PAUSE_DISPLAY, s.tray_pause_display);
    AppendMenuW(menu, MF_STRING | (state.config.slow_motion ? MF_CHECKED : 0), CMD_SLOW_MOTION, s.tray_slow_motion);
    AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(menu, MF_STRING, CMD_QUIT, s.tray_quit);

    POINT pt{};
    GetCursorPos(&pt);
    SetForegroundWindow(hwnd_);
    const UINT cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd_, nullptr);
    DestroyMenu(menu);

    core::AppEvent ev{};
    switch (cmd) {
        case CMD_OPEN_SETTINGS:
            res.open_settings = true;
            return res;
        case CMD_TOGGLE_PANEL:
            ev.type = core::EventType::SummonFromKeyboard;
            res.event = ev;
            return res;
        case CMD_TOGGLE_SIM:
            ev.type = core::EventType::ToggleSimulatedMedia;
            res.event = ev;
            return res;
        case CMD_PLAY_PAUSE:
            ev.type = core::EventType::PlayPauseClicked;
            res.event = ev;
            return res;
        case CMD_NEXT_TRACK:
            ev.type = core::EventType::NextTrackClicked;
            res.event = ev;
            return res;
        case CMD_SHAPE_NOTCH:
            ev.type = core::EventType::SetShape;
            ev.shape = core::OverlayShape::Notch;
            res.event = ev;
            return res;
        case CMD_SHAPE_CAPSULE:
            ev.type = core::EventType::SetShape;
            ev.shape = core::OverlayShape::Capsule;
            res.event = ev;
            return res;
        case CMD_HIDE_IDLE:
            ev.type = core::EventType::SetHideWhenIdle;
            ev.flag = !state.config.hide_when_idle;
            res.event = ev;
            return res;
        case CMD_SCALE_SMALL:
            ev.type = core::EventType::SetScale;
            ev.scale = core::PanelScale::Small;
            res.event = ev;
            return res;
        case CMD_SCALE_STD:
            ev.type = core::EventType::SetScale;
            ev.scale = core::PanelScale::Standard;
            res.event = ev;
            return res;
        case CMD_SCALE_LARGE:
            ev.type = core::EventType::SetScale;
            ev.scale = core::PanelScale::Large;
            res.event = ev;
            return res;
        case CMD_PAUSE_DISPLAY:
            ev.type = core::EventType::SetTrayPaused;
            ev.flag = !state.tray_paused;
            res.event = ev;
            return res;
        case CMD_SLOW_MOTION:
            ev.type = core::EventType::SetSlowMotion;
            ev.flag = !state.config.slow_motion;
            res.event = ev;
            return res;
        case CMD_QUIT:
            ev.type = core::EventType::TrayQuit;
            res.event = ev;
            return res;
        default:
            return res;
    }
}

} // namespace gogo::ui
