#include "win_host.hpp"

#include <dwmapi.h>
#include <windowsx.h>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <fstream>
#include <vector>

namespace gogo::ui {
namespace {

constexpr UINT_PTR TIMER_STATE_DEADLINE = 1;
constexpr UINT_PTR TIMER_REENTER_CHECK = 2;
constexpr UINT_PTR TIMER_HOVER_GUARD = 3;
constexpr UINT_PTR TIMER_COLLAPSE_REGION = 4;
constexpr UINT_PTR TIMER_PLAYBACK = 5;
constexpr UINT_PTR TIMER_CLOCK = 6;

constexpr UINT WM_SYNC_FULLSCREEN = WM_APP + 20;
constexpr UINT WM_SETTLE_ANIM = WM_APP + 21;

static HWND g_hook_hwnd = nullptr;

void CALLBACK win_event_proc(HWINEVENTHOOK, DWORD, HWND, LONG, LONG, DWORD, DWORD) {
    if (g_hook_hwnd && IsWindow(g_hook_hwnd)) {
        PostMessageW(g_hook_hwnd, WM_SYNC_FULLSCREEN, 0, 0);
    }
}

void pump_briefly() {
    MSG msg{};
    while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

struct AppController {
    HWND hwnd = nullptr;
    HINSTANCE hinst = nullptr;
    UINT summon_msg = 0;

    core::StateMachine sm;
    platform::MonitorInfoDip mon{};
    std::unique_ptr<IslandCompositor> compositor;
    std::unique_ptr<TrayManager> tray;

    HWND prev_foreground = nullptr;
    bool automated_mode = false;
    bool tracking_mouse = false;
    bool cursor_hand = false;
    bool dragging_seek = false;
    bool settling_collapse = false;
    int pending_track_dir = 0;
    uint64_t expected_collapse_gen = 0;
    std::chrono::steady_clock::time_point start_time = std::chrono::steady_clock::now();

    explicit AppController(core::AppState initial_state)
        : sm(std::move(initial_state)) {}

    uint64_t now_ms() const {
        return static_cast<uint64_t>(
            std::chrono::duration_cast<std::chrono::milliseconds>(
                std::chrono::steady_clock::now() - start_time).count());
    }

    core::OverlayGeometry current_geom() const {
        const auto& st = sm.state();
        return core::compute_geometry(
            st.config.shape, st.visual_state, st.config.scale, mon.work_area, mon.dpi_scale);
    }

    void position_window(bool immediate) {
        mon = platform::query_monitor_info(hwnd);
        const auto& st = sm.state();
        const auto exp_g = core::compute_geometry(
            st.config.shape, core::VisualState::Expanded, st.config.scale, mon.work_area, mon.dpi_scale);

        SetWindowPos(
            hwnd, HWND_TOPMOST,
            exp_g.surface_px.x, exp_g.surface_px.y,
            std::max(16, exp_g.surface_px.width), std::max(16, exp_g.surface_px.height),
            SWP_NOACTIVATE | (st.visual_state == core::VisualState::Hidden ? 0u : SWP_SHOWWINDOW));

        if (compositor) {
            compositor->SetDpiAndSurface(mon.dpi_scale, exp_g, st);
            core::AppEffects fx{};
            fx.visual_changed = true;
            fx.track_changed = st.media.has_value();
            fx.theme_changed = true;
            fx.immediate = immediate;
            compositor->ApplyState(st, fx, mon.dpi_scale, mon.work_area);
        }
        sync_window_clip(false);
    }

    void set_transparent_exstyle(bool enable) {
        const LONG_PTR ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        const LONG_PTR next = enable ? (ex | WS_EX_TRANSPARENT) : (ex & ~WS_EX_TRANSPARENT);
        if (next != ex) {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
    }

    void sync_window_clip(bool collapsing_now) {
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
            // Unclip GPU visuals completely while open so spring & curves are anti-aliased
            set_transparent_exstyle(false);
            SetWindowRgn(hwnd, nullptr, FALSE);
            return;
        }

        if (collapsing_now || settling_collapse) {
            // Unclipped during smooth GPU collapse; clicks pass straight through until ScopedBatch settles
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

    void sync_timers() {
        const uint64_t now = now_ms();
        if (const auto deadline = sm.next_deadline_ms()) {
            const UINT wait = static_cast<UINT>(std::clamp<uint64_t>(
                (*deadline > now) ? (*deadline - now) : 8ULL, 8ULL, 1000ULL));
            SetTimer(hwnd, TIMER_STATE_DEADLINE, wait, nullptr);
        } else {
            KillTimer(hwnd, TIMER_STATE_DEADLINE);
        }

        const auto& st = sm.state();
        if (!automated_mode && st.visual_state == core::VisualState::Expanded && !st.panel_pinned) {
            SetTimer(hwnd, TIMER_HOVER_GUARD, 40, nullptr);
        } else {
            KillTimer(hwnd, TIMER_HOVER_GUARD);
        }

        if (st.media.has_value() && st.media->playing && st.visual_state != core::VisualState::Hidden) {
            SetTimer(hwnd, TIMER_PLAYBACK, 1000, nullptr);
        } else {
            KillTimer(hwnd, TIMER_PLAYBACK);
        }

        if (st.visual_state == core::VisualState::Idle) {
            SYSTEMTIME lt{};
            GetLocalTime(&lt);
            const UINT ms = static_cast<UINT>(std::max(1, 60 - static_cast<int>(lt.wSecond))) * 1000u;
            SetTimer(hwnd, TIMER_CLOCK, ms, nullptr);
        } else {
            KillTimer(hwnd, TIMER_CLOCK);
        }
    }

    void dispatch(core::AppEvent ev) {
        if (ev.type == core::EventType::PrevTrackClicked) {
            pending_track_dir = -1;
        } else if (ev.type == core::EventType::NextTrackClicked) {
            pending_track_dir = 1;
        } else {
            pending_track_dir = 0;
        }
        const auto prev_visual = sm.state().visual_state;
        const core::AppEffects fx = sm.handle_event(ev, now_ms());
        apply_effects(fx, prev_visual);
        pending_track_dir = 0;
    }

    void apply_effects(const core::AppEffects& fx, core::VisualState prev_visual) {
        if (fx.take_focus) {
            HWND fg = GetForegroundWindow();
            if (fg && fg != hwnd) prev_foreground = fg;
            SetForegroundWindow(hwnd);
        }
        if (fx.restore_previous_focus && prev_foreground && IsWindow(prev_foreground)) {
            SetForegroundWindow(prev_foreground);
            prev_foreground = nullptr;
        }

        const auto& st = sm.state();
        const bool was_scale_change = fx.immediate && fx.visual_changed;
        if (was_scale_change) {
            position_window(true);
        } else if (compositor && (fx.visual_changed || fx.track_changed || fx.playback_ticked || fx.clock_changed || fx.tab_changed || fx.theme_changed)) {
            const bool starting_collapse =
                fx.visual_changed &&
                !fx.immediate &&
                !st.config.reduced_motion &&
                prev_visual == core::VisualState::Expanded &&
                st.visual_state != core::VisualState::Expanded;

            if (st.visual_state == core::VisualState::Expanded) {
                settling_collapse = false;
                KillTimer(hwnd, TIMER_REENTER_CHECK);
                KillTimer(hwnd, TIMER_COLLAPSE_REGION);
            } else if (starting_collapse) {
                settling_collapse = true;
                SetTimer(hwnd, TIMER_REENTER_CHECK, 16, nullptr);
                SetTimer(hwnd, TIMER_COLLAPSE_REGION, st.config.slow_motion ? 1200u : 440u, nullptr);
            }

            sync_window_clip(starting_collapse);
            const uint64_t gen = compositor->ApplyState(st, fx, mon.dpi_scale, mon.work_area, pending_track_dir);
            if (starting_collapse) {
                expected_collapse_gen = gen;
            }
        }

        if (fx.sync_tray && tray) {
            tray->add_or_update(st);
        }

        sync_timers();

        if (fx.exit) {
            PostQuitMessage(0);
        }
    }
};

std::string run_click_probe(AppController& ctrl) {
    core::AppEvent reset_ev{};
    reset_ev.type = core::EventType::EscapePressed;
    ctrl.dispatch(reset_ev);
    ctrl.settling_collapse = false;
    ctrl.sync_window_clip(false);
    pump_briefly();

    const wchar_t* cls = L"GogoIslandClickBackdrop";
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = ctrl.hinst;
    wc.lpszClassName = cls;
    RegisterClassExW(&wc);

    const auto g = ctrl.current_geom();
    HWND backdrop = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        cls, L"", WS_POPUP,
        g.surface_px.x - 40, g.surface_px.y,
        g.surface_px.width + 80, g.surface_px.height + 40,
        nullptr, nullptr, ctrl.hinst, nullptr);

    ShowWindow(backdrop, SW_SHOWNOACTIVATE);
    SetWindowPos(ctrl.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    SetWindowPos(backdrop, ctrl.hwnd, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    pump_briefly();

    auto to_screen = [&](float local_dip_x, float local_dip_y) -> POINT {
        return POINT{
            g.surface_px.x + static_cast<LONG>(std::lround(local_dip_x * g.dpi_scale)),
            g.surface_px.y + static_cast<LONG>(std::lround(local_dip_y * g.dpi_scale)),
        };
    };

    const POINT solid_pt = to_screen(g.local_body.center_x(), g.local_body.center_y());
    const POINT shoulder_pt = to_screen(g.local_body.x - 7.0f, g.local_body.y + 8.0f);
    const POINT margin_pt = to_screen(g.local_body.center_x(), g.local_body.bottom() + 8.0f);

    const HWND hit_solid = WindowFromPoint(solid_pt);
    const HWND hit_shoulder = WindowFromPoint(shoulder_pt);
    const HWND hit_margin = WindowFromPoint(margin_pt);

    const bool solid_ok = (hit_solid == ctrl.hwnd);
    const bool shoulder_ok = (hit_shoulder == backdrop);
    const bool margin_ok = (hit_margin == backdrop);
    const bool pass = solid_ok && shoulder_ok && margin_ok;

    DestroyWindow(backdrop);

    char buf[256]{};
    snprintf(buf, sizeof(buf),
        "click_through_probe: pass=%s solid_is_overlay=%s shoulder_is_backdrop=%s margin_is_backdrop=%s",
        pass ? "true" : "false",
        solid_ok ? "true" : "false",
        shoulder_ok ? "true" : "false",
        margin_ok ? "true" : "false");
    return std::string(buf);
}

std::string run_snapshot_suite(AppController& ctrl, const std::filesystem::path& dir) {
    std::filesystem::create_directories(dir);
    std::string out;

    auto wait_settled = [&]() {
        pump_briefly();
        Sleep(550);
        for (int i = 0; i < 6; ++i) {
            DwmFlush();
            pump_briefly();
        }
    };

    auto snap_now = [&](const char* name) {
        for (int i = 0; i < 2; ++i) {
            DwmFlush();
            pump_briefly();
        }
        const auto g = ctrl.current_geom();
        const int pad = static_cast<int>(std::lround(22.0f * g.dpi_scale));
        const RECT rc{
            std::max<LONG>(ctrl.mon.mon_rect.left, static_cast<LONG>(g.body_px.x - pad)),
            std::max<LONG>(ctrl.mon.mon_rect.top, static_cast<LONG>(g.body_px.y - pad)),
            std::min<LONG>(ctrl.mon.mon_rect.right, static_cast<LONG>(g.body_px.right() + pad)),
            std::min<LONG>(ctrl.mon.mon_rect.bottom, static_cast<LONG>(g.body_px.bottom() + pad)),
        };
        const auto path = dir / (std::string(name) + ".png");
        platform::save_screen_rect_png(rc, path);
        out += std::string("snapshot:") + name + "=" + path.string() + "\n";
    };

    auto capture = [&](const char* name) {
        wait_settled();
        snap_now(name);
    };

    auto set_shape = [&](core::OverlayShape s) {
        core::AppEvent ev{};
        ev.type = core::EventType::SetShape;
        ev.shape = s;
        ctrl.dispatch(ev);
    };
    auto set_hover = [&](bool in) {
        core::AppEvent ev{};
        ev.type = core::EventType::PointerHoverChanged;
        ev.flag = in;
        ctrl.dispatch(ev);
        if (!in) {
            Sleep(core::HOVER_CLOSE_MS + 20);
            ctrl.dispatch(core::AppEvent{.type = core::EventType::TickTimers});
        }
    };

    // Light backdrop window to verify zero white fringes over bright surfaces
    const wchar_t* wcls = L"GogoIslandWhiteBackdrop";
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = ctrl.hinst;
    wc.hbrBackground = static_cast<HBRUSH>(GetStockObject(WHITE_BRUSH));
    wc.lpszClassName = wcls;
    RegisterClassExW(&wc);
    HWND light_bg = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        wcls, L"", WS_POPUP,
        ctrl.mon.mon_rect.left + 400, ctrl.mon.mon_rect.top, 900, 380,
        nullptr, nullptr, ctrl.hinst, nullptr);
    ShowWindow(light_bg, SW_SHOWNOACTIVATE);
    SetWindowPos(ctrl.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    SetWindowPos(light_bg, ctrl.hwnd, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);

    // Notch Idle -> Compact -> Filmstrip Expand -> Expanded -> Light backdrop checks
    set_shape(core::OverlayShape::Notch);
    ctrl.dispatch(core::AppEvent{.type = core::EventType::ClearMedia});
    capture("cpp_notch_idle");

    ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleSimulatedMedia});
    capture("cpp_notch_compact_lightbg");

    // Capture 4 mid-motion expansion frames to verify Apple spring progression
    ctrl.dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
    Sleep(50);
    snap_now("film_expand_050ms");
    Sleep(60);
    snap_now("film_expand_110ms");
    Sleep(70);
    snap_now("film_expand_180ms");
    Sleep(100);
    snap_now("film_expand_280ms");
    capture("cpp_notch_expanded_lightbg");

    ctrl.dispatch(core::AppEvent{.type = core::EventType::SelectTab, .tab = core::PanelTab::Time});
    capture("cpp_notch_time_tab");

    ctrl.dispatch(core::AppEvent{.type = core::EventType::SelectTab, .tab = core::PanelTab::Device});
    capture("cpp_notch_device_tab");

    ctrl.dispatch(core::AppEvent{.type = core::EventType::SelectTab, .tab = core::PanelTab::Music});
    set_hover(false);

    // Capsule Compact -> Expanded
    set_shape(core::OverlayShape::Capsule);
    capture("cpp_capsule_compact_lightbg");

    set_hover(true);
    capture("cpp_capsule_expanded_lightbg");
    set_hover(false);

    DestroyWindow(light_bg);
    set_shape(core::OverlayShape::Notch);
    wait_settled();
    return out;
}

std::string run_benchmark_suite(AppController& ctrl, uint32_t static_secs) {
    const double initial_ws_mb = platform::process_private_ws_mb();
    const uint32_t hz = platform::display_refresh_hz(ctrl.hwnd);

    // Ensure media active for Compact <-> Expanded comparison
    if (!ctrl.sm.state().media.has_value()) {
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleSimulatedMedia});
        pump_briefly();
    }

    auto measure_settle = [&](bool hover_in) -> double {
        const auto t0 = std::chrono::steady_clock::now();
        core::AppEvent ev{};
        ev.type = core::EventType::PointerHoverChanged;
        ev.flag = hover_in;
        ctrl.dispatch(ev);
        if (!hover_in) {
            // Step past 80ms dwell immediately for isolated close-spring measurement
            ctrl.sm.tick(ctrl.now_ms() + core::HOVER_CLOSE_MS + 1);
            core::AppEffects fx{};
            fx.visual_changed = true;
            ctrl.apply_effects(fx, core::VisualState::Expanded);
        }
        const uint64_t target_gen = hover_in ? 0 : ctrl.expected_collapse_gen;
        MSG m{};
        SetTimer(ctrl.hwnd, 98, 2500, nullptr);
        while (GetMessageW(&m, nullptr, 0, 0) > 0) {
            if (m.message == WM_SETTLE_ANIM) {
                if (hover_in || static_cast<uint64_t>(m.wParam) == target_gen) {
                    const double dt = std::chrono::duration<double, std::milli>(
                        std::chrono::steady_clock::now() - t0).count();
                    KillTimer(ctrl.hwnd, 98);
                    return dt;
                }
            }
            if (m.message == WM_TIMER && m.wParam == 98) break;
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        KillTimer(ctrl.hwnd, 98);
        return -1.0;
    };

    const double expand_settle_ms = measure_settle(true);
    const double collapse_settle_ms = measure_settle(false);

    const auto anim_t0 = std::chrono::steady_clock::now();
    const uint64_t cpu_t0 = platform::process_cpu_100ns();
    std::vector<double> vsync_ms;
    vsync_ms.reserve(50 * 24);

    for (int i = 0; i < 50; ++i) {
        core::AppEvent open_ev{};
        open_ev.type = core::EventType::PointerHoverChanged;
        open_ev.flag = true;
        ctrl.dispatch(open_ev);
        for (int f = 0; f < 14; ++f) {
            const auto s = std::chrono::steady_clock::now();
            DwmFlush();
            pump_briefly();
            vsync_ms.push_back(std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - s).count());
        }

        ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
        for (int f = 0; f < 10; ++f) {
            const auto s = std::chrono::steady_clock::now();
            DwmFlush();
            pump_briefly();
            vsync_ms.push_back(std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - s).count());
        }
    }

    const double anim_wall_s = std::chrono::duration<double>(std::chrono::steady_clock::now() - anim_t0).count();
    const uint64_t anim_cpu = platform::process_cpu_100ns() - cpu_t0;
    SYSTEM_INFO si{};
    GetSystemInfo(&si);
    const double ncpu = std::max(1.0, static_cast<double>(si.dwNumberOfProcessors));
    const double anim_cpu_pct = static_cast<double>(anim_cpu) / 1e5 / std::max(0.001, anim_wall_s) / ncpu;

    std::sort(vsync_ms.begin(), vsync_ms.end());
    auto pct = [&](int q) {
        const size_t idx = std::min(vsync_ms.size() - 1, (vsync_ms.size() * static_cast<size_t>(q) + 99) / 100 - 1);
        return vsync_ms[idx];
    };

    // Pause media & let collapse springs finish completely before static measurement
    if (ctrl.sm.state().media.has_value() && ctrl.sm.state().media->playing) {
        ctrl.dispatch(core::AppEvent{.type = core::EventType::PlayPauseClicked});
    }
    ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
    Sleep(950);
    pump_briefly();

    const uint64_t commits_before = ctrl.compositor->commit_count();
    const uint64_t idle_cpu_start = platform::process_cpu_100ns();
    const auto idle_t0 = std::chrono::steady_clock::now();
    SetTimer(ctrl.hwnd, 99, std::clamp(static_secs, 1u, 3600u) * 1000u, nullptr);
    MSG msg{};
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        if (msg.message == WM_TIMER && msg.wParam == 99) {
            break;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    KillTimer(ctrl.hwnd, 99);

    const double idle_wall_s = std::chrono::duration<double>(std::chrono::steady_clock::now() - idle_t0).count();
    const double idle_cpu_pct = static_cast<double>(platform::process_cpu_100ns() - idle_cpu_start)
        / 1e5 / std::max(0.001, idle_wall_s) / ncpu;
    const double post_ws_mb = platform::process_private_ws_mb();
    const uint64_t extra_commits = ctrl.compositor->commit_count() - commits_before;

    char buf[640]{};
    snprintf(buf, sizeof(buf),
        "cpp_native hz=%u cycles=50 initial_priv_ws_mb=%.2f post_priv_ws_mb=%.2f\n"
        "expand_settle_ms=%.1f collapse_settle_ms=%.1f animation_app_cpu_pct=%.4f\n"
        "dwm_vsync samples=%zu median_ms=%.3f p95_ms=%.3f p99_ms=%.3f max_ms=%.3f\n"
        "static_secs=%.2f extra_commits=%llu idle_cpu_pct=%.4f",
        hz, initial_ws_mb, post_ws_mb,
        expand_settle_ms, collapse_settle_ms, anim_cpu_pct,
        vsync_ms.size(), pct(50), pct(95), pct(99), pct(100),
        idle_wall_s, static_cast<unsigned long long>(extra_commits), idle_cpu_pct);
    return std::string(buf);
}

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
            const auto g = ctrl->current_geom();
            const float lx = static_cast<float>(pt.x - g.surface_px.x) / g.dpi_scale;
            const float ly = static_cast<float>(pt.y - g.surface_px.y) / g.dpi_scale;
            return core::point_in_surface_contour(g, lx, ly) ? HTCLIENT : HTTRANSPARENT;
        }

        case WM_MOUSEMOVE: {
            if (!ctrl->tracking_mouse) {
                TRACKMOUSEEVENT tme{sizeof(tme), TME_LEAVE, hwnd, 0};
                TrackMouseEvent(&tme);
                ctrl->tracking_mouse = true;
                core::AppEvent ev{};
                ev.type = core::EventType::PointerHoverChanged;
                ev.flag = true;
                ctrl->dispatch(ev);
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
            const auto z = core::hit_test_local_dip(g, lx, ly);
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
            core::AppEvent ev{};
            ev.type = core::EventType::PointerHoverChanged;
            ev.flag = false;
            ctrl->dispatch(ev);
            return 0;
        }

        case WM_SETCURSOR:
            SetCursor(LoadCursorW(nullptr, ctrl->cursor_hand ? IDC_HAND : IDC_ARROW));
            return TRUE;

        case WM_CAPTURECHANGED:
            ctrl->dragging_seek = false;
            ctrl->tracking_mouse = false;
            return 0;

        case WM_LBUTTONDOWN: {
            const auto g = ctrl->current_geom();
            const float lx = static_cast<float>(GET_X_LPARAM(lparam)) / g.dpi_scale;
            const float ly = static_cast<float>(GET_Y_LPARAM(lparam)) / g.dpi_scale;
            const auto z = core::hit_test_local_dip(g, lx, ly);
            if (z == core::HitZone::SeekBar && ctrl->sm.state().media.has_value() && g.seek_track.width > 1.0f) {
                ctrl->dragging_seek = true;
                SetCapture(hwnd);
                const float ratio = std::clamp((lx - g.seek_track.x) / g.seek_track.width, 0.0f, 1.0f);
                ctrl->dispatch(core::AppEvent{.type = core::EventType::SeekRatio, .ratio = ratio});
            } else if (ctrl->compositor && (z == core::HitZone::Prev || z == core::HitZone::PlayPause || z == core::HitZone::Next)) {
                ctrl->compositor->BounceZone(z, true);
            }
            return 0;
        }

        case WM_LBUTTONUP: {
            if (ctrl->dragging_seek) {
                ctrl->dragging_seek = false;
                ctrl->tracking_mouse = false;
                ReleaseCapture();
                POINT pt{};
                if (GetCursorPos(&pt)) {
                    const auto g = ctrl->current_geom();
                    const float lx = static_cast<float>(pt.x - g.surface_px.x) / g.dpi_scale;
                    const float ly = static_cast<float>(pt.y - g.surface_px.y) / g.dpi_scale;
                    if (!core::point_in_surface_contour(g, lx, ly)) {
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
            const auto z = core::hit_test_local_dip(g, lx, ly);
            if (z != core::HitZone::Outside && z != core::HitZone::Body && ctrl->compositor) {
                ctrl->compositor->BounceZone(z, false);
            }
            switch (z) {
                case core::HitZone::TabMusic:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SelectTab, .tab = core::PanelTab::Music});
                    break;
                case core::HitZone::TabTime:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SelectTab, .tab = core::PanelTab::Time});
                    break;
                case core::HitZone::TabDevice:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SelectTab, .tab = core::PanelTab::Device});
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

        case WM_RBUTTONUP:
            ctrl->tracking_mouse = false;
            if (ctrl->tray) {
                if (auto ev = ctrl->tray->show_context_menu(ctrl->sm.state())) {
                    ctrl->dispatch(*ev);
                }
            }
            if (ctrl->sm.state().visual_state == core::VisualState::Expanded && !ctrl->sm.state().panel_pinned) {
                POINT pt{};
                if (GetCursorPos(&pt)) {
                    const auto g = ctrl->current_geom();
                    const float lx = static_cast<float>(pt.x - g.surface_px.x) / g.dpi_scale;
                    const float ly = static_cast<float>(pt.y - g.surface_px.y) / g.dpi_scale;
                    if (!core::point_in_surface_contour(g, lx, ly)) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = false});
                    }
                }
            }
            return 0;

        case WM_KEYDOWN:
            switch (wparam) {
                case VK_ESCAPE:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
                    return 0;
                case VK_SPACE:
                case VK_RETURN:
                    if (ctrl->sm.state().visual_state == core::VisualState::Expanded &&
                        ctrl->sm.state().active_tab == core::PanelTab::Music) {
                        ctrl->dispatch(core::AppEvent{.type = core::EventType::PlayPauseClicked});
                        if (ctrl->compositor) ctrl->compositor->BounceZone(core::HitZone::PlayPause);
                        return 0;
                    }
                    break;
                case VK_TAB: {
                    const auto next = (ctrl->sm.state().active_tab == core::PanelTab::Music) ? core::PanelTab::Time
                        : (ctrl->sm.state().active_tab == core::PanelTab::Time) ? core::PanelTab::Device
                        : core::PanelTab::Music;
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::SelectTab, .tab = next});
                    return 0;
                }
                case VK_LEFT:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::PrevTrackClicked});
                    return 0;
                case VK_RIGHT:
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::NextTrackClicked});
                    return 0;
                case 'S':
                    ctrl->dispatch(core::AppEvent{
                        .type = core::EventType::SetShape,
                        .shape = (ctrl->sm.state().config.shape == core::OverlayShape::Notch)
                            ? core::OverlayShape::Capsule
                            : core::OverlayShape::Notch,
                    });
                    return 0;
                case 'M':
                    ctrl->dispatch(core::AppEvent{
                        .type = core::EventType::SetSlowMotion,
                        .flag = !ctrl->sm.state().config.slow_motion,
                    });
                    return 0;
                default:
                    break;
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);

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
                            const auto g = ctrl->current_geom();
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
                        !ctrl->dragging_seek) {
                        POINT pt{};
                        if (GetCursorPos(&pt)) {
                            const auto g = ctrl->current_geom();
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
                case TIMER_CLOCK: {
                    const auto [hh, mm] = platform::current_local_hh_mm();
                    ctrl->dispatch(core::AppEvent{.type = core::EventType::ClockUpdated, .hour = hh, .minute = mm});
                    break;
                }
                default:
                    break;
            }
            return 0;

        case WM_TRAY_ICON: {
            const UINT ev = LOWORD(lparam);
            if (ev == WM_RBUTTONUP && ctrl->tray) {
                if (auto tev = ctrl->tray->show_context_menu(ctrl->sm.state())) {
                    ctrl->dispatch(*tev);
                }
            } else if (ev == WM_LBUTTONUP) {
                ctrl->dispatch(core::AppEvent{.type = core::EventType::SummonFromKeyboard});
            }
            return 0;
        }

        case WM_DPICHANGED:
        case WM_DISPLAYCHANGE:
            ctrl->position_window(true);
            return 0;

        case WM_SETTINGCHANGE:
        case WM_SYSCOLORCHANGE:
            ctrl->dispatch(core::AppEvent{
                .type = core::EventType::SetHighContrast,
                .flag = platform::is_high_contrast_active(),
            });
            return 0;

        case WM_SYNC_FULLSCREEN:
            ctrl->dispatch(core::AppEvent{
                .type = core::EventType::FullscreenChanged,
                .flag = platform::is_foreground_fullscreen_on_monitor(hwnd, ctrl->mon.mon_rect),
            });
            return 0;

        case WM_DESTROY:
            KillTimer(hwnd, TIMER_STATE_DEADLINE);
            KillTimer(hwnd, TIMER_REENTER_CHECK);
            KillTimer(hwnd, TIMER_HOVER_GUARD);
            KillTimer(hwnd, TIMER_COLLAPSE_REGION);
            KillTimer(hwnd, TIMER_PLAYBACK);
            KillTimer(hwnd, TIMER_CLOCK);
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
    init_state.high_contrast = platform::is_high_contrast_active();
    const auto [hh, mm] = platform::current_local_hh_mm();
    init_state.clock_hour = hh;
    init_state.clock_minute = mm;
    if (opts.simulate_media && !init_state.playlist.empty()) {
        init_state.media = init_state.playlist[0];
    }

    auto ctrl = std::make_unique<AppController>(std::move(init_state));
    ctrl->automated_mode = automated;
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
        ctrl->tray = std::make_unique<TrayManager>(ctrl->hwnd, hinst);
        ctrl->tray->add_or_update(ctrl->sm.state());
    }
    ctrl->position_window(true);
    ctrl->sync_timers();

    std::string report;
    if (!opts.snapshot_dir.empty()) {
        report += run_snapshot_suite(*ctrl, opts.snapshot_dir);
    }
    if (opts.click_test) {
        report += run_click_probe(*ctrl) + "\n";
    }
    if (opts.benchmark) {
        report += run_benchmark_suite(*ctrl, opts.static_secs) + "\n";
    }
    if (!opts.report_file.empty() && !report.empty()) {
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
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    if (hook) UnhookWinEvent(hook);
    g_hook_hwnd = nullptr;
    SetWindowLongPtrW(ctrl->hwnd, GWLP_USERDATA, 0);
    ctrl.reset();
    if (mutex) CloseHandle(mutex);
    return 0;
}

} // namespace gogo::ui
