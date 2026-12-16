#include "layout.hpp"

#include <algorithm>
#include <cmath>

namespace gogo::core {

StateMetricsDip base_metrics_dip(OverlayShape shape, VisualState state, PanelScale scale, bool lyrics_open) {
    const float f = scale_factor(scale);
    float w = 0.0f;
    float h = 0.0f;
    float r = 0.0f;
    const float lyric_extra = lyrics_open ? 26.0f : 0.0f;
    if (state == VisualState::Hidden) {
        return StateMetricsDip{};
    }
    if (shape == OverlayShape::Notch) {
        switch (state) {
            case VisualState::Idle: w = 120.0f; h = 19.0f; r = 6.0f; break;
            case VisualState::CompactMusic: w = 176.0f; h = 34.0f; r = 12.0f; break;
            case VisualState::Expanded: w = 380.0f; h = 164.0f + lyric_extra; r = 36.0f; break;
            case VisualState::Hud: w = 244.0f; h = 48.0f; r = 20.0f; break;
            case VisualState::Hidden: break;
        }
        return StateMetricsDip{
            w * f,
            h * f,
            r * f,
            (state == VisualState::Idle ? NOTCH_IDLE_SHOULDER_DIP :
             state == VisualState::Expanded ? NOTCH_EXPANDED_SHOULDER_DIP : NOTCH_SHOULDER_DIP) * f,
            0.0f,
        };
    }

    switch (state) {
        case VisualState::Idle: w = 108.0f; h = 28.0f; r = 14.0f; break;
        case VisualState::CompactMusic: w = 164.0f; h = 32.0f; r = 16.0f; break;
        case VisualState::Expanded: w = 360.0f; h = 158.0f + lyric_extra; r = 26.0f; break;
        case VisualState::Hud: w = 232.0f; h = 44.0f; r = 22.0f; break;
        case VisualState::Hidden: break;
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
    // Shape-independent max bounds keep surface CenterX fixed across Notch <-> Capsule & Lyrics switches.
    const auto exp_notch = base_metrics_dip(OverlayShape::Notch, VisualState::Expanded, scale, true);
    const auto exp_caps = base_metrics_dip(OverlayShape::Capsule, VisualState::Expanded, scale, true);
    const float pad = 28.0f; // Extra headroom for spring overshoot and subtle shadow
    const float max_w = std::max(exp_notch.width + exp_notch.shoulder * 2.0f, exp_caps.width);
    const float max_h = std::max(exp_notch.height + exp_notch.top_gap, exp_caps.height + exp_caps.top_gap);
    const float total_w = std::min(
        max_w + pad * 2.0f,
        std::max(160.0f, work_area.width - SCREEN_MARGIN_DIP * 2.0f));
    const float total_h = max_h + pad;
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
    bool lyrics_open) {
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
    const auto m = base_metrics_dip(shape, state, scale, lyrics_open);
    g.metrics = m;

    const float max_body_w = std::max(96.0f, work_area.width - SCREEN_MARGIN_DIP * 2.0f - m.shoulder * 2.0f);
    const float body_w = std::min(m.width, max_body_w);
    const float body_h = std::min(m.height, std::max(32.0f, work_area.height - SCREEN_MARGIN_DIP));
    g.metrics.width = body_w;
    g.metrics.height = body_h;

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
        g.cover_radius = (shape == OverlayShape::Capsule ? 9.0f : 6.0f) * f;
        g.cover_x = lx + (shape == OverlayShape::Capsule ? 10.0f : 9.0f) * f;
        g.cover_y = ly + (body_h - g.cover_size) * 0.5f;

        g.title_x = g.cover_x + g.cover_size + 8.0f * f;
        g.title_h = 20.0f * f;
        g.title_y = ly + (body_h - g.title_h) * 0.5f;
        g.title_w = std::max(24.0f, (lx + body_w - 34.0f * f) - g.title_x);
    }

    if (state == VisualState::Expanded) {
        // Slim centered segmented switcher (32 DIP accessible hit target, 22 DIP visual capsule)
        const float tab_gap = 4.0f * f;
        const float tab_y = ly + 6.0f * f;
        const float tab_h = MIN_BUTTON_TARGET_DIP;
        const float tab_w = std::min(68.0f * f, std::max(56.0f * f, (body_w - 48.0f * f - tab_gap * 2.0f) / 3.0f));
        const float tabs_total_w = tab_w * 3.0f + tab_gap * 2.0f;
        const float tabs_x0 = g.local_body.center_x() - tabs_total_w * 0.5f;

        g.tab_music = RectDip{tabs_x0, tab_y, tab_w, tab_h};
        g.tab_time = RectDip{g.tab_music.right() + tab_gap, tab_y, tab_w, tab_h};
        g.tab_device = RectDip{g.tab_time.right() + tab_gap, tab_y, tab_w, tab_h};

        g.cover_size = 48.0f * f;
        g.cover_radius = 11.0f * f;
        g.cover_x = lx + 42.0f * f;
        g.cover_y = g.tab_music.bottom() + 4.0f * f;

        g.session_prev_hit = RectDip{lx + 6.0f * f, g.cover_y + 8.0f * f, 32.0f * f, 32.0f * f};
        g.session_next_hit = RectDip{lx + body_w - 38.0f * f, g.cover_y + 8.0f * f, 32.0f * f, 32.0f * f};

        g.title_x = g.cover_x + g.cover_size + 12.0f * f;
        g.title_y = g.cover_y + 4.0f * f;
        g.title_h = 20.0f * f;
        g.title_w = std::max(60.0f, (lx + body_w - 78.0f * f) - g.title_x);

        g.lyric_rect = RectDip{lx + 42.0f * f, g.cover_y + g.cover_size + 6.0f * f, std::max(80.0f, body_w - 84.0f * f), 20.0f * f};

        // Inline timestamps flank the seekbar cleanly on one iOS row (swaps cleanly with inline volume row)
        const float seek_y = ly + body_h - 58.0f * f;
        const float side_time_pad = 80.0f * f;
        const float track_w = std::max(60.0f, body_w - side_time_pad * 2.0f);
        g.seek_track = RectDip{lx + side_time_pad, seek_y, track_w, 4.0f * f};
        g.seek_hit = RectDip{g.seek_track.x - 4.0f * f, seek_y - 10.0f * f, track_w + 8.0f * f, 22.0f * f};

        g.music_vol_mute_hit = RectDip{lx + 36.0f * f, seek_y - 14.0f * f, 32.0f * f, 32.0f * f};
        g.music_vol_track = RectDip{lx + 74.0f * f, seek_y - 1.0f * f, std::max(60.0f, body_w - 152.0f * f), 6.0f * f};
        g.music_vol_track_hit = RectDip{g.music_vol_track.x - 4.0f * f, seek_y - 14.0f * f, g.music_vol_track.width + 8.0f * f, 32.0f * f};

        const float btn_cy = ly + body_h - 24.0f * f;
        const float cx = g.local_body.center_x();
        const float pp = 36.0f * f;
        const float side = 34.0f * f;
        g.lyric_hit = RectDip{lx + 24.0f * f, btn_cy - side * 0.5f, side, side};
        g.play_hit = RectDip{cx - pp * 0.5f, btn_cy - pp * 0.5f, pp, pp};
        g.prev_hit = RectDip{g.play_hit.x - 22.0f * f - side, btn_cy - side * 0.5f, side, side};
        g.next_hit = RectDip{g.play_hit.right() + 22.0f * f, btn_cy - side * 0.5f, side, side};
        g.music_vol_hit = RectDip{lx + body_w - 24.0f * f - side, btn_cy - side * 0.5f, side, side};
        g.session_hit = g.session_next_hit;

        // Device tab interactive targets (>= 32 DIP tall)
        const float card_x = lx + 20.0f * f;
        const float card_y = g.tab_music.bottom() + 6.0f * f;
        const float card_w = body_w - 40.0f * f;
        g.device_mute_hit = RectDip{card_x, card_y + 12.0f * f, 34.0f * f, 34.0f * f};
        g.device_vol_track = RectDip{card_x + 42.0f * f, card_y + 26.0f * f, std::max(60.0f, card_w - 118.0f * f), 6.0f * f};
        g.device_vol_hit = RectDip{g.device_vol_track.x - 4.0f * f, card_y + 12.0f * f, g.device_vol_track.width + 8.0f * f, 34.0f * f};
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
    // Notch: square top corners flush at y = local_body.y, rounded bottom corners, + state-dependent concave shoulders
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
    bool music_volume_open) {
    if (!point_in_surface_contour(g, px, py)) {
        return HitZone::Outside;
    }
    if (g.state == VisualState::Expanded) {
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
