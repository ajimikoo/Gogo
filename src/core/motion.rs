//! Spring physics for the shell morph.
//!
//! Activity First analytical motion for presentation and hit testing.
//! All time inputs are caller-supplied monotonic milliseconds; there is no
//! hidden clock in the model, which keeps it deterministic for tests.

use super::layout::{dip_to_px_rect, OverlayGeometry, RectDip, StateMetricsDip};
use super::model::{AppState, HudKind, PanelMode, PomodoroMode};
use super::model::{OverlayShape, VisualState};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    stiffness: f64,
    damping: f32,
    response: f64,
    velocity: f32,
    limit: f32,
    pub delay: f32,
    pub fade: f32,
    pub stagger: f32,
    corner: f64,
}
impl Profile {
    const fn new([k, z, response, v, limit, delay, fade, stagger, corner]: [f64; 9]) -> Self {
        Self {
            stiffness: k,
            damping: z as f32,
            response,
            velocity: v as f32,
            limit: limit as f32,
            delay: delay as f32,
            fade: fade as f32,
            stagger: stagger as f32,
            corner,
        }
    }
    pub const SIGNATURE: Self = Self::new([460., 0.82, 105., 0.35, 2.2, 24., 180., 85., 96.]);
    pub const RESPONSIVE: Self = Self::new([960., 0.96, 100., 0., 0.5, 15., 110., 65., 110.]);
    pub const SILKY: Self = Self::new([530., 1.04, 100., 0., 0., 28., 185., 90., 95.]);
    pub const BALANCED: Self = Self::new([520., 0.84, 100., 0.45, 1.6, 22., 155., 82., 100.]);
    pub const CLOSE: Self = Self::new([560., 0.92, 100., 0., 0.4, 18., 155., 75., 100.]);
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MotionState {
    notice: Option<HudKind>,
    expanded: bool,
    page: Option<PanelMode>,
    picker: bool,
    lyrics: bool,
    rest: bool,
    playing: bool,
    running: bool,
    inline: bool,
}
impl From<&AppState> for MotionState {
    fn from(s: &AppState) -> Self {
        Self {
            notice: s
                .hud
                .as_ref()
                .filter(|_| s.visual_state == VisualState::Hud)
                .map(|h| h.kind),
            expanded: s.visual_state == VisualState::Expanded,
            page: Some(s.active_mode),
            picker: s.mode_grid_open,
            lyrics: s.lyrics_panel_open(),
            rest: s.timer.mode == PomodoroMode::Break,
            playing: s.media.as_ref().is_some_and(|m| m.playing),
            running: s.timer.running,
            inline: s.music_volume_open,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub profile: Profile,
    pub rate: f64,
    pub slow: bool,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            profile: Profile::SIGNATURE,
            rate: 20.5,
            slow: false,
        }
    }
}
impl Motion {
    // More samples near launch, where acceleration is highest. The same time
    // grid drives shell properties and content, including in slow motion.
    pub(crate) fn key_times(duration: u64) -> [(f32, u64); 101] {
        std::array::from_fn(|i| {
            let i = i as u64;
            let numerator = i * (100 + 2 * i);
            (
                numerator as f32 / 30000.,
                (duration * numerator + 15000) / 30000,
            )
        })
    }
    pub fn select(self, prev: MotionState, next: MotionState) -> Self {
        use HudKind::*;
        let page = prev.page != next.page;
        let profile = if let Some(kind) = next.notice {
            if prev.notice == next.notice {
                return self;
            }
            match kind {
                Volume | Mute | MicMute | CapsLock => Profile::RESPONSIVE,
                IncomingCall | ConnectedCall | CallEnded => Profile::BALANCED,
                PomodoroDone => Profile::SILKY,
                _ => Profile::SIGNATURE,
            }
        } else if let Some(old) = prev.notice {
            if old == PomodoroDone {
                Profile::SILKY
            } else {
                Profile::SIGNATURE
            }
        } else if prev.expanded != next.expanded {
            if next.expanded {
                Profile::SIGNATURE
            } else {
                Profile::CLOSE
            }
        } else if page || prev.picker != next.picker {
            Profile::BALANCED
        } else if prev.lyrics != next.lyrics || prev.rest != next.rest {
            Profile::SILKY
        } else if prev != next {
            Profile::RESPONSIVE
        } else {
            return self;
        };
        let rate = next.notice.map(notice_rate).unwrap_or(if !next.expanded {
            24.5
        } else if page {
            23.5
        } else {
            20.5
        });
        Self {
            profile,
            rate,
            ..self
        }
    }
    pub fn stretch(self) -> u64 {
        if self.slow {
            4
        } else {
            1
        }
    }
    pub fn horizon(self) -> u64 {
        let w = self.rate * (self.profile.stiffness / 676.).sqrt() * 100. / self.profile.response;
        let z = self.profile.damping as f64;
        let decay = if z > 1. {
            1. / (z + (z * z - 1.).sqrt())
        } else {
            z
        };
        (18000. / (w * decay * (self.profile.corner / 100.).min(1.))).ceil() as u64 * self.stretch()
    }
    pub fn spring(self, from: f32, to: f32, velocity: Option<f32>, corner: bool) -> SpringScalar {
        let p = self.profile;
        let omega =
            self.rate * (p.stiffness / 676.).sqrt() * 100. / p.response / self.stretch() as f64
                * if corner { p.corner / 100. } else { 1. };
        let span = to - from;
        let mut spring = SpringScalar {
            pos0: from,
            target: to,
            vel0: velocity.unwrap_or(span * p.velocity / self.stretch() as f32),
            damping_ratio: p.damping,
            natural_frequency: omega,
            ..Default::default()
        };
        if p.damping < 1. && span != 0. {
            spring.bound_peak(span * p.limit / 100.);
        }
        spring
    }
}

#[cfg(test)]
mod adaptive_tests {
    use super::*;
    #[test]
    fn signature_matches_activity_first_at_100ms() {
        let mut shell = ShellMotionModel::default();
        let mut m = StateMetricsDip {
            width: 116.,
            height: 36.,
            ..Default::default()
        };
        shell.snap_to(&m, OverlayShape::Notch, true, 0);
        m.width = 412.;
        m.height = 208.;
        shell.retarget(&m, OverlayShape::Notch, true, true, false, false, false, 0);
        let (x, v) = shell.width.eval_at(100);
        assert!((x - 276.43675).abs() < 0.001, "{x}");
        assert!((v - 1756.6322).abs() < 0.002);
        assert!(((shell.height.position(100) - 36.) / 172. - (x - 116.) / 296.).abs() < 0.00001);
    }
    #[test]
    fn hud_base_rates_follow_render() {
        use super::super::model::HudKind::*;
        for (kind, rate) in [
            (Volume, 48.),
            (MicMute, 36.),
            (CapsLock, 36.),
            (Charging, 29.),
            (IncomingCall, 34.),
            (PomodoroDone, 23.),
            (LowBattery, 31.),
        ] {
            assert_eq!(notice_rate(kind), rate);
        }
    }
    #[test]
    fn all_profiles_match_js_and_settle_before_compositor_horizon() {
        for (profile, x, v) in [
            (Profile::SIGNATURE, 276.43675, 1756.6322),
            (Profile::RESPONSIVE, 328.5641, 1563.8215),
            (Profile::SILKY, 272.57626, 1543.7063),
            (Profile::BALANCED, 294.04645, 1772.4018),
            (Profile::CLOSE, 289.03713, 1690.9181),
        ] {
            for slow in [true, false] {
                let m = Motion {
                    profile,
                    slow,
                    rate: 20.5,
                };
                let s = m.spring(116., 412., None, false);
                let (actual, speed) = s.eval_at(100 * m.stretch());
                assert!((x - actual).abs() < 0.001);
                assert!((v - speed * m.stretch() as f32).abs() < 0.002);
                assert_eq!(s.eval_at(m.horizon()), (412., 0.));
            }
        }
    }
    #[test]
    fn fifty_cycles_preserve_velocity_and_ignore_duplicate_targets() {
        let mut shell = ShellMotionModel::default();
        let mut m = StateMetricsDip {
            width: 116.,
            height: 36.,
            ..Default::default()
        };
        shell.snap_to(&m, OverlayShape::Notch, true, 0);
        for n in 1..=100 {
            let t = n * 27;
            let open = n % 2 == 1;
            let before = shell.width.eval_at(t);
            m.width = if open { 412. } else { 116. };
            m.height = if open { 208. } else { 36. };
            shell.retarget(&m, OverlayShape::Notch, true, open, !open, false, false, t);
            if n > 1 {
                assert_eq!(before, shell.width.eval_at(t));
            }
            shell.retarget(
                &m,
                OverlayShape::Notch,
                true,
                open,
                !open,
                false,
                false,
                t + 10,
            );
            assert_eq!(shell.width.start_ms, t);
        }
        assert_eq!(shell.width.eval_at(4000), (116., 0.));
    }
    #[test]
    fn fast_retarget_hits_bound_then_returns_without_replaying_peak() {
        let s = Motion::default().spring(100., 101., Some(1200.), false);
        assert!(s.impact.is_some());
        for t in 1..500 {
            assert!(s.position(t) <= 101.022);
        }
        assert!(s.position(80) < s.position(10));
        assert_eq!(s.eval_at(1000), (101., 0.));
    }
    #[test]
    fn repeated_feedback_and_timer_ticks_keep_current_motion() {
        use HudKind::*;
        let mut s = AppState::default();
        let mut prev = MotionState::from(&s);
        let mut m = Motion::default();
        for (kind, expected) in [
            (MicMute, Profile::RESPONSIVE),
            (Volume, Profile::RESPONSIVE),
            (LowBattery, Profile::SIGNATURE),
            (Charging, Profile::SIGNATURE),
            (IncomingCall, Profile::BALANCED),
            (ConnectedCall, Profile::BALANCED),
            (CallEnded, Profile::BALANCED),
            (PomodoroDone, Profile::SILKY),
        ] {
            s.visual_state = VisualState::Hud;
            s.hud = Some(crate::core::model::HudState {
                kind,
                value_pct: 20,
                flag: false,
                expires_ms: 1000,
            });
            let dest = MotionState::from(&s);
            m = m.select(prev, dest);
            assert_eq!(m.profile, expected);
            for i in 0..50 {
                s.clock_minute = i;
                s.hud.as_mut().unwrap().value_pct = i as i32;
                assert_eq!(m.select(dest, (&s).into()), m);
            }
            prev = dest;
        }
        assert_eq!(
            m.select(prev, MotionState::default()).profile,
            Profile::SILKY
        );
    }
    #[test]
    fn settled_smart_peek_handle_stays_hit_testable() {
        use crate::core::layout::{
            compute_geometry, point_in_surface_contour, WorkAreaDip, SMART_PEEK_HANDLE_HEIGHT_DIP,
            SMART_PEEK_HANDLE_WIDTH_DIP,
        };
        use crate::core::model::{OverlayShape, PanelScale, PanelTab};

        let g = compute_geometry(
            OverlayShape::Notch,
            VisualState::SmartPeek,
            PanelScale::Standard,
            WorkAreaDip::default(),
            1.0,
            false,
            PanelTab::Music,
            false,
        );
        let mut motion = ShellMotionModel::default();
        motion.snap_to(&g.metrics, g.shape, g.visible, 0);
        let live = motion.live_contour_geometry(&g, 1_000);
        assert!(
            live.visible,
            "SmartPeek handle ({SMART_PEEK_HANDLE_WIDTH_DIP}x{SMART_PEEK_HANDLE_HEIGHT_DIP} DIP) must stay hit-testable"
        );
        assert!(point_in_surface_contour(
            &live,
            live.local_body.center_x(),
            3.0
        ));
        assert!(point_in_surface_contour(
            &live,
            live.local_body.center_x(),
            20.0
        ));
        assert!(!point_in_surface_contour(
            &live,
            live.local_body.center_x(),
            30.0
        ));
    }

    #[test]
    fn select_motion_distinguishes_interaction_from_clock_and_pin_updates() {
        let mut s = AppState::default();
        let mut prev = MotionState::from(&s);
        let mut cue = Motion::default();
        let mut check = |s: &AppState, profile, rate| {
            let next = MotionState::from(s);
            cue = cue.select(prev, next);
            assert_eq!((cue.profile, cue.rate), (profile, rate));
            prev = next;
        };
        s.visual_state = VisualState::Expanded;
        check(&s, Profile::SIGNATURE, 20.5);
        s.panel_pinned = true;
        s.clock_minute = 32;
        check(&s, Profile::SIGNATURE, 20.5);
        s.active_mode = PanelMode::Focus;
        check(&s, Profile::BALANCED, 23.5);
        s.timer.mode = PomodoroMode::Break;
        check(&s, Profile::SILKY, 20.5);
        s.timer.running = true;
        check(&s, Profile::RESPONSIVE, 20.5);
        s.mode_grid_open = true;
        check(&s, Profile::BALANCED, 20.5);
        s.visual_state = VisualState::Idle;
        check(&s, Profile::CLOSE, 24.5);
    }
}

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
    impact: Option<(f64, f32)>,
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
            impact: None,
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
        self.impact = None;
        self.pos0 = value;
        self.vel0 = 0.0;
        self.target = value;
        self.start_ms = now_ms;
    }

    // Locate the first impact once, independently of compositor sampling cadence.
    fn bound_peak(&mut self, limit: f32) {
        let z = self.damping_ratio as f64;
        let w = self.natural_frequency;
        let u = w * (1. - z * z).sqrt();
        let d = (self.target - self.pos0) as f64;
        let v = self.vel0 as f64 / d;
        let mut hi = (std::f64::consts::PI - (v * u).atan2(w * w - z * w * v)) / u;
        let beyond = |t| (self.solve(t).0 - self.target) * d.signum() as f32 > limit.abs();
        if !beyond(hi) {
            return;
        }
        let mut lo = 0.;
        for _ in 0..24 {
            let mid = (lo + hi) * 0.5;
            if beyond(mid) {
                hi = mid
            } else {
                lo = mid
            }
        }
        self.impact = Some((hi, limit));
    }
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
        let (x, v) = self.solve(t);
        if (x - self.target).abs() < 0.001 && v.abs() < 0.025 {
            (self.target, 0.)
        } else {
            (x, v)
        }
    }
    fn solve(&self, t: f64) -> (f32, f32) {
        let wn = self.natural_frequency;
        let z = (self.damping_ratio as f64).max(0.01);
        let (t, c1, v0) = match self.impact {
            Some((hit, limit)) if t >= hit => (t - hit, limit as f64, 0.),
            _ => (t, self.pos0 as f64 - self.target as f64, self.vel0 as f64),
        };

        if z < 1. {
            let root = (1.0 - z * z).sqrt();
            let wd = wn * root;
            let c2 = (v0 + z * wn * c1) / wd;
            let env = (-z * wn * t).exp();
            let co = (wd * t).cos();
            let si = (wd * t).sin();
            let p = self.target as f64 + env * (c1 * co + c2 * si);
            let v = env * ((-z * wn * c1 + wd * c2) * co - (wd * c1 + z * wn * c2) * si);
            (p as f32, v as f32)
        } else if z > 1. {
            let root = (z * z - 1.).sqrt();
            let a = -wn / (z + root);
            let b = -wn * (z + root);
            let slow = (v0 - b * c1) / (a - b);
            let x = slow * (a * t).exp();
            let y = (c1 - slow) * (b * t).exp();
            ((self.target as f64 + x + y) as f32, (a * x + b * y) as f32)
        } else {
            let c2 = v0 + wn * c1;
            let env = (-wn * t).exp();
            let p = self.target as f64 + env * (c1 + c2 * t);
            let v = env * (v0 - wn * c2 * t);
            (p as f32, v as f32)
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
        self.impact = None;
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
        self.is_settled_with(now_ms, 0.001, 0.025)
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
    next: Option<Motion>,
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
            next: None,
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
        Volume | Mute => 48.,
        IncomingCall => 34.,
        CapsLock | MicMute => 36.,
        Charging => 29.,
        PomodoroDone => 23.,
        _ => 31.,
    }
}
impl ShellMotionModel {
    pub fn set_motion(&mut self, motion: Motion) {
        self.next = Some(motion);
    }

    /// Snap every spring immediately (initial placement, scale/monitor change).
    pub fn snap_to(
        &mut self,
        m: &StateMetricsDip,
        shape: OverlayShape,
        visible: bool,
        now_ms: u64,
    ) {
        self.next = None;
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
        let mut motion = self.next.take().unwrap_or_else(|| {
            if collapsing && !expanding {
                Motion {
                    profile: Profile::CLOSE,
                    rate: 24.5,
                    slow: false,
                }
            } else {
                Motion::default()
            }
        });
        motion.slow |= slow_motion;
        let moving = !self.is_settled(now_ms);
        for (axis, value, corner) in [
            (&mut self.width, m.width, false),
            (&mut self.height, m.height, false),
            (&mut self.radius, m.corner_radius, true),
            (&mut self.shoulder, target_sh, true),
            (&mut self.top_gap, m.top_gap, true),
        ] {
            if (axis.target - value).abs() >= 0.01 {
                let (x, v) = axis.eval_at(now_ms);
                *axis = motion.spring(x, value, moving.then_some(v), corner);
                axis.start_ms = now_ms;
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
        let snap_if_settled = |s: &SpringScalar| -> f32 { s.position(now_ms).max(0.) };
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
        let is_smart_peek = target_geom.state == VisualState::SmartPeek && self.visible_target;
        if !is_smart_peek && (m.width < 4.0 || m.height < 4.0) {
            live.visible = false;
            return live;
        }
        if is_smart_peek && (m.width < 1.0 || m.height < 1.0) {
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
