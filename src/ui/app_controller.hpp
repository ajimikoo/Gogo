#pragma once

#include "core/layout.hpp"
#include "core/model.hpp"
#include "core/motion.hpp"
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
    core::ShellMotionModel motion;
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
    core::HitZone pressed_zone = core::HitZone::Outside;
    bool dragging_seek = false;
    bool dragging_vol = false;
    bool dragging_music_vol = false;
    bool settling_collapse = false;
    int pending_track_dir = 0;
    uint64_t expected_collapse_gen = 0;
    uint64_t suppress_dev_hud_until_ms = 0;
    uint64_t last_wheel_mode_ms = 0;
    uint64_t msg_wakeups = 0;
    core::HitZone keyboard_focus_zone = core::HitZone::Outside;
    float compact_lyric_width_dip = 0.0f;
    std::chrono::steady_clock::time_point start_time = std::chrono::steady_clock::now();

    explicit AppController(core::AppState initial_state)
        : sm(std::move(initial_state)) {
        const auto g = current_geom();
        motion.snap_to(g.metrics, sm.state().config.shape, g.visible, 0);
    }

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
            (st.active_mode == core::PanelMode::Music) &&
            st.config.lyrics_enabled &&
            st.media.has_value();
        const bool multi_sess = (core::count_controllable_sessions(st.sessions) > 1);
        const auto& modes = st.grid_modes;
        return core::compute_geometry(
            st.config.shape, st.visual_state, st.config.scale, mon.work_area, mon.dpi_scale,
            lyrics_open, st.active_tab, st.media.has_value(), st.mode_grid_open,
            multi_sess, static_cast<int>(modes.size()), compact_lyric_width_dip);
    }

    core::OverlayGeometry current_visible_geom() const {
        return motion.live_contour_geometry(current_geom(), now_ms());
    }

    core::HitZone hit_test_now(const core::OverlayGeometry& target_g, float lx, float ly) const {
        const auto& st = sm.state();
        const uint64_t t = now_ms();
        const auto visible_g = motion.live_contour_geometry(target_g, t);
        const bool clickable = motion.controls_clickable(target_g, t, st.panel_open);
        const auto zone = core::hit_test_local_dip(
            target_g, lx, ly, st.active_tab, core::count_controllable_sessions(st.sessions) > 1,
            st.music_volume_open, &visible_g, clickable, st.mode_grid_open,
            static_cast<int>(st.grid_modes.size()), st.media.has_value());
        if (st.media && ((zone == core::HitZone::Prev && !st.media->can_prev) ||
            (zone == core::HitZone::Next && !st.media->can_next) ||
            (zone == core::HitZone::PlayPause && !st.media->can_play_pause) ||
            (zone == core::HitZone::SeekBar && (!st.media->can_seek || !st.media->duration_sec)))) {
            return core::HitZone::Body;
        }
        return zone;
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
