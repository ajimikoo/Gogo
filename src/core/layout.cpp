#include "layout.hpp"

#include <algorithm>
#include <cmath>

namespace gogo::core {

StateMetricsDip expanded_metrics_dip(OverlayShape shape, PanelLayoutVariant variant, PanelScale scale) {
    const float f = scale_factor(scale);
    float w = 480.0f;
    float h = 218.0f;
    switch (variant) {
        case PanelLayoutVariant::General:
            w = 480.0f;
            h = 218.0f;
            break;
        case PanelLayoutVariant::Music:
            w = 480.0f;
            h = 232.0f;
            break;
        case PanelLayoutVariant::MusicWideLyrics:
            w = 568.0f;
            h = 232.0f;
            break;
        case PanelLayoutVariant::Grid:
            w = 480.0f;
            h = 244.0f;
            break;
        case PanelLayoutVariant::GridWide:
            w = 568.0f;
            h = 244.0f;
            break;
    }
    return StateMetricsDip{
        w * f,
        h * f,
        34.0f * f,
        (shape == OverlayShape::Notch) ? (NOTCH_EXPANDED_SHOULDER_DIP * f) : 0.0f,
        (shape == OverlayShape::Notch) ? 0.0f : CAPSULE_TOP_GAP_DIP,
    };
}

StateMetricsDip base_metrics_dip(
    OverlayShape shape,
    VisualState state,
    PanelScale scale,
    bool lyrics_open,
    PanelTab active_tab,
    bool has_media,
    bool mode_grid_open,
    int visible_grid_count) {
    if (state == VisualState::Hidden) {
        return StateMetricsDip{};
    }
    const float f = scale_factor(scale);
    if (state == VisualState::Expanded) {
        const bool is_wide = (active_tab == PanelTab::Music && has_media && lyrics_open);
        PanelLayoutVariant variant = PanelLayoutVariant::General;
        if (mode_grid_open) {
            variant = is_wide ? PanelLayoutVariant::GridWide : PanelLayoutVariant::Grid;
        } else if (active_tab == PanelTab::Music && has_media) {
            variant = lyrics_open ? PanelLayoutVariant::MusicWideLyrics : PanelLayoutVariant::Music;
        }
        auto metrics = expanded_metrics_dip(shape, variant, scale);
        if (mode_grid_open && visible_grid_count <= 4) metrics.height = 156.0f * f;
        return metrics;
    }

    float w = 0.0f;
    float h = 0.0f;
    float r = 0.0f;
    switch (state) {
        case VisualState::Idle:
        case VisualState::CompactMusic:
            w = state == VisualState::Idle ? 120.0f : 192.0f;
            h = 30.0f;
            r = shape == OverlayShape::Notch ? 11.0f : h * 0.5f;
            break;
        case VisualState::Hud:
            w = 244.0f;
            h = 48.0f;
            r = (shape == OverlayShape::Notch) ? 20.0f : 24.0f;
            break;
        case VisualState::Expanded:
        case VisualState::Hidden:
            break;
    }
    if (shape == OverlayShape::Notch) {
        return StateMetricsDip{
            w * f,
            h * f,
            r * f,
            NOTCH_SHOULDER_DIP * f,
            0.0f,
        };
    }
    return StateMetricsDip{
        w * f,
        h * f,
        r * f,
        0.0f,
        CAPSULE_TOP_GAP_DIP,
    };
}

RectDip max_surface_bounds_dip(OverlayShape /*shape*/, PanelScale scale, WorkAreaDip work_area) {
    const auto wide_notch = expanded_metrics_dip(OverlayShape::Notch, PanelLayoutVariant::GridWide, scale);
    const auto wide_caps = expanded_metrics_dip(OverlayShape::Capsule, PanelLayoutVariant::GridWide, scale);
    const float pad = 28.0f;
    const float max_w = std::max(wide_notch.width + wide_notch.shoulder * 2.0f, wide_caps.width);
    const float max_h = std::max(wide_notch.height + wide_notch.top_gap, wide_caps.height + wide_caps.top_gap);
    const float total_w = std::min(
        max_w + pad * 2.0f,
        std::max(160.0f, work_area.width));
    const float total_h = std::min(
        max_h + pad,
        std::max(64.0f, work_area.height));
    const float x = std::clamp(
        work_area.center_x() - total_w * 0.5f,
        work_area.x,
        work_area.x + work_area.width - total_w);
    return RectDip{x, work_area.y, total_w, total_h};
}

RectPx dip_to_px_rect(RectDip r, float dpi_scale) {
    const int32_t x0 = static_cast<int32_t>(std::lround(r.x * dpi_scale));
    const int32_t y0 = static_cast<int32_t>(std::lround(r.y * dpi_scale));
    const int32_t x1 = static_cast<int32_t>(std::lround(r.right() * dpi_scale));
    const int32_t y1 = static_cast<int32_t>(std::lround(r.bottom() * dpi_scale));
    return RectPx{x0, y0, std::max(0, x1 - x0), std::max(0, y1 - y0)};
}

OverlayGeometry compute_geometry(
    OverlayShape shape,
    VisualState state,
    PanelScale scale,
    WorkAreaDip work_area,
    float dpi_scale,
    bool lyrics_open,
    PanelTab active_tab,
    bool has_media,
    bool mode_grid_open,
    bool has_multi_sessions,
    int visible_grid_count) {
    OverlayGeometry g{};
    g.shape = shape;
    g.state = state;
    g.dpi_scale = dpi_scale;
    g.mode_grid_open = mode_grid_open;
    g.has_multi_sessions = has_multi_sessions;
    g.surface_dip = max_surface_bounds_dip(shape, scale, work_area);
    g.surface_px = dip_to_px_rect(g.surface_dip, dpi_scale);

    if (state == VisualState::Hidden) {
        g.visible = false;
        return g;
    }

    g.visible = true;
    const auto m = base_metrics_dip(shape, state, scale, lyrics_open, active_tab, has_media, mode_grid_open, visible_grid_count);
    g.metrics = m;

    const float max_body_w = std::max(96.0f, work_area.width - SCREEN_MARGIN_DIP * 2.0f - m.shoulder * 2.0f);
    const float body_w = std::min(m.width, max_body_w);
    const float body_h = std::min(m.height, std::max(22.0f, work_area.height - SCREEN_MARGIN_DIP - m.top_gap));
    g.metrics.width = body_w;
    g.metrics.height = body_h;
    if (body_h < m.height) {
        g.metrics.corner_radius = std::min(m.corner_radius, body_h * 0.5f);
    }

    const float body_x = std::clamp(
        work_area.center_x() - body_w * 0.5f,
        work_area.x + SCREEN_MARGIN_DIP,
        work_area.x + work_area.width - SCREEN_MARGIN_DIP - body_w);
    const float body_y = work_area.y + m.top_gap;

    g.body_dip = RectDip{body_x, body_y, body_w, body_h};
    g.body_px = dip_to_px_rect(g.body_dip, dpi_scale);

    const float lx = body_x - g.surface_dip.x;
    const float ly = body_y - g.surface_dip.y;
    g.local_body = RectDip{lx, ly, body_w, body_h};

    const float f = scale_factor(scale);

    if (state == VisualState::CompactMusic || state == VisualState::Idle) {
        g.cover_size = 22.0f * f;
        const bool capsule = shape == OverlayShape::Capsule;
        const float inset = (capsule ? 10.0f : 9.0f) * f;
        g.cover_radius = (capsule ? 9.0f : 6.0f) * f;
        g.cover_x = lx + inset;
        g.compact_wave_x = lx + body_w - inset - WAVE_WIDTH_DIP;
        g.cover_y = ly + (body_h - g.cover_size) * 0.5f;

        g.title_x = g.cover_x + g.cover_size + 8.0f * f;
        g.title_h = 20.0f * f;
        g.title_y = ly + (body_h - g.title_h) * 0.5f;
        g.title_w = std::max(24.0f, (lx + body_w - 36.0f * f) - g.title_x);
    }

    if (state == VisualState::Expanded) {
        const float pad_h = std::min(23.0f * f, std::max(12.0f, body_w * 0.05f));
        const float pad_top = 11.0f * f;
        const float pad_bot = 17.0f * f;
        const float cx = g.local_body.center_x();

        // Selat 05 Stable Header: Left mode opener, Center Laguna eyes, Right clock + Pin + Settings
        const float hdr_cy = ly + pad_top + 15.5f * f;
        const float hdr_h = std::max(MIN_BUTTON_TARGET_DIP, 32.0f * f);
        const float hdr_y = hdr_cy - hdr_h * 0.5f;
        const float mode_w = std::clamp(118.0f * f, 88.0f, body_w * 0.34f);
        g.header_mode_hit = RectDip{lx + pad_h - 4.0f * f, hdr_y, mode_w, hdr_h};

        const float eyes_w = 24.0f * f;
        g.header_eyes_rect = RectDip{cx - eyes_w * 0.5f, hdr_cy - 11.0f * f, eyes_w, 22.0f * f};

        const float hdr_btn_w = std::max(MIN_BUTTON_TARGET_DIP, 32.0f * f);
        const float hdr_gap = 4.0f * f;
        g.header_settings_hit = RectDip{lx + body_w - pad_h + 4.0f * f - hdr_btn_w, hdr_y, hdr_btn_w, hdr_h};
        g.header_pin_hit = RectDip{g.header_settings_hit.x - hdr_gap - hdr_btn_w, hdr_y, hdr_btn_w, hdr_h};
        const float clk_w = 46.0f * f;
        g.header_clock_rect = RectDip{g.header_pin_hit.x - 9.0f * f - clk_w, hdr_cy - 9.0f * f, clk_w, 18.0f * f};

        // Keep legacy tab rects non-overlapping in case external callers inspect them
        g.tab_music = g.header_mode_hit;
        g.tab_time = g.header_pin_hit;
        g.tab_device = g.header_settings_hit;

        // Center each populated row independently, including a partial last row.
        const int count = std::clamp(visible_grid_count, 0, 8);
        const int rows = count > 4 ? 2 : 1;
        const float gap = 6.0f * f;
        const float cell_w = std::min(104.0f * f,
            (body_w - pad_h * 2.0f + gap) / std::max(1, std::min(count, 4)) - gap);
        const float cell_h = std::min(88.0f * f, (body_h - 64.0f * f - gap * (rows - 1)) / rows);
        for (int i = 0; i < count; ++i) {
            const int row = i / 4;
            const int columns = std::min(4, count - row * 4);
            const float offset = (i % 4 - (columns - 1) * 0.5f) * (cell_w + gap);
            g.grid_cells[i] = {cx + offset - cell_w * 0.5f,
                ly + 50.0f * f + row * (cell_h + gap), cell_w, cell_h};
        }

        // Music Expanded (480x232 single-column or 568x232 wide lyrics)
        const float music_top = std::max(g.header_mode_hit.bottom() + 4.0f * f, ly + 50.0f * f);
        g.cover_size = 78.0f * f;
        g.cover_radius = 16.0f * f;
        g.cover_y = music_top + 2.0f * f;

        const float sess_w = std::max(MIN_BUTTON_TARGET_DIP, 32.0f * f);
        const float sess_h = std::max(MIN_BUTTON_TARGET_DIP, 44.0f * f);
        const float sess_y = g.cover_y + (g.cover_size - sess_h) * 0.5f;
        if (has_multi_sessions) {
            g.session_prev_hit = RectDip{lx + 6.0f * f, sess_y, sess_w, sess_h};
            g.session_next_hit = RectDip{lx + body_w - 6.0f * f - sess_w, sess_y, sess_w, sess_h};
            g.cover_x = std::max(lx + pad_h + 23.0f * f, g.session_prev_hit.right() + 6.0f * f);
        } else {
            g.session_prev_hit = RectDip{};
            g.session_next_hit = RectDip{};
            g.cover_x = lx + pad_h;
        }
        const float badge_s = 23.0f * f;
        g.badge_rect = RectDip{
            g.cover_x + g.cover_size - badge_s + 3.0f * f,
            g.cover_y + g.cover_size - badge_s + 3.0f * f,
            badge_s,
            badge_s,
        };

        const float right_edge = has_multi_sessions
            ? (g.session_next_hit.x - 6.0f * f)
            : (lx + body_w - pad_h);

        if (lyrics_open) {
            const float div_x = std::clamp(cx - 18.0f * f,
                g.cover_x + 160.0f * f, g.cover_x + 220.0f * f);
            g.lyric_divider = RectDip{div_x, music_top + 2.0f * f, 1.0f, 80.0f * f};
            const float lyric_x = div_x + 13.0f * f;
            g.lyric_rect = RectDip{lyric_x, music_top, std::max(80.0f, right_edge - lyric_x), 84.0f * f};

            g.title_x = g.cover_x + g.cover_size + 16.0f * f;
            g.title_y = g.cover_y + 4.0f * f;
            g.title_h = 26.0f * f;
            g.title_w = std::max(32.0f, (div_x - 10.0f * f) - g.title_x);
            g.music_wave_x = g.title_x;
            g.music_wave_y = g.title_y + 52.0f * f;
            g.music_wave_scale = 1.0f;

            g.wide_music_left_col = RectDip{g.cover_x, music_top, (div_x - 8.0f * f) - g.cover_x, 84.0f * f};
            g.wide_music_right_col = g.lyric_rect;
        } else {
            g.lyric_divider = RectDip{};
            g.lyric_rect = RectDip{};
            g.music_wave_scale = 1.28f;
            const float scaled_wave_w = WAVE_WIDTH_DIP * g.music_wave_scale;
            g.music_wave_x = right_edge - scaled_wave_w - 6.0f * f;
            g.music_wave_y = g.cover_y + (g.cover_size - 14.0f) * 0.5f;

            g.title_x = g.cover_x + g.cover_size + 16.0f * f;
            g.title_y = g.cover_y + 15.0f * f;
            g.title_h = 26.0f * f;
            g.title_w = std::max(60.0f, (g.music_wave_x - 12.0f * f) - g.title_x);

            g.wide_music_left_col = RectDip{g.cover_x, music_top, right_edge - g.cover_x, 84.0f * f};
            g.wide_music_right_col = RectDip{};
        }

        // Bottom transport row: Play/Pause (41x41), Prev/Next (36x36), Lyrics (36x36), Volume (36x36)
        const float pp = std::max(MIN_BUTTON_TARGET_DIP, 41.0f * f);
        const float side = std::max(MIN_BUTTON_TARGET_DIP, 36.0f * f);
        const float btn_cy = ly + body_h - pad_bot - pp * 0.5f;
        const float max_tr_gap = std::max(8.0f, (body_w - pad_h * 2.0f - side * 4.0f - pp - 16.0f) * 0.5f);
        const float tr_gap = std::min(17.0f * f, max_tr_gap);

        g.lyric_hit = RectDip{lx + pad_h, btn_cy - side * 0.5f, side, side};
        g.play_hit = RectDip{cx - pp * 0.5f, btn_cy - pp * 0.5f, pp, pp};
        g.prev_hit = RectDip{g.play_hit.x - tr_gap - side, btn_cy - side * 0.5f, side, side};
        g.next_hit = RectDip{g.play_hit.right() + tr_gap, btn_cy - side * 0.5f, side, side};
        g.music_vol_hit = RectDip{lx + body_w - pad_h - side, btn_cy - side * 0.5f, side, side};
        g.session_hit = g.session_next_hit;

        // Seekbar / Inline Volume row (zero overlap with cover/badge above and transport below)
        const float seek_bottom_limit = std::min(g.play_hit.y, g.prev_hit.y) - 4.0f * f;
        const float seek_cy = seek_bottom_limit - MIN_BUTTON_TARGET_DIP * 0.5f;
        const float time_w = 40.0f * f;
        const float time_gap = 8.0f * f;
        g.time_elapsed_x = lx + pad_h;
        g.time_duration_x = lx + body_w - pad_h - time_w;
        g.time_y = seek_cy - 8.0f;

        const float seek_x = g.time_elapsed_x + time_w + time_gap;
        const float seek_r = g.time_duration_x - time_gap;
        const float track_w = std::max(60.0f, seek_r - seek_x);
        g.seek_track = RectDip{seek_x, seek_cy - 1.5f * f, track_w, 3.0f * f};
        g.seek_hit = RectDip{g.seek_track.x - 4.0f * f, seek_cy - MIN_BUTTON_TARGET_DIP * 0.5f, track_w + 8.0f * f, MIN_BUTTON_TARGET_DIP};

        g.music_vol_mute_hit = RectDip{lx + pad_h, seek_cy - MIN_BUTTON_TARGET_DIP * 0.5f, side, MIN_BUTTON_TARGET_DIP};
        const float mv_tr_x = g.music_vol_mute_hit.right() + 10.0f * f;
        const float mv_tr_right = lx + body_w - pad_h - 42.0f * f;
        const float mv_tr_w = std::max(60.0f, mv_tr_right - mv_tr_x);
        g.music_vol_track = RectDip{mv_tr_x, seek_cy - 2.0f * f, mv_tr_w, 4.0f * f};
        g.music_vol_track_hit = RectDip{g.music_vol_track.x - 4.0f * f, seek_cy - MIN_BUTTON_TARGET_DIP * 0.5f, mv_tr_w + 8.0f * f, MIN_BUTTON_TARGET_DIP};

        // Device mode interactive targets
        const float card_x = lx + pad_h;
        const float card_y = ly + 54.0f * f;
        const float card_w = body_w - pad_h * 2.0f;
        g.device_mute_hit = RectDip{card_x + 12.0f * f, card_y + 92.0f * f, side, std::max(MIN_BUTTON_TARGET_DIP, side)};
        const float dv_x = g.device_mute_hit.right() + 10.0f * f;
        const float dv_w = std::max(60.0f, (card_x + card_w - 58.0f * f) - dv_x);
        g.device_vol_track = RectDip{dv_x, g.device_mute_hit.center_y() - 2.5f * f, dv_w, 5.0f * f};
        g.device_vol_hit = RectDip{dv_x - 4.0f * f, g.device_mute_hit.center_y() - MIN_BUTTON_TARGET_DIP * 0.5f, dv_w + 8.0f * f, MIN_BUTTON_TARGET_DIP};
    }

    return g;
}

bool point_in_rounded_rect(float px, float py, RectDip r, float radius) {
    if (!r.contains(px, py)) {
        return false;
    }
    const float rad = std::clamp(radius, 0.0f, std::min(r.width, r.height) * 0.5f);
    if (rad <= 0.0f) {
        return true;
    }
    const float ix0 = r.x + rad;
    const float ix1 = r.right() - rad;
    const float iy0 = r.y + rad;
    const float iy1 = r.bottom() - rad;
    if ((px >= ix0 && px <= ix1) || (py >= iy0 && py <= iy1)) {
        return true;
    }
    const float cx = (px < ix0) ? ix0 : ix1;
    const float cy = (py < iy0) ? iy0 : iy1;
    const float dx = px - cx;
    const float dy = py - cy;
    return (dx * dx + dy * dy) <= (rad * rad);
}

bool point_in_surface_contour(const OverlayGeometry& g, float px, float py) {
    if (!g.visible) {
        return false;
    }
    if (g.shape == OverlayShape::Capsule) {
        return point_in_rounded_rect(px, py, g.local_body, g.metrics.corner_radius);
    }
    if (py < g.local_body.y || py > g.local_body.bottom()) {
        return false;
    }
    if (px >= g.local_body.x && px <= g.local_body.right()) {
        if (py <= g.local_body.bottom() - g.metrics.corner_radius) {
            return true;
        }
        return point_in_rounded_rect(px, py, g.local_body, g.metrics.corner_radius);
    }
    const float sh = g.metrics.shoulder;
    if (sh > 0.0f && py <= g.local_body.y + sh) {
        if (px >= g.local_body.x - sh && px < g.local_body.x) {
            const float cx = g.local_body.x - sh;
            const float cy = g.local_body.y + sh;
            const float dx = px - cx;
            const float dy = py - cy;
            return (dx * dx + dy * dy) >= (sh * sh);
        }
        if (px > g.local_body.right() && px <= g.local_body.right() + sh) {
            const float cx = g.local_body.right() + sh;
            const float cy = g.local_body.y + sh;
            const float dx = px - cx;
            const float dy = py - cy;
            return (dx * dx + dy * dy) >= (sh * sh);
        }
    }
    return false;
}

HitZone hit_test_local_dip(
    const OverlayGeometry& g,
    float px,
    float py,
    PanelTab active_tab,
    bool has_multi_sessions,
    bool music_volume_open,
    const OverlayGeometry* visible_contour,
    bool controls_clickable,
    bool mode_grid_open,
    int visible_grid_count,
    bool has_media) {
    const OverlayGeometry& contour = visible_contour ? *visible_contour : g;
    if (!point_in_surface_contour(contour, px, py)) {
        return HitZone::Outside;
    }
    if (g.state == VisualState::Expanded && controls_clickable) {
        if (g.header_mode_hit.contains(px, py)) return HitZone::HeaderMode;
        if (g.header_pin_hit.contains(px, py)) return HitZone::HeaderPin;
        if (g.header_settings_hit.contains(px, py)) return HitZone::HeaderSettings;

        if (mode_grid_open) {
            const int n = std::clamp(visible_grid_count, 0, 8);
            for (int i = 0; i < n; ++i) {
                if (g.grid_cells[i].contains(px, py)) {
                    return grid_zone_for_index(i);
                }
            }
            return HitZone::Body;
        }

        if (active_tab == PanelTab::Music && has_media) {
            if (has_multi_sessions) {
                if (g.session_prev_hit.contains(px, py)) return HitZone::SessionPrev;
                if (g.session_next_hit.contains(px, py)) return HitZone::SessionNext;
            }
            if (g.lyric_hit.contains(px, py)) return HitZone::MusicLyric;
            if (g.music_vol_hit.contains(px, py)) return HitZone::MusicVolume;
            if (g.play_hit.contains(px, py)) return HitZone::PlayPause;
            if (g.prev_hit.contains(px, py)) return HitZone::Prev;
            if (g.next_hit.contains(px, py)) return HitZone::Next;
            if (music_volume_open) {
                if (g.music_vol_mute_hit.contains(px, py)) return HitZone::DeviceMute;
                if (g.music_vol_track_hit.contains(px, py)) return HitZone::MusicVolumeTrack;
            } else {
                if (g.seek_hit.contains(px, py)) return HitZone::SeekBar;
            }
        } else if (active_tab == PanelTab::Device) {
            if (g.device_mute_hit.contains(px, py)) return HitZone::DeviceMute;
            if (g.device_vol_hit.contains(px, py)) return HitZone::DeviceVolumeBar;
        }
    }
    return HitZone::Body;
}

} // namespace gogo::core
