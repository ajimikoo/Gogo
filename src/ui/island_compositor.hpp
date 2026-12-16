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
    void BounceZone(core::HitZone zone, bool pressed_down = false);
    void ScrubPlaybackLive(const core::AppState& state, float dpi_scale, bool update_text);
    uint64_t commit_count() const { return commits_; }
    uint64_t anim_batch_count() const { return anim_batches_; }
    uint64_t animation_generation() const { return anim_gen_; }

private:
    void build_visual_tree(const core::AppState& state);
    void bind_expressions();
    void sync_static_chrome_brushes(const core::AppState& state);
    void sync_media_brushes_and_positions(const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area);
    void sync_device_and_hud_brushes(const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area);
    void sync_tab_visuals(const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area, bool animate_pill);
    void sync_playback_progress(const core::AppState& state, float dpi_scale, bool update_text_surface);
    void set_wave_animation(bool playing, bool compact_visible, bool reduced_motion, bool trigger_pulse);
    void reset_hover_visuals();
    void stop_all_animations();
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

    // Expanded staggered layers
    winrt::Windows::UI::Composition::ContainerVisual expanded_group_{nullptr};

    winrt::Windows::UI::Composition::ContainerVisual tabs_layer_{nullptr};
    winrt::Windows::UI::Composition::ContainerVisual tabs_row_{nullptr};
    winrt::Windows::UI::Composition::ShapeVisual active_tab_pill_{nullptr};
    winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry active_tab_geom_{nullptr};
    winrt::Windows::UI::Composition::CompositionSpriteShape active_tab_shape_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual tab_visuals_[3]{nullptr, nullptr, nullptr};

    winrt::Windows::UI::Composition::ContainerVisual music_tab_container_{nullptr};
    winrt::Windows::UI::Composition::ContainerVisual meta_layer_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual title_expanded_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual artist_visual_{nullptr};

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

    winrt::Windows::UI::Composition::SpriteVisual lyric_line_visual_{nullptr};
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
    winrt::Windows::UI::Composition::SpriteVisual placeholder_time_{nullptr};

    winrt::Windows::UI::Composition::ContainerVisual device_layer_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual device_mute_btn_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual device_vol_track_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual device_vol_fill_{nullptr};
    winrt::Windows::UI::Composition::CompositionRoundedRectangleGeometry device_vol_clip_{nullptr};
    winrt::Windows::UI::Composition::SpriteVisual device_info_visual_{nullptr};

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
    core::VisualState last_visual_ = core::VisualState::Idle;
    core::OverlayShape last_shape_ = core::OverlayShape::Notch;
    core::PanelScale last_scale_ = core::PanelScale::Standard;
    core::PanelTab last_tab_ = core::PanelTab::Music;
    bool last_playing_ = false;
    bool last_reduced_motion_ = false;
    bool last_slow_motion_ = false;
};

} // namespace gogo::ui
