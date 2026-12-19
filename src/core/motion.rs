//! Spring physics for the shell morph.
//!
//! Analytic damped-spring port of `src/core/motion.hpp` (Selat 05 tuning).
//! All time inputs are caller-supplied monotonic milliseconds; there is no
//! hidden clock in the model, which keeps it deterministic for tests.

use super::layout::{dip_to_px_rect, OverlayGeometry, RectDip, StateMetricsDip};
use super::model::{OverlayShape, VisualState};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringTuning {
    pub damping_ratio: f32,
    pub period_ms: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellMotionConfig {
    pub open_width: SpringTuning,
    pub open_height: SpringTuning,
    pub open_radius: SpringTuning,
    pub close_width: SpringTuning,
    pub close_height: SpringTuning,
    pub close_radius: SpringTuning,
    pub tab_resize: SpringTuning,
    pub auxiliary: SpringTuning,
}

/// Centralized motion tokens for shell and content transitions (R02-D).
///
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionTokens {
    pub shell: ShellMotionConfig,
    pub compact_width: SpringTuning,
    pub mode_navigation: SpringTuning,
    pub content_reveal: SpringTuning,
    pub lyrics_transition: SpringTuning,
    pub press_feedback: SpringTuning,
    pub reduced_motion_immediate: bool,
}

// Unit mass. The public period is rounded to milliseconds for legacy callers.
pub const ELASTIC: SpringTuning = SpringTuning {
    damping_ratio: 23. / (2. * 17.029386),
    period_ms: 59,
};
pub const CRITICAL: SpringTuning = SpringTuning {
    damping_ratio: 1.,
    period_ms: 67,
};
pub const SELAT05_MOTION: ShellMotionConfig = ShellMotionConfig {
    open_width: ELASTIC,
    open_height: ELASTIC,
    open_radius: ELASTIC,
    close_width: ELASTIC,
    close_height: ELASTIC,
    close_radius: ELASTIC,
    tab_resize: CRITICAL,
    auxiliary: CRITICAL,
};
pub const MOTION_TOKENS: MotionTokens = MotionTokens {
    shell: SELAT05_MOTION,
    compact_width: SpringTuning {
        damping_ratio: 0.90,
        period_ms: 29,
    },
    mode_navigation: CRITICAL,
    content_reveal: SpringTuning {
        damping_ratio: 0.94,
        period_ms: 28,
    },
    lyrics_transition: SpringTuning {
        damping_ratio: 0.92,
        period_ms: 32,
    },
    press_feedback: SpringTuning {
        damping_ratio: 0.95,
        period_ms: 16,
    },
    reduced_motion_immediate: true,
};

impl Default for ShellMotionConfig {
    fn default() -> Self {
        SELAT05_MOTION
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SpringScalar {
    pub natural_frequency: f64,
    pub pos0: f32,
    pub vel0: f32,
    pub target: f32,
    pub damping_ratio: f32,
    pub period_ms: i32,
    pub start_ms: u64,
}

impl Default for SpringScalar {
    fn default() -> Self {
        Self {
            natural_frequency: 1000. / 56.,
            pos0: 0.0,
            vel0: 0.0,
            target: 0.0,
            damping_ratio: 0.85,
            period_ms: 56,
            start_ms: 0,
        }
    }
}

impl SpringScalar {
    /// Snap the spring to a value at rest.
    pub fn snap(&mut self, value: f32, now_ms: u64) {
        self.pos0 = value;
        self.vel0 = 0.0;
        self.target = value;
        self.start_ms = now_ms;
    }

    /// Evaluate `(position, velocity)` at `now_ms` using the closed-form
    /// underdamped/critically-damped solution.
    pub fn eval_at(&self, now_ms: u64) -> (f32, f32) {
        if now_ms <= self.start_ms
            || ((self.pos0 - self.target).abs() < 1e-4 && self.vel0.abs() < 1e-4)
        {
            let pos = if now_ms <= self.start_ms {
                self.pos0
            } else {
                self.target
            };
            let vel = if now_ms <= self.start_ms {
                self.vel0
            } else {
                0.0
            };
            return (pos, vel);
        }
        let elapsed_ms = now_ms - self.start_ms;
        // Gracefully handle sleep/resume or arbitrarily long pauses without
        // subnormal exponential math or floating-point drift.
        if elapsed_ms >= 10_000 {
            return (self.target, 0.0);
        }
        let t = elapsed_ms as f64 / 1000.0;
        let wn = self.natural_frequency;
        let z = (self.damping_ratio as f64).max(0.01);
        let c1 = self.pos0 as f64 - self.target as f64;
        let v0 = self.vel0 as f64;

        let (out_pos, out_vel) = if z < 0.9999 {
            let root = (1.0 - z * z).sqrt();
            let wd = wn * root;
            let c2 = (v0 + z * wn * c1) / wd;
            let env = (-z * wn * t).exp();
            let co = (wd * t).cos();
            let si = (wd * t).sin();
            let p = self.target as f64 + env * (c1 * co + c2 * si);
            let v = env * ((-z * wn * c1 + wd * c2) * co - (wd * c1 + z * wn * c2) * si);
            (p as f32, v as f32)
        } else {
            let c2 = v0 + wn * c1;
            let env = (-wn * t).exp();
            let p = self.target as f64 + env * (c1 + c2 * t);
            let v = env * (v0 - wn * c2 * t);
            (p as f32, v as f32)
        };

        if (out_pos - self.target).abs() < 0.001 && out_vel.abs() < 0.05 {
            (self.target, 0.0)
        } else {
            (out_pos, out_vel)
        }
    }

    pub fn position(&self, now_ms: u64) -> f32 {
        self.eval_at(now_ms).0
    }

    /// Re-target the spring, carrying the current position and velocity so
    /// reversals are continuous. `immediate` snaps instead of animating.
    pub fn set_target(
        &mut self,
        now_ms: u64,
        new_target: f32,
        tuning: SpringTuning,
        slow_motion: bool,
        immediate: bool,
    ) {
        if immediate {
            self.snap(new_target, now_ms);
            return;
        }
        let eff_period = (if slow_motion {
            tuning.period_ms * 4
        } else {
            tuning.period_ms
        })
        .max(1);
        if (self.target - new_target).abs() < 0.01 {
            return;
        }
        let (cur_p, cur_v) = self.eval_at(now_ms);
        self.pos0 = cur_p;
        self.vel0 = cur_v;
        self.target = new_target;
        self.damping_ratio = tuning.damping_ratio;
        self.period_ms = eff_period;
        self.natural_frequency = if tuning == ELASTIC {
            290_f64.sqrt()
        } else if tuning == CRITICAL {
            225_f64.sqrt()
        } else {
            1000. / tuning.period_ms.max(1) as f64
        } / if slow_motion { 4. } else { 1. };
        self.start_ms = now_ms;
    }

    pub fn is_settled(&self, now_ms: u64) -> bool {
        self.is_settled_with(now_ms, 0.05, 1.0)
    }

    pub fn is_settled_with(&self, now_ms: u64, eps_pos: f32, eps_vel: f32) -> bool {
        let (p, v) = self.eval_at(now_ms);
        (p - self.target).abs() <= eps_pos && v.abs() <= eps_vel
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShellStart {
    pub width: f32,
    pub height: f32,
    pub initial_width: f32,
    pub initial_height: f32,
}

#[derive(Clone, Debug)]
pub struct ShellMotionModel {
    next_rate: Option<f64>,
    visible_target: bool,
    width: SpringScalar,
    height: SpringScalar,
    radius: SpringScalar,
    shoulder: SpringScalar,
    top_gap: SpringScalar,
}

impl Default for ShellMotionModel {
    fn default() -> Self {
        Self {
            next_rate: None,
            visible_target: true,
            width: SpringScalar::default(),
            height: SpringScalar::default(),
            radius: SpringScalar::default(),
            shoulder: SpringScalar::default(),
            top_gap: SpringScalar::default(),
        }
    }
}

pub fn notice_rate(kind: super::model::HudKind) -> f64 {
    use super::model::HudKind::*;
    match kind {
        Volume | Mute => 42.,
        IncomingCall => 23.,
        BatteryWarning => 26.,
        CapsLock => 39.,
        MicMute => 37.,
        Charging => 29.,
        LowBattery => 26.,
        PomodoroDone => 18.5,
        _ => 30.,
    }
}
impl ShellMotionModel {
    pub fn set_next_rate(&mut self, rate: f64) {
        self.next_rate = Some(rate);
    }

    /// Snap every spring immediately (initial placement, scale/monitor change).
    pub fn snap_to(
        &mut self,
        m: &StateMetricsDip,
        shape: OverlayShape,
        visible: bool,
        now_ms: u64,
    ) {
        self.next_rate = None;
        self.visible_target = visible;
        let shoulder = if shape == OverlayShape::Notch {
            m.shoulder
        } else {
            0.0
        };
        self.width.snap(m.width, now_ms);
        self.height.snap(m.height, now_ms);
        self.radius.snap(m.corner_radius, now_ms);
        self.shoulder.snap(shoulder, now_ms);
        self.top_gap.snap(m.top_gap, now_ms);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn retarget(
        &mut self,
        m: &StateMetricsDip,
        shape: OverlayShape,
        visible: bool,
        expanding: bool,
        collapsing: bool,
        slow_motion: bool,
        immediate: bool,
        now_ms: u64,
    ) {
        self.visible_target = visible;
        if !visible && immediate {
            self.snap_to(&StateMetricsDip::default(), shape, false, now_ms);
            return;
        }
        if immediate {
            self.snap_to(m, shape, visible, now_ms);
            return;
        }
        let target_sh = if shape == OverlayShape::Notch && visible {
            m.shoulder
        } else {
            0.0
        };
        let rate = self.next_rate.take().unwrap_or({
            if expanding {
                21.
            } else if collapsing {
                28.
            } else if self.width.target - m.width > 120. {
                23.
            } else {
                29.
            }
        }) / if slow_motion { 4. } else { 1. };
        let height_rate = rate
            * if m.height > self.height.position(now_ms) {
                0.94
            } else {
                1.05
            };
        for (axis, value, omega) in [
            (&mut self.width, m.width, rate),
            (&mut self.height, m.height, height_rate),
            (&mut self.radius, m.corner_radius, rate),
            (&mut self.shoulder, target_sh, rate),
            (&mut self.top_gap, m.top_gap, rate),
        ] {
            if (axis.target - value).abs() >= 0.01 {
                axis.set_target(now_ms, value, CRITICAL, false, false);
                axis.natural_frequency = omega;
            }
        }
    }
    /// Initial velocity/primed position metadata used by composition.
    pub fn initial_motion(&self) -> ShellStart {
        ShellStart {
            width: self.width.vel0,
            height: self.height.vel0,
            initial_width: self.width.pos0,
            initial_height: self.height.pos0,
        }
    }

    pub fn sample(&self, now_ms: u64) -> StateMetricsDip {
        let snap_if_settled = |s: &SpringScalar| -> f32 {
            if s.is_settled(now_ms) {
                s.target.max(0.0)
            } else {
                s.position(now_ms).max(0.0)
            }
        };
        StateMetricsDip {
            width: snap_if_settled(&self.width),
            height: snap_if_settled(&self.height),
            corner_radius: snap_if_settled(&self.radius),
            shoulder: snap_if_settled(&self.shoulder),
            top_gap: snap_if_settled(&self.top_gap),
        }
    }

    /// Produce the live animated contour geometry (centered on the fixed
    /// canvas) for hit testing during the morph.
    pub fn live_contour_geometry(
        &self,
        target_geom: &OverlayGeometry,
        now_ms: u64,
    ) -> OverlayGeometry {
        if !self.visible_target && self.is_settled(now_ms) {
            let mut h = target_geom.clone();
            h.visible = false;
            return h;
        }
        let mut live = target_geom.clone();
        let m = self.sample(now_ms);
        if m.width < 4.0 || m.height < 4.0 {
            live.visible = false;
            return live;
        }
        live.visible = true;
        live.metrics = m;
        let cx = target_geom.surface_dip.width * 0.5;
        let bx = cx - m.width * 0.5;
        live.local_body = RectDip {
            x: bx,
            y: m.top_gap,
            width: m.width,
            height: m.height,
        };
        live.body_dip = RectDip {
            x: target_geom.surface_dip.x + bx,
            y: target_geom.surface_dip.y + m.top_gap,
            width: m.width,
            height: m.height,
        };
        live.body_px = dip_to_px_rect(live.body_dip, live.dpi_scale);
        live
    }

    /// Controls only accept input once the expanded panel is almost fully grown.
    pub fn controls_clickable(
        &self,
        target_geom: &OverlayGeometry,
        now_ms: u64,
        panel_open: bool,
    ) -> bool {
        if !panel_open
            || target_geom.state != VisualState::Expanded
            || target_geom.metrics.height <= 1.0
        {
            return false;
        }
        let m = self.sample(now_ms);
        let w_ratio = m.width / target_geom.metrics.width.max(1.0);
        let h_ratio = m.height / target_geom.metrics.height.max(1.0);
        w_ratio >= 0.90 && h_ratio >= 0.96
    }

    pub fn is_settled(&self, now_ms: u64) -> bool {
        self.width.is_settled(now_ms)
            && self.height.is_settled(now_ms)
            && self.radius.is_settled(now_ms)
            && self.shoulder.is_settled(now_ms)
            && self.top_gap.is_settled(now_ms)
    }

    pub fn target_width(&self) -> f32 {
        self.width.target
    }

    pub fn target_height(&self) -> f32 {
        self.height.target
    }
}
