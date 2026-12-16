#include "win_host.hpp"
#include "app_controller.hpp"
#include "benchmark_runner.hpp"

#include <dwmapi.h>
#include <windowsx.h>
#include <wtsapi32.h>

#include <algorithm>
#include <cmath>
#include <fstream>

namespace gogo::ui {
namespace {

constexpr GUID kGuidConsoleDisplayState = {
    0x6fe69556, 0x704a, 0x47a0, {0x8f, 0x24, 0xc2, 0x8d, 0x93, 0x6f, 0xda, 0x47}
};

static HWND g_hook_hwnd = nullptr;

void CALLBACK win_event_proc(HWINEVENTHOOK, DWORD, HWND, LONG, LONG, DWORD, DWORD) {
    if (g_hook_hwnd && IsWindow(g_hook_hwnd)) {
        PostMessageW(g_hook_hwnd, WM_SYNC_FULLSCREEN, 0, 0);
    }
}

void sync_clock(AppController& ctrl) {
    const auto [hh, mm] = platform::current_local_hh_mm();
    ctrl.dispatch(core::AppEvent{
        .type = core::EventType::ClockUpdated,
        .hour = hh,
        .minute = mm,
        .text = platform::current_local_clock_text(),
    });
}

void sync_clock_and_system_prefs(AppController& ctrl) {
    sync_clock(ctrl);
    ctrl.dispatch(core::AppEvent{
        .type = core::EventType::SetHighContrast,
        .flag = platform::is_high_contrast_active(),
    });
    ctrl.dispatch(core::AppEvent{
        .type = core::EventType::SetSystemReducedMotion,
        .flag = platform::is_system_reduced_motion_active(),
    });
}

void resync_after_wake_or_unlock(AppController& ctrl) {
    ctrl.suppress_dev_hud_until_ms = ctrl.now_ms() + 1200;
    if (ctrl.gsmtc) {
        ctrl.gsmtc->request_refresh(true);
    }
    if (ctrl.device) {
        ctrl.device->refresh_audio_endpoint();
        ctrl.device->refresh_power_and_brightness();
    }
    sync_clock_and_system_prefs(ctrl);
    ctrl.dispatch(core::AppEvent{
        .type = core::EventType::FullscreenChanged,
        .flag = platform::is_foreground_fullscreen_on_monitor(ctrl.hwnd, ctrl.mon.mon_rect),
    });
}

} // namespace

void AppController::update_hotkey() {
    UnregisterHotKey(hwnd, HOTKEY_SUMMON_ID);
    if (!automated_mode && sm.state().config.hotkey_enabled) {
        RegisterHotKey(hwnd, HOTKEY_SUMMON_ID, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, 'I');
    }
}

void AppController::update_accessible_label() {
    const auto& st = sm.state();
    const auto& s = core::ui_strings(st.config.language);
    std::wstring name = L"GogoIsland";
    if (st.visual_state == core::VisualState::Expanded) {
        name += L" - ";
        if (st.mode_grid_open) {
            name += s.all_modes_title;
        } else if (st.active_mode == core::PanelMode::Music && st.media.has_value()) {
            name += st.media->title + L" - " + st.media->artist;
        } else {
            name += s.mode_names[static_cast<size_t>(st.active_mode)];
        }
    } else if (st.visual_state == core::VisualState::Hud && st.hud.has_value()) {
        name += (st.hud->kind == core::HudKind::Brightness) ? L" Brightness" : L" Volume";
    }
    SetWindowTextW(hwnd, name.c_str());
}

void AppController::position_window(bool immediate) {
    const auto& st = sm.state();
    mon = platform::query_monitor_info_by_device(hwnd, st.config.monitor_device);
    const bool lyrics_open =
        (st.visual_state == core::VisualState::Expanded) &&
        (st.active_mode == core::PanelMode::Music) &&
        st.config.lyrics_enabled &&
        st.media.has_value();
    const bool multi_sess = (core::count_controllable_sessions(st.sessions) > 1);
    const auto exp_g = core::compute_geometry(
        st.config.shape, core::VisualState::Expanded, st.config.scale, mon.work_area, mon.dpi_scale,
        lyrics_open, st.active_tab, st.media.has_value(), st.mode_grid_open,
        multi_sess, static_cast<int>(core::available_modes().size()));

    SetWindowPos(
        hwnd, HWND_TOPMOST,
        exp_g.surface_px.x, exp_g.surface_px.y,
        std::max(16, exp_g.surface_px.width), std::max(16, exp_g.surface_px.height),
        SWP_NOACTIVATE | (st.visual_state == core::VisualState::Hidden ? 0u : SWP_SHOWWINDOW));

    const auto cur_g = current_geom();
    motion.snap_to(cur_g.metrics, st.config.shape, cur_g.visible, now_ms());

    if (device) {
        device->set_target_monitor(mon.hmon);
    }
    if (compositor) {
        compositor->SetDpiAndSurface(mon.dpi_scale, exp_g, st);
        core::AppEffects fx{};
        fx.visual_changed = true;
        fx.track_changed = st.media.has_value();
        fx.device_changed = true;
        fx.theme_changed = true;
        fx.immediate = immediate;
        compositor->ApplyState(st, fx, mon.dpi_scale, mon.work_area);
    }
    sync_window_clip(false);
}

void AppController::set_transparent_exstyle(bool enable) {
    const LONG_PTR ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    const LONG_PTR next = enable ? (ex | WS_EX_TRANSPARENT) : (ex & ~WS_EX_TRANSPARENT);
    if (next != ex) {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
    }
}

void AppController::sync_window_clip(bool collapsing_now) {
    const auto& st = sm.state();
    if (st.visual_state == core::VisualState::Hidden && !collapsing_now) {
        set_transparent_exstyle(true);
        HRGN empty = CreateRectRgn(0, 0, 0, 0);
        if (empty && SetWindowRgn(hwnd, empty, FALSE) == 0) {
            DeleteObject(empty);
        }
        ShowWindow(hwnd, SW_HIDE);
        return;
    }

    if (!IsWindowVisible(hwnd)) {
        ShowWindow(hwnd, SW_SHOWNA);
    }

    if (st.visual_state == core::VisualState::Expanded) {
        set_transparent_exstyle(false);
        SetWindowRgn(hwnd, nullptr, FALSE);
        return;
    }

    if (collapsing_now || settling_collapse) {
        // Keep unclipped GPU surface while collapse spring settles; clicks pass through via WS_EX_TRANSPARENT
        SetWindowRgn(hwnd, nullptr, FALSE);
        set_transparent_exstyle(true);
        return;
    }

    set_transparent_exstyle(false);
    const auto g = current_geom();
    HRGN rgn = platform::build_contour_rgn(g);
    if (rgn && SetWindowRgn(hwnd, rgn, FALSE) == 0) {
        DeleteObject(rgn);
    }
}

void AppController::sync_timers() {
    const uint64_t now = now_ms();
    const auto& st = sm.state();

    if (const auto deadline = sm.next_deadline_ms()) {
        const UINT wait = static_cast<UINT>(std::clamp<uint64_t>(
            (*deadline > now) ? (*deadline - now) : 8ULL, 8ULL, 1000ULL));
        SetTimer(hwnd, TIMER_STATE_DEADLINE, wait, nullptr);
    } else {
        KillTimer(hwnd, TIMER_STATE_DEADLINE);
    }

    if (!automated_mode && st.visual_state == core::VisualState::Expanded && !st.panel_pinned) {
        SetTimer(hwnd, TIMER_HOVER_GUARD, 40, nullptr);
    } else {
        KillTimer(hwnd, TIMER_HOVER_GUARD);
    }

    // Only tick visible Expanded Music progress timer; Compact/Idle/Hidden use 0 playback timers
    const bool need_playback_timer =
        (st.visual_state == core::VisualState::Expanded) &&
        !st.mode_grid_open &&
        (st.active_mode == core::PanelMode::Music) &&
        st.media.has_value() &&
        st.media->playing &&
        st.media->can_seek &&
        st.media->duration_sec > 0;
    if (need_playback_timer) {
        SetTimer(hwnd, TIMER_PLAYBACK, 1000, nullptr);
    } else {
        KillTimer(hwnd, TIMER_PLAYBACK);
    }

    if ((st.visual_state == core::VisualState::Idle && !st.config.show_mascot) ||
        st.visual_state == core::VisualState::Expanded) {
        SYSTEMTIME lt{};
        GetLocalTime(&lt);
        const UINT ms = static_cast<UINT>(std::max(1, 60 - static_cast<int>(lt.wSecond))) * 1000u;
        SetTimer(hwnd, TIMER_CLOCK, ms, nullptr);
    } else {
        KillTimer(hwnd, TIMER_CLOCK);
    }

    bool armed_lyric_timer = false;
    if (st.visual_state == core::VisualState::Expanded &&
        !st.mode_grid_open &&
        st.active_mode == core::PanelMode::Music &&
        st.config.lyrics_enabled &&
        st.media.has_value() &&
        st.media->playing &&
        !st.lyrics.lines.empty()) {
        const uint64_t pos_ms = core::project_position_ms(*st.media, now);
        for (const auto& line : st.lyrics.lines) {
            if (static_cast<uint64_t>(line.time_ms) > pos_ms) {
                const uint64_t wait = std::clamp<uint64_t>(
                    static_cast<uint64_t>(line.time_ms) - pos_ms + 8ULL, 16ULL, 60000ULL);
                SetTimer(hwnd, TIMER_LYRIC_LINE, static_cast<UINT>(wait), nullptr);
                armed_lyric_timer = true;
                break;
            }
        }
    }
    if (!armed_lyric_timer) {
        KillTimer(hwnd, TIMER_LYRIC_LINE);
    }
}

void AppController::dispatch(core::AppEvent ev) {
    if (ev.type == core::EventType::PrevTrackClicked || ev.type == core::EventType::SessionPrevClicked) {
        pending_track_dir = -1;
    } else if (ev.type == core::EventType::NextTrackClicked || ev.type == core::EventType::SessionNextClicked) {
        pending_track_dir = 1;
    } else {
        pending_track_dir = 0;
    }
    if (ev.type == core::EventType::SetShowMascot && !ev.flag) {
        sync_clock(*this);
    }
    const auto prev_visual = sm.state().visual_state;
    const auto prev_sel_sess = sm.state().selected_session_id;
    const core::AppEffects fx = sm.handle_event(ev, now_ms());
    if (gsmtc &&
        (ev.type == core::EventType::CycleMediaSession ||
         ev.type == core::EventType::SessionPrevClicked ||
         ev.type == core::EventType::SessionNextClicked) &&
        sm.state().selected_session_id != prev_sel_sess) {
        gsmtc->set_preferred_session(sm.state().selected_session_id);
    }
    apply_effects(fx, prev_visual);
    pending_track_dir = 0;
}

void AppController::apply_effects(const core::AppEffects& fx, core::VisualState prev_visual) {
    if (fx.take_focus) {
        HWND fg = GetForegroundWindow();
        if (fg && fg != hwnd) prev_foreground = fg;
        SetForegroundWindow(hwnd);
    }
    if (fx.restore_previous_focus && prev_foreground && IsWindow(prev_foreground)) {
        SetForegroundWindow(prev_foreground);
        prev_foreground = nullptr;
    }

    if (fx.hotkey_changed) {
        update_hotkey();
    }

    if (fx.remote_cmd != core::AppEffects::RemoteCmd::None) {
        using RC = core::AppEffects::RemoteCmd;
        if (gsmtc) {
            switch (fx.remote_cmd) {
                case RC::PlayPause: gsmtc->send_play_pause(fx.remote_session_id); break;
                case RC::Prev: gsmtc->send_prev(fx.remote_session_id); break;
                case RC::Next: gsmtc->send_next(fx.remote_session_id); break;
                case RC::SeekSec: gsmtc->send_seek_sec(fx.remote_session_id, fx.remote_seek_sec); break;
                default: break;
            }
        }
        if (device) {
            if (fx.remote_cmd == RC::ToggleMute) {
                suppress_dev_hud_until_ms = now_ms() + 300;
                device->toggle_mute();
            } else if (fx.remote_cmd == RC::SetVolumePct) {
                suppress_dev_hud_until_ms = now_ms() + 300;
                device->set_volume_pct(fx.remote_volume_pct);
            }
        }
    }

    const auto& st = sm.state();
    if (fx.cancel_lyrics_fetch && lyrics) {
        lyrics->cancel_all(!st.config.lyrics_online_enabled);
    }
    if (fx.request_lyrics_fetch && lyrics && st.media.has_value()) {
        lyrics->request_lyrics(*st.media, fx.lyrics_allow_online);
    }
    if (fx.save_config && !automated_mode && settings_writer) {
        settings_writer->request_save(st.config);
    }

    if (fx.open_settings && settings_win) {
        settings_win->open_or_focus(st);
    }
    if (st.visual_state != core::VisualState::Expanded || st.mode_grid_open) {
        keyboard_focus_zone = core::HitZone::Outside;
        if (compositor) {
            compositor->SetKeyboardFocusZone(core::HitZone::Outside, st, mon.dpi_scale, mon.work_area);
        }
    }

    const bool was_scale_change = (fx.immediate && fx.monitor_changed) ||
        (fx.immediate && fx.visual_changed && (fx.theme_changed || fx.monitor_changed));
    if (was_scale_change || (fx.immediate && fx.visual_changed && !st.effective_reduced_motion() && fx.save_config)) {
        position_window(true);
    } else if (compositor && (fx.visual_changed || fx.track_changed || fx.playback_ticked || fx.lyrics_changed ||
                              fx.clock_changed || fx.tab_changed || fx.mode_changed || fx.grid_changed ||
                              fx.header_changed || fx.theme_changed || fx.hud_changed || fx.device_changed)) {
        const bool reduced = st.effective_reduced_motion();
        const bool imm = fx.immediate || reduced;
        const bool starting_collapse =
            fx.visual_changed &&
            !imm &&
            prev_visual == core::VisualState::Expanded &&
            st.visual_state != core::VisualState::Expanded;

        if (st.visual_state == core::VisualState::Expanded || reduced || fx.immediate) {
            settling_collapse = false;
            KillTimer(hwnd, TIMER_REENTER_CHECK);
            KillTimer(hwnd, TIMER_COLLAPSE_REGION);
        } else if (starting_collapse) {
            settling_collapse = true;
            SetTimer(hwnd, TIMER_REENTER_CHECK, 16, nullptr);
            SetTimer(hwnd, TIMER_COLLAPSE_REGION, st.config.slow_motion ? 1400u : 380u, nullptr);
        }

        if (fx.visual_changed || fx.tab_changed || fx.mode_changed || fx.grid_changed ||
            fx.theme_changed || fx.track_changed || fx.hud_changed) {
            const auto target_g = current_geom();
            const bool shell_resize = (fx.tab_changed || fx.mode_changed || fx.grid_changed) &&
                (prev_visual == core::VisualState::Expanded) &&
                (st.visual_state == core::VisualState::Expanded);
            const bool expanding = (st.visual_state == core::VisualState::Expanded) && !shell_resize;
            const bool collapsing = (st.visual_state != core::VisualState::Expanded) && !shell_resize;
            motion.retarget(
                target_g.metrics,
                st.config.shape,
                target_g.visible,
                expanding,
                collapsing,
                st.config.slow_motion,
                imm,
                now_ms());
        }

        sync_window_clip(starting_collapse);
        const uint64_t gen = compositor->ApplyState(st, fx, mon.dpi_scale, mon.work_area,
            pending_track_dir, motion.initial_motion());
        if (starting_collapse) {
            expected_collapse_gen = gen;
        }
    }

    if (fx.visual_changed || fx.tab_changed || fx.mode_changed || fx.grid_changed || fx.track_changed) {
        update_accessible_label();
    }

    if (settings_win && (fx.save_config || fx.track_changed || fx.theme_changed)) {
        settings_win->sync_from_state(st);
    }

    if (fx.sync_tray && tray) {
        tray->add_or_update(st);
    }

    sync_timers();

    if (fx.exit) {
        PostQuitMessage(0);
    }
}

namespace {

LRESULT CALLBACK wnd_proc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam) {
    auto* ctrl = reinterpret_cast<AppController*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (!ctrl) {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    if (ctrl->tray && msg == ctrl->tray->taskbar_created_msg()) {
        ctrl->tray->handle_taskbar_created(ctrl->sm.state());
        return 0;
    }
    if (msg == ctrl->summon_msg && ctrl->summon_msg != 0) {
        ctrl->dispatch(core::AppEvent{.type = core::EventType::SummonFromKeyboard});
        return 0;
    }

    switch (msg) {
        case WM_PAINT:
            ValidateRect(hwnd, nullptr);
            return 0;

        case WM_MOUSEACTIVATE:
            return MA_NOACTIVATE;

        case WM_NCHITTEST: {
            const POINT pt{GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam)};
            const auto g = ctrl->current_visible_geom();
            const float lx = static_cast<float>(pt.x - g.surface_px.x) / g.dpi_scale;
            const float ly = static_cast<float>(pt.y - g.surface_px.y) / g.dpi_scale;
            return core::point_in_surface_contour(g, lx, ly) ? HTCLIENT : HTTRANSPARENT;
        }

        case WM_MOUSEMOVE: {
            if (!ctrl->tracking_mouse) {
                TRACKMOUSEEVENT tme{sizeof(tme), TME_LEAVE, hwnd, 0};
                TrackMouseEvent(&tme);
                ctrl->tracking_mouse = true;
                ctrl->dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
            }
            const auto g = ctrl->current_geom();
            const float lx = static_cast<float>(GET_X_LPARAM(lparam)) / g.dpi_scale;
            const float ly = static_cast<float>(GET_Y_LPARAM(lparam)) / g.dpi_scale;
            if (ctrl->dragging_seek && g.seek_track.width > 1.0f) {
                const float ratio = std::clamp((lx - g.seek_track.x) / g.seek_track.width, 0.0f, 1.0f);
                const uint32_t prev_sec = ctrl->sm.state().media.has_value() ? ctrl->sm.state().media->position_sec : 0;
                ctrl->sm.handle_event(core::AppEvent{.type = core::EventType::SeekRatio, .ratio = ratio}, ctrl->now_ms());
                const uint32_t new_sec = ctrl->sm.state().media.has_value() ? ctrl->sm.state().media->position_sec : 0;
                if (ctrl->compositor) {
                    ctrl->compositor->ScrubPlaybackLive(ctrl->sm.state(), g.dpi_scale, new_sec != prev_sec);
                }
                return 0;
            }
            if (ctrl->dragging_vol && g.device_vol_track.width > 1.0f) {
                const float ratio = std::clamp((lx - g.device_vol_track.x) / g.device_vol_track.width, 0.0f, 1.0f);
                ctrl->dispatch(core::AppEvent{.type = core::EventType::DeviceVolumeRatio, .ratio = ratio});
                return 0;
            }
            if (ctrl->dragging_music_vol && g.music_vol_track.width > 1.0f) {
                const float ratio = std::clamp((lx - g.music_vol_track.x) / g.music_vol_track.width, 0.0f, 1.0f);
                ctrl->dispatch(core::AppEvent{.type = core::EventType::DeviceVolumeRatio, .ratio = ratio});
                return 0;
            }
            const auto z = ctrl->hit_test_now(g, lx, ly);
            ctrl->cursor_hand = (z != core::HitZone::Outside && z != core::HitZone::Body);
            if (ctrl->compositor) {
                ctrl->compositor->SetHoveredZone(z);
            }
            return 0;
        }

        case WM_MOUSELEAVE: {
            ctrl->tracking_mouse = false;
            ctrl->cursor_hand = false;
            if (ctrl->compositor && !ctrl->dragging_seek) {
                ctrl->compositor->SetHoveredZone(core::HitZone::Outside);
            }
            ctrl->dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = false});
            return 0;
        }

        case WM_SETCURSOR:
            SetCursor(LoadCursorW(nullptr, ctrl->cursor_hand ? IDC_HAND : IDC_ARROW));
            return TRUE;

        case WM_CAPTURECHANGED:
            ctrl->dragging_seek = false;
            ctrl->dragging_vol = false;
            ctrl->dragging_music_vol = false;
            ctrl->tracking_mouse = false;
            return 0;

        case WM_LBUTTONDOWN: {
            const auto g = ctrl->current_geom();
            const float lx = static_cast<float>(GET_X_LPARAM(lparam)) / g.dpi_scale;
            const float ly = static_cast<float>(GET_Y_LPARAM(lparam)) / g.dpi_scale;
            const auto z = ctrl->hit_test_now(g, lx, ly);
            const auto& st = ctrl->sm.state();
            if (z == core::HitZone::SeekBar && st.media.has_value() && st.media->can_seek &&
                st.media->duration_sec > 0 && g.seek_track.width > 1.0f) {
                ctrl->dragging_seek = true;
                SetCapture(hwnd);
                const float ratio = std::clamp((lx - g.seek_track.x) / g.seek_track.width, 0.0f, 1.0f);
                ctrl->sm.handle_event(core::AppEvent{.type = core::EventType::SeekRatio, .ratio = ratio}, ctrl->now_ms());
                if (ctrl->compositor) {
                    ctrl->compositor->ScrubPlaybackLive(ctrl->sm.state(), g.dpi_scale, true);
                }
            } else if (z == core::HitZone::DeviceVolumeBar && st.device.audio_available && g.device_vol_track.width > 1.0f) {
                ctrl->dragging_vol = true;
                SetCapture(hwnd);
                const float ratio = std::clamp((lx - g.device_vol_track.x) / g.device_vol_track.width, 0.0f, 1.0f);
                ctrl->dispatch(core::AppEvent{.type = core::EventType::DeviceVolumeRatio, .ratio = ratio});
            } else if (z == core::HitZone::MusicVolumeTrack && st.device.audio_available && g.music_vol_track.width > 1.0f) {
                ctrl->dragging_music_vol = true;
                SetCapture(hwnd);
                const float ratio = std::clamp((lx - g.music_vol_track.x) / g.music_vol_track.width, 0.0f, 1.0f);
                ctrl->dispatch(core::AppEvent{.type = core::EventType::DeviceVolumeRatio, .ratio = ratio});
            } else if (ctrl->compositor && (z == core::HitZone::HeaderMode || z == core::HitZone::HeaderPin ||
                       z == core::HitZone::HeaderSettings || core::is_grid_cell_zone(z) ||
                       z == core::HitZone::Prev || z == core::HitZone::PlayPause || z == core::HitZone::Next ||
                       z == core::HitZone::DeviceMute || z == core::HitZone::SessionCycle ||
                       z == core::HitZone::SessionPrev || z == core::HitZone::SessionNext ||
                       z == core::HitZone::MusicLyric || z == core::HitZone::MusicVolume)) {
                ctrl->compositor->BounceZone(z, true);
            }
            return 0;
        }

        case WM_LBUTTONUP: {
            if (ctrl->dragging_seek || ctrl->dragging_vol || ctrl->dragging_music_vol) {
                const bool was_seek = ctrl->dragging_seek;
                ctrl->dragging_seek = false;
                ctrl->dragging_vol = false;
                ctrl->dragging_music_vol = false;
                ctrl->tracking_mouse = false;
                ReleaseCapture();
                const auto g = ctrl->current_geom();
                const float lx = static_cast<float>(GET_X_LPARAM(lparam)) / g.dpi_scale;
                if (was_seek && g.seek_track.width > 1.0f) {
                    const float ratio = std::clamp((lx - g.seek_track.x) / g.seek_track.width, 0.0f, 1.0f);
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SeekRatio, .ratio = ratio});
                }
                POINT pt{};
                if (GetCursorPos(&pt)) {
                    const float pt_lx = static_cast<float>(pt.x - g.surface_px.x) / g.dpi_scale;
                    const float pt_ly = static_cast<float>(pt.y - g.surface_px.y) / g.dpi_scale;
                    if (!core::point_in_surface_contour(g, pt_lx, pt_ly)) {
                        ctrl->cursor_hand = false;
                        if (ctrl->compositor) ctrl->compositor->SetHoveredZone(core::HitZone::Outside);
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = false});
                    }
                }
                return 0;
            }
            const auto g = ctrl->current_geom();
            const float lx = static_cast<float>(GET_X_LPARAM(lparam)) / g.dpi_scale;
            const float ly = static_cast<float>(GET_Y_LPARAM(lparam)) / g.dpi_scale;
            const auto z = ctrl->hit_test_now(g, lx, ly);
            if (z != core::HitZone::Outside && z != core::HitZone::Body && ctrl->compositor) {
                ctrl->compositor->BounceZone(z, false);
            }
            if (core::is_grid_cell_zone(z)) {
                const int idx = core::grid_cell_index(z);
                const auto modes = core::available_modes();
                if (idx >= 0 && static_cast<size_t>(idx) < modes.size()) {
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SelectMode, .mode = modes[static_cast<size_t>(idx)]});
                }
                return 0;
            }
            switch (z) {
                case core::HitZone::HeaderMode:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::ToggleModeGrid});
                    break;
                case core::HitZone::HeaderPin:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::TogglePinClicked});
                    break;
                case core::HitZone::HeaderSettings:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SettingsClicked});
                    break;
                case core::HitZone::TabMusic:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SelectMode, .mode = core::PanelMode::Music});
                    break;
                case core::HitZone::TabTime:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SelectMode, .mode = core::PanelMode::Focus});
                    break;
                case core::HitZone::TabDevice:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SelectMode, .mode = core::PanelMode::Device});
                    break;
                case core::HitZone::PlayPause:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::PlayPauseClicked});
                    break;
                case core::HitZone::Prev:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::PrevTrackClicked});
                    break;
                case core::HitZone::Next:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::NextTrackClicked});
                    break;
                case core::HitZone::SessionCycle:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::CycleMediaSession});
                    break;
                case core::HitZone::SessionPrev:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SessionPrevClicked});
                    break;
                case core::HitZone::SessionNext:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SessionNextClicked});
                    break;
                case core::HitZone::MusicLyric:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::ToggleLyricsClicked});
                    break;
                case core::HitZone::MusicVolume:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::ToggleMusicVolumeClicked});
                    break;
                case core::HitZone::DeviceMute:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::DeviceMuteToggleClicked});
                    break;
                case core::HitZone::SeekBar: {
                    const float ratio = (lx - g.seek_track.x) / std::max(1.0f, g.seek_track.width);
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SeekRatio, .ratio = ratio});
                    break;
                }
                default:
                    break;
            }
            return 0;
        }

        case WM_MOUSEWHEEL: {
            const POINT pt{GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam)};
            const auto g = ctrl->current_geom();
            const float lx = static_cast<float>(pt.x - g.surface_px.x) / g.dpi_scale;
            const float ly = static_cast<float>(pt.y - g.surface_px.y) / g.dpi_scale;
            const auto hz = ctrl->hit_test_now(g, lx, ly);
            if (hz == core::HitZone::DeviceVolumeBar || hz == core::HitZone::MusicVolume || hz == core::HitZone::MusicVolumeTrack) {
                const int notch = GET_WHEEL_DELTA_WPARAM(wparam) / WHEEL_DELTA;
                const int delta_pct = (notch != 0) ? (notch * 2) : (GET_WHEEL_DELTA_WPARAM(wparam) > 0 ? 2 : -2);
                ctrl->dispatch(core::AppEvent{.type = core::EventType::DeviceVolumeDelta, .delta = delta_pct});
                return 0;
            }
            if (hz != core::HitZone::Outside && hz != core::HitZone::SeekBar &&
                ctrl->sm.state().visual_state == core::VisualState::Expanded &&
                !ctrl->sm.state().mode_grid_open) {
                const uint64_t now = ctrl->now_ms();
                if (now - ctrl->last_wheel_mode_ms >= 320ULL) {
                    ctrl->last_wheel_mode_ms = now;
                    const int step = (GET_WHEEL_DELTA_WPARAM(wparam) < 0) ? 1 : -1;
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::CycleModeStep, .delta = step});
                }
                return 0;
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }

        case WM_RBUTTONUP:
            ctrl->tracking_mouse = false;
            if (ctrl->tray) {
                const auto res = ctrl->tray->show_context_menu(ctrl->sm.state());
                if (res.open_settings && ctrl->settings_win) {
                    ctrl->settings_win->open_or_focus(ctrl->sm.state());
                } else if (res.event) {
                    ctrl->dispatch(*res.event);
                }
            }
            if (ctrl->sm.state().visual_state == core::VisualState::Expanded && !ctrl->sm.state().panel_pinned) {
                POINT pt{};
                if (GetCursorPos(&pt)) {
                    const auto g = ctrl->current_visible_geom();
                    const float lx = static_cast<float>(pt.x - g.surface_px.x) / g.dpi_scale;
                    const float ly = static_cast<float>(pt.y - g.surface_px.y) / g.dpi_scale;
                    if (!core::point_in_surface_contour(g, lx, ly)) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = false});
                    }
                }
            }
            return 0;

        case WM_KEYDOWN: {
            const auto& st = ctrl->sm.state();
            if (wparam >= '1' && wparam <= '8') {
                const auto mode = static_cast<core::PanelMode>(wparam - '1');
                ctrl->dispatch(core::AppEvent{.type = core::EventType::SelectMode, .mode = mode});
                return 0;
            }
            switch (wparam) {
                case VK_ESCAPE:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
                    return 0;
                case 'M':
                    if (GetKeyState(VK_CONTROL) < 0) {
                        ctrl->dispatch(core::AppEvent{
                            .type = core::EventType::SetSlowMotion,
                            .flag = !st.config.slow_motion,
                        });
                    } else {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::ToggleModeGrid, .flag = true});
                    }
                    return 0;
                case VK_RETURN:
                    if (st.mode_grid_open) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::GridConfirmFocused});
                        return 0;
                    }
                    if (st.visual_state == core::VisualState::Expanded &&
                        ctrl->keyboard_focus_zone != core::HitZone::Outside) {
                        switch (ctrl->keyboard_focus_zone) {
                            case core::HitZone::HeaderMode:
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::ToggleModeGrid});
                                return 0;
                            case core::HitZone::HeaderPin:
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::TogglePinClicked});
                                return 0;
                            case core::HitZone::HeaderSettings:
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::SettingsClicked});
                                return 0;
                            case core::HitZone::SessionPrev:
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::SessionPrevClicked});
                                return 0;
                            case core::HitZone::SessionNext:
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::SessionNextClicked});
                                return 0;
                            case core::HitZone::MusicLyric:
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::ToggleLyricsClicked});
                                return 0;
                            case core::HitZone::Prev:
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::PrevTrackClicked});
                                return 0;
                            case core::HitZone::PlayPause:
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::PlayPauseClicked});
                                return 0;
                            case core::HitZone::Next:
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::NextTrackClicked});
                                return 0;
                            case core::HitZone::MusicVolume:
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::ToggleMusicVolumeClicked});
                                return 0;
                            case core::HitZone::DeviceMute:
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::DeviceMuteToggleClicked});
                                return 0;
                            default:
                                break;
                        }
                    }
                    [[fallthrough]];
                case VK_SPACE:
                    if (st.mode_grid_open) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::GridConfirmFocused});
                        return 0;
                    }
                    if (st.visual_state == core::VisualState::Expanded &&
                        st.active_mode == core::PanelMode::Music && st.media.has_value()) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::PlayPauseClicked});
                        if (ctrl->compositor) ctrl->compositor->BounceZone(core::HitZone::PlayPause);
                        return 0;
                    }
                    break;
                case VK_TAB: {
                    if (st.visual_state != core::VisualState::Expanded) break;
                    if (st.mode_grid_open) {
                        const bool rev = (GetKeyState(VK_SHIFT) < 0);
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::GridNavigate, .delta = rev ? -1 : 1});
                        return 0;
                    }
                    std::vector<core::HitZone> order = {
                        core::HitZone::HeaderMode, core::HitZone::HeaderPin, core::HitZone::HeaderSettings
                    };
                    if (st.active_mode == core::PanelMode::Music && st.media.has_value()) {
                        if (core::count_controllable_sessions(st.sessions) > 1) {
                            order.push_back(core::HitZone::SessionPrev);
                        }
                        order.push_back(core::HitZone::MusicLyric);
                        order.push_back(core::HitZone::Prev);
                        order.push_back(core::HitZone::PlayPause);
                        order.push_back(core::HitZone::Next);
                        order.push_back(core::HitZone::MusicVolume);
                        if (st.music_volume_open) {
                            order.push_back(core::HitZone::DeviceMute);
                        }
                        if (core::count_controllable_sessions(st.sessions) > 1) {
                            order.push_back(core::HitZone::SessionNext);
                        }
                    } else if (st.active_mode == core::PanelMode::Device) {
                        order.push_back(core::HitZone::DeviceMute);
                    }
                    const bool rev = (GetKeyState(VK_SHIFT) < 0);
                    auto it = std::find(order.begin(), order.end(), ctrl->keyboard_focus_zone);
                    size_t next_i = 0;
                    if (it != order.end()) {
                        const size_t cur = static_cast<size_t>(it - order.begin());
                        next_i = rev ? ((cur + order.size() - 1) % order.size()) : ((cur + 1) % order.size());
                    } else if (rev && !order.empty()) {
                        next_i = order.size() - 1;
                    }
                    ctrl->keyboard_focus_zone = order[next_i];
                    if (ctrl->compositor) {
                        ctrl->compositor->SetKeyboardFocusZone(ctrl->keyboard_focus_zone, st, ctrl->mon.dpi_scale, ctrl->mon.work_area);
                    }
                    return 0;
                }
                case VK_LEFT:
                    if (st.mode_grid_open) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::GridNavigate, .delta = -1});
                    } else if (st.active_mode == core::PanelMode::Music && st.media.has_value()) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::PrevTrackClicked});
                    }
                    return 0;
                case VK_RIGHT:
                    if (st.mode_grid_open) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::GridNavigate, .delta = 1});
                    } else if (st.active_mode == core::PanelMode::Music && st.media.has_value()) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::NextTrackClicked});
                    }
                    return 0;
                case VK_UP:
                    if (st.mode_grid_open) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::GridNavigate, .delta = -4});
                        return 0;
                    }
                    break;
                case VK_DOWN:
                    if (st.mode_grid_open) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::GridNavigate, .delta = 4});
                        return 0;
                    }
                    break;
                case 'S':
                    ctrl->dispatch(core::AppEvent{
                        .type = core::EventType::SetShape,
                        .shape = (st.config.shape == core::OverlayShape::Notch)
                            ? core::OverlayShape::Capsule
                            : core::OverlayShape::Notch,
                    });
                    return 0;
                default:
                    break;
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }

        case WM_ACTIVATE:
            if (LOWORD(wparam) == WA_INACTIVE && ctrl->sm.state().panel_pinned) {
                ctrl->dispatch(core::AppEvent{.type = core::EventType::ClickedOutside});
            }
            return 0;

        case WM_SETTLE_ANIM:
            if (ctrl->settling_collapse &&
                static_cast<uint64_t>(wparam) == ctrl->expected_collapse_gen &&
                ctrl->sm.state().visual_state != core::VisualState::Expanded) {
                ctrl->settling_collapse = false;
                KillTimer(hwnd, TIMER_REENTER_CHECK);
                KillTimer(hwnd, TIMER_COLLAPSE_REGION);
                ctrl->sync_window_clip(false);
            }
            return 0;

        case WM_TIMER:
            switch (wparam) {
                case TIMER_STATE_DEADLINE:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::TickTimers});
                    break;
                case TIMER_REENTER_CHECK:
                    if (ctrl->settling_collapse) {
                        POINT pt{};
                        if (GetCursorPos(&pt)) {
                            const auto g = ctrl->current_visible_geom();
                            const float lx = static_cast<float>(pt.x - g.surface_px.x) / g.dpi_scale;
                            const float ly = static_cast<float>(pt.y - g.surface_px.y) / g.dpi_scale;
                            if (core::point_in_surface_contour(g, lx, ly)) {
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
                            }
                        }
                    } else {
                        KillTimer(hwnd, TIMER_REENTER_CHECK);
                    }
                    break;
                case TIMER_HOVER_GUARD:
                    if (ctrl->sm.state().visual_state == core::VisualState::Expanded &&
                        !ctrl->sm.state().panel_pinned &&
                        !ctrl->dragging_seek &&
                        !ctrl->dragging_vol &&
                        !ctrl->dragging_music_vol) {
                        POINT pt{};
                        if (GetCursorPos(&pt)) {
                            const auto g = ctrl->current_visible_geom();
                            const float lx = static_cast<float>(pt.x - g.surface_px.x) / g.dpi_scale;
                            const float ly = static_cast<float>(pt.y - g.surface_px.y) / g.dpi_scale;
                            if (!core::point_in_surface_contour(g, lx, ly)) {
                                ctrl->tracking_mouse = false;
                                ctrl->cursor_hand = false;
                                if (ctrl->compositor) {
                                    ctrl->compositor->SetHoveredZone(core::HitZone::Outside);
                                }
                                if (ctrl->sm.state().hover_inside || !ctrl->sm.next_deadline_ms().has_value()) {
                                    ctrl->dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = false});
                                }
                            } else if (!ctrl->sm.state().hover_inside) {
                                ctrl->dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
                            }
                        }
                    } else {
                        KillTimer(hwnd, TIMER_HOVER_GUARD);
                    }
                    break;
                case TIMER_COLLAPSE_REGION:
                    KillTimer(hwnd, TIMER_COLLAPSE_REGION);
                    if (ctrl->settling_collapse && ctrl->sm.state().visual_state != core::VisualState::Expanded) {
                        ctrl->settling_collapse = false;
                        KillTimer(hwnd, TIMER_REENTER_CHECK);
                        ctrl->sync_window_clip(false);
                    }
                    break;
                case TIMER_PLAYBACK:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::PlaybackTick1s});
                    break;
                case TIMER_CLOCK:
                    sync_clock(*ctrl);
                    break;
                case TIMER_LYRIC_LINE:
                    KillTimer(hwnd, TIMER_LYRIC_LINE);
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::LyricTick});
                    break;
                default:
                    break;
            }
            return 0;

        case WM_TRAY_ICON: {
            const UINT ev = LOWORD(lparam);
            if (ev == WM_RBUTTONUP && ctrl->tray) {
                const auto res = ctrl->tray->show_context_menu(ctrl->sm.state());
                if (res.open_settings && ctrl->settings_win) {
                    ctrl->settings_win->open_or_focus(ctrl->sm.state());
                } else if (res.event) {
                    ctrl->dispatch(*res.event);
                }
            } else if (ev == WM_LBUTTONUP) {
                ctrl->dispatch(core::AppEvent{.type = core::EventType::SummonFromKeyboard});
            }
            return 0;
        }

        case WM_GSMTC_UPDATED:
            if (ctrl->gsmtc) {
                auto snap = ctrl->gsmtc->latest_snapshot();
                if (snap.media.has_value() && snap.media->anchor_mono_ms > 0) {
                    const uint64_t steady_now = platform::monotonic_steady_ms();
                    const uint64_t age = (steady_now > snap.media->anchor_mono_ms)
                        ? (steady_now - snap.media->anchor_mono_ms) : 0ULL;
                    const uint64_t ctrl_now = ctrl->now_ms();
                    snap.media->anchor_mono_ms = (ctrl_now > age) ? (ctrl_now - age) : 0ULL;
                }
                ctrl->dispatch(core::AppEvent{
                    .type = core::EventType::RealMediaUpdated,
                    .real_media = std::move(snap.media),
                    .real_sessions = std::move(snap.sessions),
                });
            }
            return 0;

        case WM_DEVICE_UPDATED:
            if (ctrl->device) {
                ctrl->dispatch(core::AppEvent{
                    .type = core::EventType::RealDeviceUpdated,
                    .device = ctrl->device->snapshot(),
                    .suppress_hud = (ctrl->now_ms() < ctrl->suppress_dev_hud_until_ms),
                });
            }
            return 0;

        case WM_LYRICS_UPDATED:
            if (ctrl->lyrics) {
                ctrl->dispatch(core::AppEvent{
                    .type = core::EventType::LyricsUpdated,
                    .lyrics = ctrl->lyrics->latest_result(),
                });
            }
            return 0;

        case WM_WTSSESSION_CHANGE:
            if (wparam == WTS_SESSION_LOCK) {
                ctrl->dispatch(core::AppEvent{.type = core::EventType::SessionLockChanged, .flag = true});
            } else if (wparam == WTS_SESSION_UNLOCK) {
                ctrl->dispatch(core::AppEvent{.type = core::EventType::SessionLockChanged, .flag = false});
                resync_after_wake_or_unlock(*ctrl);
            }
            return 0;

        case WM_POWERBROADCAST:
            if (wparam == PBT_POWERSETTINGCHANGE && lparam != 0) {
                const auto* pbs = reinterpret_cast<const POWERBROADCAST_SETTING*>(lparam);
                if (pbs->PowerSetting == kGuidConsoleDisplayState && pbs->DataLength >= sizeof(DWORD)) {
                    const DWORD disp_state = *reinterpret_cast<const DWORD*>(pbs->Data);
                    const bool off = (disp_state == 0);
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::ScreenOffChanged, .flag = off});
                    if (!off) {
                        resync_after_wake_or_unlock(*ctrl);
                    }
                }
            } else if (wparam == PBT_APMSUSPEND) {
                ctrl->dispatch(core::AppEvent{.type = core::EventType::ScreenOffChanged, .flag = true});
            } else if (wparam == PBT_APMRESUMESUSPEND || wparam == PBT_APMRESUMEAUTOMATIC) {
                ctrl->dispatch(core::AppEvent{.type = core::EventType::ScreenOffChanged, .flag = false});
                resync_after_wake_or_unlock(*ctrl);
            } else if (wparam == PBT_APMPOWERSTATUSCHANGE && ctrl->device) {
                ctrl->device->refresh_power_and_brightness();
                const auto [hh, mm] = platform::current_local_hh_mm();
                ctrl->dispatch(core::AppEvent{
                    .type = core::EventType::ClockUpdated,
                    .hour = hh,
                    .minute = mm,
                    .text = platform::current_local_clock_text(),
                });
            }
            return TRUE;

        case WM_HOTKEY:
            if (wparam == HOTKEY_SUMMON_ID) {
                ctrl->dispatch(core::AppEvent{.type = core::EventType::SummonFromKeyboard});
            }
            return 0;

        case WM_DPICHANGED:
        case WM_DISPLAYCHANGE:
            ctrl->position_window(true);
            return 0;

        case WM_TIMECHANGE:
        case WM_SETTINGCHANGE:
        case WM_SYSCOLORCHANGE:
            sync_clock_and_system_prefs(*ctrl);
            return 0;

        case WM_SYNC_FULLSCREEN:
            ctrl->dispatch(core::AppEvent{
                .type = core::EventType::FullscreenChanged,
                .flag = platform::is_foreground_fullscreen_on_monitor(hwnd, ctrl->mon.mon_rect),
            });
            return 0;

        case WM_QUERYENDSESSION:
            return TRUE;

        case WM_ENDSESSION:
            if (wparam) {
                if (ctrl->settings_writer) ctrl->settings_writer->flush_and_stop();
                ctrl->tray.reset();
            }
            return 0;

        case WM_DESTROY:
            UnregisterHotKey(hwnd, HOTKEY_SUMMON_ID);
            if (ctrl->power_notify) {
                UnregisterPowerSettingNotification(ctrl->power_notify);
                ctrl->power_notify = nullptr;
            }
            if (ctrl->wts_registered) {
                WTSUnRegisterSessionNotification(hwnd);
                ctrl->wts_registered = false;
            }
            KillTimer(hwnd, TIMER_STATE_DEADLINE);
            KillTimer(hwnd, TIMER_REENTER_CHECK);
            KillTimer(hwnd, TIMER_HOVER_GUARD);
            KillTimer(hwnd, TIMER_COLLAPSE_REGION);
            KillTimer(hwnd, TIMER_PLAYBACK);
            KillTimer(hwnd, TIMER_CLOCK);
            KillTimer(hwnd, TIMER_LYRIC_LINE);
            ctrl->lyrics.reset();
            ctrl->gsmtc.reset();
            ctrl->device.reset();
            ctrl->settings_win.reset();
            if (ctrl->settings_writer) {
                ctrl->settings_writer->flush_and_stop();
                ctrl->settings_writer.reset();
            }
            ctrl->tray.reset();
            return 0;

        default:
            return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
}

} // namespace

int run_app(HINSTANCE hinst, const AppOptions& opts) {
    winrt::init_apartment(winrt::apartment_type::single_threaded);
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

    const bool automated = opts.click_test || opts.benchmark || !opts.snapshot_dir.empty();
    const UINT summon_msg = RegisterWindowMessageW(L"GogoIslandNative_Summon");

    HANDLE mutex = nullptr;
    if (!automated) {
        mutex = CreateMutexW(nullptr, TRUE, L"Local\\GogoIslandNative_Mutex");
        if (GetLastError() == ERROR_ALREADY_EXISTS) {
            PostMessageW(HWND_BROADCAST, summon_msg, 0, 0);
            if (mutex) CloseHandle(mutex);
            return 0;
        }
    }

    const wchar_t* cls_name = L"GogoIslandOverlayClass";
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = wnd_proc;
    wc.hInstance = hinst;
    wc.hIcon = LoadIconW(hinst, MAKEINTRESOURCEW(101));
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.lpszClassName = cls_name;
    RegisterClassExW(&wc);

    core::AppState init_state{};
    init_state.config = opts.config;
    init_state.config.language = platform::detect_system_language();
    const std::filesystem::path cfg_path = automated ? std::filesystem::path{} : platform::default_settings_path();
    if (!automated && !cfg_path.empty()) {
        init_state.config = platform::load_config_from_path(cfg_path, init_state.config);
    }
    init_state.high_contrast = platform::is_high_contrast_active();
    init_state.system_reduced_motion = platform::is_system_reduced_motion_active();
    const auto [hh, mm] = platform::current_local_hh_mm();
    init_state.clock_hour = hh;
    init_state.clock_minute = mm;
    init_state.clock_text = platform::current_local_clock_text();

    const bool use_sim = opts.simulate_explicit ? opts.simulate_media : automated;
    if (use_sim && !init_state.playlist.empty()) {
        init_state.media = init_state.playlist[0];
    }

    auto ctrl = std::make_unique<AppController>(std::move(init_state));
    ctrl->automated_mode = automated;
    ctrl->settings_path = cfg_path;
    if (!automated && !cfg_path.empty()) {
        ctrl->settings_writer = std::make_unique<platform::AsyncSettingsWriter>(cfg_path);
    }
    ctrl->hinst = hinst;
    ctrl->summon_msg = summon_msg;

    ctrl->hwnd = CreateWindowExW(
        WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        cls_name,
        L"GogoIsland",
        WS_POPUP,
        0, 0, 460, 280,
        nullptr, nullptr, hinst, nullptr);

    if (!ctrl->hwnd) {
        if (mutex) CloseHandle(mutex);
        return 1;
    }

    SetWindowLongPtrW(ctrl->hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(ctrl.get()));
    ctrl->compositor = std::make_unique<IslandCompositor>(ctrl->hwnd, WM_SETTLE_ANIM);
    if (!automated) {
        ctrl->power_notify = RegisterPowerSettingNotification(
            ctrl->hwnd, &kGuidConsoleDisplayState, DEVICE_NOTIFY_WINDOW_HANDLE);
        ctrl->wts_registered = (WTSRegisterSessionNotification(ctrl->hwnd, NOTIFY_FOR_THIS_SESSION) != FALSE);
        ctrl->tray = std::make_unique<TrayManager>(ctrl->hwnd, hinst);
        ctrl->tray->add_or_update(ctrl->sm.state());
        ctrl->settings_win = std::make_unique<SettingsWindow>(
            hinst, ctrl->hwnd, [c = ctrl.get()](core::AppEvent ev) { c->dispatch(std::move(ev)); });
        ctrl->suppress_dev_hud_until_ms = ctrl->now_ms() + 1500;
        ctrl->device = std::make_unique<platform::DeviceBridge>(ctrl->hwnd, WM_DEVICE_UPDATED);
        ctrl->gsmtc = std::make_unique<platform::GsmtcBridge>(ctrl->hwnd, WM_GSMTC_UPDATED);
        ctrl->lyrics = std::make_unique<platform::LyricsBridge>(ctrl->hwnd, WM_LYRICS_UPDATED);
    }
    ctrl->position_window(true);
    if (!automated && ctrl->tray && !ctrl->sm.state().config.first_run_hint_shown) {
        ctrl->tray->show_first_run_hint(ctrl->sm.state());
        ctrl->dispatch(core::AppEvent{.type = core::EventType::SetFirstRunHintShown, .flag = true});
    }
    ctrl->update_hotkey();
    ctrl->sync_timers();

    std::string report;
    if (!opts.snapshot_dir.empty()) {
        report += run_snapshot_suite(*ctrl, opts.snapshot_dir);
    }
    if (opts.click_test) {
        report += run_click_probe(*ctrl) + "\n";
    }
    if (opts.benchmark) {
        report += run_benchmark_suite(*ctrl, opts) + "\n";
    }
    if (!opts.report_file.empty() && !report.empty()) {
        if (!opts.report_file.parent_path().empty()) {
            std::filesystem::create_directories(opts.report_file.parent_path());
        }
        std::ofstream f(opts.report_file, std::ios::binary);
        f << report;
    }

    if (automated) {
        SetWindowLongPtrW(ctrl->hwnd, GWLP_USERDATA, 0);
        DestroyWindow(ctrl->hwnd);
        if (mutex) CloseHandle(mutex);
        return 0;
    }

    g_hook_hwnd = ctrl->hwnd;
    HWINEVENTHOOK hook = SetWinEventHook(
        EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND,
        nullptr, win_event_proc, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);

    MSG msg{};
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        ++ctrl->msg_wakeups;
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    if (hook) UnhookWinEvent(hook);
    g_hook_hwnd = nullptr;
    if (ctrl->hwnd && IsWindow(ctrl->hwnd)) {
        DestroyWindow(ctrl->hwnd);
    }
    if (ctrl->hwnd) {
        SetWindowLongPtrW(ctrl->hwnd, GWLP_USERDATA, 0);
    }
    ctrl.reset();
    if (mutex) CloseHandle(mutex);
    return 0;
}

} // namespace gogo::ui
