#pragma once

#include "layout.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>

namespace gogo::core {

struct SpringTuning {
    float damping_ratio = 0.85f;
    int period_ms = 56;
};

struct ShellMotionConfig {
    SpringTuning open_width{0.82f, 47};
    SpringTuning open_height{0.85f, 49};
    SpringTuning open_radius{0.84f, 48};
    SpringTuning close_width{0.90f, 43};
    SpringTuning close_height{0.91f, 40};
    SpringTuning close_radius{0.90f, 42};
    SpringTuning tab_resize{0.86f, 50};
    SpringTuning auxiliary{0.88f, 48};
};

inline constexpr ShellMotionConfig SELAT05_MOTION{};

// Analytic estimate used for hit testing. Validate against the separate pixel probe.
struct SpringScalar {
    float pos0 = 0.0f;
    float vel0 = 0.0f;
    float target = 0.0f;
    float damping_ratio = 0.85f;
    int period_ms = 56;
    uint64_t start_ms = 0;

    void snap(float value, uint64_t now_ms = 0) {
        pos0 = value;
        vel0 = 0.0f;
        target = value;
        start_ms = now_ms;
    }

    void eval_at(uint64_t now_ms, float& out_pos, float& out_vel) const {
        if (now_ms <= start_ms || std::abs(pos0 - target) < 1e-4f && std::abs(vel0) < 1e-4f) {
            out_pos = (now_ms <= start_ms) ? pos0 : target;
            out_vel = (now_ms <= start_ms) ? vel0 : 0.0f;
            return;
        }
        const double t = static_cast<double>(now_ms - start_ms) / 1000.0;
        const double tau = std::max(0.001, static_cast<double>(period_ms) / 1000.0);
        const double wn = 1.0 / tau;
        const double z = std::max(0.01, static_cast<double>(damping_ratio));
        const double c1 = static_cast<double>(pos0) - static_cast<double>(target);
        const double v0 = static_cast<double>(vel0);

        if (z < 0.9999) {
            const double root = std::sqrt(1.0 - z * z);
            const double wd = wn * root;
            const double c2 = (v0 + z * wn * c1) / wd;
            const double env = std::exp(-z * wn * t);
            const double co = std::cos(wd * t);
            const double si = std::sin(wd * t);
            out_pos = target + static_cast<float>(env * (c1 * co + c2 * si));
            out_vel = static_cast<float>(env * ((-z * wn * c1 + wd * c2) * co - (wd * c1 + z * wn * c2) * si));
        } else {
            const double c2 = v0 + wn * c1;
            const double env = std::exp(-wn * t);
            out_pos = target + static_cast<float>(env * (c1 + c2 * t));
            out_vel = static_cast<float>(env * (v0 - wn * c2 * t));
        }

        if (std::abs(out_pos - target) < 0.001f && std::abs(out_vel) < 0.05f) {
            out_pos = target;
            out_vel = 0.0f;
        }
    }

    float position(uint64_t now_ms) const {
        float p = target;
        float v = 0.0f;
        eval_at(now_ms, p, v);
        return p;
    }

    void set_target(uint64_t now_ms, float new_target, SpringTuning tuning, bool slow_motion, bool immediate) {
        if (immediate) {
            snap(new_target, now_ms);
            return;
        }
        const int eff_period = std::max(1, slow_motion ? tuning.period_ms * 4 : tuning.period_ms);
        if (std::abs(target - new_target) < 0.01f) {
            return;
        }
        float cur_p = pos0;
        float cur_v = vel0;
        eval_at(now_ms, cur_p, cur_v);
        pos0 = cur_p;
        vel0 = cur_v;
        target = new_target;
        damping_ratio = tuning.damping_ratio;
        period_ms = eff_period;
        start_ms = now_ms;
    }

    bool is_settled(uint64_t now_ms, float eps_pos = 0.25f, float eps_vel = 2.0f) const {
        float p = target;
        float v = 0.0f;
        eval_at(now_ms, p, v);
        return std::abs(p - target) <= eps_pos && std::abs(v) <= eps_vel;
    }
};

struct ShellStart {
    float width = 0.0f;
    float height = 0.0f;
    float initial_width = 0.0f;
    float initial_height = 0.0f;
};

class ShellMotionModel {
public:
    void snap_to(const StateMetricsDip& m, OverlayShape shape, bool visible, uint64_t now_ms) {
        primed_ = false;
        visible_target_ = visible;
        const float shoulder = (shape == OverlayShape::Notch) ? m.shoulder : 0.0f;
        width_.snap(m.width, now_ms);
        height_.snap(m.height, now_ms);
        radius_.snap(m.corner_radius, now_ms);
        shoulder_.snap(shoulder, now_ms);
        top_gap_.snap(m.top_gap, now_ms);
    }

    void retarget(
        const StateMetricsDip& m,
        OverlayShape shape,
        bool visible,
        bool expanding,
        bool collapsing,
        bool slow_motion,
        bool immediate,
        uint64_t now_ms) {
        visible_target_ = visible;
        if (!visible && immediate) {
            snap_to(StateMetricsDip{}, shape, false, now_ms);
            return;
        }
        if (immediate) {
            snap_to(m, shape, visible, now_ms);
            return;
        }
        const float target_sh = (shape == OverlayShape::Notch && visible) ? m.shoulder : 0.0f;
        const auto w_t = expanding ? SELAT05_MOTION.open_width
            : collapsing ? SELAT05_MOTION.close_width
            : SELAT05_MOTION.tab_resize;
        const auto h_t = expanding ? SELAT05_MOTION.open_height
            : collapsing ? SELAT05_MOTION.close_height
            : SELAT05_MOTION.tab_resize;
        const auto r_t = expanding ? SELAT05_MOTION.open_radius : SELAT05_MOTION.close_radius;

        const bool launch = expanding && is_settled(now_ms) && m.width > width_.target;
        primed_ = launch && !slow_motion && width_.target > 0.0f;
        width_.set_target(now_ms, m.width, w_t, slow_motion, false);
        height_.set_target(now_ms, m.height, h_t, slow_motion, false);
        // Give a resting shell an initial velocity proportional to travel. During
        // a reversal set_target already carries the actual derivative forward.
        if (launch) {
            const float rate = slow_motion ? 1.0f : 4.0f;
            width_.vel0 = rate * (m.width - width_.pos0);
            height_.vel0 = rate * (m.height - height_.pos0);
            // Composition otherwise spends the first submitted frame at the
            // identical resting pose. Start partway through the first interval
            // (3 ms, below half a 144 Hz frame), never on reversals.
            if (primed_) {
                width_.eval_at(now_ms + 3, width_.pos0, width_.vel0);
                height_.eval_at(now_ms + 3, height_.pos0, height_.vel0);
            }
        }
        radius_.set_target(now_ms, m.corner_radius, r_t, slow_motion, false);
        shoulder_.set_target(now_ms, target_sh, SELAT05_MOTION.auxiliary, slow_motion, false);
        top_gap_.set_target(now_ms, m.top_gap, SELAT05_MOTION.auxiliary, slow_motion, false);
    }

    ShellStart initial_motion() const {
        return {width_.vel0, height_.vel0, primed_ ? width_.pos0 : 0.0f, primed_ ? height_.pos0 : 0.0f};
    }

    StateMetricsDip sample(uint64_t now_ms) const {
        return StateMetricsDip{
            std::max(0.0f, width_.position(now_ms)),
            std::max(0.0f, height_.position(now_ms)),
            std::max(0.0f, radius_.position(now_ms)),
            std::max(0.0f, shoulder_.position(now_ms)),
            std::max(0.0f, top_gap_.position(now_ms)),
        };
    }

    OverlayGeometry live_contour_geometry(const OverlayGeometry& target_geom, uint64_t now_ms) const {
        if (!visible_target_ && is_settled(now_ms)) {
            OverlayGeometry h = target_geom;
            h.visible = false;
            return h;
        }
        OverlayGeometry live = target_geom;
        const auto m = sample(now_ms);
        if (m.width < 4.0f || m.height < 4.0f) {
            live.visible = false;
            return live;
        }
        live.visible = true;
        live.metrics = m;
        const float cx = target_geom.surface_dip.width * 0.5f;
        const float bx = cx - m.width * 0.5f;
        live.local_body = RectDip{bx, m.top_gap, m.width, m.height};
        live.body_dip = RectDip{
            target_geom.surface_dip.x + bx,
            target_geom.surface_dip.y + m.top_gap,
            m.width,
            m.height,
        };
        live.body_px = dip_to_px_rect(live.body_dip, live.dpi_scale);
        return live;
    }

    bool controls_clickable(const OverlayGeometry& target_geom, uint64_t now_ms, bool panel_open) const {
        if (!panel_open || target_geom.state != VisualState::Expanded || target_geom.metrics.height <= 1.0f) {
            return false;
        }
        const auto m = sample(now_ms);
        const float w_ratio = m.width / std::max(1.0f, target_geom.metrics.width);
        const float h_ratio = m.height / std::max(1.0f, target_geom.metrics.height);
        return w_ratio >= 0.90f && h_ratio >= 0.96f;
    }

    bool is_settled(uint64_t now_ms, float eps_pos = 0.25f, float eps_vel = 2.0f) const {
        return width_.is_settled(now_ms, eps_pos, eps_vel) && height_.is_settled(now_ms, eps_pos, eps_vel);
    }

    float target_width() const { return width_.target; }
    float target_height() const { return height_.target; }

private:
    bool primed_ = false;
    bool visible_target_ = true;
    SpringScalar width_{};
    SpringScalar height_{};
    SpringScalar radius_{};
    SpringScalar shoulder_{};
    SpringScalar top_gap_{};
};

} // namespace gogo::core
