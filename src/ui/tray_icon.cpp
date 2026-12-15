#include "tray_icon.hpp"
#include "core/i18n.hpp"

#include <shellapi.h>

namespace gogo::ui {

namespace {

constexpr UINT IDI_APP_ICON = 101;
constexpr UINT IDI_MONO_ICON = 102;

enum TrayCmd : UINT {
    CMD_TOGGLE_PANEL = 2001,
    CMD_TOGGLE_SIM = 2002,
    CMD_PLAY_PAUSE = 2003,
    CMD_NEXT_TRACK = 2004,
    CMD_SHAPE_NOTCH = 2005,
    CMD_SHAPE_CAPSULE = 2006,
    CMD_HIDE_IDLE = 2007,
    CMD_SCALE_SMALL = 2008,
    CMD_SCALE_STD = 2009,
    CMD_SCALE_LARGE = 2010,
    CMD_PAUSE_DISPLAY = 2011,
    CMD_SLOW_MOTION = 2012,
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

    const UINT icon_id = state.high_contrast ? IDI_MONO_ICON : IDI_APP_ICON;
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

std::optional<core::AppEvent> TrayManager::show_context_menu(const core::AppState& state) {
    const auto& s = core::ui_strings(state.config.language);
    HMENU menu = CreatePopupMenu();
    if (!menu) return std::nullopt;

    AppendMenuW(menu, MF_STRING, CMD_TOGGLE_PANEL, s.tray_show_panel);
    AppendMenuW(menu, MF_STRING | (state.media.has_value() ? MF_CHECKED : 0), CMD_TOGGLE_SIM, s.tray_toggle_sim);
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
        case CMD_TOGGLE_PANEL:
            ev.type = core::EventType::SummonFromKeyboard;
            return ev;
        case CMD_TOGGLE_SIM:
            ev.type = core::EventType::ToggleSimulatedMedia;
            return ev;
        case CMD_PLAY_PAUSE:
            ev.type = core::EventType::PlayPauseClicked;
            return ev;
        case CMD_NEXT_TRACK:
            ev.type = core::EventType::NextTrackClicked;
            return ev;
        case CMD_SHAPE_NOTCH:
            ev.type = core::EventType::SetShape;
            ev.shape = core::OverlayShape::Notch;
            return ev;
        case CMD_SHAPE_CAPSULE:
            ev.type = core::EventType::SetShape;
            ev.shape = core::OverlayShape::Capsule;
            return ev;
        case CMD_HIDE_IDLE:
            ev.type = core::EventType::SetHideWhenIdle;
            ev.flag = !state.config.hide_when_idle;
            return ev;
        case CMD_SCALE_SMALL:
            ev.type = core::EventType::SetScale;
            ev.scale = core::PanelScale::Small;
            return ev;
        case CMD_SCALE_STD:
            ev.type = core::EventType::SetScale;
            ev.scale = core::PanelScale::Standard;
            return ev;
        case CMD_SCALE_LARGE:
            ev.type = core::EventType::SetScale;
            ev.scale = core::PanelScale::Large;
            return ev;
        case CMD_PAUSE_DISPLAY:
            ev.type = core::EventType::SetTrayPaused;
            ev.flag = !state.tray_paused;
            return ev;
        case CMD_SLOW_MOTION:
            ev.type = core::EventType::SetSlowMotion;
            ev.flag = !state.config.slow_motion;
            return ev;
        case CMD_QUIT:
            ev.type = core::EventType::TrayQuit;
            return ev;
        default:
            return std::nullopt;
    }
}

} // namespace gogo::ui
