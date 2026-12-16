#pragma once

#include "core/layout.hpp"
#include "core/model.hpp"
#include "core/state_machine.hpp"
#include "platform/device_bridge.hpp"
#include "platform/gsmtc_bridge.hpp"
#include "platform/lyrics_bridge.hpp"
#include "platform/perf_metrics.hpp"
#include "platform/settings_store.hpp"
#include "platform/win_util.hpp"
#include "ui/island_compositor.hpp"
#include "ui/settings_window.hpp"
#include "ui/tray_icon.hpp"

#include <windows.h>
#include <chrono>
#include <filesystem>
#include <memory>

namespace gogo::ui {

inline constexpr UINT_PTR TIMER_STATE_DEADLINE = 1;
inline constexpr UINT_PTR TIMER_REENTER_CHECK = 2;
inline constexpr UINT_PTR TIMER_HOVER_GUARD = 3;
inline constexpr UINT_PTR TIMER_COLLAPSE_REGION = 4;
inline constexpr UINT_PTR TIMER_PLAYBACK = 5;
inline constexpr UINT_PTR TIMER_CLOCK = 6;
inline constexpr UINT_PTR TIMER_LYRIC_LINE = 7;

inline constexpr UINT WM_SYNC_FULLSCREEN = WM_APP + 20;
inline constexpr UINT WM_SETTLE_ANIM = WM_APP + 21;
inline constexpr UINT WM_GSMTC_UPDATED = WM_APP + 22;
inline constexpr UINT WM_DEVICE_UPDATED = WM_APP + 23;
inline constexpr UINT WM_LYRICS_UPDATED = WM_APP + 24;
inline constexpr int HOTKEY_SUMMON_ID = 1;

struct AppController {
    HWND hwnd = nullptr;
    HINSTANCE hinst = nullptr;
    HPOWERNOTIFY power_notify = nullptr;
    bool wts_registered = false;
    UINT summon_msg = 0;

    core::StateMachine sm;
    platform::MonitorInfoDip mon{};
    std::unique_ptr<IslandCompositor> compositor;
    std::unique_ptr<TrayManager> tray;
    std::unique_ptr<platform::GsmtcBridge> gsmtc;
    std::unique_ptr<platform::DeviceBridge> device;
    std::unique_ptr<platform::LyricsBridge> lyrics;
    std::unique_ptr<SettingsWindow> settings_win;
    std::unique_ptr<platform::AsyncSettingsWriter> settings_writer;
    std::filesystem::path settings_path;

    HWND prev_foreground = nullptr;
    bool automated_mode = false;
    bool tracking_mouse = false;
    bool cursor_hand = false;
    bool dragging_seek = false;
    bool dragging_vol = false;
    bool dragging_music_vol = false;
    bool settling_collapse = false;
    int pending_track_dir = 0;
    uint64_t expected_collapse_gen = 0;
    uint64_t suppress_dev_hud_until_ms = 0;
    uint64_t msg_wakeups = 0;
    std::chrono::steady_clock::time_point start_time = std::chrono::steady_clock::now();

    explicit AppController(core::AppState initial_state)
        : sm(std::move(initial_state)) {}

    uint64_t now_ms() const {
        return static_cast<uint64_t>(
            std::chrono::duration_cast<std::chrono::milliseconds>(
                std::chrono::steady_clock::now() - start_time)
                .count());
    }

    core::OverlayGeometry current_geom() const {
        const auto& st = sm.state();
        const bool lyrics_open =
            (st.visual_state == core::VisualState::Expanded) &&
            (st.active_tab == core::PanelTab::Music) &&
            st.config.lyrics_enabled &&
            st.media.has_value();
        return core::compute_geometry(
            st.config.shape, st.visual_state, st.config.scale, mon.work_area, mon.dpi_scale, lyrics_open);
    }

    core::HitZone hit_test_now(const core::OverlayGeometry& g, float lx, float ly) const {
        const auto& st = sm.state();
        return core::hit_test_local_dip(
            g, lx, ly, st.active_tab, st.sessions.size() > 1, st.music_volume_open);
    }

    void update_hotkey();
    void update_accessible_label();
    void position_window(bool immediate);
    void set_transparent_exstyle(bool enable);
    void sync_window_clip(bool collapsing_now);
    void sync_timers();
    void dispatch(core::AppEvent ev);
    void apply_effects(const core::AppEffects& fx, core::VisualState prev_visual);
};

} // namespace gogo::ui
