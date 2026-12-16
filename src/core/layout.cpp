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
    bool /*lyrics_open*/,
    PanelTab active_tab,
    bool has_media) {
    if (state == VisualState::Hidden) {
        return StateMetricsDip{};
    }
    const float f = scale_factor(scale);
    if (state == VisualState::Expanded) {
        const auto variant = (active_tab == PanelTab::Music && has_media)
            ? PanelLayoutVariant::Music
            : PanelLayoutVariant::General;
        return expanded_metrics_dip(shape, variant, scale);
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
    // Shape-independent max bounds reserve up to S02 GridWide (568x244) + shoulders + overshoot headroom
    // while preserving an invariant horizontal center across all states and shapes.
    const auto wide_notch = expanded_metrics_dip(OverlayShape::Notch, PanelLayoutVariant::GridWide, scale);
    const auto wide_caps = expanded_metrics_dip(OverlayShape::Capsule, PanelLayoutVariant::GridWide, scale);
    const float pad = 28.0f; // Extra headroom for <=2% spring overshoot & soft shadow
    const float max_w = std::max(wide_notch.width + wide_notch.shoulder * 2.0f, wide_caps.width);
    const float max_h = std::max(wide_notch.height + wide_notch.top_gap, wide_caps.height + wide_caps.top_gap);
    const float total_w = std::min(
        max_w + pad * 2.0f,
        std::max(160.0f, work_area.width));
    const float total_h = std::min(
        max_h + pad,
        std::max(64.0f, work_area.height));
    const float x = std::clamp(
        work_area.x + (work_area.width - total_w) * 0.5f,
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
    bool has_media) {
    OverlayGeometry g{};
    g.shape = shape;
    g.state = state;
    g.dpi_scale = dpi_scale;
    g.surface_dip = max_surface_bounds_dip(shape, scale, work_area);
    g.surface_px = dip_to_px_rect(g.surface_dip, dpi_scale);

    if (state == VisualState::Hidden) {
        g.visible = false;
        return g;
    }

    g.visible = true;
    const auto m = base_metrics_dip(shape, state, scale, lyrics_open, active_tab, has_media);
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
        work_area.x + (work_area.width - body_w) * 0.5f,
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
        // The drawn bars are fixed-size DIPs even when the panel is scaled.
        g.compact_wave_x = lx + body_w - inset - WAVE_WIDTH_DIP;
        g.cover_y = ly + (body_h - g.cover_size) * 0.5f;

        g.title_x = g.cover_x + g.cover_size + 8.0f * f;
        g.title_h = 20.0f * f;
        g.title_y = ly + (body_h - g.title_h) * 0.5f;
        g.title_w = std::max(24.0f, (lx + body_w - 36.0f * f) - g.title_x);
    }

    if (state == VisualState::Expanded) {
        // Slim centered segmented switcher with >= 32 DIP minimum click targets on all scales
        const float tab_gap = 6.0f * f;
        const float tab_y = ly + 10.0f * f;
        const float tab_h = std::max(MIN_BUTTON_TARGET_DIP, 32.0f * f);
        const float tab_w = std::min(88.0f * f, std::max(60.0f * f, (body_w - 64.0f * f - tab_gap * 2.0f) / 3.0f));
        const float tabs_total_w = tab_w * 3.0f + tab_gap * 2.0f;
        const float tabs_x0 = g.local_body.center_x() - tabs_total_w * 0.5f;

        g.tab_music = RectDip{tabs_x0, tab_y, tab_w, tab_h};
        g.tab_time = RectDip{g.tab_music.right() + tab_gap, tab_y, tab_w, tab_h};
        g.tab_device = RectDip{g.tab_time.right() + tab_gap, tab_y, tab_w, tab_h};

        // Hero cover, title & symmetric session arrows (>= 32x32 DIP even at Small 0.9x)
        const float sess_s = std::max(MIN_BUTTON_TARGET_DIP, 34.0f * f);
        g.cover_size = 56.0f * f;
        g.cover_radius = 12.0f * f;
        g.cover_y = g.tab_music.bottom() + 8.0f * f;
        const float sess_y = g.cover_y + (g.cover_size - sess_s) * 0.5f;

        g.session_prev_hit = RectDip{lx + 10.0f * f, sess_y, sess_s, sess_s};
        g.session_next_hit = RectDip{lx + body_w - 10.0f * f - sess_s, sess_y, sess_s, sess_s};
        g.cover_x = std::max(lx + 48.0f * f, g.session_prev_hit.right() + 6.0f);

        g.title_x = g.cover_x + g.cover_size + 14.0f * f;
        g.title_y = g.cover_y + 4.0f * f;
        g.title_h = 22.0f * f;
        g.title_w = std::max(60.0f, (g.session_next_hit.x - 46.0f * f) - g.title_x);

        const float lyric_y = std::max(g.cover_y + g.cover_size, g.title_y + g.title_h + 20.0f * f) + 6.0f * f;
        g.lyric_rect = RectDip{lx + 36.0f * f, lyric_y, std::max(80.0f, body_w - 72.0f * f), 20.0f * f};

        // Bottom transport row (explicit >= 32x32 DIP hit rects at all scales, no overlap)
        const float pp = std::max(MIN_BUTTON_TARGET_DIP, 38.0f * f);
        const float side = std::max(MIN_BUTTON_TARGET_DIP, 34.0f * f);
        const float btn_cy = ly + body_h - 14.0f * f - pp * 0.5f;
        const float cx = g.local_body.center_x();
        const float side_edge_pad = std::min(26.0f * f, std::max(14.0f, body_w * 0.055f));
        const float max_tr_gap = std::max(8.0f, (body_w - side_edge_pad * 2.0f - side * 4.0f - pp - 16.0f) * 0.5f);
        const float tr_gap = std::min(24.0f * f, max_tr_gap);

        g.lyric_hit = RectDip{lx + side_edge_pad, btn_cy - side * 0.5f, side, side};
        g.play_hit = RectDip{cx - pp * 0.5f, btn_cy - pp * 0.5f, pp, pp};
        g.prev_hit = RectDip{g.play_hit.x - tr_gap - side, btn_cy - side * 0.5f, side, side};
        g.next_hit = RectDip{g.play_hit.right() + tr_gap, btn_cy - side * 0.5f, side, side};
        g.music_vol_hit = RectDip{lx + body_w - side_edge_pad - side, btn_cy - side * 0.5f, side, side};
        g.session_hit = g.session_next_hit;

        // Seekbar / Inline volume row placed cleanly above bottom transport row with >= 32 DIP height
        const float seek_bottom_limit = std::min(g.play_hit.y, g.prev_hit.y) - 4.0f * f;
        const float seek_cy = seek_bottom_limit - MIN_BUTTON_TARGET_DIP * 0.5f;
        const float side_time_pad = std::min(84.0f * f, std::max(64.0f, body_w * 0.175f));
        const float track_w = std::max(60.0f, body_w - side_time_pad * 2.0f);
        g.seek_track = RectDip{lx + side_time_pad, seek_cy - 2.0f * f, track_w, 4.0f * f};
        g.seek_hit = RectDip{g.seek_track.x - 4.0f * f, seek_cy - MIN_BUTTON_TARGET_DIP * 0.5f, track_w + 8.0f * f, MIN_BUTTON_TARGET_DIP};

        const float mv_mute_x = lx + std::min(38.0f * f, side_edge_pad + 8.0f);
        g.music_vol_mute_hit = RectDip{mv_mute_x, seek_cy - side * 0.5f, side, side};
        const float mv_tr_x = g.music_vol_mute_hit.right() + 10.0f * f;
        const float mv_tr_right = lx + body_w - std::min(80.0f * f, side_edge_pad + 48.0f);
        const float mv_tr_w = std::max(60.0f, mv_tr_right - mv_tr_x);
        g.music_vol_track = RectDip{mv_tr_x, seek_cy - 3.0f * f, mv_tr_w, 6.0f * f};
        g.music_vol_track_hit = RectDip{g.music_vol_track.x - 4.0f * f, seek_cy - MIN_BUTTON_TARGET_DIP * 0.5f, mv_tr_w + 8.0f * f, MIN_BUTTON_TARGET_DIP};

        // Device tab interactive targets (>= 32x32 DIP with clear separation)
        const float card_x = lx + 23.0f * f;
        const float card_y = g.tab_music.bottom() + 14.0f * f;
        const float card_w = body_w - 46.0f * f;
        g.device_mute_hit = RectDip{card_x, card_y + 10.0f * f, side, side};
        const float dv_x = g.device_mute_hit.right() + 10.0f * f;
        const float dv_w = std::max(60.0f, (card_x + card_w - 72.0f * f) - dv_x);
        g.device_vol_track = RectDip{dv_x, g.device_mute_hit.center_y() - 3.0f * f, dv_w, 6.0f * f};
        g.device_vol_hit = RectDip{dv_x - 4.0f * f, g.device_mute_hit.center_y() - MIN_BUTTON_TARGET_DIP * 0.5f, dv_w + 8.0f * f, MIN_BUTTON_TARGET_DIP};

        // Prepared Sprint 02 wide-music & 4x2 mode grid helper metrics
        const auto wide_m = expanded_metrics_dip(shape, PanelLayoutVariant::MusicWideLyrics, scale);
        const float w_left_edge = g.surface_dip.width * 0.5f - wide_m.width * 0.5f;
        const float pad_h = 23.0f * f;
        const float col_top = ly + 50.0f * f;
        const float left_col_w = (wide_m.width - pad_h * 2.0f) * 0.50f;
        g.wide_music_left_col = RectDip{w_left_edge + pad_h, col_top, left_col_w, 84.0f * f};
        g.wide_music_right_col = RectDip{g.wide_music_left_col.right() + 18.0f * f, col_top, (w_left_edge + wide_m.width - pad_h) - (g.wide_music_left_col.right() + 18.0f * f), 84.0f * f};

        const auto grid_m = expanded_metrics_dip(shape, PanelLayoutVariant::Grid, scale);
        const float gx0 = g.surface_dip.width * 0.5f - grid_m.width * 0.5f + pad_h;
        const float gy0 = ly + 48.0f * f;
        const float grid_w = grid_m.width - pad_h * 2.0f;
        const float grid_h = 177.0f * f;
        const float cell_gx = 6.0f * f;
        const float cell_gy = 4.0f * f;
        const float cell_w = (grid_w - cell_gx * 3.0f) * 0.25f;
        const float cell_h = (grid_h - cell_gy) * 0.5f;
        for (int i = 0; i < 8; ++i) {
            const int col = i % 4;
            const int row = i / 4;
            g.grid_cells[i] = RectDip{
                gx0 + col * (cell_w + cell_gx),
                gy0 + row * (cell_h + cell_gy),
                cell_w,
                cell_h,
            };
        }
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
    // Notch: square top corners flush at y = local_body.y, rounded bottom corners, + symmetric tangent shoulders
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
    bool controls_clickable) {
    const OverlayGeometry& contour = visible_contour ? *visible_contour : g;
    if (!point_in_surface_contour(contour, px, py)) {
        return HitZone::Outside;
    }
    if (g.state == VisualState::Expanded && controls_clickable) {
        if (g.tab_music.contains(px, py)) return HitZone::TabMusic;
        if (g.tab_time.contains(px, py)) return HitZone::TabTime;
        if (g.tab_device.contains(px, py)) return HitZone::TabDevice;
        if (active_tab == PanelTab::Music) {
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
