#include "core/color.hpp"
#include "core/i18n.hpp"
#include "core/layout.hpp"
#include "core/model.hpp"
#include "core/motion.hpp"
#include "core/state_machine.hpp"
#include "platform/lyrics_bridge.hpp"
#include "platform/settings_store.hpp"

#ifdef NDEBUG
#undef NDEBUG
#endif
#include <atomic>
#include <cassert>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <mutex>
#include <vector>

using namespace gogo::core;

namespace {

void test_shape_metrics_and_dpi_scaling() {
    WorkAreaDip wa{0.0f, 0.0f, 1920.0f, 1032.0f};
    const auto n_idle = compute_geometry(OverlayShape::Notch, VisualState::Idle, PanelScale::Standard, wa, 1.25f);
    assert(n_idle.visible);
    assert(std::abs(n_idle.metrics.width - 120.0f) < 0.01f);
    assert(std::abs(n_idle.metrics.height - 30.0f) < 0.01f);
    assert(std::abs(n_idle.metrics.corner_radius - 11.0f) < 0.01f);
    assert(std::abs(n_idle.metrics.shoulder - 10.0f) < 0.01f);
    assert(std::abs(n_idle.metrics.top_gap - 0.0f) < 0.01f);

    const auto c_idle = compute_geometry(OverlayShape::Capsule, VisualState::Idle, PanelScale::Standard, wa, 1.50f);
    assert(c_idle.visible);
    assert(std::abs(c_idle.metrics.width - 120.0f) < 0.01f);
    assert(std::abs(c_idle.metrics.height - 30.0f) < 0.01f);
    assert(std::abs(c_idle.metrics.corner_radius - 15.0f) < 0.01f);
    assert(std::abs(c_idle.metrics.top_gap - 10.0f) < 0.01f);
    assert(std::abs(c_idle.body_dip.center_x() - n_idle.body_dip.center_x()) < 0.01f);
    assert(std::abs(c_idle.surface_dip.width - n_idle.surface_dip.width) < 0.01f);
    assert(std::abs(c_idle.surface_dip.x - n_idle.surface_dip.x) < 0.01f);

    const auto large = compute_geometry(OverlayShape::Notch, VisualState::Expanded, PanelScale::Large, wa, 2.0f);
    assert(std::abs(large.metrics.width - 392.0f * 1.15f) < 0.1f);
    assert(large.body_px.width > 900);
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
    assert(exp.metrics.shoulder == 16.0f && exp.metrics.corner_radius == 28.0f);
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
    assert(exp.header_mode_hit.height >= MIN_BUTTON_TARGET_DIP);
    assert(hit_test_local_dip(exp, exp.play_hit.center_x(), exp.play_hit.center_y()) == HitZone::PlayPause);
    assert(hit_test_local_dip(exp, exp.header_mode_hit.center_x(), exp.header_mode_hit.center_y()) == HitZone::HeaderMode);
    assert(hit_test_local_dip(exp, exp.header_pin_hit.center_x(), exp.header_pin_hit.center_y()) == HitZone::HeaderPin);
    assert(hit_test_local_dip(exp, exp.header_settings_hit.center_x(), exp.header_settings_hit.center_y()) == HitZone::HeaderSettings);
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
    src.lyrics_enabled = true;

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
    assert(loaded.lyrics_enabled);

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

void test_music_lyrics_inline_volume_and_session_arrows() {
    // 1. LRC parser: timestamps, multi-tag lines, sorting, empty tag skip
    const std::wstring sample_lrc =
        L"[00:12.50]Second line\n"
        L"[00:05.00][00:25.125]Repeated hook\n"
        L"[00:18.00]\n";
    const auto parsed = parse_lrc_text(sample_lrc);
    assert(parsed.size() == 4);
    assert(parsed[0].time_ms == 5000 && parsed[0].text == L"Repeated hook");
    assert(parsed[1].time_ms == 12500 && parsed[1].text == L"Second line");
    assert(parsed[2].time_ms == 18000 && parsed[2].text == L"\x266A");
    assert(parsed[3].time_ms == 25125 && parsed[3].text == L"Repeated hook");

    // 2. Geometry & hit testing for Lyrics button, Volume button, inline volume row, and 2-session arrows
    const WorkAreaDip wa{0.0f, 0.0f, 1920.0f, 1040.0f};
    const auto base_exp = compute_geometry(OverlayShape::Notch, VisualState::Expanded, PanelScale::Standard, wa, 1.0f, false, PanelTab::Music, true, false, false);
    const auto multi_exp = compute_geometry(OverlayShape::Notch, VisualState::Expanded, PanelScale::Standard, wa, 1.0f, false, PanelTab::Music, true, false, true);
    const auto lyric_exp = compute_geometry(OverlayShape::Notch, VisualState::Expanded, PanelScale::Standard, wa, 1.0f, true, PanelTab::Music, true, false, true);
    assert(std::abs(base_exp.local_body.height - 182.0f) < 0.01f);
    assert(std::abs(base_exp.local_body.width - 392.0f) < 0.01f);
    assert(std::abs(lyric_exp.local_body.height - 244.0f) < 0.01f);
    assert(std::abs(lyric_exp.local_body.width - 392.0f) < 0.01f);

    // Without 2+ sessions, arrow rects are empty and hit testing returns Body; with 2+ sessions, hit SessionPrev/SessionNext
    assert(base_exp.session_prev_hit.width == 0.0f && base_exp.session_next_hit.width == 0.0f);
    assert(hit_test_local_dip(base_exp, multi_exp.session_prev_hit.center_x(), multi_exp.session_prev_hit.center_y(), PanelTab::Music, false, false) == HitZone::Body);
    assert(hit_test_local_dip(multi_exp, multi_exp.session_prev_hit.center_x(), multi_exp.session_prev_hit.center_y(), PanelTab::Music, true, false) == HitZone::SessionPrev);
    assert(hit_test_local_dip(multi_exp, multi_exp.session_next_hit.center_x(), multi_exp.session_next_hit.center_y(), PanelTab::Music, true, false) == HitZone::SessionNext);
    assert(hit_test_local_dip(base_exp, base_exp.lyric_hit.center_x(), base_exp.lyric_hit.center_y(), PanelTab::Music, false, false) == HitZone::MusicLyric);
    assert(hit_test_local_dip(base_exp, base_exp.music_vol_hit.center_x(), base_exp.music_vol_hit.center_y(), PanelTab::Music, false, false) == HitZone::MusicVolume);
    assert(hit_test_local_dip(base_exp, base_exp.seek_hit.center_x(), base_exp.seek_hit.center_y(), PanelTab::Music, false, false) == HitZone::SeekBar);
    assert(hit_test_local_dip(base_exp, base_exp.music_vol_track_hit.center_x(), base_exp.music_vol_track_hit.center_y(), PanelTab::Music, false, true) == HitZone::MusicVolumeTrack);
    assert(hit_test_local_dip(base_exp, base_exp.music_vol_mute_hit.center_x(), base_exp.music_vol_mute_hit.center_y(), PanelTab::Music, false, true) == HitZone::DeviceMute);

    // 3. Opt-in lyrics toggle, simulated lyrics progression, stale track_key guard, inline volume auto-close, SessionPrev/Next
    AppState init{};
    MediaTrack sim = simulated_playlist()[0];
    sim.playing = true;
    sim.position_sec = 0;
    sim.anchor_position_sec = 0;
    sim.anchor_mono_ms = 100;
    init.media = sim;
    init.sessions = {
        {L"spotify.exe", L"Spotify", sim.title, sim.artist, true},
        {L"youtube.exe", L"YouTube", L"Clip", L"Channel", false},
    };
    init.selected_session_id = L"spotify.exe";
    StateMachine sm(init);
    assert(!sm.state().config.lyrics_enabled);

    sm.handle_event(AppEvent{.type = EventType::SummonFromKeyboard}, 100);
    auto fx = sm.handle_event(AppEvent{.type = EventType::ToggleLyricsClicked}, 200);
    assert(sm.state().config.lyrics_enabled);
    assert(fx.save_config && fx.lyrics_changed && fx.visual_changed);
    assert(sm.state().lyrics.status == LyricsStatus::Simulated);
    assert(sm.state().active_lyric_idx == 0);

    // Stale external lyrics with mismatched track_key are rejected
    LyricsState stale{};
    stale.status = LyricsStatus::Synced;
    stale.track_key = L"other|song";
    stale.lines = {{0, L"Wrong track"}};
    fx = sm.handle_event(AppEvent{.type = EventType::LyricsUpdated, .lyrics = stale}, 250);
    assert(!fx.lyrics_changed);

    // Advancing clock + LyricTick selects later line
    fx = sm.handle_event(AppEvent{.type = EventType::LyricTick}, 70000);
    assert(fx.lyrics_changed && sm.state().active_lyric_idx >= 1);

    // Inline music volume toggle opens slider and resets cleanly on panel collapse
    fx = sm.handle_event(AppEvent{.type = EventType::ToggleMusicVolumeClicked}, 70100);
    assert(fx.device_changed && sm.state().music_volume_open);
    sm.handle_event(AppEvent{.type = EventType::SessionNextClicked}, 70200);
    assert(*sm.state().selected_session_id == L"youtube.exe");
    sm.handle_event(AppEvent{.type = EventType::SessionPrevClicked}, 70300);
    assert(*sm.state().selected_session_id == L"spotify.exe");
    sm.handle_event(AppEvent{.type = EventType::EscapePressed}, 70400);
    assert(!sm.state().music_volume_open);
}

void test_selat05_sprint01_geometry_matrix_and_symmetry() {
    auto rects_overlap = [](const RectDip& a, const RectDip& b) {
        return a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y;
    };

    const WorkAreaDip monitors[] = {
        {0.0f, 0.0f, 1920.0f, 1032.0f},     // Primary 1080p
        {-1920.0f, -120.0f, 1280.0f, 760.0f}, // Negative origin left/above monitor
        {0.0f, 0.0f, 460.0f, 680.0f},       // Narrow work area
    };

    for (const auto& wa : monitors) {
        for (float dpi : {1.0f, 1.25f, 1.50f, 2.0f}) {
            for (PanelScale scale : {PanelScale::Small, PanelScale::Standard, PanelScale::Large}) {
                const float f = scale_factor(scale);
                const bool is_wide_desktop = (wa.width >= 720.0f);

                const auto n_idle = compute_geometry(OverlayShape::Notch, VisualState::Idle, scale, wa, dpi);
                const auto c_idle = compute_geometry(OverlayShape::Capsule, VisualState::Idle, scale, wa, dpi);
                const auto n_comp = compute_geometry(OverlayShape::Notch, VisualState::CompactMusic, scale, wa, dpi);
                const auto c_comp = compute_geometry(OverlayShape::Capsule, VisualState::CompactMusic, scale, wa, dpi);
                const auto n_exp = compute_geometry(OverlayShape::Notch, VisualState::Expanded, scale, wa, dpi);
                const auto c_exp = compute_geometry(OverlayShape::Capsule, VisualState::Expanded, scale, wa, dpi);

                if (is_wide_desktop) {
                    assert(std::abs(n_comp.metrics.width - 192.0f * f) < 0.05f);
                    assert(std::abs(n_comp.metrics.height - 30.0f * f) < 0.05f);
                    assert(std::abs(c_comp.metrics.width - 192.0f * f) < 0.05f);
                    assert(std::abs(c_comp.metrics.corner_radius - 15.0f * f) < 0.05f);
                    assert(std::abs(c_comp.cover_radius - 9.0f * f) < 0.01f);
                    assert(std::abs(c_comp.cover_x - c_comp.local_body.x - 10.0f * f) < 0.01f);
                    assert(std::abs(n_exp.metrics.width - 392.0f * f) < 0.05f);
                    assert(std::abs(n_exp.metrics.height - 182.0f * f) < 0.05f);
                    assert(std::abs(c_exp.metrics.width - 392.0f * f) < 0.05f);
                    assert(std::abs(c_exp.metrics.height - 182.0f * f) < 0.05f);
                    assert(std::abs(c_exp.metrics.corner_radius - 28.0f * f) < 0.05f);
                    assert(std::abs(c_exp.metrics.top_gap - 10.0f) < 0.05f);
                }

                for (const auto& compact : {n_comp, c_comp}) {
                    const auto& idle = compact.shape == OverlayShape::Notch ? n_idle : c_idle;
                    const float left = compact.cover_x - compact.local_body.x;
                    const float right = compact.local_body.right() - compact.compact_wave_x - WAVE_WIDTH_DIP;
                    assert(std::abs(left - right) < 0.01f);
                    ShellMotionModel transition;
                    transition.snap_to(idle.metrics, idle.shape, true, 0);
                    for (const auto& goal : {compact, idle}) {
                        const uint64_t start = goal.state == VisualState::Idle ? 500 : 0;
                        transition.retarget(goal.metrics, goal.shape, true, false, true, false, false, start);
                        for (uint64_t dt = 0; dt <= 500; dt += 10) {
                            const auto frame = transition.sample(start + dt);
                            assert(frame.height == idle.metrics.height);
                            assert(frame.corner_radius == idle.metrics.corner_radius);
                            assert(frame.shoulder == idle.metrics.shoulder);
                            assert(frame.top_gap == idle.metrics.top_gap);
                        }
                        assert(std::abs(transition.sample(start + 500).width - goal.metrics.width) < 0.1f);
                    }
                }
                for (const auto& g : {n_idle, c_idle, n_comp, c_comp, n_exp, c_exp}) {
                    // Host surface always contains visual body + Notch shoulders inside work area
                    assert(g.local_body.x >= g.metrics.shoulder - 0.01f);
                    assert(g.local_body.right() + g.metrics.shoulder <= g.surface_dip.width + 0.01f);
                    assert(g.local_body.bottom() <= g.surface_dip.height + 0.01f);
                    // Center X remains aligned across states
                    assert(std::abs(g.body_dip.center_x() - n_idle.body_dip.center_x()) < 0.1f);
                    // Physical pixel L/R padding within <= 1 px symmetry
                    const int left_gap_px = g.body_px.x - g.surface_px.x;
                    const int right_gap_px = g.surface_px.right() - g.body_px.right();
                    assert(std::abs(left_gap_px - right_gap_px) <= 1);
                    // Respects negative origin work_area bounds cleanly
                    assert(g.body_dip.x >= wa.x + SCREEN_MARGIN_DIP - 0.1f);
                    assert(g.body_dip.right() <= wa.x + wa.width - SCREEN_MARGIN_DIP + 0.1f);
                }

                // Minimum 32x32 DIP interactive targets across ALL scales & monitors, zero overlap
                for (const OverlayShape shape : {OverlayShape::Notch, OverlayShape::Capsule}) {
                    const auto exp_multi = compute_geometry(shape, VisualState::Expanded, scale, wa, dpi, false, PanelTab::Music, true, false, true);
                    const auto exp_wide = compute_geometry(shape, VisualState::Expanded, scale, wa, dpi, true, PanelTab::Music, true, false, true);
                    for (const auto& g : {exp_multi, exp_wide}) {
                        const RectDip music_targets[] = {
                            g.header_mode_hit, g.header_pin_hit, g.header_settings_hit,
                            g.session_prev_hit, g.session_next_hit,
                            g.lyric_hit, g.prev_hit, g.play_hit, g.next_hit, g.music_vol_hit,
                            g.seek_hit,
                        };
                        for (const auto& r : music_targets) {
                            assert(r.width >= MIN_BUTTON_TARGET_DIP - 0.01f);
                            assert(r.height >= MIN_BUTTON_TARGET_DIP - 0.01f);
                            assert(g.local_body.contains(r.center_x(), r.center_y()));
                        }
                        assert(g.music_vol_mute_hit.width >= MIN_BUTTON_TARGET_DIP - 0.01f);
                        assert(g.music_vol_mute_hit.height >= MIN_BUTTON_TARGET_DIP - 0.01f);
                        assert(g.music_vol_track_hit.height >= MIN_BUTTON_TARGET_DIP - 0.01f);
                        assert(g.device_mute_hit.width >= MIN_BUTTON_TARGET_DIP - 0.01f);
                        assert(g.device_mute_hit.height >= MIN_BUTTON_TARGET_DIP - 0.01f);
                        assert(g.device_vol_hit.height >= MIN_BUTTON_TARGET_DIP - 0.01f);

                        assert(!rects_overlap(g.header_mode_hit, g.header_pin_hit));
                        assert(!rects_overlap(g.header_pin_hit, g.header_settings_hit));
                        assert(!rects_overlap(g.header_mode_hit, g.seek_hit));
                        assert(!rects_overlap(g.seek_hit, g.prev_hit));
                        assert(!rects_overlap(g.seek_hit, g.play_hit));
                        assert(!rects_overlap(g.seek_hit, g.next_hit));
                        assert(!rects_overlap(g.seek_hit, g.lyric_hit));
                        assert(!rects_overlap(g.seek_hit, g.music_vol_hit));
                        assert(!rects_overlap(g.lyric_hit, g.prev_hit));
                        assert(!rects_overlap(g.prev_hit, g.play_hit));
                        assert(!rects_overlap(g.play_hit, g.next_hit));
                        assert(!rects_overlap(g.next_hit, g.music_vol_hit));
                        assert(!rects_overlap(g.music_vol_mute_hit, g.music_vol_track_hit));
                        assert(!rects_overlap(g.device_mute_hit, g.device_vol_hit));
                    }
                    for (int count = 1; count <= 8; ++count) {
                        for (bool wide : {false, true}) {
                            const auto grid = compute_geometry(shape, VisualState::Expanded, scale, wa,
                                dpi, wide, PanelTab::Music, true, true, false, count);
                            assert(std::abs(grid.metrics.height - (count <= 4 ? 124 : 204) * f) < 0.01f);
                            assert(grid.metrics.width == (wide ? exp_wide : exp_multi).metrics.width);
                            for (int i = 0; i < count; ++i) {
                                const auto& c = grid.grid_cells[i];
                                assert(c.width >= 32 && c.height >= 32 && c.width <= 88.0f * f);
                                assert(c.x >= grid.local_body.x && c.right() <= grid.local_body.right());
                                assert(c.y > grid.header_mode_hit.bottom() && c.bottom() < grid.local_body.bottom());
                                const int first = i / 4 * 4;
                                const auto& mirror = grid.grid_cells[first + std::min(first + 4, count) - 1 - i];
                                assert(std::abs(c.center_x() + mirror.center_x() - 2 * grid.local_body.center_x()) < 0.01f);
                                assert(hit_test_local_dip(grid, c.center_x(), c.center_y(), PanelTab::Music,
                                    false, false, nullptr, true, true, count) == grid_zone_for_index(i));
                                for (int j = 0; j < i; ++j) assert(!rects_overlap(c, grid.grid_cells[j]));
                            }
                        }
                    }
                }
            }
        }
    }
}

void test_selat05_sprint01_audit_state_machine_regressions() {
    // AUDIT.md Spec #2 & #3: 1 -> 2 -> 1 session count change while same track stays active,
    // and external paused seek updates active lyric index immediately.
    AppState init{};
    init.config.lyrics_enabled = true;
    MediaTrack tr{};
    tr.simulated = false;
    tr.playing = true;
    tr.session_id = L"spotify.exe";
    tr.source_app = L"Spotify";
    tr.title = L"Track A";
    tr.artist = L"Artist A";
    tr.duration_sec = 200;
    tr.position_sec = 5;
    tr.anchor_position_sec = 5;
    tr.anchor_mono_ms = 1000;
    tr.cover_hash = 42;
    tr.accent = FALLBACK_ACCENT;
    init.media = tr;
    init.selected_session_id = L"spotify.exe";
    init.sessions = {{L"spotify.exe", L"Spotify", L"Track A", L"Artist A", true}};

    StateMachine sm(init);
    sm.handle_event(AppEvent{.type = EventType::SummonFromKeyboard}, 1000);
    LyricsState lyr{};
    lyr.status = LyricsStatus::Synced;
    lyr.track_key = make_track_key(L"spotify.exe", L"Track A", L"Artist A");
    lyr.lines = {{0, L"Line 0"}, {20000, L"Line 1"}, {60000, L"Line 2"}};
    sm.handle_event(AppEvent{.type = EventType::LyricsUpdated, .lyrics = lyr}, 1100);
    assert(sm.state().active_lyric_idx == 0);

    // 1 -> 2 sessions with identical track A metadata must update UI control visibility!
    std::vector<MediaSessionInfo> two = {
        {L"spotify.exe", L"Spotify", L"Track A", L"Artist A", true},
        {L"edge.exe", L"Edge", L"Video B", L"Creator B", false},
    };
    auto fx = sm.handle_event(AppEvent{
        .type = EventType::RealMediaUpdated,
        .real_media = tr,
        .real_sessions = two,
    }, 1200);
    assert(fx.track_changed);

    fx = sm.handle_event(AppEvent{.type = EventType::RealMediaUpdated, .real_media = tr, .real_sessions = two}, 1300);
    assert(fx.playback_ticked && !fx.grid_changed && !fx.track_changed && !fx.lyrics_changed);

    // External paused seek jumping over two lines updates lyrics_changed immediately
    tr.playing = false;
    tr.position_sec = 65;
    tr.anchor_position_sec = 65;
    tr.anchor_mono_ms = 2000;
    fx = sm.handle_event(AppEvent{
        .type = EventType::RealMediaUpdated,
        .real_media = tr,
        .real_sessions = two,
    }, 2000);
    assert(std::abs(sm.state().active_lyric_idx - 2) == 0);
    assert(fx.lyrics_changed);
}

void test_selat05_sprint01_spring_reversals_and_visible_hit_testing() {
    const WorkAreaDip wa{0.0f, 0.0f, 1920.0f, 1032.0f};

    // Prepared Sprint 02 Wide Music (568x232) & Mode Grid (480/568x244) metrics
    for (OverlayShape shape : {OverlayShape::Notch, OverlayShape::Capsule}) {
        const auto m_gen = expanded_metrics_dip(shape, PanelLayoutVariant::General, PanelScale::Standard);
        const auto m_mus = expanded_metrics_dip(shape, PanelLayoutVariant::Music, PanelScale::Standard);
        const auto m_wide = expanded_metrics_dip(shape, PanelLayoutVariant::MusicWideLyrics, PanelScale::Standard);
        const auto m_grid = expanded_metrics_dip(shape, PanelLayoutVariant::Grid, PanelScale::Standard);
        const auto m_grid_w = expanded_metrics_dip(shape, PanelLayoutVariant::GridWide, PanelScale::Standard);
        assert(m_gen.width == 392.0f && m_gen.height == 132.0f);
        assert(m_mus.width == 392.0f && m_mus.height == 182.0f);
        assert(m_wide.width == 392.0f && m_wide.height == 244.0f);
        assert(m_grid.width == 392.0f && m_grid.height == 204.0f);
        assert(m_grid_w.width == 392.0f && m_grid_w.height == 204.0f);

        const auto compact = compute_geometry(shape, VisualState::CompactMusic, PanelScale::Standard, wa, 1.0f);
        const auto exp = compute_geometry(shape, VisualState::Expanded, PanelScale::Standard, wa, 1.0f);


        // Open trajectory: overshoot <= 2.0%, settles within 320-440 ms
        ShellMotionModel motion;
        motion.snap_to(compact.metrics, shape, true, 0);
        motion.retarget(exp.metrics, shape, true, true, false, false, false, 0);

        float peak_w = compact.metrics.width;
        float peak_h = compact.metrics.height;
        // Model response only. Screen presentation is measured separately.
        const auto first = motion.sample(10);
        const auto pose = motion.sample(0);
        assert(pose.width > compact.metrics.width && pose.width < first.width);
        assert(pose.height > compact.metrics.height && pose.height < first.height);
        assert(motion.initial_motion().initial_width == pose.width);
        assert(motion.initial_motion().initial_height == pose.height);
        assert(pose.width - compact.metrics.width < 0.02f * (exp.metrics.width - compact.metrics.width));
        assert(first.width >= compact.metrics.width + 0.04f * (exp.metrics.width - compact.metrics.width));
        assert(first.height >= compact.metrics.height + 0.04f * (exp.metrics.height - compact.metrics.height));
        for (uint64_t hz : {60ULL, 100ULL, 120ULL, 144ULL}) {
            const auto early = motion.sample(2000 / hz);
            assert(early.width >= compact.metrics.width + 2.0f);
            assert(early.height >= compact.metrics.height + 2.0f);
        }
        uint64_t last_unsettled_open_ms = 0;
        for (uint64_t t = 10; t <= 600; t += 10) {
            const auto s = motion.sample(t);
            peak_w = std::max(peak_w, s.width);
            peak_h = std::max(peak_h, s.height);
            if (std::abs(s.width - exp.metrics.width) > 1.0f ||
                std::abs(s.height - exp.metrics.height) > 1.0f) {
                last_unsettled_open_ms = t;
            }
        }
        const uint64_t settle_open_ms = last_unsettled_open_ms + 10;
        const float overshoot_pct = ((peak_w - exp.metrics.width) / (exp.metrics.width - compact.metrics.width)) * 100.0f;
        assert(overshoot_pct <= 2.0f);
        assert(peak_h <= exp.metrics.height + 0.02f * (exp.metrics.height - compact.metrics.height));
        assert(settle_open_ms >= 320 && settle_open_ms <= 380);

        // Mid-transition visible contour hit testing:
        // At t=20ms, outer corner & unreached bottom PlayPause are Outside live contour, while live center is Body.
        const auto live_early = motion.live_contour_geometry(exp, 20);
        assert(!motion.controls_clickable(exp, 20, true));
        assert(hit_test_local_dip(exp, exp.local_body.x + 8.0f, exp.local_body.bottom() - 8.0f,
            PanelTab::Music, false, false, &live_early, false) == HitZone::Outside);
        assert(hit_test_local_dip(exp, exp.play_hit.center_x(), exp.play_hit.center_y(),
            PanelTab::Music, false, false, &live_early, false) == HitZone::Outside);
        assert(hit_test_local_dip(exp, live_early.local_body.center_x(), live_early.local_body.center_y(),
            PanelTab::Music, false, false, &live_early, false) == HitZone::Body);

        // At t=120ms, height covers top header physically, but controls_clickable=false rejects hidden header clicks
        const auto live_mid = motion.live_contour_geometry(exp, 120);
        assert(!motion.controls_clickable(exp, 120, true));
        if (live_mid.local_body.contains(exp.header_mode_hit.center_x(), exp.header_mode_hit.center_y())) {
            assert(hit_test_local_dip(exp, exp.header_mode_hit.center_x(), exp.header_mode_hit.center_y(),
                PanelTab::Music, false, false, &live_mid, false) == HitZone::Body);
        }

        // Once settled, controls become clickable normally
        const auto live_settled = motion.live_contour_geometry(exp, 460);
        assert(motion.controls_clickable(exp, 460, true));
        assert(hit_test_local_dip(exp, exp.play_hit.center_x(), exp.play_hit.center_y(),
            PanelTab::Music, false, false, &live_settled, true) == HitZone::PlayPause);

        // Close trajectory: settles cleanly within 240-360 ms
        motion.retarget(compact.metrics, shape, true, false, true, false, false, 500);
        uint64_t last_unsettled_close_ms = 0;
        for (uint64_t t = 510; t <= 1000; t += 10) {
            const auto s = motion.sample(t);
            if (std::abs(s.width - compact.metrics.width) > 1.0f ||
                std::abs(s.height - compact.metrics.height) > 1.0f) {
                last_unsettled_close_ms = t - 500;
            }
        }
        const uint64_t settle_close_ms = last_unsettled_close_ms + 10;
        assert(settle_close_ms >= 240 && settle_close_ms <= 360);

        // Derive fractions from the measured model duration for each shape.
        for (uint64_t quarter : {1ULL, 2ULL, 3ULL}) {
            const auto rev_t = settle_open_ms * quarter / 4;
            motion.snap_to(compact.metrics, shape, true, 0);
            motion.retarget(exp.metrics, shape, true, true, false, false, false, 0);
            const float before_rev_w = motion.sample(rev_t).width;
            const float before_rev_h = motion.sample(rev_t).height;
            motion.retarget(compact.metrics, shape, true, false, true, false, false, rev_t);
            const float at_rev_w = motion.sample(rev_t).width;
            assert(std::abs(at_rev_w - before_rev_w) < 0.05f);
            assert(std::abs(motion.sample(rev_t).height - before_rev_h) < 0.05f);
            // Reverse back to open 40ms later preserves continuity and settles <= 1 px error
            motion.retarget(exp.metrics, shape, true, true, false, false, false, rev_t + 40);
            assert(motion.initial_motion().initial_width == 0.0f);
            assert(motion.initial_motion().initial_height == 0.0f);
            assert(std::abs(motion.sample(rev_t + 600).width - exp.metrics.width) <= 0.5f);
            assert(std::abs(motion.sample(rev_t + 600).height - exp.metrics.height) <= 0.5f);
        }

        // Reduced motion immediate snap
        motion.snap_to(compact.metrics, shape, true, 0);
        motion.retarget(exp.metrics, shape, true, true, false, true, false, 0);
        assert(motion.initial_motion().initial_width == 0.0f);
        assert(std::abs(motion.sample(40).width - first.width) < 0.02f * exp.metrics.width);
        motion.snap_to(compact.metrics, shape, true, 0);
        motion.retarget(exp.metrics, shape, true, true, false, false, true, 100);
        assert(std::abs(motion.sample(100).width - exp.metrics.width) < 0.01f);
        assert(std::abs(motion.sample(100).height - exp.metrics.height) < 0.01f);
    }
}

void test_monitor_centering_across_taskbar_edges() {
    const WorkAreaDip taskbar_right{0.0f, 0.0f, 1860.0f, 1080.0f, 0.0f, 1920.0f};
    const WorkAreaDip taskbar_left{60.0f, 0.0f, 1860.0f, 1080.0f, 0.0f, 1920.0f};
    const WorkAreaDip taskbar_bottom{0.0f, 0.0f, 1920.0f, 1032.0f, 0.0f, 1920.0f};
    const WorkAreaDip taskbar_top{0.0f, 48.0f, 1920.0f, 1032.0f, 0.0f, 1920.0f};

    for (const auto& wa : {taskbar_right, taskbar_left, taskbar_bottom, taskbar_top}) {
        for (VisualState vs : {VisualState::Idle, VisualState::CompactMusic, VisualState::Expanded}) {
            const auto g = compute_geometry(OverlayShape::Notch, vs, PanelScale::Standard, wa, 1.0f);
            assert(std::abs(g.body_dip.center_x() - 960.0f) < 0.01f);
            assert(std::abs(g.surface_dip.center_x() - 960.0f) < 0.01f);
        }
    }
    assert(std::abs(compute_geometry(OverlayShape::Notch, VisualState::Idle, PanelScale::Standard, taskbar_top, 1.0f).body_dip.y - 48.0f) < 0.01f);
    assert(std::abs(compute_geometry(OverlayShape::Capsule, VisualState::Idle, PanelScale::Standard, taskbar_top, 1.0f).body_dip.y - (48.0f + CAPSULE_TOP_GAP_DIP)) < 0.01f);

    const WorkAreaDip secondary_right{1920.0f, 0.0f, 1860.0f, 1080.0f, 1920.0f, 1920.0f};
    assert(std::abs(compute_geometry(OverlayShape::Notch, VisualState::Idle, PanelScale::Standard, secondary_right, 1.0f).body_dip.center_x() - 2880.0f) < 0.01f);

    // Narrow monitor with large right taskbar clamps expanded panel inside work_area
    const WorkAreaDip narrow_right{0.0f, 0.0f, 600.0f, 1080.0f, 0.0f, 1024.0f};
    const auto clamped = compute_geometry(OverlayShape::Notch, VisualState::Expanded, PanelScale::Standard, narrow_right, 1.0f);
    assert(clamped.body_dip.right() <= narrow_right.x + narrow_right.width - SCREEN_MARGIN_DIP + 0.01f);
    assert(clamped.surface_dip.right() <= narrow_right.x + narrow_right.width + 0.01f);
}

void test_lrclib_consent_cancellation_and_structured_key() {
    // 1. Structured TrackKey avoids delimiter collision when metadata contains '|'
    assert(make_track_key(L"app", L"a|b", L"c") != make_track_key(L"app", L"a", L"b|c"));

    // 2. Legacy settings with lyrics_enabled=true must NOT enable lyrics_online_enabled
    const auto tmp_cfg = std::filesystem::temp_directory_path() / L"gogoisland_lrclib_consent_cfg.json";
    std::error_code ec;
    std::filesystem::remove(tmp_cfg, ec);
    {
        std::ofstream f(tmp_cfg, std::ios::binary | std::ios::trunc);
        f << "{\n  \"version\": 1,\n  \"lyrics_enabled\": true\n}\n";
    }
    const AppConfig migrated = gogo::platform::load_config_from_path(tmp_cfg, AppConfig{});
    assert(migrated.lyrics_enabled);
    assert(!migrated.lyrics_online_enabled);
    std::filesystem::remove(tmp_cfg, ec);

    // 3. StateMachine consent gating & post-opt-out rejection
    AppState init{};
    MediaTrack real_t{};
    real_t.simulated = false;
    real_t.playing = true;
    real_t.session_id = L"app.exe";
    real_t.title = L"Song|A";
    real_t.artist = L"Artist";
    real_t.duration_sec = 180;
    init.media = real_t;
    StateMachine sm(init);

    auto fx = sm.handle_event(AppEvent{.type = EventType::ToggleLyricsClicked}, 100);
    assert(sm.state().config.lyrics_enabled);
    assert(!sm.state().config.lyrics_online_enabled);
    assert(fx.request_lyrics_fetch && !fx.lyrics_allow_online);

    // Online result arriving without online consent is rejected
    LyricsState unconsented{};
    unconsented.status = LyricsStatus::Synced;
    unconsented.track_key = make_track_key(real_t.session_id, real_t.title, real_t.artist);
    unconsented.lines = {{0, L"Unauthorized online line"}};
    unconsented.from_online = true;
    fx = sm.handle_event(AppEvent{.type = EventType::LyricsUpdated, .lyrics = unconsented}, 120);
    assert(!fx.lyrics_changed);
    assert(sm.state().lyrics.lines.empty());

    // Opting out of lyrics_enabled emits cancel_lyrics_fetch
    fx = sm.handle_event(AppEvent{.type = EventType::ToggleLyricsClicked}, 140);
    assert(!sm.state().config.lyrics_enabled);
    assert(fx.cancel_lyrics_fetch);

    // 4. FakeLyricsTransport tests (local .lrc priority, local-only mode, mid-flight cancel, offline)
    class FakeLyricsTransport final : public gogo::platform::ILyricsTransport {
    public:
        std::mutex mu;
        std::condition_variable cv;
        int call_count = 0;
        bool block_first = false;
        bool first_entered = false;
        bool release_first = false;
        bool simulate_offline = false;
        gogo::platform::LyricsHttpResponse next_resp{};

        gogo::platform::LyricsHttpResponse get(
            const std::wstring&,
            const std::atomic<bool>& cancel_flag) override {
            std::unique_lock<std::mutex> lk(mu);
            ++call_count;
            if (block_first && call_count == 1) {
                first_entered = true;
                cv.notify_all();
                cv.wait(lk, [&]() { return release_first || cancel_flag.load(); });
                if (cancel_flag.load()) {
                    gogo::platform::LyricsHttpResponse c{};
                    c.cancelled = true;
                    return c;
                }
            }
            if (simulate_offline) {
                gogo::platform::LyricsHttpResponse off{};
                off.network_error = true;
                return off;
            }
            return next_resp;
        }

        void abort() override {
            cv.notify_all();
        }
    };

    const auto tmp_music = std::filesystem::temp_directory_path() / L"gogoisland_test_music_lrc";
    std::filesystem::remove_all(tmp_music, ec);
    std::filesystem::create_directories(tmp_music, ec);

    // 4a. Local .lrc takes priority even if online allowed (0 network calls)
    {
        std::ofstream lrc(tmp_music / L"Artist - LocalSong.lrc", std::ios::binary | std::ios::trunc);
        lrc << "[00:01.00]Local lyric line\n";
    }
    {
        auto tr = std::make_shared<FakeLyricsTransport>();
        gogo::platform::LyricsBridge bridge(nullptr, 0, tr, tmp_music);
        MediaTrack lt = real_t;
        lt.title = L"LocalSong";
        bridge.request_lyrics(lt, true);
        for (int i = 0; i < 60 && bridge.latest_result().status != LyricsStatus::Synced; ++i) {
            std::this_thread::sleep_for(std::chrono::milliseconds(10));
        }
        assert(bridge.latest_result().status == LyricsStatus::Synced);
        assert(!bridge.latest_result().from_online);
        assert(tr->call_count == 0);
    }

    // 4b. Without online consent and no local .lrc -> LocalOnly with 0 network calls
    {
        auto tr = std::make_shared<FakeLyricsTransport>();
        gogo::platform::LyricsBridge bridge(nullptr, 0, tr, tmp_music);
        MediaTrack nt = real_t;
        nt.title = L"RemoteSong";
        bridge.request_lyrics(nt, false);
        for (int i = 0; i < 60 && bridge.latest_result().status != LyricsStatus::LocalOnly; ++i) {
            std::this_thread::sleep_for(std::chrono::milliseconds(10));
        }
        assert(bridge.latest_result().status == LyricsStatus::LocalOnly);
        assert(tr->call_count == 0);
    }

    // 4c. Hold first request mid-flight, revoke/cancel, release -> 0 second /api/search call, 0 online result applied
    {
        auto tr = std::make_shared<FakeLyricsTransport>();
        tr->block_first = true;
        tr->next_resp.ok = true;
        tr->next_resp.body = R"({"syncedLyrics":"[00:02.00]Online Line"})";
        gogo::platform::LyricsBridge bridge(nullptr, 0, tr, tmp_music);
        MediaTrack nt = real_t;
        nt.title = L"BlockedSong";
        bridge.request_lyrics(nt, true);

        {
            std::unique_lock<std::mutex> lk(tr->mu);
            tr->cv.wait(lk, [&]() { return tr->first_entered; });
        }
        bridge.cancel_all(true);
        {
            std::lock_guard<std::mutex> lk(tr->mu);
            tr->release_first = true;
        }
        tr->cv.notify_all();
        std::this_thread::sleep_for(std::chrono::milliseconds(50));
        assert(tr->call_count == 1);
        assert(bridge.latest_result().status == LyricsStatus::Disabled);
        assert(bridge.latest_result().lines.empty());
    }

    // 4d. Offline network failure returns LyricsStatus::Offline
    {
        auto tr = std::make_shared<FakeLyricsTransport>();
        tr->simulate_offline = true;
        gogo::platform::LyricsBridge bridge(nullptr, 0, tr, tmp_music);
        MediaTrack nt = real_t;
        nt.title = L"OfflineSong";
        bridge.request_lyrics(nt, true);
        for (int i = 0; i < 60 && bridge.latest_result().status != LyricsStatus::Offline; ++i) {
            std::this_thread::sleep_for(std::chrono::milliseconds(10));
        }
        assert(bridge.latest_result().status == LyricsStatus::Offline);
        assert(!bridge.latest_result().from_online);
    }

    std::filesystem::remove_all(tmp_music, ec);
}

void test_selat05_sprint02_navigation_grid_header_and_multisession() {
    const WorkAreaDip wa{0.0f, 0.0f, 1920.0f, 1032.0f};

    // 1. Header & Grid hit testing + flush vertical lyrics height (182 -> 244)
    const auto g_base = compute_geometry(OverlayShape::Notch, VisualState::Expanded, PanelScale::Standard, wa, 1.0f, false, PanelTab::Music, true, true, false, 2);
    const auto g_lyr_mode = compute_geometry(OverlayShape::Notch, VisualState::Expanded, PanelScale::Standard, wa, 1.0f, true, PanelTab::Music, true, true, false, 2);
    assert(std::abs(g_base.local_body.width - 392.0f) < 0.01f);
    assert(std::abs(g_base.local_body.height - 124.0f) < 0.01f);
    assert(std::abs(g_lyr_mode.local_body.width - 392.0f) < 0.01f);
    assert(std::abs(g_lyr_mode.local_body.height - 124.0f) < 0.01f);
    const auto g_480 = g_base;

    assert(hit_test_local_dip(g_480, g_480.header_mode_hit.center_x(), g_480.header_mode_hit.center_y(), PanelTab::Music, false, false, nullptr, true, true, 2) == HitZone::HeaderMode);
    assert(hit_test_local_dip(g_480, g_480.header_pin_hit.center_x(), g_480.header_pin_hit.center_y(), PanelTab::Music, false, false, nullptr, true, true, 2) == HitZone::HeaderPin);
    assert(hit_test_local_dip(g_480, g_480.header_settings_hit.center_x(), g_480.header_settings_hit.center_y(), PanelTab::Music, false, false, nullptr, true, true, 2) == HitZone::HeaderSettings);
    assert(hit_test_local_dip(g_480, g_480.grid_cells[0].center_x(), g_480.grid_cells[0].center_y(), PanelTab::Music, false, false, nullptr, true, true, 2) == HitZone::GridCell0);
    assert(hit_test_local_dip(g_480, g_480.grid_cells[1].center_x(), g_480.grid_cells[1].center_y(), PanelTab::Music, false, false, nullptr, true, true, 2) == HitZone::GridCell1);
    // Unimplemented slots 2..7 do not produce clickable cells in Sprint 02
    assert(hit_test_local_dip(g_480, g_480.local_body.center_x(), g_480.grid_cells[0].center_y(), PanelTab::Music, false, false, nullptr, true, true, 2) == HitZone::Body);
    // Music controls underneath grid are blocked while grid is open
    assert(hit_test_local_dip(g_480, g_480.play_hit.center_x(), g_480.play_hit.center_y(), PanelTab::Music, false, false, nullptr, true, true, 2) == HitZone::Body);

    // 2. Navigation Grid state machine: M opens, arrows navigate, Enter selects, Esc closes topmost layer first, remembers last mode
    AppState init{};
    init.media = simulated_playlist()[0];
    StateMachine sm(init);
    sm.handle_event(AppEvent{.type = EventType::SummonFromKeyboard}, 100);
    assert(sm.state().visual_state == VisualState::Expanded);
    assert(!sm.state().mode_grid_open);

    auto fx = sm.handle_event(AppEvent{.type = EventType::ToggleModeGrid}, 110);
    assert(fx.grid_changed && fx.visual_changed && sm.state().mode_grid_open);
    assert(sm.state().grid_focus_idx == 0);

    fx = sm.handle_event(AppEvent{.type = EventType::GridNavigate, .delta = 1}, 120);
    assert(fx.grid_changed && sm.state().grid_focus_idx == 1);

    fx = sm.handle_event(AppEvent{.type = EventType::GridConfirmFocused}, 130);
    assert(fx.mode_changed && !sm.state().mode_grid_open);
    assert(sm.state().active_mode == PanelMode::Device);

    // Unimplemented mode key (e.g. Focus = 2, Weather = 6) must NOT switch into dummy page
    fx = sm.handle_event(AppEvent{.type = EventType::SelectMode, .mode = PanelMode::Focus}, 140);
    assert(sm.state().active_mode == PanelMode::Device);
    fx = sm.handle_event(AppEvent{.type = EventType::SelectMode, .mode = PanelMode::Weather}, 145);
    assert(sm.state().active_mode == PanelMode::Device);

    // Collapse & hover reopen remembers last mode (Device) during session
    sm.handle_event(AppEvent{.type = EventType::EscapePressed}, 150);
    assert(sm.state().visual_state == VisualState::CompactMusic);
    sm.handle_event(AppEvent{.type = EventType::PointerHoverChanged, .flag = true}, 160);
    assert(sm.state().visual_state == VisualState::Expanded);
    assert(sm.state().active_mode == PanelMode::Device);

    // Esc closes topmost layer first: grid -> inline volume -> panel
    sm.handle_event(AppEvent{.type = EventType::SelectMode, .mode = PanelMode::Music}, 170);
    sm.handle_event(AppEvent{.type = EventType::ToggleMusicVolumeClicked}, 180);
    assert(sm.state().music_volume_open);
    sm.handle_event(AppEvent{.type = EventType::ToggleModeGrid}, 190);
    assert(sm.state().mode_grid_open);

    sm.handle_event(AppEvent{.type = EventType::EscapePressed}, 200);
    assert(!sm.state().mode_grid_open && sm.state().panel_open); // Layer 1 closed (grid)
    sm.handle_event(AppEvent{.type = EventType::ToggleMusicVolumeClicked}, 210);
    assert(sm.state().music_volume_open);
    sm.handle_event(AppEvent{.type = EventType::EscapePressed}, 220);
    assert(!sm.state().music_volume_open && sm.state().panel_open); // Layer 2 closed (volume)
    sm.handle_event(AppEvent{.type = EventType::EscapePressed}, 230);
    assert(!sm.state().panel_open); // Layer 3 closed (panel)

    // 3. Pin toggle & unpin close scheduling
    sm.handle_event(AppEvent{.type = EventType::PointerHoverChanged, .flag = true}, 300);
    sm.handle_event(AppEvent{.type = EventType::TogglePinClicked}, 310);
    assert(sm.state().panel_pinned);
    sm.handle_event(AppEvent{.type = EventType::PointerHoverChanged, .flag = false}, 320);
    assert(!sm.next_deadline_ms().has_value()); // Pinned stays open
    sm.handle_event(AppEvent{.type = EventType::TogglePinClicked}, 330);
    assert(!sm.state().panel_pinned && sm.next_deadline_ms().has_value()); // Unpinning outside schedules close

    // 4. Multi-session S05-04 / S05-05: no auto-play/pause/volume/seek on switch, stale response rejected, session removal clears old data
    AppState ms{};
    ms.config.lyrics_enabled = true;
    MediaTrack ta{};
    ta.simulated = false;
    ta.playing = true;
    ta.session_id = L"spotify.exe";
    ta.source_app = L"Spotify";
    ta.title = L"Song A";
    ta.artist = L"Artist A";
    ta.duration_sec = 200;
    ta.position_sec = 40;
    MediaTrack tb{};
    tb.simulated = false;
    tb.playing = false; // Paused session must remain selectable
    tb.session_id = L"edge.exe";
    tb.source_app = L"Edge";
    tb.title = L"Clip B";
    tb.artist = L"Creator B";
    tb.duration_sec = 120;
    tb.position_sec = 10;

    std::vector<MediaSessionInfo> two = {
        {L"spotify.exe", L"Spotify", L"Song A", L"Artist A", true, true},
        {L"edge.exe", L"Edge", L"Clip B", L"Creator B", false, true},
    };
    StateMachine msm(ms);
    msm.handle_event(AppEvent{.type = EventType::RealMediaUpdated, .real_media = ta, .real_sessions = two}, 1000);
    LyricsState lyr_a{};
    lyr_a.status = LyricsStatus::Synced;
    lyr_a.track_key = make_track_key(ta.session_id, ta.title, ta.artist);
    lyr_a.lines = {{0, L"Lyric A"}};
    msm.handle_event(AppEvent{.type = EventType::LyricsUpdated, .lyrics = lyr_a}, 1010);
    assert(!msm.state().lyrics.lines.empty());

    for (int i = 0; i < 10; ++i) {
        msm.handle_event(AppEvent{.type = EventType::SessionNextClicked}, 1020 + i * 2);
        msm.handle_event(AppEvent{.type = EventType::SessionPrevClicked}, 1021 + i * 2);
        assert(*msm.state().selected_session_id == ta.session_id);
    }
    fx = msm.handle_event(AppEvent{.type = EventType::RealMediaUpdated, .real_media = ta, .real_sessions = two}, 1050);
    assert(fx.request_lyrics_fetch && !fx.lyrics_allow_online);
    msm.handle_event(AppEvent{.type = EventType::LyricsUpdated, .lyrics = lyr_a}, 1060);
    assert(msm.state().active_lyric_idx == 0);

    // Switching A -> B sends NO RemoteCmd and clears A's lyrics immediately
    fx = msm.handle_event(AppEvent{.type = EventType::SessionNextClicked}, 1100);
    assert(fx.remote_cmd == AppEffects::RemoteCmd::None);
    assert(*msm.state().selected_session_id == L"edge.exe");
    assert(msm.state().lyrics.lines.empty());
    assert(fx.cancel_lyrics_fetch);

    // Stale async response for A while B is still present is ignored without reverting selected_session_id
    fx = msm.handle_event(AppEvent{.type = EventType::RealMediaUpdated, .real_media = ta, .real_sessions = two}, 1120);
    assert(*msm.state().selected_session_id == L"edge.exe");
    assert(msm.state().media->session_id == L"spotify.exe"); // Not overwritten until B arrives or stale ignored

    // Arriving snapshot for B updates state to B
    fx = msm.handle_event(AppEvent{.type = EventType::RealMediaUpdated, .real_media = tb, .real_sessions = two}, 1140);
    assert(msm.state().media->session_id == L"edge.exe");
    assert(msm.state().media->title == L"Clip B");

    // B vanishes -> falls back to valid A, clears B data
    std::vector<MediaSessionInfo> one = {two[0]};
    fx = msm.handle_event(AppEvent{.type = EventType::RealMediaUpdated, .real_media = ta, .real_sessions = one}, 1200);
    assert(*msm.state().selected_session_id == L"spotify.exe");
    assert(msm.state().media->title == L"Song A");
    assert(fx.cancel_lyrics_fetch);
}

void test_compact_lyrics_always_visible_and_dynamic_width() {
    AppState st{};
    st.config.hide_when_idle = true;
    st.config.lyrics_enabled = false;
    MediaTrack tr{};
    tr.session_id = L"spotify.exe";
    tr.title = L"Pasang";
    tr.artist = L"Ranu";
    tr.duration_sec = 200;
    tr.playing = false;
    st.media = tr;

    StateMachine sm(st);
    // Lyrics OFF + paused + hide_when_idle => Hidden
    assert(sm.state().visual_state == VisualState::Hidden);

    // Turning lyrics ON keeps CompactMusic active even when paused and hide_when_idle=true
    auto fx = sm.handle_event(AppEvent{.type = EventType::ToggleLyricsClicked}, 1000);
    assert(sm.state().config.lyrics_enabled);
    assert(sm.state().visual_state == VisualState::CompactMusic);
    assert(fx.visual_changed);

    // Turning lyrics OFF returns paused + hide_when_idle back to Hidden
    fx = sm.handle_event(AppEvent{.type = EventType::ToggleLyricsClicked}, 1100);
    assert(!sm.state().config.lyrics_enabled);
    assert(sm.state().visual_state == VisualState::Hidden);

    // Dynamic compact width override clamping and symmetric wave/title spacing
    const WorkAreaDip wa{0, 0, 1920, 1032};
    const auto g_default = compute_geometry(OverlayShape::Notch, VisualState::CompactMusic, PanelScale::Standard, wa, 1.0f);
    assert(g_default.metrics.width == 192.0f);

    const auto g_short = compute_geometry(OverlayShape::Notch, VisualState::CompactMusic, PanelScale::Standard, wa, 1.0f,
        false, PanelTab::Music, true, false, false, 2, 110.0f);
    assert(g_short.metrics.width == COMPACT_LYRICS_MIN_WIDTH_DIP);
    assert(g_short.title_w < g_default.title_w);

    const auto g_wide = compute_geometry(OverlayShape::Notch, VisualState::CompactMusic, PanelScale::Standard, wa, 1.0f,
        false, PanelTab::Music, true, false, false, 2, 310.0f);
    assert(g_wide.metrics.width == 310.0f);
    assert(g_wide.title_w > g_default.title_w);
    assert(std::abs((g_wide.compact_wave_x - 8.0f) - (g_wide.title_x + g_wide.title_w)) < 0.01f);

    const auto g_max = compute_geometry(OverlayShape::Notch, VisualState::CompactMusic, PanelScale::Standard, wa, 1.0f,
        false, PanelTab::Music, true, false, false, 2, 520.0f);
    assert(g_max.metrics.width == COMPACT_LYRICS_MAX_WIDTH_DIP);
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
    test_music_lyrics_inline_volume_and_session_arrows();
    test_selat05_sprint01_geometry_matrix_and_symmetry();
    test_selat05_sprint01_audit_state_machine_regressions();
    test_selat05_sprint01_spring_reversals_and_visible_hit_testing();
    test_monitor_centering_across_taskbar_edges();
    test_lrclib_consent_cancellation_and_structured_key();
    test_selat05_sprint02_navigation_grid_header_and_multisession();
    test_compact_lyrics_always_visible_and_dynamic_width();
    std::cout << "All gogoisland_core_tests passed (16/16).\n";
    return 0;
}
