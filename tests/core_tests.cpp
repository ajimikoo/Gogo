#include "core/color.hpp"
#include "core/i18n.hpp"
#include "core/layout.hpp"
#include "core/model.hpp"
#include "core/state_machine.hpp"
#include "platform/settings_store.hpp"

#ifdef NDEBUG
#undef NDEBUG
#endif
#include <cassert>
#include <cmath>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <vector>

using namespace gogo::core;

namespace {

void test_shape_metrics_and_dpi_scaling() {
    WorkAreaDip wa{0.0f, 0.0f, 1920.0f, 1032.0f};
    const auto n_idle = compute_geometry(OverlayShape::Notch, VisualState::Idle, PanelScale::Standard, wa, 1.25f);
    assert(n_idle.visible);
    assert(std::abs(n_idle.metrics.width - 120.0f) < 0.01f);
    assert(std::abs(n_idle.metrics.height - 19.0f) < 0.01f);
    assert(std::abs(n_idle.metrics.shoulder - 6.0f) < 0.01f);
    assert(std::abs(n_idle.metrics.top_gap - 0.0f) < 0.01f);

    const auto c_idle = compute_geometry(OverlayShape::Capsule, VisualState::Idle, PanelScale::Standard, wa, 1.50f);
    assert(c_idle.visible);
    assert(std::abs(c_idle.metrics.width - 108.0f) < 0.01f);
    assert(std::abs(c_idle.metrics.height - 28.0f) < 0.01f);
    assert(std::abs(c_idle.metrics.top_gap - 8.0f) < 0.01f);
    assert(std::abs(c_idle.body_dip.center_x() - n_idle.body_dip.center_x()) < 0.01f);
    assert(std::abs(c_idle.surface_dip.width - n_idle.surface_dip.width) < 0.01f);
    assert(std::abs(c_idle.surface_dip.x - n_idle.surface_dip.x) < 0.01f);

    const auto large = compute_geometry(OverlayShape::Notch, VisualState::Expanded, PanelScale::Large, wa, 2.0f);
    assert(std::abs(large.metrics.width - 380.0f * 1.15f) < 0.1f);
    assert(large.body_px.width > 800);
}

void test_hide_when_idle_independence_gi01() {
    for (OverlayShape shape : {OverlayShape::Notch, OverlayShape::Capsule}) {
        AppState init{};
        init.config.shape = shape;
        init.config.hide_when_idle = false;
        init.media.reset();

        StateMachine sm(init);
        assert(sm.state().visual_state == VisualState::Idle);

        auto fx = sm.handle_event(AppEvent{.type = EventType::SetHideWhenIdle, .flag = true}, 10);
        assert(fx.visual_changed);
        assert(sm.state().visual_state == VisualState::Hidden);
        assert(sm.state().config.shape == shape);

        // Starting music surfaces the chosen shape even when hide_when_idle is on
        fx = sm.handle_event(AppEvent{.type = EventType::ToggleSimulatedMedia}, 20);
        assert(fx.visual_changed);
        assert(sm.state().visual_state == VisualState::CompactMusic);
        assert(sm.state().config.shape == shape);
    }
}

void test_contour_hit_testing_and_concave_shoulders() {
    WorkAreaDip wa{0.0f, 0.0f, 1920.0f, 1032.0f};
    const auto g = compute_geometry(OverlayShape::Notch, VisualState::CompactMusic, PanelScale::Standard, wa, 1.25f);

    // Center of body must hit
    assert(hit_test_local_dip(g, g.local_body.center_x(), g.local_body.center_y()) == HitZone::Body);

    // Transparent concave corner cutout at shoulder outer bottom-left (x-8, y+8) must pass through
    assert(!point_in_surface_contour(g, g.local_body.x - 8.0f, g.local_body.y + 8.0f));
    assert(hit_test_local_dip(g, g.local_body.x - 8.0f, g.local_body.y + 8.0f) == HitZone::Outside);

    // Near top-inner fillet (x-1, y+0.5) is inside filled ear
    assert(point_in_surface_contour(g, g.local_body.x - 1.0f, g.local_body.y + 0.5f));

    // Margin below body must pass through
    assert(!point_in_surface_contour(g, g.local_body.center_x(), g.local_body.bottom() + 4.0f));

    // Expanded Music control rects >= 32 DIP target check
    const auto exp = compute_geometry(OverlayShape::Notch, VisualState::Expanded, PanelScale::Standard, wa, 1.0f);
    assert(exp.metrics.shoulder == 20.0f && exp.metrics.corner_radius == 36.0f);
    for (const auto visual : {VisualState::Idle, VisualState::CompactMusic, VisualState::Expanded}) {
        for (const auto scale : {PanelScale::Small, PanelScale::Standard, PanelScale::Large}) {
            const auto shape = compute_geometry(OverlayShape::Notch, visual, scale, wa, 1.25f);
            const auto& b = shape.local_body;
            const float shoulder = shape.metrics.shoulder;
            const float radius = shape.metrics.corner_radius;
            assert(shoulder + radius < b.height);
            for (float sign : {-1.f, 1.f}) {
                auto hit = [&](float dx, float y) {
                    return point_in_surface_contour(shape, b.center_x() + sign * (b.width / 2 + dx), y);
                };
                assert(hit(shoulder * .1f, shoulder * .1f));
                assert(!hit(shoulder * .75f, shoulder * .75f));
                assert(!hit(-radius * .1f, b.bottom() - radius * .1f));
                assert(hit(-radius * .5f, b.bottom() - radius * .5f));
            }
        }
    }
    assert(exp.play_hit.width >= MIN_BUTTON_TARGET_DIP && exp.play_hit.height >= MIN_BUTTON_TARGET_DIP);
    assert(exp.tab_music.height >= MIN_BUTTON_TARGET_DIP);
    assert(hit_test_local_dip(exp, exp.play_hit.center_x(), exp.play_hit.center_y()) == HitZone::PlayPause);
    assert(hit_test_local_dip(exp, exp.tab_time.center_x(), exp.tab_time.center_y()) == HitZone::TabTime);
}

void test_state_machine_hover_dwell_fullscreen_and_escape() {
    AppState init{};
    init.media = simulated_playlist()[0];
    StateMachine sm(init);
    assert(sm.state().visual_state == VisualState::CompactMusic);

    // Hover opens immediately without stealing focus
    auto fx = sm.handle_event(AppEvent{.type = EventType::PointerHoverChanged, .flag = true}, 100);
    assert(fx.visual_changed && !fx.take_focus);
    assert(sm.state().visual_state == VisualState::Expanded);

    // Leave schedules 80ms deadline; re-entering at +40ms cancels close
    sm.handle_event(AppEvent{.type = EventType::PointerHoverChanged, .flag = false}, 200);
    assert(sm.next_deadline_ms().has_value());
    assert(*sm.next_deadline_ms() == 280);

    sm.handle_event(AppEvent{.type = EventType::PointerHoverChanged, .flag = true}, 240);
    assert(!sm.next_deadline_ms().has_value());
    sm.tick(300);
    assert(sm.state().visual_state == VisualState::Expanded);

    // Leave again and wait past 80ms closes to CompactMusic
    sm.handle_event(AppEvent{.type = EventType::PointerHoverChanged, .flag = false}, 400);
    sm.tick(479);
    assert(sm.state().visual_state == VisualState::Expanded);
    fx = sm.tick(480);
    assert(fx.visual_changed);
    assert(sm.state().visual_state == VisualState::CompactMusic);

    // Fullscreen overrides everything
    fx = sm.handle_event(AppEvent{.type = EventType::FullscreenChanged, .flag = true}, 500);
    assert(fx.visual_changed && sm.state().visual_state == VisualState::Hidden);
    fx = sm.handle_event(AppEvent{.type = EventType::FullscreenChanged, .flag = false}, 600);
    assert(fx.visual_changed && sm.state().visual_state == VisualState::CompactMusic);

    // Keyboard summon + Escape restores previous foreground focus
    fx = sm.handle_event(AppEvent{.type = EventType::SummonFromKeyboard}, 700);
    assert(fx.take_focus && sm.state().visual_state == VisualState::Expanded);
    fx = sm.handle_event(AppEvent{.type = EventType::EscapePressed}, 750);
    assert(fx.restore_previous_focus && sm.state().visual_state == VisualState::CompactMusic);
}

void test_adaptive_accent_contrast_and_i18n() {
    // Pure white or black or empty pixels fall back cleanly to #05CEEC
    std::vector<uint8_t> white(16, 255);
    assert(extract_adaptive_accent(white) == FALLBACK_ACCENT);
    std::vector<uint8_t> empty;
    assert(extract_adaptive_accent(empty) == FALLBACK_ACCENT);

    // Vibrant blue pixels pass >= 4.5:1 on #000000 and >= 3.0:1 on #0B0D12
    std::vector<uint8_t> blue = {0x00, 0x6C, 0xFF, 0xFF, 0x20, 0x80, 0xFF, 0xFF};
    const Rgb accent = extract_adaptive_accent(blue);
    assert(contrast_ratio(accent, SURFACE_BLACK) >= 4.5f);
    assert(contrast_ratio(accent, DARK_GLYPH) >= 3.0f);

    assert(std::wstring(ui_strings(Language::Id).tab_music) == L"Musik");
    assert(std::wstring(ui_strings(Language::En).tab_music) == L"Music");
}

void test_m2_hud_priority_sessions_and_capabilities() {
    AppState init{};
    init.config.hide_when_idle = true;
    StateMachine sm(init);
    assert(sm.state().visual_state == VisualState::Hidden);

    // Volume HUD surfaces even when hide_when_idle is on, holds 1400ms, then returns Hidden
    DeviceStatus dev{};
    dev.audio_available = true;
    dev.volume_pct = 45;
    auto fx = sm.handle_event(AppEvent{.type = EventType::RealDeviceUpdated, .device = dev}, 1000);
    assert(fx.visual_changed);
    assert(sm.state().visual_state == VisualState::Hud);
    assert(sm.state().hud.has_value() && sm.state().hud->value_pct == 45);
    assert(*sm.next_deadline_ms() == 1000 + HUD_HOLD_MS);

    sm.tick(1000 + HUD_HOLD_MS - 1);
    assert(sm.state().visual_state == VisualState::Hud);
    fx = sm.tick(1000 + HUD_HOLD_MS);
    assert(fx.visual_changed && sm.state().visual_state == VisualState::Hidden);

    // Fullscreen discards active HUD
    dev.volume_pct = 60;
    sm.handle_event(AppEvent{.type = EventType::RealDeviceUpdated, .device = dev}, 3000);
    assert(sm.state().visual_state == VisualState::Hud);
    sm.handle_event(AppEvent{.type = EventType::FullscreenChanged, .flag = true}, 3100);
    assert(sm.state().visual_state == VisualState::Hidden);
    sm.handle_event(AppEvent{.type = EventType::FullscreenChanged, .flag = false}, 3200);
    assert(sm.state().visual_state == VisualState::Hidden);

    // Real GSMTC multi-session & capability gating (live stream cannot seek)
    MediaTrack live{};
    live.simulated = false;
    live.playing = true;
    live.session_id = L"spotify.exe";
    live.source_app = L"Spotify";
    live.title = L"Radio Stream";
    live.artist = L"Live";
    live.duration_sec = 0;
    live.can_seek = false;
    live.can_next = false;

    std::vector<MediaSessionInfo> sessions = {
        {L"spotify.exe", L"Spotify", L"Radio Stream", L"Live", true},
        {L"chrome.exe", L"Chrome", L"Video", L"Author", false},
    };
    fx = sm.handle_event(AppEvent{
        .type = EventType::RealMediaUpdated,
        .real_media = live,
        .real_sessions = sessions,
    }, 4000);
    assert(sm.state().visual_state == VisualState::CompactMusic);

    // Attempting SeekRatio on live non-seekable track emits no RemoteCmd
    fx = sm.handle_event(AppEvent{.type = EventType::SeekRatio, .ratio = 0.5f}, 4100);
    assert(fx.remote_cmd == AppEffects::RemoteCmd::None);

    // Two-phase GSMTC thumbnail arrival (same title/artist/size/fallback accent, different cover_hash) still triggers track_changed
    live.cover_w = 2;
    live.cover_h = 2;
    live.cover_bgra = std::vector<uint8_t>(16, 0x20);
    live.cover_hash = 101;
    live.accent = FALLBACK_ACCENT;
    sm.handle_event(AppEvent{.type = EventType::RealMediaUpdated, .real_media = live, .real_sessions = sessions}, 4120);
    live.cover_bgra = std::vector<uint8_t>(16, 0xA0);
    live.cover_hash = 202;
    fx = sm.handle_event(AppEvent{.type = EventType::RealMediaUpdated, .real_media = live, .real_sessions = sessions}, 4140);
    assert(fx.track_changed);

    // Cycling session switches preferred session cleanly
    fx = sm.handle_event(AppEvent{.type = EventType::CycleMediaSession}, 4200);
    assert(fx.track_changed);
    assert(*sm.state().selected_session_id == L"chrome.exe");

    // HUD must never interrupt open Expanded panel
    sm.handle_event(AppEvent{.type = EventType::SummonFromKeyboard}, 4300);
    assert(sm.state().visual_state == VisualState::Expanded);
    dev.volume_pct = 82;
    sm.handle_event(AppEvent{.type = EventType::RealDeviceUpdated, .device = dev}, 4400);
    assert(sm.state().visual_state == VisualState::Expanded);
    assert(!sm.state().hud.has_value());
    assert(sm.state().device.volume_pct == 82);

    // Clearing real GSMTC sessions restores Idle/Hidden
    sm.handle_event(AppEvent{.type = EventType::EscapePressed}, 4500);
    fx = sm.handle_event(AppEvent{.type = EventType::RealMediaUpdated}, 4600);
    assert(!sm.state().media.has_value());
    assert(sm.state().visual_state == VisualState::Hidden);
}

void test_m1_settings_persistence_roundtrip() {
    const auto tmp = std::filesystem::temp_directory_path() / L"gogoisland_test_settings.json";
    std::error_code ec;
    std::filesystem::remove(tmp, ec);

    AppConfig src{};
    src.shape = OverlayShape::Capsule;
    src.scale = PanelScale::Large;
    src.hide_when_idle = true;
    src.language = Language::En;
    src.reduced_motion = true;
    src.monitor_device = L"\\\\.\\DISPLAY2";
    src.hud_volume_enabled = false;
    src.hud_brightness_enabled = false;
    StateMachine sm(AppState{});
    assert(sm.state().config.show_mascot);
    const auto toggle = sm.handle_event(AppEvent{.type = EventType::SetShowMascot, .flag = false}, 10);
    assert(toggle.clock_changed && toggle.save_config && !sm.state().config.show_mascot);
    src.show_mascot = false;
    src.show_battery = false;
    src.hotkey_enabled = true;
    src.first_run_hint_shown = true;

    assert(gogo::platform::save_config_to_path(tmp, src));
    const AppConfig loaded = gogo::platform::load_config_from_path(tmp, AppConfig{});
    assert(loaded.shape == OverlayShape::Capsule);
    assert(loaded.scale == PanelScale::Large);
    assert(loaded.hide_when_idle);
    assert(loaded.language == Language::En);
    assert(loaded.reduced_motion);
    assert(loaded.monitor_device == L"\\\\.\\DISPLAY2");
    assert(!loaded.hud_volume_enabled);
    assert(!loaded.hud_brightness_enabled);
    assert(!loaded.show_mascot);
    assert(!loaded.show_battery);
    assert(loaded.hotkey_enabled);
    assert(loaded.first_run_hint_shown);

    // Corrupt file recovers safely to fallback defaults
    {
        std::ofstream bad(tmp, std::ios::binary | std::ios::trunc);
        bad << "not valid json";
    }
    const AppConfig recovered = gogo::platform::load_config_from_path(tmp, AppConfig{});
    assert(recovered.shape == OverlayShape::Notch);
    assert(!recovered.hotkey_enabled);
    std::filesystem::remove(tmp, ec);

    // AsyncSettingsWriter coalesces bursts & flushes atomically on stop
    {
        gogo::platform::AsyncSettingsWriter writer(tmp, std::chrono::milliseconds(80));
        AppConfig a{};
        a.shape = OverlayShape::Capsule;
        writer.request_save(a);
        a.shape = OverlayShape::Notch;
        a.hide_when_idle = true;
        a.scale = PanelScale::Large;
        writer.request_save(a);
        writer.flush_and_stop();
    }
    const AppConfig async_loaded = gogo::platform::load_config_from_path(tmp, AppConfig{});
    assert(async_loaded.shape == OverlayShape::Notch);
    assert(async_loaded.hide_when_idle);
    assert(async_loaded.scale == PanelScale::Large);
    std::filesystem::remove(tmp, ec);
}

void test_playback_projection_paused_idle_power_and_reduced_motion() {
    AppState init{};
    MediaTrack t = simulated_playlist()[0];
    t.playing = true;
    t.position_sec = 30;
    t.anchor_position_sec = 30;
    t.anchor_mono_ms = 1000;
    init.media = t;
    StateMachine sm(init);
    assert(sm.state().visual_state == VisualState::CompactMusic);

    // Monotonic projection projects elapsed seconds without needing 1s Compact ticks
    assert(project_position_sec(*sm.state().media, 1000) == 30);
    assert(project_position_sec(*sm.state().media, 13499) == 42);

    // Opening panel projects current second immediately on entry
    auto fx = sm.handle_event(AppEvent{.type = EventType::PointerHoverChanged, .flag = true}, 16000);
    assert(sm.state().visual_state == VisualState::Expanded);
    assert(sm.state().media->position_sec == 45);

    // Pausing stays Expanded while open, freezes projection, and transitions to Idle when closed (PRD.md)
    fx = sm.handle_event(AppEvent{.type = EventType::PlayPauseClicked}, 16000);
    assert(!sm.state().media->playing);
    assert(sm.state().visual_state == VisualState::Expanded);
    assert(project_position_sec(*sm.state().media, 25000) == 45);
    fx = sm.handle_event(AppEvent{.type = EventType::EscapePressed}, 25000);
    assert(fx.visual_changed);
    assert(sm.state().visual_state == VisualState::Idle);

    // Paused + hide_when_idle -> Hidden
    fx = sm.handle_event(AppEvent{.type = EventType::SetHideWhenIdle, .flag = true}, 25100);
    assert(sm.state().visual_state == VisualState::Hidden);

    // Resume playing -> CompactMusic; SessionLock & ScreenOff suppress to Hidden cleanly
    fx = sm.handle_event(AppEvent{.type = EventType::PlayPauseClicked}, 26000);
    assert(sm.state().visual_state == VisualState::CompactMusic);
    fx = sm.handle_event(AppEvent{.type = EventType::SessionLockChanged, .flag = true}, 27000);
    assert(fx.visual_changed && sm.state().visual_state == VisualState::Hidden);
    fx = sm.handle_event(AppEvent{.type = EventType::SessionLockChanged, .flag = false}, 28000);
    assert(fx.visual_changed && sm.state().visual_state == VisualState::CompactMusic);

    fx = sm.handle_event(AppEvent{.type = EventType::ScreenOffChanged, .flag = true}, 29000);
    assert(fx.visual_changed && sm.state().visual_state == VisualState::Hidden);
    fx = sm.handle_event(AppEvent{.type = EventType::ScreenOffChanged, .flag = false}, 30000);
    assert(fx.visual_changed && sm.state().visual_state == VisualState::CompactMusic);

    // System/User Reduced Motion change triggers immediate visual snap
    fx = sm.handle_event(AppEvent{.type = EventType::SetSystemReducedMotion, .flag = true}, 31000);
    assert(fx.immediate && fx.visual_changed && sm.state().effective_reduced_motion());
    fx = sm.handle_event(AppEvent{.type = EventType::SetSystemReducedMotion, .flag = false}, 32000);
    assert(fx.immediate && fx.visual_changed && !sm.state().effective_reduced_motion());
}

} // namespace

int main() {
    test_shape_metrics_and_dpi_scaling();
    test_hide_when_idle_independence_gi01();
    test_contour_hit_testing_and_concave_shoulders();
    test_state_machine_hover_dwell_fullscreen_and_escape();
    test_adaptive_accent_contrast_and_i18n();
    test_m2_hud_priority_sessions_and_capabilities();
    test_m1_settings_persistence_roundtrip();
    test_playback_projection_paused_idle_power_and_reduced_motion();
    std::cout << "All gogoisland_core_tests passed (8/8).\n";
    return 0;
}
