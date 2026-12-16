#pragma once

#include "core/layout.hpp"
#include "core/model.hpp"
#include "core/motion.hpp"
#include "d2d_surfaces.hpp"

#include <DispatcherQueue.h>
#include <memory>
#include <string>
#include <unordered_map>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.Composition.Desktop.h>
#include <winrt/Windows.UI.Composition.h>

namespace gogo::ui {

class IslandCompositor {
public:
    explicit IslandCompositor(HWND hwnd, UINT settle_notify_msg);
    ~IslandCompositor();

    void SetDpiAndSurface(float dpi_scale, const core::OverlayGeometry& expanded_geom, const core::AppState& state);
    uint64_t ApplyState(
        const core::AppState& state,
        const core::AppEffects& effects,
        float dpi_scale,
        const core::WorkAreaDip& work_area,
        int track_switch_dir = 0,
        core::ShellStart start = {});

    void SetHoveredZone(core::HitZone zone, bool force = false);
    void SetKeyboardFocusZone(core::HitZone zone, const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area);
    void BounceZone(core::HitZone zone, bool pressed_down = false);
    void ScrubPlaybackLive(const core::AppState& state, float dpi_scale, bool update_text);
    float measure_compact_width_dip(const core::AppState& state) const;
    uint64_t commit_count() const { return commits_; }
    uint64_t anim_batch_count() const { return anim_batches_; }
    uint64_t animation_generation() const { return anim_gen_; }

private:
    void build_visual_tree(const core::AppState& state);
    void bind_expressions();
    void sync_static_chrome_brushes(const core::AppState& state);
    void sync_header_brushes_and_positions(const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area);
    void sync_grid_brushes_and_positions(const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area);
    void sync_media_brushes_and_positions(const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area);
    void sync_device_and_hud_brushes(const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area, bool animate_row_swap);
    void sync_seek_or_volume_row(const core::AppState& state, bool animate_row_swap);
    void sync_content_visibility(const core::AppState& state, const core::AppEffects& effects, float dpi_scale, const core::WorkAreaDip& work_area);
    void sync_playback_progress(const core::AppState& state, float dpi_scale, bool update_text_surface);
    void sync_session_arrows_visibility(const core::AppState& state, bool animate);
    void sync_focus_ring(const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area);
    void set_wave_animation(bool playing, bool compact_visible, bool reduced_motion, bool trigger_pulse);
    void reset_hover_visuals();
    void stop_all_animations();
    winrt::Windows::UI::Composition::CompositionSurfaceBrush make_surface_brush(
        const winrt::Windows::UI::Composition::CompositionDrawingSurface& surface,
        bool crisp_nearest = false) const;
    void set_scalar_prop(const wchar_t* prop_name, float value);

    winrt::Windows::UI::Composition::SpringScalarNaturalMotionAnimation make_scalar_spring(
        float target,
        core::SpringTuning tuning,
        bool slow_motion) const;

    void start_scalar_spring(
        const wchar_t* prop_name,
        float target,
        core::SpringTuning tuning,
        bool slow_motion,
        bool immediate,
        float velocity = 0.0f,
        float initial = 0.0f);

    HWND hwnd_ = nullptr;
    UINT settle_notify_msg_ = 0;
    uint64_t anim_gen_ = 0;
    uint64_t commits_ = 0;
    uint64_t anim_batches_ = 0;
    float dpi_scale_ = 1.0f;
    std::unordered_map<std::wstring, float> prop_targets_;

    winrt::Windows::System::DispatcherQueueController dq_ctrl_{nullptr};
    winrt::Windows::UI::Composition::Compositor compositor_{nullptr};
    winrt::Windows::UI::Composition::Desktop::DesktopWindowTarget target_{nullptr};
    std::unique_ptr<D2DSurfaceFactory> surfaces_;

    winrt::Windows::UI::Composition::CompositionPropertySet props_{nullptr};
    winrt::Windows::UI::Composition::ContainerVisual root_{nullptr};
    winrt::Windows::UI::Composition::InsetClip root_top_clip_{nullptr};

    winrt::Windows::UI::Composition::SpriteVisual shadow_visual_{nullptr};
    winrt::Windows::UI::Composition::CompositionNineGridBrush shadow_brush_{nullptr};

    winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry body_geom_{nullptr};
    winrt::Windows::UI::Composition::CompositionSpriteShape body_shape_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual body_shape_visual_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual left_ear_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual right_ear_{nullptr};
    winrt::Windows::UI::Composition::CompositionPathGeometry left_ear_geom_{nullptr};
    winrt::Windows::UI::Composition::CompositionPathGeometry right_ear_geom_{nullptr};
    winrt::Windows::UI::Composition::CompositionPathGeometry left_ear_rim_geom_{nullptr};
    winrt::Windows::UI::Composition::CompositionPathGeometry right_ear_rim_geom_{nullptr};
    winrt::Windows::UI::Composition::CompositionSpriteShape left_ear_shape_{nullptr};
    winrt::Windows::UI::Composition::CompositionSpriteShape right_ear_shape_{nullptr};
    winrt::Windows::UI::Composition::CompositionSpriteShape left_ear_rim_shape_{nullptr};
    winrt::Windows::UI::Composition::CompositionSpriteShape right_ear_rim_shape_{nullptr};

    winrt::Windows::UI::Composition::ContainerVisual content_clip_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual idle_clock_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual cover_visual_{nullptr};
    winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry cover_clip_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual title_compact_{nullptr};
    winrt::Windows::UI::Composition::ContainerVisual wave_group_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual wave_bars_[5]{nullptr, nullptr, nullptr, nullptr, nullptr};

    winrt::Windows::UI::Composition::ContainerVisual expanded_group_{nullptr};

    // Selat 05 Stable Header
    winrt::Windows::UI::Composition::ContainerVisual header_layer_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual header_mode_hover_bg_{nullptr};
    winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry header_mode_hover_geom_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual header_mode_visual_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual header_eyes_visual_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual header_clock_visual_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual header_pin_hover_bg_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual header_pin_visual_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual header_settings_hover_bg_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual header_settings_visual_{nullptr};

    // Selat 05 4x2 Mode Grid
    winrt::Windows::UI::Composition::ContainerVisual grid_layer_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual grid_hover_bgs_[core::MODE_COUNT]{
        nullptr, nullptr, nullptr, nullptr, nullptr, nullptr, nullptr, nullptr};
    winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry grid_hover_geoms_[core::MODE_COUNT]{
        nullptr, nullptr, nullptr, nullptr, nullptr, nullptr, nullptr, nullptr};
    winrt::Windows::UI::Composition::SpriteVisual grid_tile_visuals_[core::MODE_COUNT]{
        nullptr, nullptr, nullptr, nullptr, nullptr, nullptr, nullptr, nullptr};

    // Music Mode
    winrt::Windows::UI::Composition::ContainerVisual music_tab_container_{nullptr};
    winrt::Windows::UI::Composition::ContainerVisual meta_layer_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual app_badge_visual_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual title_expanded_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual artist_visual_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual lyric_divider_visual_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual lyric_line_visual_{nullptr};

    winrt::Windows::UI::Composition::ContainerVisual controls_layer_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual seek_track_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual seek_fill_{nullptr};
    winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry seek_clip_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual seek_thumb_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual time_elapsed_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual time_duration_{nullptr};

    winrt::Windows::UI::Composition::ShapeVisual prev_hover_bg_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual play_hover_bg_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual next_hover_bg_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual prev_visual_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual play_visual_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual next_visual_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual session_prev_visual_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual session_next_visual_{nullptr};

    winrt::Windows::UI::Composition::ShapeVisual lyric_hover_bg_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual lyric_btn_visual_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual music_vol_hover_bg_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual music_vol_btn_visual_{nullptr};

    winrt::Windows::UI::Composition::ContainerVisual music_vol_row_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual music_vol_mute_btn_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual music_vol_track_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual music_vol_fill_{nullptr};
    winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry music_vol_clip_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual music_vol_pct_visual_{nullptr};

    winrt::Windows::UI::Composition::SpriteVisual no_media_prompt_{nullptr};

    winrt::Windows::UI::Composition::ContainerVisual device_layer_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual device_mute_btn_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual device_vol_track_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual device_vol_fill_{nullptr};
    winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry device_vol_clip_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual device_info_visual_{nullptr};

    // Keyboard focus indicator ring
    winrt::Windows::UI::Composition::ShapeVisual focus_ring_visual_{nullptr};
    winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry focus_ring_geom_{nullptr};

    winrt::Windows::UI::Composition::ContainerVisual hud_group_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual hud_icon_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual hud_bar_track_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual hud_bar_fill_{nullptr};
    winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry hud_bar_clip_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual hud_text_{nullptr};

    core::WorkAreaDip cached_work_area_{};
    float seek_left_dip_ = 0.0f;
    float seek_width_dip_ = 200.0f;
    float seek_center_y_dip_ = 140.0f;
    float seek_ratio_ = 0.0f;
    bool wave_running_ = false;
    core::HitZone hovered_zone_ = core::HitZone::Outside;
    core::HitZone keyboard_focus_zone_ = core::HitZone::Outside;
    core::VisualState last_visual_ = core::VisualState::Idle;
    core::OverlayShape last_shape_ = core::OverlayShape::Notch;
    core::PanelScale last_scale_ = core::PanelScale::Standard;
    core::PanelMode last_mode_ = core::PanelMode::Music;
    bool arrows_visible_ = false;
    bool last_lyrics_enabled_ = false;
    bool last_grid_open_ = false;
    bool last_playing_ = false;
    bool last_reduced_motion_ = false;
    bool last_slow_motion_ = false;
    bool last_music_vol_open_ = false;
};

} // namespace gogo::ui
