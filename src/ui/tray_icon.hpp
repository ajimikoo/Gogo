#pragma once

#include "core/model.hpp"
#include <windows.h>
#include <optional>

namespace gogo::ui {

inline constexpr UINT WM_TRAY_ICON = WM_APP + 10;

struct TrayMenuResult {
    bool open_settings = false;
    std::optional<core::AppEvent> event;
};

class TrayManager {
public:
    TrayManager(HWND hwnd, HINSTANCE hinst);
    ~TrayManager();

    void add_or_update(const core::AppState& state);
    void show_first_run_hint(const core::AppState& state);
    void handle_taskbar_created(const core::AppState& state);
    UINT taskbar_created_msg() const { return taskbar_created_msg_; }

    TrayMenuResult show_context_menu(const core::AppState& state);

private:
    void remove();

    HWND hwnd_ = nullptr;
    HINSTANCE hinst_ = nullptr;
    UINT taskbar_created_msg_ = 0;
    bool added_ = false;
};

} // namespace gogo::ui
