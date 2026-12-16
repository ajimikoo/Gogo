#pragma once

#include "model.hpp"

namespace gogo::core {

inline constexpr float SCREEN_MARGIN_DIP = 12.0f;
// Five bars at 4.2 DIP pitch, ending with a 2.2 DIP bar.
inline constexpr float WAVE_BAR_WIDTH_DIP = 2.2f;
inline constexpr float WAVE_PITCH_DIP = 4.2f;
inline constexpr float WAVE_WIDTH_DIP = 4 * WAVE_PITCH_DIP + WAVE_BAR_WIDTH_DIP;
inline constexpr float NOTCH_SHOULDER_DIP = 10.0f;
inline constexpr float NOTCH_EXPANDED_SHOULDER_DIP = 16.0f;
inline constexpr float COMPACT_LYRICS_MIN_WIDTH_DIP = 156.0f;
inline constexpr float COMPACT_LYRICS_MAX_WIDTH_DIP = 392.0f;
inline constexpr float CAPSULE_TOP_GAP_DIP = 10.0f;
inline constexpr float MIN_BUTTON_TARGET_DIP = 32.0f;

enum class PanelLayoutVariant {
    General = 0,          // 392 x 132 DIP
    Music = 1,            // 392 x 182 DIP
    MusicWideLyrics = 2,  // 392 x 244 DIP (vertical flush lyrics)
    Grid = 3,             // 392 x 124 / 204 DIP
    GridWide = 4,         // 392 x 124 / 204 DIP
};

struct WorkAreaDip {
    float x = 0.0f;
    float y = 0.0f;
    float width = 1920.0f;
    float height = 1032.0f;
    float monitor_x = 0.0f;
    float monitor_width = 0.0f;

    float center_x() const {
        return (monitor_width > 0.0f)
            ? (monitor_x + monitor_width * 0.5f)
            : (x + width * 0.5f);
    }
};

struct RectDip {
    float x = 0.0f;
    float y = 0.0f;
    float width = 0.0f;
    float height = 0.0f;

    float right() const { return x + width; }
    float bottom() const { return y + height; }
    float center_x() const { return x + width * 0.5f; }
    float center_y() const { return y + height * 0.5f; }
    bool contains(float px, float py) const {
        return width > 0.0f && height > 0.0f && px >= x && px <= right() && py >= y && py <= bottom();
    }
};

struct RectPx {
    int32_t x = 0;
    int32_t y = 0;
    int32_t width = 0;
    int32_t height = 0;

    int32_t right() const { return x + width; }
    int32_t bottom() const { return y + height; }
};

struct StateMetricsDip {
    float width = 0.0f;
    float height = 0.0f;
    float corner_radius = 0.0f;
    float shoulder = 0.0f;
    float top_gap = 0.0f;
};

enum class HitZone {
    Outside,
    Body,
    HeaderMode,
    HeaderPin,
    HeaderSettings,
    GridCell0,
    GridCell1,
    GridCell2,
    GridCell3,
    GridCell4,
    GridCell5,
    GridCell6,
    GridCell7,
    TabMusic,
    TabTime,
    TabDevice,
    SessionPrev,
    SessionNext,
    SessionCycle,
    MusicLyric,
    MusicVolume,
    MusicVolumeTrack,
    Prev,
    PlayPause,
    Next,
    SeekBar,
    DeviceMute,
    DeviceVolumeBar,
};

inline constexpr bool is_grid_cell_zone(HitZone z) {
    return z >= HitZone::GridCell0 && z <= HitZone::GridCell7;
}

inline constexpr int grid_cell_index(HitZone z) {
    return is_grid_cell_zone(z)
        ? (static_cast<int>(z) - static_cast<int>(HitZone::GridCell0))
        : -1;
}

inline constexpr HitZone grid_zone_for_index(int idx) {
    return (idx >= 0 && idx < 8)
        ? static_cast<HitZone>(static_cast<int>(HitZone::GridCell0) + idx)
        : HitZone::Outside;
}

struct OverlayGeometry {
    float compact_wave_x = 0.0f;
    OverlayShape shape = OverlayShape::Notch;
    VisualState state = VisualState::Idle;
    float dpi_scale = 1.0f;
    bool visible = true;
    bool mode_grid_open = false;
    bool has_multi_sessions = false;

    RectDip surface_dip{};
    RectPx surface_px{};
    RectDip body_dip{};
    RectPx body_px{};

    StateMetricsDip metrics{};

    // Surface-local DIP rects (0..surface_dip.width, 0..surface_dip.height)
    RectDip local_body{};
    float cover_x = 0.0f;
    float cover_y = 0.0f;
    float cover_size = 0.0f;
    float cover_radius = 0.0f;
    RectDip badge_rect{};

    float title_x = 0.0f;
    float title_y = 0.0f;
    float title_w = 0.0f;
    float title_h = 0.0f;

    float music_wave_x = 0.0f;
    float music_wave_y = 0.0f;
    float music_wave_scale = 1.0f;

    float time_elapsed_x = 0.0f;
    float time_duration_x = 0.0f;
    float time_y = 0.0f;

    RectDip header_mode_hit{};
    RectDip header_eyes_rect{};
    RectDip header_clock_rect{};
    RectDip header_pin_hit{};
    RectDip header_settings_hit{};

    RectDip tab_music{};
    RectDip tab_time{};
    RectDip tab_device{};
    RectDip seek_track{};
    RectDip seek_hit{};
    RectDip prev_hit{};
    RectDip play_hit{};
    RectDip next_hit{};
    RectDip session_prev_hit{};
    RectDip session_next_hit{};
    RectDip lyric_hit{};
    RectDip lyric_rect{};
    RectDip lyric_divider{};
    RectDip music_vol_hit{};
    RectDip music_vol_mute_hit{};
    RectDip music_vol_track{};
    RectDip music_vol_track_hit{};
    RectDip session_hit{};
    RectDip device_mute_hit{};
    RectDip device_vol_track{};
    RectDip device_vol_hit{};

    RectDip wide_music_left_col{};
    RectDip wide_music_right_col{};
    RectDip grid_cells[8]{};
};

StateMetricsDip expanded_metrics_dip(OverlayShape shape, PanelLayoutVariant variant, PanelScale scale);
StateMetricsDip base_metrics_dip(
    OverlayShape shape,
    VisualState state,
    PanelScale scale,
    bool lyrics_open = false,
    PanelTab active_tab = PanelTab::Music,
    bool has_media = true,
    bool mode_grid_open = false,
    int visible_grid_count = 2,
    float compact_width_override_dip = 0.0f);
RectDip max_surface_bounds_dip(OverlayShape shape, PanelScale scale, WorkAreaDip work_area);
RectPx dip_to_px_rect(RectDip r, float dpi_scale);
OverlayGeometry compute_geometry(
    OverlayShape shape,
    VisualState state,
    PanelScale scale,
    WorkAreaDip work_area,
    float dpi_scale,
    bool lyrics_open = false,
    PanelTab active_tab = PanelTab::Music,
    bool has_media = true,
    bool mode_grid_open = false,
    bool has_multi_sessions = false,
    int visible_grid_count = 2,
    float compact_width_override_dip = 0.0f);
bool point_in_rounded_rect(float px, float py, RectDip r, float radius);
bool point_in_surface_contour(const OverlayGeometry& g, float px, float py);
HitZone hit_test_local_dip(
    const OverlayGeometry& g,
    float px,
    float py,
    PanelTab active_tab = PanelTab::Music,
    bool has_multi_sessions = false,
    bool music_volume_open = false,
    const OverlayGeometry* visible_contour = nullptr,
    bool controls_clickable = true,
    bool mode_grid_open = false,
    int visible_grid_count = 2,
    bool has_media = true);

} // namespace gogo::core
