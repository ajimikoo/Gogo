#include "core/color.hpp"
#include "core/i18n.hpp"
#include "core/layout.hpp"
#include "core/model.hpp"
#include "core/state_machine.hpp"

#include <cassert>
#include <cmath>
#include <iostream>
#include <vector>

using namespace gogo::core;

namespace {

void test_shape_metrics_and_dpi_scaling() {
    WorkAreaDip wa{0.0f, 0.0f, 1920.0f, 1032.0f};
    const auto n_idle = compute_geometry(OverlayShape::Notch, VisualState::Idle, PanelScale::Standard, wa, 1.25f);
    assert(n_idle.visible);
    assert(std::abs(n_idle.metrics.width - 120.0f) < 0.01f);
    assert(std::abs(n_idle.metrics.height - 30.0f) < 0.01f);
    assert(std::abs(n_idle.metrics.shoulder - 10.0f) < 0.01f);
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
    // Pure white or black or empty pixels fall back cleanly to #80C7FF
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

} // namespace

int main() {
    test_shape_metrics_and_dpi_scaling();
    test_hide_when_idle_independence_gi01();
    test_contour_hit_testing_and_concave_shoulders();
    test_state_machine_hover_dwell_fullscreen_and_escape();
    test_adaptive_accent_contrast_and_i18n();
    std::cout << "All gogoisland_core_tests passed (5/5).\n";
    return 0;
}
