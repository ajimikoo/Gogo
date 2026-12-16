#include "benchmark_runner.hpp"

#include <dwmapi.h>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <fstream>
#include <numeric>
#include <vector>

namespace gogo::ui {
namespace {

struct PixelRegionProbe {
    HWND white_bg = nullptr;
    RECT screen_rc{};
    HDC scr_dc = nullptr;
    HDC mem_dc = nullptr;
    HBITMAP dib = nullptr;
    void* bits = nullptr;
    int width = 0;
    int height = 0;

    bool init(HWND overlay_hwnd, HINSTANCE hinst, const RECT& mon_rect, const core::OverlayGeometry& exp_g) {
        width = std::max(64, exp_g.surface_px.width);
        height = std::max(64, exp_g.surface_px.height);
        screen_rc = {
            exp_g.surface_px.x,
            exp_g.surface_px.y,
            exp_g.surface_px.x + width,
            exp_g.surface_px.y + height,
        };
        if (screen_rc.left < mon_rect.left || screen_rc.right > mon_rect.right) {
            return false;
        }

        const wchar_t* cls = L"GogoIslandPerfProbeWhiteBg";
        WNDCLASSEXW wc{};
        wc.cbSize = sizeof(wc);
        wc.lpfnWndProc = DefWindowProcW;
        wc.hInstance = hinst;
        wc.hbrBackground = static_cast<HBRUSH>(GetStockObject(WHITE_BRUSH));
        wc.lpszClassName = cls;
        RegisterClassExW(&wc);

        white_bg = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls, L"", WS_POPUP,
            screen_rc.left - 24, screen_rc.top,
            width + 48, height + 32,
            nullptr, nullptr, hinst, nullptr);
        if (!white_bg) {
            return false;
        }
        ShowWindow(white_bg, SW_SHOWNOACTIVATE);
        SetWindowPos(overlay_hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        SetWindowPos(white_bg, overlay_hwnd, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);

        scr_dc = GetDC(nullptr);
        mem_dc = CreateCompatibleDC(scr_dc);
        BITMAPINFO bmi{};
        bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height; // Top-down BGRA
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        dib = CreateDIBSection(scr_dc, &bmi, DIB_RGB_COLORS, &bits, nullptr, 0);
        if (!dib || !bits) {
            destroy();
            return false;
        }
        SelectObject(mem_dc, dib);
        return true;
    }

    void measure_overlay_span(int& out_span_w, int& out_span_h) const {
        out_span_w = 0;
        out_span_h = 0;
        if (!mem_dc || !bits) return;
        if (!BitBlt(mem_dc, 0, 0, width, height, scr_dc, screen_rc.left, screen_rc.top, SRCCOPY) || !GdiFlush()) return;
        const uint32_t* px = static_cast<const uint32_t*>(bits);
        auto is_dark = [](uint32_t bgra) {
            const int r = static_cast<int>((bgra >> 16) & 0xFF);
            const int g = static_cast<int>((bgra >> 8) & 0xFF);
            const int b = static_cast<int>(bgra & 0xFF);
            return (r < 90 && g < 90 && b < 90);
        };
        const int cx = width / 2;
        int min_y = height, max_y = -1;
        for (int y = 0; y < height; ++y) {
            if (is_dark(px[y * width + cx])) {
                min_y = std::min(min_y, y);
                max_y = std::max(max_y, y);
            }
        }
        if (max_y >= min_y) {
            out_span_h = max_y - min_y + 1;
            // Sample through the body, away from the shoulders and rounded corners.
            const int row = (min_y + max_y) / 2;
            int left = width, right = -1;
            for (int x = 0; x < width; ++x) {
                if (is_dark(px[row * width + x])) {
                    left = std::min(left, x);
                    right = x;
                }
            }
            if (right >= left) out_span_w = right - left + 1;
        }
    }

    void destroy() {
        if (mem_dc) { DeleteDC(mem_dc); mem_dc = nullptr; }
        if (dib) { DeleteObject(dib); dib = nullptr; bits = nullptr; }
        if (scr_dc) { ReleaseDC(nullptr, scr_dc); scr_dc = nullptr; }
        if (white_bg) { DestroyWindow(white_bg); white_bg = nullptr; }
    }

    ~PixelRegionProbe() { destroy(); }
};

struct MotionCurveMetrics {
    double first_visible_ms = -1.0;
    double tenth_ms = -1.0;
    double halfway_ms = -1.0;
    double visual_settle_ms = -1.0;
    double batch_complete_ms = -1.0;
    double overshoot_pct = 0.0;
    int start_w_px = 0;
    int end_w_px = 0;
    int peak_w_px = 0;
    int start_h_px = 0;
    int end_h_px = 0;
    int peak_h_px = 0;
};

MotionCurveMetrics measure_transition_curve(
    AppController& ctrl,
    PixelRegionProbe& probe,
    bool open_expand,
    int max_sample_ms) {
    MotionCurveMetrics m{};
    for (int i = 0; i < 3; ++i) {
        DwmFlush();
        pump_messages_briefly();
    }
    probe.measure_overlay_span(m.start_w_px, m.start_h_px);

    const auto t0 = std::chrono::steady_clock::now();
    if (open_expand) {
        ctrl.dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
    } else {
        ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
    }
    const uint64_t target_anim_gen = ctrl.compositor->animation_generation();

    struct FrameSample {
        double t_ms;
        int w_px;
        int h_px;
    };
    std::vector<FrameSample> samples;
    samples.reserve(64);

    while (true) {
        MSG msg{};
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
            if (msg.message == WM_SETTLE_ANIM) {
                if (static_cast<uint64_t>(msg.wParam) == target_anim_gen) {
                    if (m.batch_complete_ms < 0.0) {
                        m.batch_complete_ms = std::chrono::duration<double, std::milli>(
                            std::chrono::steady_clock::now() - t0).count();
                    }
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Avoid imposing a full DWM wait before the first readback. BitBlt can
        // itself block, so this is still an observation bound, not presentation.
        if (m.first_visible_ms >= 0.0 || samples.size() >= 10) DwmFlush();
        int sw = 0, sh = 0;
        probe.measure_overlay_span(sw, sh);
        const double t_ms = std::chrono::duration<double, std::milli>(
            std::chrono::steady_clock::now() - t0).count();
        if (!sw || !sh || !m.start_w_px || !m.start_h_px) return MotionCurveMetrics{};
        if (m.first_visible_ms < 0.0 &&
            (std::abs(sw - m.start_w_px) >= 2 || std::abs(sh - m.start_h_px) >= 2)) {
            m.first_visible_ms = t_ms;
        }
        samples.push_back(FrameSample{t_ms, sw, sh});
        if (t_ms >= static_cast<double>(max_sample_ms) && m.batch_complete_ms >= 0.0) {
            break;
        }
        if (t_ms >= static_cast<double>(std::max(max_sample_ms, 1300))) {
            break;
        }
    }

    if (!samples.empty()) {
        m.end_w_px = samples.back().w_px;
        m.end_h_px = samples.back().h_px;
        m.peak_w_px = m.start_w_px;
        m.peak_h_px = m.start_h_px;
        const int travel = m.end_w_px - m.start_w_px;
        for (const auto& s : samples) {
            if (std::abs(travel) >= 8) {
                const double progress = static_cast<double>(s.w_px - m.start_w_px) / travel;
                if (progress >= 0.10 && m.tenth_ms < 0) m.tenth_ms = s.t_ms;
                if (progress >= 0.50 && m.halfway_ms < 0) m.halfway_ms = s.t_ms;
            }
            if (open_expand) {
                m.peak_w_px = std::max(m.peak_w_px, s.w_px);
                m.peak_h_px = std::max(m.peak_h_px, s.h_px);
            } else {
                m.peak_w_px = std::min(m.peak_w_px, s.w_px);
                m.peak_h_px = std::min(m.peak_h_px, s.h_px);
            }
        }
        const auto overshoot = [open_expand](int start, int end, int peak) {
            const int delta = std::abs(end - start);
            if (delta < 8) return 0.0;
            return 100.0 * std::max(0, open_expand ? peak - end : end - peak) / delta;
        };
        m.overshoot_pct = std::max(overshoot(m.start_w_px, m.end_w_px, m.peak_w_px),
                                   overshoot(m.start_h_px, m.end_h_px, m.peak_h_px));
        m.visual_settle_ms = 0.0;
        for (const auto& s : samples) {
            if (std::abs(s.w_px - m.end_w_px) > 1 || std::abs(s.h_px - m.end_h_px) > 1) {
                m.visual_settle_ms = s.t_ms;
            }
        }
        // Advance one frame past last >1px delta (per MOTION_SPEC <= 1 px settled error)
        for (const auto& s : samples) {
            if (s.t_ms > m.visual_settle_ms) {
                m.visual_settle_ms = s.t_ms;
                break;
            }
        }
    }
    return m;
}

double pct_sorted(const std::vector<double>& v, int q) {
    if (v.empty()) return 0.0;
    const size_t idx = std::min(v.size() - 1, (v.size() * static_cast<size_t>(q) + 99) / 100 - 1);
    return v[idx];
}

} // namespace

void pump_messages_briefly() {
    MSG msg{};
    while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

std::string run_click_probe(AppController& ctrl) {
    auto test_shape = [&](core::OverlayShape shape, const char* label) {
        ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
        ctrl.dispatch(core::AppEvent{.type = core::EventType::SetShape, .shape = shape});
        ctrl.settling_collapse = false;
        ctrl.sync_window_clip(false);
        pump_messages_briefly();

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
        pump_messages_briefly();

        auto to_screen = [&](float local_dip_x, float local_dip_y) -> POINT {
            return POINT{
                g.surface_px.x + static_cast<LONG>(std::lround(local_dip_x * g.dpi_scale)),
                g.surface_px.y + static_cast<LONG>(std::lround(local_dip_y * g.dpi_scale)),
            };
        };

        const POINT solid_pt = to_screen(g.local_body.center_x(), g.local_body.center_y());
        const POINT shoulder_pt = (shape == core::OverlayShape::Notch)
            ? to_screen(g.local_body.x - 7.0f, g.local_body.y + 8.0f)
            : to_screen(g.local_body.x + 2.0f, g.local_body.y + 2.0f);
        const POINT margin_pt = to_screen(g.local_body.center_x(), g.local_body.bottom() + 8.0f);

        const bool solid_ok = (WindowFromPoint(solid_pt) == ctrl.hwnd);
        const bool corner_ok = (WindowFromPoint(shoulder_pt) == backdrop);
        const bool margin_ok = (WindowFromPoint(margin_pt) == backdrop);
        const bool pass = solid_ok && corner_ok && margin_ok;

        DestroyWindow(backdrop);
        char buf[256]{};
        snprintf(buf, sizeof(buf),
            "click_through_%s: pass=%s solid_is_overlay=%s transparent_edge_is_backdrop=%s margin_is_backdrop=%s",
            label,
            pass ? "true" : "false",
            solid_ok ? "true" : "false",
            corner_ok ? "true" : "false",
            margin_ok ? "true" : "false");
        return std::string(buf);
    };

    const auto orig_shape = ctrl.sm.state().config.shape;
    std::string res = test_shape(core::OverlayShape::Notch, "notch");
    res += "\n" + test_shape(core::OverlayShape::Capsule, "capsule");
    // Verify overlay right-click / context-menu messages are ignored without opening a menu
    const LPARAM center_lp = MAKELPARAM(static_cast<int>(ctrl.current_visible_geom().local_body.center_x()),
                                        static_cast<int>(ctrl.current_visible_geom().local_body.center_y()));
    const LRESULT rdown = SendMessageW(ctrl.hwnd, WM_RBUTTONDOWN, MK_RBUTTON, center_lp);
    const LRESULT rup = SendMessageW(ctrl.hwnd, WM_RBUTTONUP, 0, center_lp);
    const LRESULT ctx = SendMessageW(ctrl.hwnd, WM_CONTEXTMENU, reinterpret_cast<WPARAM>(ctrl.hwnd), center_lp);
    const bool rclick_ignored = (rdown == 0 && rup == 0 && ctx == 0 &&
        ctrl.sm.state().visual_state != core::VisualState::Expanded);
    res += "\noverlay_right_click_disabled: pass=" + std::string(rclick_ignored ? "true" : "false");
    // Exercise the real callback and popup loop without registering an Explorer icon.
    ctrl.tray = std::make_unique<TrayManager>(ctrl.hwnd, ctrl.hinst);
    const auto close_menu = [](HWND hwnd, UINT, UINT_PTR id, DWORD) {
        GUITHREADINFO info{sizeof(GUITHREADINFO)};
        if (GetGUIThreadInfo(GetCurrentThreadId(), &info) && info.hwndMenuOwner == hwnd &&
            (info.flags & GUI_POPUPMENUMODE)) {
            SetPropW(hwnd, L"GogoTrayMenuObserved", hwnd);
        }
        KillTimer(hwnd, id);
        EndMenu();
    };
    if (SetTimer(ctrl.hwnd, 97, 80, close_menu)) {
        SendMessageW(ctrl.hwnd, WM_TRAY_ICON, 0, WM_RBUTTONUP);
        KillTimer(ctrl.hwnd, 97);
    }
    const bool tray_ok = RemovePropW(ctrl.hwnd, L"GogoTrayMenuObserved") != nullptr;
    res += "\ntray_right_click_menu: pass=" + std::string(tray_ok ? "true" : "false");
    ctrl.tray.reset();

    // Only the automated host runs this probe. It has no GSMTC or WASAPI bridge.
    if (ctrl.sm.state().media && ctrl.sm.state().media->simulated) {
        const bool reduced = ctrl.sm.state().config.reduced_motion;
        ctrl.dispatch(core::AppEvent{.type = core::EventType::SetReducedMotion, .flag = true});
        ctrl.dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
        auto key = [&](WPARAM vk) { SendMessageW(ctrl.hwnd, WM_KEYDOWN, vk, 0); };
        key('M');
        key(VK_RIGHT);
        key(VK_RETURN);
        const bool device = ctrl.sm.state().active_mode == core::PanelMode::Device;
        key('1');
        key('M');
        key(VK_ESCAPE);
        const auto& state = ctrl.sm.state();
        const bool keyboard_ok = device && state.active_mode == core::PanelMode::Music &&
            !state.mode_grid_open && state.panel_open;
        res += "\nkeyboard_grid: pass=" + std::string(keyboard_ok ? "true" : "false");

        auto dev = state.device;
        dev.audio_available = true;
        dev.volume_pct = 50;
        ctrl.dispatch(core::AppEvent{.type = core::EventType::RealDeviceUpdated, .device = dev});
        const auto music = ctrl.current_geom();
        auto point = [&](core::RectDip rect) {
            return MAKELPARAM(std::lround(rect.center_x() * music.dpi_scale),
                std::lround(rect.center_y() * music.dpi_scale));
        };
        const auto position = state.media->position_sec;
        SendMessageW(ctrl.hwnd, WM_LBUTTONDOWN, MK_LBUTTON, point(music.music_vol_hit));
        SendMessageW(ctrl.hwnd, WM_LBUTTONUP, 0, point(music.seek_track));
        const bool cancelled = !state.music_volume_open && position == state.media->position_sec;
        SendMessageW(ctrl.hwnd, WM_LBUTTONDOWN, MK_LBUTTON, point(music.music_vol_hit));
        SendMessageW(ctrl.hwnd, WM_LBUTTONUP, 0, point(music.music_vol_hit));
        const auto slider = point(music.music_vol_track);
        SendMessageW(ctrl.hwnd, WM_MOUSEWHEEL, MAKEWPARAM(0, WHEEL_DELTA),
            MAKELPARAM(music.surface_px.x + LOWORD(slider), music.surface_px.y + HIWORD(slider)));
        const bool volume_ok = cancelled && state.music_volume_open && state.device.volume_pct == 52 &&
            state.active_mode == core::PanelMode::Music && state.media->position_sec == position;
        res += "\nvolume_without_seek: pass=" + std::string(volume_ok ? "true" : "false");
        key(VK_ESCAPE);
        key(VK_ESCAPE);
        ctrl.dispatch(core::AppEvent{.type = core::EventType::SetReducedMotion, .flag = reduced});
    }
    ctrl.dispatch(core::AppEvent{.type = core::EventType::SetShape, .shape = orig_shape});
    pump_messages_briefly();
    return res;
}

std::string run_snapshot_suite(AppController& ctrl, const std::filesystem::path& dir) {
    std::filesystem::create_directories(dir);
    std::string out;

    auto wait_settled = [&]() {
        pump_messages_briefly();
        Sleep(480);
        for (int i = 0; i < 4; ++i) {
            DwmFlush();
            pump_messages_briefly();
        }
    };

    auto snap_now = [&](const char* name, const core::OverlayGeometry* frame = nullptr) {
        for (int i = 0; i < 2; ++i) {
            DwmFlush();
            pump_messages_briefly();
        }
        const auto g = frame ? *frame : ctrl.current_geom();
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
        ctrl.dispatch(core::AppEvent{.type = core::EventType::SetShape, .shape = s});
    };
    auto set_hover = [&](bool in) {
        ctrl.dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = in});
        if (!in) {
            Sleep(core::HOVER_CLOSE_MS + 20);
            ctrl.dispatch(core::AppEvent{.type = core::EventType::TickTimers});
        }
    };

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

    set_shape(core::OverlayShape::Notch);
    ctrl.dispatch(core::AppEvent{.type = core::EventType::ClearMedia});
    capture("cpp_notch_idle");
    ctrl.dispatch(core::AppEvent{.type = core::EventType::SetShowMascot, .flag = false});
    capture("cpp_notch_clock");
    ctrl.dispatch(core::AppEvent{.type = core::EventType::SetShowMascot, .flag = true});
    set_shape(core::OverlayShape::Capsule);
    capture("cpp_capsule_idle");
    set_shape(core::OverlayShape::Notch);

    ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleSimulatedMedia});
    capture("cpp_notch_compact_lightbg");

    // Expansion filmstrip covering Selat 05 calibrated 320-440ms open curve
    ctrl.dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
    Sleep(50);
    snap_now("film_expand_050ms");
    Sleep(90);
    snap_now("film_expand_140ms");
    Sleep(100);
    snap_now("film_expand_240ms");
    Sleep(130);
    snap_now("film_expand_370ms");
    capture("cpp_notch_expanded_lightbg");

    // Multi-session < > arrows + Lyrics ON + Inline Music Volume row + Mode Grid
    {
        core::MediaTrack sim = ctrl.sm.state().playlist[0];
        sim.playing = true;
        sim.session_id = L"spotify.exe";
        sim.source_app = L"Spotify";
        std::vector<core::MediaSessionInfo> two_sessions = {
            {L"spotify.exe", L"Spotify", sim.title, sim.artist, true, true},
            {L"youtube.exe", L"YouTube", L"Video", L"Creator", false, true},
        };
        ctrl.dispatch(core::AppEvent{
            .type = core::EventType::RealMediaUpdated,
            .real_media = sim,
            .real_sessions = two_sessions,
        });
        capture("cpp_notch_music_multisession");

        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleLyricsClicked});
        pump_messages_briefly();
        Sleep(40);
        snap_now("film_music_lyrics_040ms");
        Sleep(50);
        snap_now("film_music_lyrics_100ms");
        Sleep(90);
        snap_now("film_music_lyrics_200ms");
        capture("cpp_notch_music_lyrics");

        // Render isolated copies. Fixtures never enter the live state machine or lyrics worker.
        KillTimer(ctrl.hwnd, TIMER_LYRIC_LINE);
        KillTimer(ctrl.hwnd, TIMER_PLAYBACK);
        auto fixture = ctrl.sm.state();
        auto present = [&](const char* name) {
            core::AppEffects fx{};
            fx.visual_changed = fx.lyrics_changed = fx.grid_changed = fx.track_changed = true;
            fx.immediate = true;
            ctrl.compositor->ApplyState(fixture, fx, ctrl.mon.dpi_scale, ctrl.mon.work_area);
            const auto frame = core::compute_geometry(fixture.config.shape, fixture.visual_state,
                fixture.config.scale, ctrl.mon.work_area, ctrl.mon.dpi_scale, fixture.config.lyrics_enabled,
                fixture.active_tab, true, fixture.mode_grid_open, true, static_cast<int>(fixture.grid_modes.size()));
            wait_settled();
            snap_now(name, &frame);
        };
        fixture.lyrics.lines = {{0, L"Ombak tenang menyentuh tepian pagi"},
                                {1000, L"Angin membawa nada dari pelabuhan menuju rumah kita"},
                                {2000, L"Langkah kita di bawah langit biru"}};
        fixture.active_lyric_idx = 1;
        fixture.lyrics.status = core::LyricsStatus::Synced;
        present("cpp_notch_lyrics_long");
        fixture.lyrics.lines[1].text = L"The lighthouse fades beyond the horizon as the waves roll past the harbour and the last boat sails away";
        present("lyrics_english");
        fixture.lyrics.lines[1].text = std::wstring(500, L'W');
        present("lyrics_unbroken");
        fixture.lyrics.lines[1].text = L"夜空に浮かぶ月の光が静かな海を照らしている";
        present("lyrics_cjk");
        fixture.lyrics.lines[1].text.clear();
        present("lyrics_empty");
        fixture.lyrics.lines[1].text = L"♪ Instrumental ♪";
        present("lyrics_instrumental");
        fixture.lyrics.lines.clear();
        fixture.lyrics.status = core::LyricsStatus::Offline;
        present("lyrics_offline");
        fixture.lyrics.status = core::LyricsStatus::LocalOnly;
        present("lyrics_local_only");
        fixture.lyrics.status = core::LyricsStatus::NotFound;
        present("lyrics_missing");
        fixture = ctrl.sm.state();
        fixture.media->title = L"Pasang di Pesisir Selatan Saat Mentari Terbenam";
        present("music_title_long");
        fixture = ctrl.sm.state();
        present("lyrics_restored");

        // Dynamic Compact Lyrics snapshots (long & short lines)
        fixture.panel_open = false;
        fixture.visual_state = core::VisualState::CompactMusic;
        fixture.lyrics.lines = {{0, L"Ombak"}, {1000, L"Angin membawa nada dari pelabuhan"}};
        fixture.lyrics.status = core::LyricsStatus::Synced;
        fixture.active_lyric_idx = 1;
        auto present_compact = [&](const char* name) {
            core::AppEffects fx{};
            fx.visual_changed = fx.lyrics_changed = fx.track_changed = true;
            fx.immediate = true;
            ctrl.compositor->ApplyState(fixture, fx, ctrl.mon.dpi_scale, ctrl.mon.work_area);
            const float cw = ctrl.compositor->measure_compact_width_dip(fixture);
            const auto frame = core::compute_geometry(fixture.config.shape, core::VisualState::CompactMusic,
                fixture.config.scale, ctrl.mon.work_area, ctrl.mon.dpi_scale, false,
                core::PanelTab::Music, true, false, false, 2, cw);
            wait_settled();
            snap_now(name, &frame);
        };
        present_compact("cpp_notch_compact_lyrics_wide");
        fixture.active_lyric_idx = 0;
        present_compact("cpp_notch_compact_lyrics_short");
        {
            core::AppEffects restore_fx{};
            restore_fx.visual_changed = restore_fx.lyrics_changed = restore_fx.grid_changed = restore_fx.track_changed = true;
            restore_fx.immediate = true;
            ctrl.compositor->ApplyState(ctrl.sm.state(), restore_fx, ctrl.mon.dpi_scale, ctrl.mon.work_area);
            wait_settled();
        }

        core::DeviceStatus mdev = ctrl.sm.state().device;
        mdev.audio_available = true;
        mdev.volume_pct = 72;
        mdev.muted = false;
        ctrl.dispatch(core::AppEvent{.type = core::EventType::RealDeviceUpdated, .device = mdev});
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleMusicVolumeClicked});
        capture("cpp_notch_music_volume");
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleMusicVolumeClicked});

        // Grid preserving 568 wide width
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleModeGrid});
        capture("cpp_notch_mode_grid_wide");
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleModeGrid});

        // Grid preserving 480 width
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleLyricsClicked});
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleModeGrid});
        capture("cpp_notch_mode_grid");
        ctrl.compositor->SetHoveredZone(core::HitZone::GridCell1);
        capture("grid_hover");
        ctrl.compositor->SetHoveredZone(core::HitZone::Outside);
        fixture = ctrl.sm.state();
        fixture.grid_modes.clear();
        for (const auto& mode : core::kModeCatalog) {
            fixture.grid_modes.push_back(mode.mode);
            if (fixture.grid_modes.size() == 4) present("grid_four");
        }
        present("grid_eight");
        fixture = ctrl.sm.state();
        present("grid_restored");
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleModeGrid});
        pump_messages_briefly();
        Sleep(100);
        snap_now("film_grid_music_100ms");
        Sleep(90);
        snap_now("film_grid_music_200ms");
        wait_settled();
        ctrl.compositor->SetHoveredZone(core::HitZone::SeekBar);
        capture("seek_hover");
        ctrl.compositor->SetHoveredZone(core::HitZone::PlayPause);
        capture("play_hover");
        ctrl.compositor->BounceZone(core::HitZone::PlayPause, true);
        capture("play_pressed");
        ctrl.compositor->BounceZone(core::HitZone::PlayPause, false);
        ctrl.compositor->SetHoveredZone(core::HitZone::Outside);

        const auto ctrl_frame = ctrl.current_geom();
        // Interrupt a partially opened grid, then inspect it at reduced speed.
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleModeGrid});
        pump_messages_briefly();
        Sleep(55);
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleModeGrid});
        capture("film_grid_reversal");
        ctrl.dispatch(core::AppEvent{.type = core::EventType::SetSlowMotion, .flag = true});
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleModeGrid});
        pump_messages_briefly();
        Sleep(360);
        snap_now("film_grid_slow", &ctrl_frame);
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleModeGrid});
        pump_messages_briefly();
        Sleep(360);
        snap_now("film_grid_slow_return");
        ctrl.dispatch(core::AppEvent{.type = core::EventType::SetSlowMotion, .flag = false});
        wait_settled();

        ctrl.dispatch(core::AppEvent{.type = core::EventType::RealMediaUpdated});
        if (!ctrl.sm.state().media.has_value()) {
            ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleSimulatedMedia});
        }
    }

    const auto expanded_frame = ctrl.current_geom();
    // Half-cycle reversal capture (collapse -> reverse mid-flight at 110ms)
    ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
    pump_messages_briefly();
    Sleep(110);
    snap_now("film_reverse_midcollapse", &expanded_frame);
    ctrl.dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
    pump_messages_briefly();
    Sleep(90);
    snap_now("film_reverse_reopen_90ms");
    capture("cpp_notch_reopened");

    ctrl.dispatch(core::AppEvent{.type = core::EventType::SelectMode, .mode = core::PanelMode::Device});
    capture("cpp_notch_device_tab");

    ctrl.dispatch(core::AppEvent{.type = core::EventType::SelectMode, .mode = core::PanelMode::Music});
    set_hover(false);

    core::DeviceStatus hud_dev = ctrl.sm.state().device;
    hud_dev.audio_available = true;
    hud_dev.volume_pct = (hud_dev.volume_pct == 72) ? 64 : 72;
    hud_dev.muted = false;
    ctrl.dispatch(core::AppEvent{.type = core::EventType::RealDeviceUpdated, .device = hud_dev});
    capture("cpp_hud_volume");
    ctrl.sm.tick(ctrl.now_ms() + core::HUD_HOLD_MS + 10);
    ctrl.dispatch(core::AppEvent{.type = core::EventType::TickTimers});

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

std::string run_benchmark_suite(AppController& ctrl, const AppOptions& opts) {
    std::string out;
    platform::GpuUtilMonitor gpu_mon;
    const auto init_res = platform::query_process_resource_stats();
    const uint32_t hz = platform::display_refresh_hz(ctrl.hwnd);
    const double period_ms = 1000.0 / static_cast<double>(std::max(1u, hz));
    const auto dwm0 = platform::query_dwm_timing(ctrl.hwnd);
    SYSTEM_POWER_STATUS sps{};
    GetSystemPowerStatus(&sps);
    const char* power_src = (sps.ACLineStatus == 1) ? "AC" : (sps.ACLineStatus == 0) ? "Battery" : "Unknown";
    const int scale_pct = static_cast<int>(std::lround(core::scale_factor(ctrl.sm.state().config.scale) * 100.0f));
    const int dpi_pct = static_cast<int>(std::lround(ctrl.mon.dpi_scale * 100.0f));

    char hdr[640]{};
    snprintf(hdr, sizeof(hdr),
        "measurement_info hz=%u refresh_period_ms=%.2f dpi_pct=%d panel_scale_pct=%d power=%s logical_cpus=%u "
        "etw_status=unavailable(kernel_etw_requires_elevation_using_cpu_dispatch_dwm_flush_and_pixel_probe)\n"
        "initial_mem priv_ws_mb=%.2f(exact=%s) priv_commit_mb=%.2f total_ws_mb=%.2f shared_ws_mb=%.2f handles=%u threads=%u\n",
        hz,
        period_ms,
        dpi_pct,
        scale_pct,
        power_src,
        init_res.logical_cpus,
        init_res.mem.private_ws_mb, init_res.mem.private_ws_exact ? "true" : "false",
        init_res.mem.private_commit_mb,
        init_res.mem.total_ws_mb,
        init_res.mem.shared_ws_mb,
        init_res.handle_count,
        init_res.thread_count);
    out += hdr;

    if (!ctrl.sm.state().media.has_value()) {
        ctrl.dispatch(core::AppEvent{.type = core::EventType::ToggleSimulatedMedia});
        pump_messages_briefly();
    } else if (!ctrl.sm.state().media->playing) {
        ctrl.dispatch(core::AppEvent{.type = core::EventType::PlayPauseClicked});
        pump_messages_briefly();
    }

    // 1. Pixel-accurate Motion Choreography Probes for BOTH Notch & Capsule
    {
        const auto orig_shape = ctrl.sm.state().config.shape;
        const auto exp_notch_g = core::compute_geometry(
            core::OverlayShape::Notch, core::VisualState::Expanded, ctrl.sm.state().config.scale, ctrl.mon.work_area, ctrl.mon.dpi_scale);
        PixelRegionProbe probe;
        if (probe.init(ctrl.hwnd, ctrl.hinst, ctrl.mon.mon_rect, exp_notch_g)) {
            for (core::OverlayShape s : {core::OverlayShape::Notch, core::OverlayShape::Capsule}) {
                const char* sname = (s == core::OverlayShape::Notch) ? "notch" : "capsule";
                ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
                ctrl.dispatch(core::AppEvent{.type = core::EventType::SetShape, .shape = s});
                // Shape changes need dispatcher time before the first compact sample.
                const auto ready = std::chrono::steady_clock::now() + std::chrono::milliseconds(600);
                do {
                    pump_messages_briefly();
                    DwmFlush();
                } while (std::chrono::steady_clock::now() < ready);

                const auto trials = opts.motion_trials ? opts.motion_trials : std::max(1u, opts.benchmark_runs);
                for (uint32_t trial = 0; trial < trials; ++trial) {
                    const auto exp_m = measure_transition_curve(ctrl, probe, true, 520);
                    const auto col_m = measure_transition_curve(ctrl, probe, false, 450);

                    char mbuf[512]{};
                    snprintf(mbuf, sizeof(mbuf),
                        "motion_probe_%s dispatch_to_probe_ms=%.2f elapsed_periods=%.2f within_two_periods=%s "
                        "width_10_ms=%.2f width_50_ms=%.2f visual_expand_settle_ms=%.1f batch_expand_ms=%.1f expand_overshoot_pct=%.2f "
                        "visual_collapse_settle_ms=%.1f batch_collapse_ms=%.1f "
                        "span_w_px=%d->%d(peak=%d) span_h_px=%d->%d\n",
                        sname,
                        exp_m.first_visible_ms, exp_m.first_visible_ms / period_ms,
                        exp_m.first_visible_ms < 0 ? "unknown" : exp_m.first_visible_ms <= 2 * period_ms ? "yes" : "no",
                        exp_m.tenth_ms, exp_m.halfway_ms, exp_m.visual_settle_ms, exp_m.batch_complete_ms, exp_m.overshoot_pct,
                        col_m.visual_settle_ms, col_m.batch_complete_ms,
                        exp_m.start_w_px, exp_m.end_w_px, exp_m.peak_w_px,
                        exp_m.start_h_px, exp_m.end_h_px);
                    out += mbuf;
                }
            }
            ctrl.dispatch(core::AppEvent{.type = core::EventType::SetShape, .shape = orig_shape});
            Sleep(350);
            pump_messages_briefly();
        }
    }

    // 2. Fixed-delay reversals, rapid hover and reduced motion mid-flight.
    if (opts.reversal_test || opts.rapid_hover_test || opts.benchmark) {
        auto test_reversal_at_ms = [&](int wait_ms) -> bool {
            ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
            Sleep(420);
            pump_messages_briefly();
            ctrl.dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
            Sleep(static_cast<DWORD>(wait_ms));
            pump_messages_briefly();
            ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
            Sleep(60);
            pump_messages_briefly();
            ctrl.dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
            const bool expanded = (ctrl.sm.state().visual_state == core::VisualState::Expanded);
            Sleep(540);
            pump_messages_briefly();
            return expanded && ctrl.motion.is_settled(ctrl.now_ms(), 0.5f, 5.0f);
        };

        const auto rev_t0 = std::chrono::steady_clock::now();
        const uint64_t batches_before_rev = ctrl.compositor->anim_batch_count();
        const bool rev_90_ok = test_reversal_at_ms(90);
        const bool rev_180_ok = test_reversal_at_ms(180);
        const bool rev_270_ok = test_reversal_at_ms(270);
        const double rev_ms = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - rev_t0).count();
        const uint64_t rev_batches = ctrl.compositor->anim_batch_count() - batches_before_rev;

        // Rapid hover enter/leave (20 fast cycles within 40ms dwell -> must stay Expanded smoothly)
        bool rapid_ok = true;
        for (int i = 0; i < 20; ++i) {
            ctrl.dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = false});
            Sleep(15);
            ctrl.dispatch(core::AppEvent{.type = core::EventType::TickTimers});
            ctrl.dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
            if (ctrl.sm.state().visual_state != core::VisualState::Expanded) {
                rapid_ok = false;
            }
        }

        // Reduced motion mid-flight check: start collapse, turn reduced motion ON -> immediate snap
        ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
        Sleep(60);
        ctrl.dispatch(core::AppEvent{.type = core::EventType::SetReducedMotion, .flag = true});
        const bool rm_snapped = ctrl.sm.state().visual_state == core::VisualState::CompactMusic &&
            ctrl.motion.is_settled(ctrl.now_ms());
        ctrl.dispatch(core::AppEvent{.type = core::EventType::SetReducedMotion, .flag = false});

        char rbuf[420]{};
        snprintf(rbuf, sizeof(rbuf),
            "interaction_stress rev_90ms_ok=%s rev_180ms_ok=%s rev_270ms_ok=%s reversal_wall_ms=%.1f reversal_batches=%llu "
            "rapid_hover_dwell_ok=%s reduced_motion_midflight_snap=%s\n",
            rev_90_ok ? "true" : "false",
            rev_180_ok ? "true" : "false",
            rev_270_ok ? "true" : "false",
            rev_ms, static_cast<unsigned long long>(rev_batches),
            rapid_ok ? "true" : "false",
            rm_snapped ? "true" : "false");
        out += rbuf;
    }

    // 3. Multi-Run 50-Cycle Animation Workload (separating CPU dispatch, animation scheduling, DWM flush & presentation note)
    const uint32_t runs = std::max(1u, opts.benchmark_runs);
    const double slow_frame_thresh_ms = period_ms * 1.5;
    for (uint32_t run_idx = 1; run_idx <= runs; ++run_idx) {
        ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
        Sleep(400);
        pump_messages_briefly();

        // Matched control for DwmFlush stalls when no transition is running.
        std::vector<double> stationary;
        for (int i = 0; i < 50; ++i) {
            const auto t = std::chrono::steady_clock::now();
            DwmFlush();
            pump_messages_briefly();
            stationary.push_back(std::chrono::duration<double, std::milli>(
                std::chrono::steady_clock::now() - t).count());
        }
        std::sort(stationary.begin(), stationary.end());
        char control[160]{};
        snprintf(control, sizeof(control), "stationary_flush_%u samples=50 median_ms=%.3f p95_ms=%.3f max_ms=%.3f\n",
            run_idx, stationary[24], stationary[47], stationary.back());
        out += control;
        const auto dwm_start = platform::query_dwm_timing(ctrl.hwnd);
        const uint64_t commits_start = ctrl.compositor->commit_count();
        const uint64_t batches_start = ctrl.compositor->anim_batch_count();
        const auto res_start = platform::query_process_resource_stats();
        const auto anim_t0 = std::chrono::steady_clock::now();

        std::vector<double> vsync_ms;
        std::vector<double> dispatch_us;
        vsync_ms.reserve(50 * 24);
        dispatch_us.reserve(100);
        for (int i = 0; i < 50; ++i) {
            const auto d0 = std::chrono::steady_clock::now();
            ctrl.dispatch(core::AppEvent{.type = core::EventType::PointerHoverChanged, .flag = true});
            dispatch_us.push_back(std::chrono::duration<double, std::micro>(std::chrono::steady_clock::now() - d0).count());
            for (int f = 0; f < 14; ++f) {
                const auto s = std::chrono::steady_clock::now();
                DwmFlush();
                pump_messages_briefly();
                vsync_ms.push_back(std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - s).count());
            }
            const auto d1 = std::chrono::steady_clock::now();
            ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
            dispatch_us.push_back(std::chrono::duration<double, std::micro>(std::chrono::steady_clock::now() - d1).count());
            for (int f = 0; f < 10; ++f) {
                const auto s = std::chrono::steady_clock::now();
                DwmFlush();
                pump_messages_briefly();
                vsync_ms.push_back(std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - s).count());
            }
        }

        const double anim_wall_s = std::chrono::duration<double>(std::chrono::steady_clock::now() - anim_t0).count();
        const auto res_end = platform::query_process_resource_stats();
        const auto dwm_end = platform::query_dwm_timing(ctrl.hwnd);
        const auto gpu = gpu_mon.sample();
        const double anim_cpu_pct = static_cast<double>(res_end.cpu_100ns - res_start.cpu_100ns)
            / 1e5 / std::max(0.001, anim_wall_s) / static_cast<double>(res_end.logical_cpus);
        const uint64_t app_commits = ctrl.compositor->commit_count() - commits_start;
        const uint64_t app_batches = ctrl.compositor->anim_batch_count() - batches_start;

        uint64_t gt_1_5x_period = 0;
        for (double v : vsync_ms) {
            if (v > slow_frame_thresh_ms) ++gt_1_5x_period;
        }
        std::sort(vsync_ms.begin(), vsync_ms.end());
        std::sort(dispatch_us.begin(), dispatch_us.end());

        char gbuf[64]{};
        std::string gpu_str;
        if (gpu.available) {
            snprintf(gbuf, sizeof(gbuf), "%.3f", gpu.util_pct);
            gpu_str = gbuf;
        } else {
            gpu_str = "unavailable(" + gpu.reason + ")";
        }

        const uint64_t dwm_refresh_delta = (dwm_end.c_refresh >= dwm_start.c_refresh)
            ? (dwm_end.c_refresh - dwm_start.c_refresh) : 0ULL;
        const std::string dwm_stats_str = (dwm_refresh_delta > 10)
            ? [&]() {
                char dbuf[160]{};
                snprintf(dbuf, sizeof(dbuf), "c_refresh=%llu displayed=%llu missed=%llu dropped=%llu",
                    static_cast<unsigned long long>(dwm_refresh_delta),
                    static_cast<unsigned long long>(dwm_end.c_frames_displayed - dwm_start.c_frames_displayed),
                    static_cast<unsigned long long>(dwm_end.c_frames_missed - dwm_start.c_frames_missed),
                    static_cast<unsigned long long>(dwm_end.c_frames_dropped - dwm_start.c_frames_dropped));
                return std::string(dbuf);
            }()
            : std::string("unavailable(win11_dwm_timing_static_without_etw)");

        char run_buf[720]{};
        snprintf(run_buf, sizeof(run_buf),
            "run_%u cycles=50 app_commits=%llu app_anim_batches=%llu anim_cpu_pct=%.4f app_gpu_pct=%s "
            "cpu_dispatch_us(med=%.1f p95=%.1f max=%.1f) "
            "priv_ws_mb=%.2f priv_commit_mb=%.2f total_ws_mb=%.2f handles=%u threads=%u "
            "dwm_flush_ms(samples=%zu med=%.3f p95=%.3f p99=%.3f max=%.3f gt_1_5x_period=%llu) "
            "presentation_etw(%s)\n",
            run_idx,
            static_cast<unsigned long long>(app_commits),
            static_cast<unsigned long long>(app_batches),
            anim_cpu_pct,
            gpu_str.c_str(),
            pct_sorted(dispatch_us, 50), pct_sorted(dispatch_us, 95), pct_sorted(dispatch_us, 100),
            res_end.mem.private_ws_mb,
            res_end.mem.private_commit_mb,
            res_end.mem.total_ws_mb,
            res_end.handle_count,
            res_end.thread_count,
            vsync_ms.size(),
            pct_sorted(vsync_ms, 50), pct_sorted(vsync_ms, 95), pct_sorted(vsync_ms, 99), pct_sorted(vsync_ms, 100),
            static_cast<unsigned long long>(gt_1_5x_period),
            dwm_stats_str.c_str());
        out += run_buf;
    }

    // 4. Static Verification (both Active CompactMusic quiet wave & Paused Idle)
    {
        Sleep(950);
        pump_messages_briefly();

        auto measure_static = [&](const char* label, uint32_t secs) {
            const uint64_t commits_0 = ctrl.compositor->commit_count();
            const uint64_t batches_0 = ctrl.compositor->anim_batch_count();
            const uint64_t wakeups_0 = ctrl.msg_wakeups;
            const auto r0 = platform::query_process_resource_stats();
            const auto t0 = std::chrono::steady_clock::now();

            SetTimer(ctrl.hwnd, 99, std::clamp(secs, 1u, 3600u) * 1000u, nullptr);
            MSG msg{};
            while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
                ++ctrl.msg_wakeups;
                if (msg.message == WM_TIMER && msg.wParam == 99) {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            KillTimer(ctrl.hwnd, 99);

            const double wall_s = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
            const auto r1 = platform::query_process_resource_stats();
            const double cpu_pct = static_cast<double>(r1.cpu_100ns - r0.cpu_100ns)
                / 1e5 / std::max(0.001, wall_s) / static_cast<double>(r1.logical_cpus);
            char sbuf[320]{};
            snprintf(sbuf, sizeof(sbuf),
                "static_%s secs=%.2f extra_commits=%llu extra_batches=%llu msg_wakeups=%llu "
                "cpu_pct=%.4f priv_ws_mb=%.2f handles=%u\n",
                label,
                wall_s,
                static_cast<unsigned long long>(ctrl.compositor->commit_count() - commits_0),
                static_cast<unsigned long long>(ctrl.compositor->anim_batch_count() - batches_0),
                static_cast<unsigned long long>(ctrl.msg_wakeups - wakeups_0),
                cpu_pct,
                r1.mem.private_ws_mb,
                r1.handle_count);
            out += sbuf;
        };

        // CompactMusic stationary check (wait for any queued collapse batch / region timers from cycles to drain first)
        ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
        ctrl.settling_collapse = false;
        ctrl.sync_window_clip(false);
        Sleep(1100);
        pump_messages_briefly();
        measure_static("compact_music", std::max(5u, opts.static_secs / 2));

        // Pause media -> enters Idle state -> verify 0 extra commits
        if (ctrl.sm.state().media.has_value() && ctrl.sm.state().media->playing) {
            ctrl.dispatch(core::AppEvent{.type = core::EventType::PlayPauseClicked});
        }
        ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
        Sleep(950);
        pump_messages_briefly();
        measure_static("idle_paused", opts.static_secs);
    }

    // 5. Optional Warm-Up + 1 Hz Soak Idle Protocol (e.g. 2 min warm-up + 10 min idle)
    if (opts.idle_secs > 0) {
        if (ctrl.sm.state().media.has_value()) {
            ctrl.dispatch(core::AppEvent{.type = core::EventType::ClearMedia});
        }
        ctrl.dispatch(core::AppEvent{.type = core::EventType::EscapePressed});
        Sleep(450);
        pump_messages_briefly();

        auto run_idle_loop = [&](uint32_t duration_s, std::ofstream* csv_out) {
            if (duration_s == 0) return;
            uint32_t sec_idx = 0;
            double sum_priv_ws = 0.0, max_priv_ws = 0.0;
            uint32_t min_handles = UINT32_MAX, max_handles = 0;
            const auto loop_r0 = platform::query_process_resource_stats();
            const uint64_t loop_commits0 = ctrl.compositor->commit_count();
            const auto loop_t0 = std::chrono::steady_clock::now();
            auto last_sample_r = loop_r0;
            auto last_sample_t = loop_t0;
            uint64_t last_commits = loop_commits0;
            uint64_t last_wakeups = ctrl.msg_wakeups;

            SetTimer(ctrl.hwnd, 97, 1000, nullptr);
            MSG msg{};
            while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
                ++ctrl.msg_wakeups;
                if (msg.message == WM_TIMER && msg.wParam == 97) {
                    ++sec_idx;
                    const auto now_t = std::chrono::steady_clock::now();
                    const double dt_s = std::chrono::duration<double>(now_t - last_sample_t).count();
                    const auto r = platform::query_process_resource_stats();
                    const auto g = gpu_mon.sample();
                    const double step_cpu = static_cast<double>(r.cpu_100ns - last_sample_r.cpu_100ns)
                        / 1e5 / std::max(0.001, dt_s) / static_cast<double>(r.logical_cpus);
                    const uint64_t d_commits = ctrl.compositor->commit_count() - last_commits;
                    const uint64_t d_wakeups = ctrl.msg_wakeups - last_wakeups;

                    sum_priv_ws += r.mem.private_ws_mb;
                    max_priv_ws = std::max(max_priv_ws, r.mem.private_ws_mb);
                    min_handles = std::min(min_handles, r.handle_count);
                    max_handles = std::max(max_handles, r.handle_count);

                    if (csv_out && *csv_out) {
                        *csv_out << sec_idx << ","
                                 << r.mem.private_ws_mb << ","
                                 << r.mem.private_commit_mb << ","
                                 << r.mem.total_ws_mb << ","
                                 << r.handle_count << ","
                                 << r.thread_count << ","
                                 << step_cpu << ","
                                 << (g.available ? g.util_pct : -1.0) << ","
                                 << d_commits << ","
                                 << d_wakeups << "\n";
                    }
                    last_sample_r = r;
                    last_sample_t = now_t;
                    last_commits = ctrl.compositor->commit_count();
                    last_wakeups = ctrl.msg_wakeups;
                    if (sec_idx >= duration_s) {
                        break;
                    }
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            KillTimer(ctrl.hwnd, 97);

            if (csv_out) {
                const double total_s = std::chrono::duration<double>(std::chrono::steady_clock::now() - loop_t0).count();
                const auto end_r = platform::query_process_resource_stats();
                const double avg_cpu = static_cast<double>(end_r.cpu_100ns - loop_r0.cpu_100ns)
                    / 1e5 / std::max(0.001, total_s) / static_cast<double>(end_r.logical_cpus);
                char ibuf[420]{};
                snprintf(ibuf, sizeof(ibuf),
                    "idle_soak_summary secs=%u avg_priv_ws_mb=%.2f max_priv_ws_mb=%.2f "
                    "end_priv_commit_mb=%.2f handles_min=%u handles_max=%u handles_end=%u "
                    "threads_end=%u avg_cpu_pct=%.4f total_commits_delta=%llu\n",
                    sec_idx,
                    (sec_idx > 0) ? (sum_priv_ws / sec_idx) : 0.0,
                    max_priv_ws,
                    end_r.mem.private_commit_mb,
                    min_handles, max_handles, end_r.handle_count,
                    end_r.thread_count,
                    avg_cpu,
                    static_cast<unsigned long long>(ctrl.compositor->commit_count() - loop_commits0));
                out += ibuf;
            }
        };

        if (opts.warmup_secs > 0) {
            run_idle_loop(opts.warmup_secs, nullptr);
        }
        std::ofstream csv;
        if (!opts.perf_csv.empty()) {
            std::filesystem::create_directories(opts.perf_csv.parent_path());
            csv.open(opts.perf_csv, std::ios::binary | std::ios::trunc);
            csv << "second,private_ws_mib,private_commit_mib,total_ws_mib,handles,threads,cpu_pct,gpu_pct,commits_delta,wakeups_delta\n";
            run_idle_loop(opts.idle_secs, &csv);
        } else {
            // Unpolled passive idle window (no 1 Hz Toolhelp32/PDH harness self-polling overhead)
            const uint64_t commits_0 = ctrl.compositor->commit_count();
            const uint64_t wakeups_0 = ctrl.msg_wakeups;
            const auto r0 = platform::query_process_resource_stats();
            const auto t0 = std::chrono::steady_clock::now();
            SetTimer(ctrl.hwnd, 98, std::clamp(opts.idle_secs, 1u, 3600u) * 1000u, nullptr);
            MSG msg{};
            uint64_t pointer_commits = 0;
            uint64_t timer_commits = 0;
            uint64_t other_commits = 0;
            while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
                ++ctrl.msg_wakeups;
                if (msg.message == WM_TIMER && msg.wParam == 98) {
                    break;
                }
                const auto before = ctrl.compositor->commit_count();
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                const auto delta = ctrl.compositor->commit_count() - before;
                if (msg.message == WM_MOUSELEAVE || (msg.message >= WM_MOUSEFIRST && msg.message <= WM_MOUSELAST)) {
                    pointer_commits += delta;
                } else if (msg.message == WM_TIMER) {
                    timer_commits += delta;
                } else {
                    other_commits += delta;
                }
            }
            KillTimer(ctrl.hwnd, 98);
            const double wall_s = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
            const auto r1 = platform::query_process_resource_stats();
            const double avg_cpu = static_cast<double>(r1.cpu_100ns - r0.cpu_100ns)
                / 1e5 / std::max(0.001, wall_s) / static_cast<double>(r1.logical_cpus);
            char pbuf[320]{};
            snprintf(pbuf, sizeof(pbuf),
                "passive_idle_summary secs=%.2f avg_cpu_pct=%.4f priv_ws_mb=%.2f priv_commit_mb=%.2f total_ws_mb=%.2f "
                "handles=%u threads=%u msg_wakeups=%llu commits_delta=%llu\n",
                wall_s,
                avg_cpu,
                r1.mem.private_ws_mb,
                r1.mem.private_commit_mb,
                r1.mem.total_ws_mb,
                r1.handle_count,
                r1.thread_count,
                static_cast<unsigned long long>(ctrl.msg_wakeups - wakeups_0),
                static_cast<unsigned long long>(ctrl.compositor->commit_count() - commits_0));
            out += pbuf;
            snprintf(pbuf, sizeof(pbuf), "idle_dispatch_commits pointer=%llu timer=%llu other=%llu\n",
                static_cast<unsigned long long>(pointer_commits),
                static_cast<unsigned long long>(timer_commits),
                static_cast<unsigned long long>(other_commits));
            out += pbuf;
        }
    }

    (void)dwm0;
    return out;
}

} // namespace gogo::ui
