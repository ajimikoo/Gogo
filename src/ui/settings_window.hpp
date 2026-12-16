#pragma once

#include "core/model.hpp"
#include "platform/win_util.hpp"

#include <windows.h>
#include <functional>
#include <vector>

namespace gogo::ui {

class SettingsWindow {
public:
    using DispatchFn = std::function<void(core::AppEvent)>;

    SettingsWindow(HINSTANCE hinst, HWND parent, DispatchFn on_event);
    ~SettingsWindow();

    void open_or_focus(const core::AppState& state);
    void sync_from_state(const core::AppState& state);
    void close();

private:
    static LRESULT CALLBACK wnd_proc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam);
    void build_controls();
    void apply_labels(const core::AppState& state);
    void draw_shape_card(const DRAWITEMSTRUCT* dis, bool is_capsule, bool selected) const;

    HINSTANCE hinst_ = nullptr;
    HWND parent_ = nullptr;
    HWND hwnd_ = nullptr;
    DispatchFn on_event_;

    HFONT font_regular_ = nullptr;
    HFONT font_bold_ = nullptr;
    HBRUSH bg_brush_ = nullptr;

    HWND card_notch_ = nullptr;
    HWND card_capsule_ = nullptr;
    HWND chk_hide_idle_ = nullptr;
    HWND lbl_scale_ = nullptr;
    HWND cmb_scale_ = nullptr;
    HWND lbl_monitor_ = nullptr;
    HWND cmb_monitor_ = nullptr;
    HWND lbl_lang_ = nullptr;
    HWND cmb_lang_ = nullptr;
    HWND chk_hud_vol_ = nullptr;
    HWND chk_hud_bright_ = nullptr;
    HWND chk_mascot_ = nullptr;
    HWND chk_battery_ = nullptr;
    HWND chk_reduced_ = nullptr;
    HWND chk_hotkey_ = nullptr;
    HWND chk_lyrics_online_ = nullptr;
    HWND chk_sim_media_ = nullptr;
    HWND btn_reset_ = nullptr;

    core::AppState cached_state_{};
    std::vector<platform::DisplayMonitorEntry> monitors_;
    bool updating_ui_ = false;
};

} // namespace gogo::ui
