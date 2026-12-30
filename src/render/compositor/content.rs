//! Pooled retained shared-element content layer manager for the Windows Composition
//! renderer.
//!
//! Key R04.2 optimizations & correctness improvements over R04.1:
//! - **Pooled retained layer lifecycle**: Layers are retained in `layers: HashMap<ElementId, _>`
//!   and toggled via `SetIsVisible(false)` / `SetIsVisible(true)` instead of being destroyed
//!   and recreated across expand/collapse cycles. Eliminates recurring `CreateSpriteVisual`
//!   and `CreateDrawingSurface` overhead on first submit.
//! - **Shared bounded `BrushCache` + `SurfaceCache` + `TextFormatCache` + `CoverLru`**:
//!   Solid layers share `CompositionColorBrush`es; icons, pills, gradient tiles, and static
//!   labels hit the bounded `SurfaceCache` without allocating new surfaces or calling D2D.
//! - **Live in-flight `AnimTrack` reversal continuity**: Every layer tracks its active
//!   `Offset`, `Size`, and `Opacity` animation curves so mid-flight reversals retarget
//!   smoothly from the live sampled state rather than snapping from the old destination.
//! - **Coordinated reveal**: Newly shown layers use subtle staggered ease-out fades
//!   (`RevealGroup::delay_ms`) completely driven by the Windows Compositor.

use super::components::{
    paint_composer_field_dc, paint_glyph_dc, paint_gradient_tile_dc, paint_note_dc, paint_pill_dc,
    paint_text_dc, upload_rgba_cover_surface, ElementId, Ink,
};
use super::counters::CounterBank;
use super::d2d::{
    comp_color, BrushCache, CoverLru, Rgba, SurfaceCache, TextAlign, TextFormatCache,
    MAX_SURFACE_CACHE,
};
use super::widgets::{build_full_scene, mood, Mood};
use crate::core::motion::{Motion, Profile, SpringScalar};
use crate::runtime::clock::{now_us as clock_now_us, us_to_ms};
use crate::ui::UiState;
use std::collections::{HashMap, HashSet};
use windows::Foundation::TimeSpan;
use windows::UI::Color;
use windows::{
    core::{Result, HSTRING},
    Foundation::Size,
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Win32::Graphics::{Direct2D::ID2D1Factory1, DirectWrite::IDWriteFactory},
    UI::Composition::*,
};
use windows_numerics::{Vector2, Vector3};

const TICKS_PER_MS: i64 = 10_000;
const PRESS_KEY_SAMPLES: usize = 41;
const EQ_SETTLE_MS: i64 = 260;
const EQ_WAVE_MS: [i64; 4] = [1720, 2140, 1920, 2240];
const STATUS_DOT_PULSE_MS: i64 = 3400;
const STATUS_DOT_MIN_OPACITY: f32 = 0.42;

fn status_dot_pulse_active(ui: &UiState) -> bool {
    ui.timer_running && !ui.reduced_motion
}
// Normalized keyframes shared across all bars so reused ScalarKeyFrameAnimations
// overwrite every slot cleanly. Each curve starts/ends near the resting bar
// height ([4.0, 6.0, 4.0] DIP within the 16 DIP host) for a seamless Forever
// loop wrap and a gentle ramp-in on resume.
const EQ_WAVE_CURVES: [[(f32, f32); 5]; 4] = [
    [
        (0.0, 4.2),
        (0.25, 13.8),
        (0.50, 5.0),
        (0.75, 10.6),
        (1.0, 4.2),
    ],
    [
        (0.0, 5.0),
        (0.25, 15.2),
        (0.50, 6.4),
        (0.75, 13.0),
        (1.0, 5.0),
    ],
    [
        (0.0, 4.4),
        (0.25, 12.6),
        (0.50, 4.2),
        (0.75, 14.2),
        (1.0, 4.4),
    ],
    [
        (0.0, 4.8),
        (0.25, 13.2),
        (0.50, 5.0),
        (0.75, 12.8),
        (1.0, 4.8),
    ],
];

fn press_key_times(duration_ms: u64) -> [(f32, u64); PRESS_KEY_SAMPLES] {
    const LAST: u64 = (PRESS_KEY_SAMPLES - 1) as u64;
    const DENOM: u64 = LAST * 3 * LAST;
    std::array::from_fn(|i| {
        let i = i as u64;
        if i == LAST {
            (1.0, duration_ms)
        } else {
            let num = i * (LAST + 2 * i);
            (
                num as f32 / DENOM as f32,
                (duration_ms.saturating_mul(num) + DENOM / 2) / DENOM,
            )
        }
    })
}

fn is_capsule_bar(id: ElementId) -> bool {
    matches!(
        id,
        ElementId::SeekTrack
            | ElementId::SeekFill
            | ElementId::MusicVolTrack
            | ElementId::MusicVolFill
            | ElementId::TimeProgressTrack
            | ElementId::TimeProgressFill
            | ElementId::VisualizerBar(_)
    )
}

#[derive(Clone, Copy, Debug)]
struct Path([SpringScalar; 2]);
impl Path {
    fn new(
        m: Motion,
        from: [f32; 2],
        to: [f32; 2],
        prior: Option<(Self, u64)>,
        now_us: u64,
    ) -> Self {
        Self(std::array::from_fn(|i| {
            let velocity = prior.map(|(path, start_us)| {
                path.0[i]
                    .eval_at(us_to_ms(now_us.saturating_sub(start_us)))
                    .1
            });
            m.spring(from[i], to[i], velocity, false)
        }))
    }
    fn at(self, ms: u64) -> [f32; 2] {
        self.0.map(|axis| axis.position(ms))
    }
    fn frames(self, duration: u64) -> impl Iterator<Item = (f32, [f32; 2])> {
        Motion::key_times(duration).into_iter().map(move |(p, ms)| {
            (
                p,
                if ms == duration {
                    self.0.map(|axis| axis.target)
                } else {
                    self.at(ms)
                },
            )
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct Vec3Track {
    path: Option<Path>,
    from: Vector3,
    to: Vector3,
    start_us: u64,
    duration_us: u64,
}

impl Vec3Track {
    fn static_at(v: Vector3, now_us: u64) -> Self {
        Self {
            path: None,
            from: v,
            to: v,
            start_us: now_us,
            duration_us: 0,
        }
    }

    fn is_in_flight(&self, now_us: u64) -> bool {
        self.duration_us > 0 && now_us.saturating_sub(self.start_us) < self.duration_us
    }

    fn sample(&self, now_us: u64) -> Vector3 {
        if !self.is_in_flight(now_us) {
            return self.to;
        }
        let elapsed_us = now_us.saturating_sub(self.start_us);
        if let Some(path) = self.path {
            let [x, y] = path.at(us_to_ms(elapsed_us));
            return Vector3 { x, y, z: 0. };
        }
        let k = 1. - (1. - elapsed_us as f32 / self.duration_us as f32).powi(2);
        Vector3 {
            x: self.from.x + (self.to.x - self.from.x) * k,
            y: self.from.y + (self.to.y - self.from.y) * k,
            z: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Vec2Track {
    path: Option<Path>,
    to: Vector2,
    start_us: u64,
    duration_us: u64,
}

impl Vec2Track {
    fn static_at(v: Vector2, now_us: u64) -> Self {
        Self {
            path: None,
            to: v,
            start_us: now_us,
            duration_us: 0,
        }
    }

    fn is_in_flight(&self, now_us: u64) -> bool {
        self.duration_us > 0 && now_us.saturating_sub(self.start_us) < self.duration_us
    }

    fn sample(&self, now_us: u64) -> Vector2 {
        if !self.is_in_flight(now_us) {
            return self.to;
        }
        let [x, y] = self
            .path
            .unwrap()
            .at(us_to_ms(now_us.saturating_sub(self.start_us)));
        Vector2 { x, y }
    }
}

#[derive(Clone, Copy, Debug)]
struct ScalarTrack {
    from: f32,
    to: f32,
    start_us: u64,
    duration_us: u64,
}

impl ScalarTrack {
    fn static_at(v: f32, now_us: u64) -> Self {
        Self {
            from: v,
            to: v,
            start_us: now_us,
            duration_us: 0,
        }
    }

    fn sample(&self, now_us: u64) -> f32 {
        if self.duration_us == 0 {
            return self.to;
        }
        let elapsed_us = now_us.saturating_sub(self.start_us);
        if elapsed_us >= self.duration_us {
            return self.to;
        }
        let t = (elapsed_us as f32 / self.duration_us as f32).min(1.);
        self.from + (self.to - self.from) * (1. - (1. - t).powi(2))
    }
}

/// Only start a shared fade if it cannot restart an already visible member.
/// Mixed transitions (for example opening lyrics while chrome remains) can
/// still use an individual fade without interrupting the existing pulse.
#[derive(Clone, Copy, PartialEq)]
enum PulseState {
    Free,
    Occupied,
    Started,
}

struct Reveals {
    values: CompositionPropertySet,
    bindings: [ExpressionAnimation; 4],
    names: [HSTRING; 4],
    exit_binding: ExpressionAnimation,
    exit_name: HSTRING,
    opacity: HSTRING,
    fade: ScalarKeyFrameAnimation,
    easing: CubicBezierEasingFunction,
}

impl Reveals {
    fn new(c: &Compositor, counters: &CounterBank) -> Result<Self> {
        let values = c.CreatePropertySet()?;
        let names = ["Immediate", "Primary", "Controls", "Chrome"].map(HSTRING::from);
        let bind = |name: &HSTRING| -> Result<ExpressionAnimation> {
            values.InsertScalar(name, 1.)?;
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!(
                "pulse.{}",
                name.to_string_lossy()
            )))?;
            e.SetReferenceParameter(&HSTRING::from("pulse"), &values)?;
            Ok(e)
        };
        let bindings = [
            bind(&names[0])?,
            bind(&names[1])?,
            bind(&names[2])?,
            bind(&names[3])?,
        ];
        let exit_name = HSTRING::from("Exit");
        let exit_binding = bind(&exit_name)?;
        CounterBank::add(&counters.animation_creations, 6);
        Ok(Self {
            values,
            bindings,
            names,
            exit_binding,
            exit_name,
            opacity: HSTRING::from("Opacity"),
            fade: c.CreateScalarKeyFrameAnimation()?,
            easing: c.CreateCubicBezierEasingFunction(
                Vector2 {
                    x: 1. / 3.,
                    y: 2. / 3.,
                },
                Vector2 { x: 2. / 3., y: 1. },
            )?,
        })
    }

    fn prepare(&self, from: f32, to: f32, span: u64, delay: u64) -> Result<()> {
        self.fade.InsertKeyFrame(0., from)?;
        self.fade
            .InsertKeyFrameWithEasingFunction(1., to, &self.easing)?;
        let mut dur = self.fade.Duration()?;
        dur.duration = span as i64 * TICKS_PER_MS;
        self.fade.SetDuration(dur)?;
        dur.duration = delay as i64 * TICKS_PER_MS;
        self.fade.SetDelayTime(dur)?;
        self.fade
            .SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)
    }

    #[allow(clippy::too_many_arguments)]
    fn show(
        &self,
        sprite: &SpriteVisual,
        slot: &mut Option<usize>,
        pass: &mut [PulseState; 4],
        from: f32,
        to: f32,
        reveal: super::components::RevealGroup,
        timing: Entrance,
        newly_visible: bool,
        now_us: u64,
        ms: u64,
        counters: &CounterBank,
    ) -> Result<ScalarTrack> {
        if ms == 0 {
            sprite.StopAnimation(&self.opacity)?;
            *slot = None;
            sprite.SetOpacity(to)?;
            return Ok(ScalarTrack::static_at(to, now_us));
        }
        use super::components::RevealGroup;
        let index = match reveal {
            RevealGroup::Shared => 0,
            RevealGroup::Primary => 1,
            RevealGroup::Controls => 2,
            RevealGroup::Chrome => 3,
        };
        let delay = if newly_visible { timing.delay } else { 0 };
        let span = (timing.span * (to - from).abs().sqrt()).round().max(1.) as u64;
        if newly_visible && timing.grouped && to == 1. && pass[index] != PulseState::Occupied {
            if pass[index] == PulseState::Free {
                self.prepare(0., 1., span, delay)?;
                self.values.StartAnimation(&self.names[index], &self.fade)?;
                CounterBank::inc(&counters.animation_starts);
                pass[index] = PulseState::Started;
            }
            if *slot != Some(index) {
                sprite.StartAnimation(&self.opacity, &self.bindings[index])?;
                CounterBank::inc(&counters.animation_starts);
                *slot = Some(index);
            }
        } else {
            *slot = None;
            self.prepare(from, to, span, delay)?;
            sprite.SetOpacity(to)?;
            sprite.StartAnimation(&self.opacity, &self.fade)?;
            CounterBank::inc(&counters.animation_starts);
        }
        Ok(ScalarTrack {
            from,
            to,
            start_us: now_us.saturating_add(delay.saturating_mul(1_000)),
            duration_us: span.saturating_mul(1_000),
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn fade_out(
        &self,
        sprite: &SpriteVisual,
        slot: &mut Option<usize>,
        exit_pulse: &mut PulseState,
        from: f32,
        now_us: u64,
        exit_ms: u64,
        counters: &CounterBank,
    ) -> Result<ScalarTrack> {
        if from == 1.0 && *exit_pulse != PulseState::Occupied {
            if *exit_pulse == PulseState::Free {
                self.prepare(1.0, 0.0, exit_ms, 0)?;
                self.values.StartAnimation(&self.exit_name, &self.fade)?;
                CounterBank::inc(&counters.animation_starts);
                *exit_pulse = PulseState::Started;
            }
            if *slot != Some(4) {
                sprite.StartAnimation(&self.opacity, &self.exit_binding)?;
                CounterBank::inc(&counters.animation_starts);
                *slot = Some(4);
            }
        } else {
            *slot = None;
            self.prepare(from, 0.0, exit_ms, 0)?;
            sprite.SetOpacity(0.0)?;
            sprite.StartAnimation(&self.opacity, &self.fade)?;
            CounterBank::inc(&counters.animation_starts);
        }
        Ok(ScalarTrack {
            from,
            to: 0.0,
            start_us: now_us,
            duration_us: exit_ms.saturating_mul(1_000),
        })
    }
}

fn vec2_changed(a: Vector2, b: Vector2) -> bool {
    (a.x - b.x).abs() > 0.25 || (a.y - b.y).abs() > 0.25
}

fn vec3_changed(a: Vector3, b: Vector3) -> bool {
    (a.x - b.x).abs() > 0.25 || (a.y - b.y).abs() > 0.25
}

/// Returns `(exit_ms, independent_pulse)`. Hover pills and focus rings always
/// fade out briskly with `Profile::RESPONSIVE.fade` and never occupy the shared
/// panel exit pulse.
fn exit_timing(id: ElementId, motion: Motion, live_op: f32) -> (u64, bool) {
    let is_hover = matches!(id, ElementId::HoverPill(_) | ElementId::FocusRing);
    let shared = matches!(
        id,
        ElementId::TimeRing
            | ElementId::Cover
            | ElementId::HeaderClock
            | ElementId::HeaderDate
            | ElementId::TimeMainDisplay
            | ElementId::CallIcon
            | ElementId::BatteryRing(_)
    );
    let base = if shared { 68. } else { 62. };
    let fade = if is_hover {
        Profile::RESPONSIVE.fade
    } else {
        motion.profile.fade
    };
    let ms = (base * fade / 144. * live_op.sqrt() * motion.stretch() as f32)
        .round()
        .max(1.) as u64;
    (ms, shared || is_hover)
}

#[derive(Clone, Copy)]
struct Entrance {
    delay: u64,
    span: f32,
    grouped: bool,
}
fn entrance(
    ui: &UiState,
    id: ElementId,
    group: super::components::RevealGroup,
    motion: Motion,
    room: &impl Fn(f32) -> u64,
) -> Entrance {
    use super::components::RevealGroup::*;
    use crate::ui::view_model::visual_state::{EXPANDED, HUD};
    use ElementId::*;
    let p = motion.profile;
    let factor = motion.stretch() as f32;
    let stagger = p.stagger / 100.;
    let shared = match id {
        Cover | TimeRing | MiniRing => Some(35.),
        HeaderDate => Some(80.),
        HeaderClock | ClockDigits(_) | TimeMainDisplay | CompactColon | CompactLyric => Some(48.),
        CallIcon | HudAvatar | HudAvatarContent => Some(40.),
        BatteryRing(_) => Some(28.),
        Indicator(super::components::GlyphKind::Battery)
            if ui.hud.as_ref().is_some_and(|h| {
                matches!(
                    h.kind,
                    crate::core::model::HudKind::Charging
                        | crate::core::model::HudKind::LowBattery
                        | crate::core::model::HudKind::BatteryWarning
                )
            }) =>
        {
            Some(28.)
        }
        _ => None,
    };
    if let Some(wait) = shared {
        return Entrance {
            delay: (wait * stagger * factor).round() as u64,
            span: 108. * p.fade / 144. * factor,
            grouped: false,
        };
    }
    if matches!(id, HoverPill(_) | FocusRing) {
        return Entrance {
            delay: 0,
            span: Profile::RESPONSIVE.fade * factor,
            grouped: false,
        };
    }
    let words = matches!(
        id,
        LyricsPrev | LyricsActive | LyricsNext | LyricsBoxBg | LyricsDivider
    );
    let f = ui.layout.ui_scale;
    let (wait, h) = match ui.visual_state {
        HUD => (0., 0.),
        EXPANDED if words => (55., ui.body_h - 36. * f),
        EXPANDED if matches!(group, Chrome | Shared) => (0., 0.),
        EXPANDED if ui.mode_grid_open => (24., 108. * f),
        EXPANDED if ui.active_tab == 1 => (20., 117. * f),
        EXPANDED if ui.active_tab == 3 => (16., 108. * f),
        EXPANDED => (
            group.delay_ms() as f32,
            if matches!(group, Controls) {
                153.
            } else {
                108.
            } * f,
        ),
        _ => (24., 0.),
    };
    let delay = ((p.delay + wait * stagger) * factor).round() as u64;
    Entrance {
        delay: delay.max(if h > 0. { room(h) } else { 0 }),
        span: p.fade
            * factor
            * if ui.visual_state == HUD {
                110. / 144.
            } else {
                1.
            },
        grouped: !words,
    }
}

/// Newly revealed non-shared content breathes with a subtle center-anchored
/// micro-scale (`0.94 -> 1.0`) synchronized with its fade entrance.
fn should_spatial_reveal(
    id: ElementId,
    group: super::components::RevealGroup,
    reduced_motion: bool,
) -> bool {
    if reduced_motion {
        return false;
    }
    if matches!(
        id,
        ElementId::HoverPill(_) | ElementId::FocusRing | ElementId::TimeMainDisplay
    ) {
        return false;
    }
    matches!(
        group,
        super::components::RevealGroup::Primary
            | super::components::RevealGroup::Controls
            | super::components::RevealGroup::Chrome
    )
}

// The ring's geometry stays on the compositor across both countdown ticks and
// compact <-> expanded size morphs via expression-driven stroke ratio scaling.
struct ProgressRing {
    dpi: f32,
    running_until: Option<(u64, u32, bool, bool)>,
    arc_shape: CompositionSpriteShape,
    arc: CompositionEllipseGeometry,
    track_brush: CompositionColorBrush,
    solid_brush: CompositionColorBrush,
    grad_brush: CompositionLinearGradientBrush,
    linear: LinearEasingFunction,
    trim_anim: ScalarKeyFrameAnimation,
    using_grad: bool,
}
impl ProgressRing {
    fn new(c: &Compositor, sprite: &SpriteVisual, dpi: f32) -> Result<Self> {
        let base_size = 76.0 * dpi.max(0.5);
        let host = c.CreateShapeVisual()?;
        let bind_parent = |expr: &str| -> Result<ExpressionAnimation> {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(expr))?;
            e.SetReferenceParameter(&HSTRING::from("parentRing"), sprite)?;
            e.SetScalarParameter(&HSTRING::from("baseSize"), base_size)?;
            e.SetScalarParameter(&HSTRING::from("dpi"), dpi.max(0.5))?;
            Ok(e)
        };
        host.SetSize(Vector2 {
            x: base_size,
            y: base_size,
        })?;
        let center = Vector2 {
            x: base_size / 2.,
            y: base_size / 2.,
        };
        host.SetCenterPoint(Vector3 {
            x: center.x,
            y: center.y,
            z: 0.,
        })?;
        host.SetRotationAngleInDegrees(-90.)?;
        // Smoothly interpolate stroke ratio between compact (0.125 at 18 DIP) and expanded
        // (0.075 at 76 DIP) without destroying/recreating the ring on size flips.
        let ratio_expr =
            "Clamp(0.125 - 0.05 * ((parentRing.Size.X / dpi - 18.0) / 58.0), 0.075, 0.125)";
        let stroke_expr = format!("({ratio_expr}) * baseSize");
        let radius_expr = format!("Vector2((0.452 - 0.5 * ({ratio_expr})) * baseSize, (0.452 - 0.5 * ({ratio_expr})) * baseSize)");
        let circle = |color: Color| -> Result<_> {
            let arc = c.CreateEllipseGeometry()?;
            arc.SetCenter(center)?;
            arc.StartAnimation(&HSTRING::from("Radius"), &bind_parent(&radius_expr)?)?;
            let shape = c.CreateSpriteShapeWithGeometry(&arc)?;
            let brush = c.CreateColorBrushWithColor(color)?;
            shape.SetStrokeBrush(&brush)?;
            shape.StartAnimation(
                &HSTRING::from("StrokeThickness"),
                &bind_parent(&stroke_expr)?,
            )?;
            shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            host.Shapes()?.Append(&shape)?;
            Ok((shape, arc, brush))
        };
        let (_, _, track_brush) = circle(Color::default())?;
        let (arc_shape, arc, solid_brush) = circle(Color::default())?;

        // Pre-build Laguna Blue (#1D55FF) -> Laguna Cyan (#05CEEC) gradient brush for running Focus.
        let grad_brush = c.CreateLinearGradientBrush()?;
        grad_brush.SetMappingMode(CompositionMappingMode::Relative)?;
        grad_brush.SetStartPoint(Vector2 { x: 0.0, y: 0.0 })?;
        grad_brush.SetEndPoint(Vector2 { x: 1.0, y: 1.0 })?;
        let stops = grad_brush.ColorStops()?;
        let s0 = c.CreateColorGradientStopWithOffsetAndColor(
            0.0,
            Color {
                A: 255,
                R: super::components::LAGUNA_BLUE.0,
                G: super::components::LAGUNA_BLUE.1,
                B: super::components::LAGUNA_BLUE.2,
            },
        )?;
        let s1 = c.CreateColorGradientStopWithOffsetAndColor(
            1.0,
            Color {
                A: 255,
                R: super::components::LAGUNA_CYAN.0,
                G: super::components::LAGUNA_CYAN.1,
                B: super::components::LAGUNA_CYAN.2,
            },
        )?;
        stops.Append(&s0)?;
        stops.Append(&s1)?;

        sprite.Children()?.RemoveAll()?;
        let wrapper = c.CreateContainerVisual()?;
        wrapper.Children()?.InsertAtTop(&host)?;
        wrapper.StartAnimation(
            &HSTRING::from("Scale"),
            &bind_parent("Vector3(parentRing.Size.X/baseSize,parentRing.Size.Y/baseSize,1.0)")?,
        )?;
        sprite.Children()?.InsertAtTop(&wrapper)?;
        Ok(Self {
            dpi,
            arc_shape,
            arc,
            track_brush,
            solid_brush,
            grad_brush,
            linear: c.CreateLinearEasingFunction()?,
            trim_anim: c.CreateScalarKeyFrameAnimation()?,
            using_grad: false,
            running_until: None,
        })
    }
    fn sync(&mut self, ui: &UiState, now_us: u64) -> Result<()> {
        let configured_ms = ui.timer_minutes.max(1) as u64 * 60_000;
        let light = ui.skin.is_light();
        let deadline_us = now_us.saturating_add(ui.timer_remaining_ms.saturating_mul(1_000));
        let running = ui.timer_running && !ui.reduced_motion && ui.timer_remaining_ms > 0;
        if running
            && self
                .running_until
                .is_some_and(|(end_us, minutes, rest, lt)| {
                    minutes == ui.timer_minutes as u32
                        && rest == ui.break_mode
                        && lt == light
                        && end_us.abs_diff(deadline_us) < 100_000
                })
        {
            return Ok(());
        }
        self.running_until =
            running.then_some((deadline_us, ui.timer_minutes as u32, ui.break_mode, light));

        let track = if light {
            super::components::RING_TRACK_LIGHT
        } else {
            super::components::RING_TRACK
        };
        self.track_brush.SetColor(comp_color(track))?;

        let is_paused = !ui.break_mode
            && !ui.timer_running
            && ui.timer_remaining_ms > 0
            && ui.timer_remaining_ms < configured_ms;
        let is_ready = !ui.break_mode && !ui.timer_running && !is_paused;

        if ui.timer_running && !ui.break_mode {
            if !self.using_grad {
                self.arc_shape.SetStrokeBrush(&self.grad_brush)?;
                self.using_grad = true;
            }
        } else {
            let rgba = if ui.break_mode {
                if light {
                    super::components::EMERALD_TEXT_LIGHT
                } else {
                    super::components::EMERALD_BREAK
                }
            } else if is_paused {
                super::components::SLATE_BLUE_PAUSED
            } else {
                (0, 0, 0, 0)
            };
            self.solid_brush.SetColor(comp_color(rgba))?;
            if self.using_grad {
                self.arc_shape.SetStrokeBrush(&self.solid_brush)?;
                self.using_grad = false;
            }
        }

        let remaining_frac = if is_ready {
            0.0
        } else {
            (ui.timer_remaining_ms as f32 / configured_ms as f32).clamp(0., 1.)
        };
        let property = HSTRING::from("TrimEnd");
        self.arc.StopAnimation(&property)?;
        self.arc.SetTrimEnd(remaining_frac)?;
        if running {
            self.trim_anim.InsertKeyFrame(0., remaining_frac)?;
            self.trim_anim
                .InsertKeyFrameWithEasingFunction(1., 0., &self.linear)?;
            let mut duration = self.trim_anim.Duration()?;
            duration.duration = ui.timer_remaining_ms as i64 * TICKS_PER_MS;
            self.trim_anim.SetDuration(duration)?;
            self.arc.StartAnimation(&property, &self.trim_anim)?;
        }
        Ok(())
    }
}

struct CapsuleBar {
    visual: ShapeVisual,
    geom: CompositionRoundedRectangleGeometry,
    brush: CompositionColorBrush,
    color: Rgba,
    host_h: f32,
    cur_w: f32,
    cur_h: f32,
    h_track: ScalarTrack,
    dpi: f32,
    eq_active: bool,
    seek_running: Option<(u64, f32, u32)>,
    timer_prog_running: Option<(u64, f32, u32, bool)>,
}

impl CapsuleBar {
    #[allow(clippy::too_many_arguments)]
    fn new(
        c: &Compositor,
        sprite: &SpriteVisual,
        color: Rgba,
        w_px: f32,
        h_px: f32,
        host_h: f32,
        sprite_h: f32,
        dpi: f32,
        now_us: u64,
    ) -> Result<Self> {
        let geom = c.CreateRoundedRectangleGeometry()?;
        let r = w_px.min(h_px) * 0.5;
        geom.SetOffset(Vector2 {
            x: 0.0,
            y: (host_h - h_px) * 0.5,
        })?;
        geom.SetSize(Vector2 { x: w_px, y: h_px })?;
        geom.SetCornerRadius(Vector2 { x: r, y: r })?;
        let brush = c.CreateColorBrushWithColor(comp_color(color))?;
        let shape = c.CreateSpriteShapeWithGeometry(&geom)?;
        shape.SetFillBrush(&brush)?;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(Vector2 {
            x: w_px.max(1.0),
            y: host_h.max(1.0),
        })?;
        visual.SetOffset(Vector3 {
            x: 0.0,
            y: (sprite_h - host_h) * 0.5,
            z: 0.0,
        })?;
        visual.Shapes()?.Append(&shape)?;
        sprite.SetBrush(None::<&CompositionBrush>)?;
        sprite.Children()?.InsertAtTop(&visual)?;
        Ok(Self {
            visual,
            geom,
            brush,
            color,
            host_h,
            cur_w: w_px,
            cur_h: h_px,
            h_track: ScalarTrack::static_at(h_px, now_us),
            dpi,
            eq_active: false,
            seek_running: None,
            timer_prog_running: None,
        })
    }

    fn set_color(&mut self, color: Rgba) -> Result<()> {
        if self.color != color {
            self.color = color;
            self.brush.SetColor(comp_color(color))?;
        }
        Ok(())
    }

    fn animate_thickness(
        &mut self,
        target_h: f32,
        animate: bool,
        anim: &ScalarKeyFrameAnimation,
        ease: &CubicBezierEasingFunction,
        now_us: u64,
        counters: &CounterBank,
    ) -> Result<()> {
        let live_h = self.h_track.sample(now_us);
        if (self.h_track.to - target_h).abs() < 0.05
            && (!animate || (live_h - target_h).abs() < 0.05)
        {
            return Ok(());
        }
        let target_off_y = (self.host_h - target_h) * 0.5;
        let target_r = target_h * 0.5;
        if !animate {
            for prop in ["Size.Y", "Offset.Y", "CornerRadius.X", "CornerRadius.Y"] {
                self.geom.StopAnimation(&HSTRING::from(prop))?;
            }
            self.geom.SetSize(Vector2 {
                x: self.cur_w,
                y: target_h,
            })?;
            self.geom.SetOffset(Vector2 {
                x: 0.0,
                y: target_off_y,
            })?;
            self.geom.SetCornerRadius(Vector2 {
                x: target_r,
                y: target_r,
            })?;
            self.h_track = ScalarTrack::static_at(target_h, now_us);
            self.cur_h = target_h;
            return Ok(());
        }
        let dur_ms: u64 = 120;
        let live_off_y = (self.host_h - live_h) * 0.5;
        let live_r = live_h * 0.5;
        let mut span = anim.Duration()?;
        span.duration = dur_ms as i64 * TICKS_PER_MS;
        anim.SetDuration(span)?;
        anim.SetDelayTime(TimeSpan { duration: 0 })?;
        for (prop, from, to) in [
            ("Size.Y", live_h, target_h),
            ("Offset.Y", live_off_y, target_off_y),
            ("CornerRadius.X", live_r, target_r),
            ("CornerRadius.Y", live_r, target_r),
        ] {
            anim.InsertKeyFrame(0.0, from)?;
            anim.InsertKeyFrameWithEasingFunction(1.0, to, ease)?;
            self.geom.StartAnimation(&HSTRING::from(prop), anim)?;
        }
        CounterBank::add(&counters.animation_starts, 4);
        self.h_track = ScalarTrack {
            from: live_h,
            to: target_h,
            start_us: now_us,
            duration_us: dur_ms * 1_000,
        };
        self.cur_h = target_h;
        Ok(())
    }
}

type TextSurface = (
    CompositionDrawingSurface,
    CompositionSurfaceBrush,
    (i32, i32),
);

fn digit_strip_edges(width: f32, digit: f32, colon: f32, align: TextAlign) -> [f32; 6] {
    let text_w = 4. * digit + colon;
    let start = match align {
        TextAlign::Left => 0.,
        TextAlign::Center => (width - text_w) * 0.5,
        TextAlign::Right => width - text_w,
    };
    [
        0.,
        (start + digit).round().clamp(0., width),
        (start + 2. * digit).round().clamp(0., width),
        (start + 2. * digit + colon).round().clamp(0., width),
        (start + 3. * digit + colon).round().clamp(0., width),
        width,
    ]
}

fn swap_columns(id: ElementId, old: &str, new: &str, animate: bool) -> Option<Vec<bool>> {
    use ElementId::*;
    if !animate || old == new {
        return None;
    }
    let numeric = |s: &str| matches!(s.as_bytes(), [a,b,b':',c,d] if [a,b,c,d].iter().all(|n| n.is_ascii_digit()));
    match id {
        CompactLyric | LyricsPrev | LyricsActive | LyricsNext | HeaderDate => Some(vec![true]),
        TimeMainDisplay | HeaderClock if numeric(old) && numeric(new) => {
            Some(old.bytes().zip(new.bytes()).map(|(a, b)| a != b).collect())
        }
        _ => None,
    }
}

fn lyric_motion(id: ElementId, reduced: bool, adjacent: bool) -> Option<u64> {
    if reduced || !adjacent {
        return None;
    }
    match id {
        ElementId::CompactLyric => Some(300),
        ElementId::LyricsActive | ElementId::LyricsPrev | ElementId::LyricsNext => Some(380),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct LineMotion {
    ms: u64,
    incoming: f32,
    outgoing: f32,
}

struct RetainedLayer {
    strips: Vec<[SpriteVisual; 2]>,
    previous: Option<TextSurface>,
    fade_overlay: Option<SpriteVisual>,
    fade_overlay_end_us: Option<u64>,
    countdown_size: Option<(SpringScalar, u64)>,
    feedback: Option<(SpringScalar, u64)>,
    spatial_reveal_active: bool,
    loop_active: bool,
    pulse: Option<usize>,
    sprite: SpriteVisual,
    visible: bool,
    exiting: bool,
    exit_end_us: Option<u64>,
    owned_surface: Option<TextSurface>,
    ink: Ink,
    px_dim: (i32, i32),
    dpi: f32,
    offset_track: Vec3Track,
    size_track: Vec2Track,
    opacity_track: ScalarTrack,
}

fn control(id: ElementId, ui: &UiState) -> Option<crate::core::layout::HitZone> {
    use crate::core::layout::HitZone as Z;
    use ElementId::*;
    Some(match id {
        HeaderPinIcon | HoverPill(0) => Z::HeaderPin,
        HeaderSettingsIcon | HoverPill(2) => Z::HeaderSettings,
        HeaderModeIcon | HoverPill(1) => Z::HeaderMode,
        FooterIcon(i) => Z::Footer(i as usize),
        HoverPill(i @ 30..=31) => Z::Footer((i - 30) as usize),
        HoverPill(i @ 10..=14) => return control(PlaybackBtnIcon(i - 10), ui),
        MusicVolClose | HoverPill(15) => Z::MusicVolumeClose,
        MusicVolMuteIcon | HoverPill(16) => Z::DeviceMute,
        SessionPrev => Z::SessionPrev,
        SessionNext => Z::SessionNext,
        PlaybackBtnIcon(i) => *[
            Z::MusicLyric,
            Z::Prev,
            Z::PlayPause,
            Z::Next,
            Z::MusicVolume,
        ]
        .get(i as usize)?,
        ResetIcon | HoverPill(20) => Z::TimerReset,
        TimeExtend | HoverPill(21) => Z::TimerExtend,
        TimeStepMinus | HoverPill(22) => Z::TimerStepMinus,
        TimeStepPlus | HoverPill(23) => Z::TimerStepPlus,
        BreakSkip | HoverPill(24) => Z::BreakSkip,
        TimeModePill(0) | TimeBtnLabel(0) => Z::FocusMode,
        TimeModePill(1) | TimeBtnLabel(1) | HoverPill(25) => Z::BreakMode,
        TimeToggleBg | TimeToggleIcon | TimeBtnLabel(2) => Z::TimerToggle,
        TimePreset(i) | TimePresetText(i) | HoverPill(i @ 26..=28) => {
            Z::FocusPreset(if i >= 26 { i - 26 } else { i })
        }
        TodayLabel(0) => Z::TodayAgenda,
        TodayLabel(1) => Z::TodayTasks,
        TodayLabel(2) => Z::TodayAdd,
        TodayLabel(3) => Z::TodayRefresh,
        TodayLabel(6) => Z::TaskClearDone,
        TodayPlate(5) | TodayLabel(7) => Z::TodayCalendar,
        TodayPlate(4) | TodayLabel(8) => Z::TodayJoin,
        TodayPlate(2) | TodayLabel(19) => Z::TodayEmptyAdd,
        TodayLabel(47) => Z::TodayComposerDelete,
        TodayLabel(48) | TodayPlate(15) => Z::TodayComposerCancel,
        TodayLabel(49) | TodayPlate(16) => Z::TodayComposerSave,
        TaskRowCheck(i) => Z::TaskRow(i),
        SeekThumb => Z::SeekBar,
        MusicVolThumb => Z::MusicVolumeTrack,
        DoneAction(i) | DoneLabel(i) => match ui.hud.as_ref()?.kind {
            crate::core::model::HudKind::IncomingCall => Z::Call(i == 1),
            crate::core::model::HudKind::PomodoroDone => {
                if i == 0 {
                    Z::PomodoroDismiss
                } else {
                    Z::PomodoroContinue
                }
            }
            _ => return None,
        },
        _ => return None,
    })
}

impl RetainedLayer {
    fn resize_countdown(
        &mut self,
        next: &Ink,
        now_us: u64,
        motion: Motion,
        instant: bool,
        counters: &CounterBank,
    ) -> Result<()> {
        let (Ink::Text { size: from, .. }, Ink::Text { size: to, .. }) = (&self.ink, next) else {
            return Ok(());
        };
        let key = HSTRING::from("Scale");
        if instant {
            self.sprite.StopAnimation(&key)?;
            self.sprite.SetScale(Vector3 {
                x: 1.,
                y: 1.,
                z: 1.,
            })?;
            self.countdown_size = None;
            return Ok(());
        }
        if from == to || *to <= 0. {
            return Ok(());
        }
        let (start, velocity) = self.countdown_size.map_or((*from, None), |(s, t_us)| {
            let (x, v) = s.eval_at(us_to_ms(now_us.saturating_sub(t_us)));
            (x, Some(v))
        });
        let s = motion.spring(start, *to, velocity, false);
        let c = self.sprite.Compositor()?;
        let anim = c.CreateVector3KeyFrameAnimation()?;
        let linear = c.CreateLinearEasingFunction()?;
        let duration = motion.horizon();
        for (p, ms) in Motion::key_times(duration) {
            let k = if ms == duration {
                1.
            } else {
                s.position(ms) / to
            };
            anim.InsertKeyFrameWithEasingFunction(p, Vector3 { x: k, y: k, z: 1. }, &linear)?;
        }
        let mut span = anim.Duration()?;
        span.duration = duration as i64 * TICKS_PER_MS;
        anim.SetDuration(span)?;
        self.sprite.SetCenterPoint(Vector3 {
            x: self.px_dim.0 as f32 / 2.,
            y: self.px_dim.1 as f32 / 2.,
            z: 0.,
        })?;
        self.sprite.StartAnimation(&key, &anim)?;
        self.countdown_size = Some((s, now_us));
        CounterBank::inc(&counters.animation_creations);
        CounterBank::inc(&counters.animation_starts);
        Ok(())
    }
    fn reset_text(&mut self) -> Result<()> {
        if !self.strips.is_empty() {
            for pair in self.strips.drain(..) {
                let children = self.sprite.Children()?;
                let _ = children.Remove(&pair[0]);
                let _ = children.Remove(&pair[1]);
            }
            if let Some((_, brush, _)) = &self.owned_surface {
                self.sprite.SetBrush(brush)?;
            }
        }
        self.previous = None;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn crossfade_old_brush(
        &mut self,
        c: &Compositor,
        old_brush: &CompositionBrush,
        sz: Vector2,
        dur_ms: u64,
        now_us: u64,
        anim: &ScalarKeyFrameAnimation,
        easing: &CubicBezierEasingFunction,
        counters: &CounterBank,
    ) -> Result<()> {
        let overlay = if let Some(existing) = &self.fade_overlay {
            existing.clone()
        } else {
            let sp = c.CreateSpriteVisual()?;
            let bind_sz = c.CreateExpressionAnimationWithExpression(&HSTRING::from("p.Size"))?;
            bind_sz.SetReferenceParameter(&HSTRING::from("p"), &self.sprite)?;
            sp.StartAnimation(&HSTRING::from("Size"), &bind_sz)?;
            self.sprite.Children()?.InsertAtTop(&sp)?;
            self.fade_overlay = Some(sp.clone());
            CounterBank::inc(&counters.layer_creations);
            sp
        };
        overlay.SetIsVisible(true)?;
        overlay.SetSize(sz)?;
        overlay.SetBrush(old_brush)?;
        anim.InsertKeyFrame(0.0, 1.0)?;
        anim.InsertKeyFrameWithEasingFunction(1.0, 0.0, easing)?;
        let mut span = anim.Duration()?;
        span.duration = dur_ms as i64 * TICKS_PER_MS;
        anim.SetDuration(span)?;
        anim.SetDelayTime(TimeSpan { duration: 0 })?;
        overlay.SetOpacity(0.0)?;
        overlay.StartAnimation(&HSTRING::from("Opacity"), anim)?;
        self.fade_overlay_end_us = Some(now_us.saturating_add(dur_ms.saturating_mul(1_000)));
        CounterBank::inc(&counters.animation_starts);
        Ok(())
    }

    // Keep the parent available for shell motion. Only its children crossfade.
    fn swap_text(
        &mut self,
        c: &Compositor,
        changed: &[bool],
        line: Option<LineMotion>,
        swap_anim: &ScalarKeyFrameAnimation,
        easing: &CubicBezierEasingFunction,
        counters: &CounterBank,
    ) -> Result<()> {
        let (Ink::Text { size, align, .. }, Some((_, old, _)), Some((_, brush, (w, h)))) =
            (&self.ink, &self.previous, &self.owned_surface)
        else {
            return Ok(());
        };
        let digits = changed.len() == 5;
        if self.strips.is_empty() {
            let width = self.px_dim.0 as f32;
            let edges = if digits {
                let digit = crate::shell::geometry::measure_weighted("0", *size, 600)? * self.dpi;
                let colon = crate::shell::geometry::measure_weighted(":", *size, 600)? * self.dpi;
                digit_strip_edges(width, digit, colon, *align).to_vec()
            } else {
                vec![0., width]
            };
            for pair in edges.windows(2) {
                let strips = [c.CreateSpriteVisual()?, c.CreateSpriteVisual()?];
                for strip in &strips {
                    strip.SetSize(self.sprite.Size()?)?;
                    let clip = c.CreateInsetClip()?;
                    clip.SetLeftInset(pair[0])?;
                    clip.SetRightInset(width - pair[1])?;
                    strip.SetClip(&clip)?;
                    self.sprite.Children()?.InsertAtTop(strip)?;
                    CounterBank::inc(&counters.layer_creations);
                }
                self.strips.push(strips);
            }
        }
        self.sprite.SetBrush(None::<&CompositionBrush>)?;
        let out_x = match align {
            TextAlign::Left => 0.,
            TextAlign::Center => (*w - self.px_dim.0) as f32 * 0.5,
            TextAlign::Right => (*w - self.px_dim.0) as f32,
        };
        swap_anim.SetDelayTime(TimeSpan { duration: 0 })?;
        for (&change, [outgoing, incoming]) in changed.iter().zip(&self.strips) {
            if !digits {
                incoming.SetSize(Vector2 {
                    x: *w as f32,
                    y: *h as f32,
                })?;
                outgoing.SetSize(Vector2 {
                    x: self.px_dim.0 as f32,
                    y: self.px_dim.1 as f32,
                })?;
                outgoing.SetOffset(Vector3 {
                    x: out_x,
                    y: 0.,
                    z: 0.,
                })?;
            }
            incoming.SetBrush(brush)?;
            outgoing.SetIsVisible(change)?;
            if !change {
                incoming.StopAnimation(&HSTRING::from("Opacity"))?;
                incoming.StopAnimation(&HSTRING::from("Offset.Y"))?;
                incoming.SetOpacity(1.)?;
                incoming.SetOffset(Vector3::default())?;
                continue;
            }
            outgoing.SetBrush(old)?;
            let alpha = if digits { 0.68 } else { 0. };
            let dy = line.map_or(if digits { -0.065 * size } else { 2. } * self.dpi, |l| {
                l.incoming
            });
            for (strip, key, from, to) in [
                (outgoing, "Opacity", 1. - alpha, 0.),
                (incoming, "Opacity", alpha, 1.),
                (incoming, "Offset.Y", dy, 0.),
                (outgoing, "Offset.Y", 0., line.map_or(0., |l| l.outgoing)),
            ] {
                if from == to {
                    continue;
                }
                swap_anim.InsertKeyFrame(0., from)?;
                swap_anim.InsertKeyFrameWithEasingFunction(1., to, easing)?;
                let mut duration = swap_anim.Duration()?;
                duration.duration =
                    line.map_or(if digits { 165 } else { 170 }, |l| l.ms as i64) * TICKS_PER_MS;
                swap_anim.SetDuration(duration)?;
                strip.StartAnimation(&HSTRING::from(key), swap_anim)?;
                CounterBank::inc(&counters.animation_starts);
            }
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn press(
        &mut self,
        pressed: bool,
        now_us: u64,
        motion: Motion,
        instant: bool,
        pivot_center: Option<Vector3>,
        press_anim: &Vector3KeyFrameAnimation,
        linear: &LinearEasingFunction,
        counters: &CounterBank,
    ) -> Result<bool> {
        let scale = if pressed && !instant { 0.93 } else { 1. };
        if self.feedback.is_none() && scale == 1. {
            return Ok(false);
        }
        let key = HSTRING::from("Scale");
        let vector = |v| Vector3 { x: v, y: v, z: 1. };
        if instant {
            self.sprite.StopAnimation(&key)?;
            self.sprite.SetScale(vector(1.))?;
            self.feedback = None;
            return Ok(true);
        }
        if self.feedback.is_some_and(|(s, _)| s.target == scale) {
            return Ok(false);
        }
        let duration = 240 * motion.stretch();
        let (x, v) = self.feedback.map_or((1., 0.), |(s, start_us)| {
            let t = us_to_ms(now_us.saturating_sub(start_us));
            if t >= duration {
                (s.target, 0.)
            } else {
                s.eval_at(t)
            }
        });
        let spring = Motion {
            profile: Profile::RESPONSIVE,
            rate: 26.,
            ..motion
        }
        .spring(x, scale, Some(v), false);
        let grid = press_key_times(duration);
        for (idx, &(frac, ms)) in grid.iter().enumerate() {
            let value = if idx + 1 == PRESS_KEY_SAMPLES {
                scale
            } else {
                spring.position(ms)
            };
            press_anim.InsertKeyFrameWithEasingFunction(frac, vector(value), linear)?;
        }
        let mut span = press_anim.Duration()?;
        span.duration = duration as i64 * TICKS_PER_MS;
        press_anim.SetDuration(span)?;
        self.sprite.SetCenterPoint(pivot_center.unwrap_or(Vector3 {
            x: self.size_track.to.x / 2.,
            y: self.size_track.to.y / 2.,
            z: 0.,
        }))?;
        self.sprite.SetScale(vector(scale))?;
        self.sprite.StartAnimation(&key, press_anim)?;
        self.feedback = Some((spring, now_us));
        CounterBank::inc(&counters.animation_starts);
        Ok(true)
    }

    fn spatial_reveal(
        &mut self,
        c: &Compositor,
        target_sz: Vector2,
        timing: Entrance,
        easing: &CubicBezierEasingFunction,
        counters: &CounterBank,
    ) -> Result<()> {
        let key = HSTRING::from("Scale");
        let anim = c.CreateVector3KeyFrameAnimation()?;
        anim.InsertKeyFrame(
            0.0,
            Vector3 {
                x: 0.94,
                y: 0.94,
                z: 1.0,
            },
        )?;
        anim.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            easing,
        )?;
        let span_ms = (timing.span.round().max(1.0) as u64).max(120);
        let mut dur = anim.Duration()?;
        dur.duration = span_ms as i64 * TICKS_PER_MS;
        anim.SetDuration(dur)?;
        dur.duration = timing.delay as i64 * TICKS_PER_MS;
        anim.SetDelayTime(dur)?;
        anim.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        self.sprite.SetCenterPoint(Vector3 {
            x: target_sz.x * 0.5,
            y: target_sz.y * 0.5,
            z: 0.0,
        })?;
        self.sprite.SetScale(Vector3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        })?;
        self.sprite.StartAnimation(&key, &anim)?;
        self.feedback = None;
        self.spatial_reveal_active = true;
        CounterBank::inc(&counters.animation_creations);
        CounterBank::inc(&counters.animation_starts);
        Ok(())
    }
}

pub(super) struct ContentScene {
    lyric_track_key: String,
    lyric_index: i32,
    #[cfg(test)]
    pub(super) clock_fixture: Option<windows::Win32::Foundation::SYSTEMTIME>,
    ring: Option<ProgressRing>,
    bars: HashMap<ElementId, CapsuleBar>,
    cover_clip_geom: CompositionRoundedRectangleGeometry,
    cover_clip: CompositionGeometricClip,
    cover_radius_track: ScalarTrack,
    cover_clip_attached: bool,
    seek_thumb_expr: ExpressionAnimation,
    seek_thumb_bound: bool,
    reduced_motion: bool,
    previous_tab: Option<usize>,
    reveals: Reveals,
    offset: Vector3KeyFrameAnimation,
    size: Vector2KeyFrameAnimation,
    press_anim: Vector3KeyFrameAnimation,
    swap_anim: ScalarKeyFrameAnimation,
    bar_anim: ScalarKeyFrameAnimation,
    crossfade_anim: ScalarKeyFrameAnimation,
    slide_anim: ScalarKeyFrameAnimation,
    seek_linear_anim: ScalarKeyFrameAnimation,
    eq_size_anim: ScalarKeyFrameAnimation,
    eq_off_anim: ScalarKeyFrameAnimation,
    eq_settle_anim: ScalarKeyFrameAnimation,
    dot_pulse_anim: ScalarKeyFrameAnimation,
    eq_ease: CubicBezierEasingFunction,
    eq_settle_ease: CubicBezierEasingFunction,
    linear: LinearEasingFunction,
    layers: HashMap<ElementId, RetainedLayer>,
    active_count: usize,
    brush_cache: BrushCache,
    surface_cache: SurfaceCache,
    cover_lru: CoverLru,
    text_formats: TextFormatCache,
}

impl ContentScene {
    pub(super) fn new(c: &Compositor, counters: &CounterBank) -> Result<Self> {
        CounterBank::add(&counters.animation_creations, 12);
        let cover_clip_geom = c.CreateRoundedRectangleGeometry()?;
        let cover_clip = c.CreateGeometricClipWithGeometry(&cover_clip_geom)?;
        let seek_thumb_expr = c.CreateExpressionAnimationWithExpression(&HSTRING::from(
            "Vector3(trackX + fillGeom.Size.X - halfThumb, thumbY, 0.0)",
        ))?;
        let eq_ease = c.CreateCubicBezierEasingFunction(
            Vector2 { x: 0.37, y: 0.0 },
            Vector2 { x: 0.63, y: 1.0 },
        )?;
        let eq_settle_ease = c.CreateCubicBezierEasingFunction(
            Vector2 { x: 0.22, y: 1.0 },
            Vector2 { x: 0.36, y: 1.0 },
        )?;
        Ok(Self {
            ring: None,
            bars: HashMap::with_capacity(8),
            cover_clip_geom,
            cover_clip,
            cover_radius_track: ScalarTrack::static_at(0.0, 0),
            cover_clip_attached: false,
            seek_thumb_expr,
            seek_thumb_bound: false,
            lyric_track_key: String::new(),
            lyric_index: -1,
            #[cfg(test)]
            clock_fixture: None,
            reduced_motion: false,
            previous_tab: None,
            reveals: Reveals::new(c, counters)?,
            offset: c.CreateVector3KeyFrameAnimation()?,
            size: c.CreateVector2KeyFrameAnimation()?,
            press_anim: c.CreateVector3KeyFrameAnimation()?,
            swap_anim: c.CreateScalarKeyFrameAnimation()?,
            bar_anim: c.CreateScalarKeyFrameAnimation()?,
            crossfade_anim: c.CreateScalarKeyFrameAnimation()?,
            slide_anim: c.CreateScalarKeyFrameAnimation()?,
            seek_linear_anim: c.CreateScalarKeyFrameAnimation()?,
            eq_size_anim: c.CreateScalarKeyFrameAnimation()?,
            eq_off_anim: c.CreateScalarKeyFrameAnimation()?,
            eq_settle_anim: c.CreateScalarKeyFrameAnimation()?,
            dot_pulse_anim: c.CreateScalarKeyFrameAnimation()?,
            eq_ease,
            eq_settle_ease,
            linear: c.CreateLinearEasingFunction()?,
            layers: HashMap::with_capacity(48),
            active_count: 0,
            brush_cache: BrushCache::new(),
            surface_cache: SurfaceCache::new(MAX_SURFACE_CACHE),
            cover_lru: CoverLru::new(),
            text_formats: TextFormatCache::new(),
        })
    }

    pub(super) fn clear(&mut self, container: &ContainerVisual) -> Result<()> {
        container.Children()?.RemoveAll()?;
        self.ring = None;
        self.bars.clear();
        self.cover_clip_attached = false;
        self.cover_radius_track = ScalarTrack::static_at(0.0, 0);
        self.seek_thumb_bound = false;
        self.layers.clear();
        self.lyric_track_key.clear();
        self.lyric_index = -1;
        self.active_count = 0;
        self.brush_cache.clear();
        self.surface_cache.clear();
        self.cover_lru.clear();
        self.text_formats.clear();
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn marquee_active(&self) -> bool {
        self.layers
            .get(&ElementId::TrackTitle)
            .is_some_and(|layer| layer.visible && !layer.exiting && layer.owned_surface.is_some())
    }
    pub(super) fn layer_count(&self) -> usize {
        self.active_count
    }

    pub(super) fn pooled_layer_count(&self) -> usize {
        self.layers.len()
    }

    pub(super) fn surface_cache_len(&self) -> usize {
        self.surface_cache.len()
    }

    pub(super) fn surface_cache_bytes(&self) -> usize {
        let volatile_bytes: usize = self
            .layers
            .values()
            .flat_map(|l| l.owned_surface.iter().chain(l.previous.iter()))
            .map(|(_, _, (w, h))| (*w as usize).saturating_mul(*h as usize).saturating_mul(4))
            .sum();
        self.surface_cache
            .estimated_bytes()
            .saturating_add(volatile_bytes)
    }

    pub(super) fn cover_lru_len(&self) -> usize {
        self.cover_lru.len()
    }

    pub(super) fn cover_lru_bytes(&self) -> usize {
        self.cover_lru.estimated_bytes()
    }

    /// Earliest remaining exit animation duration (ms) + 16 ms guard so
    /// `ShellTaskId::CompositorSettle` hides exiting layers cleanly with zero ghost layers.
    pub(super) fn pending_exit_delay_ms(&self) -> Option<u64> {
        let now_us = clock_now_us();
        self.layers
            .values()
            .filter(|l| l.visible && l.exiting)
            .filter_map(|l| l.exit_end_us)
            .max()
            .map(|end_us| us_to_ms(end_us.saturating_sub(now_us)) + 16)
    }

    /// Hides exiting layers whose coordinated fade-out has completed, plus finished cross-fade overlays.
    pub(super) fn finish_exiting(&mut self, now_us: u64, counters: &CounterBank) -> Result<bool> {
        let mut hid_any = false;
        for layer in self.layers.values_mut() {
            if let Some(end_us) = layer.fade_overlay_end_us {
                if now_us >= end_us {
                    if let Some(overlay) = &layer.fade_overlay {
                        overlay.SetIsVisible(false)?;
                    }
                    layer.fade_overlay_end_us = None;
                }
            }
            if layer.visible && layer.exiting && layer.exit_end_us.is_none_or(|end| now_us >= end) {
                if layer.pulse.is_none() {
                    let _ = layer.sprite.StopAnimation(&self.reveals.opacity);
                }
                layer.sprite.SetIsVisible(false)?;
                layer.visible = false;
                layer.exiting = false;
                layer.exit_end_us = None;
                layer.opacity_track = ScalarTrack::static_at(0.0, now_us);
                CounterBank::inc(&counters.layer_hides);
                hid_any = true;
            }
        }
        Ok(hid_any)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn sync(
        &mut self,
        c: &Compositor,
        container: &ContainerVisual,
        graphics: &CompositionGraphicsDevice,
        d2d_factory: &ID2D1Factory1,
        write: &IDWriteFactory,
        ui: &UiState,
        dpi: f32,
        now_us: u64,
        animate_ms: u64,
        motion: Motion,
        room: impl Fn(f32) -> u64,
        counters: &CounterBank,
    ) -> Result<bool> {
        let sync_t0 = std::time::Instant::now();
        CounterBank::inc(&counters.layer_sync_calls);

        let build_t0 = std::time::Instant::now();
        let motion_changed = self.reduced_motion != ui.reduced_motion;
        self.reduced_motion = ui.reduced_motion;
        let mut items = build_full_scene(ui);
        let adjacent = !ui.lyric_track_key.is_empty()
            && self.lyric_track_key == ui.lyric_track_key
            && ui.lyric_index >= 0
            && ui.lyric_index.checked_sub(1) == Some(self.lyric_index);
        self.lyric_track_key.clone_from(&ui.lyric_track_key);
        self.lyric_index = ui.lyric_index;
        let center = |id| {
            items
                .iter()
                .find(|i| i.id == id)
                .map(|i| (i.rect.y + i.rect.h * 0.5) * dpi)
        };
        let active = center(ElementId::LyricsActive);
        let above = active
            .zip(center(ElementId::LyricsPrev))
            .map_or(0., |(a, b)| a - b);
        let below = active
            .zip(center(ElementId::LyricsNext))
            .map_or(0., |(a, b)| b - a);
        let edge = 7. * ui.layout.ui_scale * dpi;
        let split_clock = items.iter().any(|i| i.id == ElementId::ClockDigits(true));
        let header_clock = items.iter().any(|i| i.id == ElementId::HeaderClock);
        let clock_center = items
            .iter()
            .find(|i| i.id == ElementId::HeaderClock)
            .map(|i| {
                let (x, _, w, _) = super::components::canvas_rect(ui, i.rect, dpi);
                x.round() + w.round() * 0.5
            });
        for item in &mut items {
            item.id = item.ink.retained_id(item.id);
            if item.id == ElementId::MiniRing {
                item.id = ElementId::TimeRing;
            }
            if item.id == ElementId::CallIcon {
                item.id = ElementId::HudAvatarContent;
            }
        }
        let toggle_pivot = items
            .iter()
            .find(|i| i.id == ElementId::TimeToggleBg)
            .map(|i| {
                let (x, y, w, h) = super::components::canvas_rect(ui, i.rect, dpi);
                Vector3 {
                    x: x + w * 0.5,
                    y: y + h * 0.5,
                    z: 0.0,
                }
            });
        let seek_playing =
            ui.playing && !ui.is_scrubbing && !ui.reduced_motion && ui.duration_sec > 0;
        let tab = (ui.visual_state == crate::ui::view_model::visual_state::EXPANDED
            && !ui.mode_grid_open)
            .then(|| ui.grid_items.iter().position(|i| i.selected))
            .flatten();
        let slide = if animate_ms > 0 {
            tab.zip(self.previous_tab).map_or(0., |(new, old)| {
                (new as f32 - old as f32).signum() * if new == old { 0. } else { 8. * dpi }
            })
        } else {
            0.
        };
        self.previous_tab = tab;
        CounterBank::add(
            &counters.stage_scene_build_us,
            build_t0.elapsed().as_micros() as u64,
        );

        let span_us = animate_ms.saturating_mul(1_000);
        let anchor = |id| {
            self.layers
                .get(&id)
                .filter(|l| l.visible && l.opacity_track.sample(now_us) > 0.)
                .map(|l| {
                    let off = l.offset_track.sample(now_us);
                    let sz = l.size_track.sample(now_us);
                    (
                        Vector3 {
                            x: off.x + sz.x / 2.,
                            y: off.y + sz.y / 2.,
                            z: 0.,
                        },
                        l.offset_track,
                        l.opacity_track.sample(now_us),
                    )
                })
        };
        let clock_anchor = anchor(if header_clock {
            ElementId::CompactColon
        } else {
            ElementId::HeaderClock
        });
        let art_anchor = anchor(ElementId::Cover);
        let ring_anchor = anchor(ElementId::TimeRing);
        let span_ticks = (animate_ms.max(1) as i64) * TICKS_PER_MS;

        let children = container.Children()?;
        let mut active_ids = HashSet::with_capacity(items.len());
        let mut any_changed = false;

        let mut pass = [PulseState::Free; 4];
        for item in &items {
            if let Some(index) = self
                .layers
                .get(&item.id)
                .filter(|l| l.visible && !l.exiting)
                .and_then(|l| l.pulse)
                .filter(|&idx| idx < 4)
            {
                pass[index] = PulseState::Occupied;
            }
        }
        for item in items {
            active_ids.insert(item.id);
            let entering = self
                .layers
                .get(&item.id)
                .is_none_or(|l| !l.visible || l.opacity_track.sample(now_us) == 0.);
            let (ox, oy, w_px, h_px) = super::components::canvas_rect(ui, item.rect, dpi);
            let px_dim = if matches!(
                item.ink,
                Ink::Text { .. } | Ink::NoteText(..) | Ink::ComposerField(..)
            ) {
                (w_px.ceil().max(1.0) as i32, h_px.ceil().max(1.0) as i32)
            } else {
                (w_px.round().max(1.0) as i32, h_px.round().max(1.0) as i32)
            };
            let is_slider_bar = matches!(
                item.id,
                ElementId::SeekTrack
                    | ElementId::SeekFill
                    | ElementId::MusicVolTrack
                    | ElementId::MusicVolFill
                    | ElementId::TimeProgressTrack
                    | ElementId::TimeProgressFill
            );
            let slider_host_h = (6.0 * dpi).max(h_px);
            // Snap settled text & glyph sprites to integer physical pixels so fractional DPI
            // (125%, 150%) renders 1:1 without bilinear resampling blur.
            let snap_px = !item.id.animates_size()
                && !is_slider_bar
                && matches!(
                    item.ink,
                    Ink::Text { .. }
                        | Ink::NoteText(..)
                        | Ink::ComposerField(..)
                        | Ink::Glyph(_, _)
                        | Ink::Pill { .. }
                );
            let target_off = Vector3 {
                x: if snap_px { ox.round() } else { ox },
                y: if is_slider_bar {
                    oy + (h_px - slider_host_h) * 0.5
                } else if snap_px {
                    oy.round()
                } else {
                    oy
                },
                z: 0.0,
            };
            let target_sz = Vector2 {
                x: if snap_px { px_dim.0 as f32 } else { w_px },
                y: if is_slider_bar {
                    slider_host_h
                } else if snap_px {
                    px_dim.1 as f32
                } else {
                    h_px
                },
            };
            let is_scrub_target = ui.is_scrubbing
                && matches!(
                    item.id,
                    ElementId::SeekFill
                        | ElementId::SeekThumb
                        | ElementId::MusicVolFill
                        | ElementId::MusicVolThumb
                );

            let tile = match item.id {
                ElementId::ModeGridIcon(i)
                | ElementId::ModeGridTile(i)
                | ElementId::ModeGridLabel(i) => Some(i as i32),
                _ => None,
            };
            let drag = ui.dragged_widget.filter(|(kind, _)| Some(*kind) == tile);
            let newly_visible;
            let mut reveal_timing = None;
            let is_cover = item.id == ElementId::Cover;
            let is_hover_crossfade = matches!(
                item.id,
                ElementId::HeaderPinIcon
                    | ElementId::HeaderSettingsIcon
                    | ElementId::ModeGridTile(_)
                    | ElementId::ClipboardRowBg(_)
                    | ElementId::ControlCenter(_, 0)
            );
            let is_text_crossfade =
                matches!(item.id, ElementId::TrackTitle | ElementId::TrackArtist);
            let is_non_adj_lyric = !adjacent
                && matches!(
                    item.id,
                    ElementId::LyricsPrev
                        | ElementId::LyricsActive
                        | ElementId::LyricsNext
                        | ElementId::CompactLyric
                );
            if let Some(mut existing) = self.layers.remove(&item.id) {
                if tile.is_some() {
                    existing.sprite.SetCenterPoint(Vector3 {
                        x: w_px * 0.5,
                        y: h_px * 0.5,
                        z: 0.,
                    })?;
                    existing
                        .sprite
                        .SetRotationAngleInDegrees(drag.map_or(0., |(_, angle)| angle))?;
                    if drag.is_some() {
                        children.Remove(&existing.sprite)?;
                        children.InsertAtTop(&existing.sprite)?;
                    }
                }
                let was_exiting = existing.exiting;
                let was_hidden = !existing.visible || (was_exiting && entering);
                if was_exiting {
                    existing.exiting = false;
                    existing.exit_end_us = None;
                    any_changed = true;
                }
                if was_hidden {
                    existing.sprite.SetIsVisible(true)?;
                    existing.visible = true;
                    CounterBank::inc(&counters.layer_pool_reuses);
                    any_changed = true;
                }

                // The compact atlas advances independently of incidental UI snapshots.
                if matches!(item.id, ElementId::ClockDigits(_)) && !was_hidden && !was_exiting {
                    if let (Ink::Text { text: old, .. }, Ink::Text { text: new, .. }) =
                        (&mut existing.ink, &item.ink)
                    {
                        old.clone_from(new);
                    }
                }
                let cover_art_changed = is_cover
                    && match (&existing.ink, &item.ink) {
                        (
                            Ink::Cover {
                                image: a,
                                accent: ac_a,
                                seed: s_a,
                                ..
                            },
                            Ink::Cover {
                                image: b,
                                accent: ac_b,
                                seed: s_b,
                                ..
                            },
                        ) => {
                            let ah = a.as_ref().filter(|c| c.is_valid()).map(|c| c.hash);
                            let bh = b.as_ref().filter(|c| c.is_valid()).map(|c| c.hash);
                            ah != bh || (ah.is_none() && (ac_a != ac_b || s_a != s_b))
                        }
                        _ => false,
                    };
                let ink_changed = (motion_changed && matches!(item.id, ElementId::ClockDigits(_)))
                    || ((motion_changed || was_hidden || was_exiting)
                        && item.id == ElementId::TrackTitle)
                    || existing.ink != item.ink
                    || (existing.dpi - dpi).abs() > 0.01;
                let size_repaint = !item.id.animates_size()
                    && !is_capsule_bar(item.id)
                    && !matches!(item.ink, Ink::Solid(_))
                    && existing.px_dim != px_dim;

                let reset_digits = animate_ms == 0
                    || was_hidden
                    || was_exiting
                    || (size_repaint
                        && !matches!(item.id, ElementId::CompactLyric | ElementId::HeaderDate))
                    || existing.dpi != dpi;
                let line = lyric_motion(item.id, ui.reduced_motion, adjacent)
                    .map(|ms| {
                        let (incoming, outgoing) = match item.id {
                            ElementId::LyricsPrev => (above, -edge),
                            ElementId::LyricsActive => (below, -above),
                            ElementId::LyricsNext => (edge, -below),
                            _ => (edge, -edge),
                        };
                        LineMotion {
                            ms,
                            incoming,
                            outgoing,
                        }
                    })
                    .or_else(|| {
                        (is_non_adj_lyric && !ui.reduced_motion && animate_ms > 0).then_some(
                            LineMotion {
                                ms: 170,
                                incoming: 0.,
                                outgoing: 0.,
                            },
                        )
                    });
                let can_swap = line.is_some() || lyric_motion(item.id, false, true).is_none();
                let swap = match (&existing.ink, &item.ink) {
                    (
                        Ink::Text {
                            text: old,
                            size: a,
                            align: align_a,
                            ..
                        },
                        Ink::Text {
                            text: new,
                            size: b,
                            align: align_b,
                            ..
                        },
                    ) if !is_text_crossfade => swap_columns(
                        item.id,
                        old,
                        new,
                        can_swap && !reset_digits && a == b && align_a == align_b,
                    ),
                    _ => None,
                };
                if swap.is_some() {
                    std::mem::swap(&mut existing.previous, &mut existing.owned_surface);
                } else if reset_digits || ink_changed || size_repaint {
                    existing.reset_text()?;
                }
                if item.id == ElementId::TimeMainDisplay && (ink_changed || reset_digits) {
                    let instant = animate_ms == 0 || was_hidden || existing.dpi != dpi;
                    existing.px_dim = px_dim;
                    existing.resize_countdown(&item.ink, now_us, motion, instant, counters)?;
                }
                let need_brush_fade = !was_hidden
                    && !was_exiting
                    && !ui.reduced_motion
                    && animate_ms > 0
                    && !is_capsule_bar(item.id)
                    && ((is_cover && cover_art_changed)
                        || (is_text_crossfade && ink_changed)
                        || (is_hover_crossfade && ink_changed));
                let old_brush = need_brush_fade
                    .then(|| existing.sprite.Brush().ok())
                    .flatten();
                let clipboard_enter = matches!(item.id, ElementId::ClipboardRowBg(_));
                let old_was_transparent = matches!(
                    existing.ink,
                    Ink::Pill {
                        fill: (_, _, _, 0),
                        ..
                    }
                );
                let new_is_transparent = matches!(
                    item.ink,
                    Ink::Pill {
                        fill: (_, _, _, 0),
                        ..
                    }
                );
                if (ink_changed || size_repaint) && !is_capsule_bar(item.id) {
                    let cover_only_radius =
                        is_cover && !cover_art_changed && (existing.dpi - dpi).abs() <= 0.01;
                    if !cover_only_radius {
                        self.apply_ink(
                            c,
                            graphics,
                            d2d_factory,
                            write,
                            &existing.sprite,
                            item.id,
                            &mut existing.owned_surface,
                            &item.ink,
                            px_dim,
                            dpi,
                            counters,
                        )?;
                    }
                    if let Some(changed) = swap {
                        existing.swap_text(
                            c,
                            &changed,
                            line,
                            &self.swap_anim,
                            &self.reveals.easing,
                            counters,
                        )?;
                    } else if let Some(prev_brush) = old_brush {
                        if !(clipboard_enter && old_was_transparent) {
                            let dur_ms = if is_cover {
                                200
                            } else if is_text_crossfade {
                                180
                            } else {
                                120
                            };
                            existing.crossfade_old_brush(
                                c,
                                &prev_brush,
                                target_sz,
                                dur_ms,
                                now_us,
                                &self.crossfade_anim,
                                &self.reveals.easing,
                                counters,
                            )?;
                        }
                    }
                    if clipboard_enter
                        && old_was_transparent
                        && !new_is_transparent
                        && !ui.reduced_motion
                        && animate_ms > 0
                    {
                        self.crossfade_anim.InsertKeyFrame(0.0, 0.0)?;
                        self.crossfade_anim.InsertKeyFrameWithEasingFunction(
                            1.0,
                            item.opacity,
                            &self.reveals.easing,
                        )?;
                        let mut span = self.crossfade_anim.Duration()?;
                        span.duration = 120 * TICKS_PER_MS;
                        self.crossfade_anim.SetDuration(span)?;
                        self.crossfade_anim.SetDelayTime(TimeSpan { duration: 0 })?;
                        existing.sprite.SetOpacity(item.opacity)?;
                        existing
                            .sprite
                            .StartAnimation(&self.reveals.opacity, &self.crossfade_anim)?;
                        existing.opacity_track = ScalarTrack {
                            from: 0.0,
                            to: item.opacity,
                            start_us: now_us,
                            duration_us: 120_000,
                        };
                    }
                    existing.ink = item.ink;
                    existing.px_dim = px_dim;
                    existing.dpi = dpi;
                    any_changed = true;
                } else if is_capsule_bar(item.id) {
                    existing.ink = item.ink;
                    existing.px_dim = px_dim;
                    existing.dpi = dpi;
                }

                let anim_t0 = std::time::Instant::now();
                let mut live_off = existing.offset_track.sample(now_us);
                let live_sz = existing.size_track.sample(now_us);
                let is_left_text = matches!(
                    existing.ink,
                    Ink::Text {
                        align: TextAlign::Left,
                        ..
                    }
                );
                if item.id.is_shared() && !item.id.animates_size() && !was_hidden {
                    if !is_left_text {
                        live_off.x += (live_sz.x - target_sz.x) * 0.5;
                    }
                    live_off.y += (live_sz.y - target_sz.y) * 0.5;
                }
                let live_op = existing.opacity_track.sample(now_us);

                let thumb_follows_gpu = item.id == ElementId::SeekThumb && seek_playing;
                let seek_thumb_unbound =
                    !thumb_follows_gpu && item.id == ElementId::SeekThumb && self.seek_thumb_bound;
                if seek_thumb_unbound {
                    let _ = existing.sprite.StopAnimation(&HSTRING::from("Offset"));
                    self.seek_thumb_bound = false;
                }
                let moved = vec3_changed(existing.offset_track.to, target_off)
                    || (item.id.is_shared()
                        && !item.id.animates_size()
                        && vec2_changed(live_sz, target_sz));
                if !thumb_follows_gpu
                    && (moved
                        || is_scrub_target
                        || seek_thumb_unbound
                        || (animate_ms == 0 && existing.offset_track.is_in_flight(now_us))
                        || was_hidden)
                {
                    if drag.is_none()
                        && !is_scrub_target
                        && !seek_thumb_unbound
                        && !was_hidden
                        && item.id.is_shared()
                    {
                        if animate_ms > 0 {
                            if existing.offset_track.is_in_flight(now_us) {
                                CounterBank::inc(&counters.reversal_retargets);
                            }
                            let anim = &self.offset;
                            let old = existing.offset_track;
                            let path = Path::new(
                                motion,
                                [live_off.x, live_off.y],
                                [target_off.x, target_off.y],
                                old.path
                                    .filter(|_| old.is_in_flight(now_us))
                                    .map(|p| (p, old.start_us)),
                                now_us,
                            );
                            for (t, [x, y]) in path.frames(animate_ms) {
                                anim.InsertKeyFrameWithEasingFunction(
                                    t,
                                    Vector3 { x, y, z: 0. },
                                    &self.linear,
                                )?;
                            }
                            let mut dur = anim.Duration()?;
                            dur.duration = span_ticks;
                            anim.SetDuration(dur)?;
                            existing.sprite.SetOffset(target_off)?;
                            existing
                                .sprite
                                .StartAnimation(&HSTRING::from("Offset"), anim)?;
                            CounterBank::inc(&counters.animation_starts);
                            existing.offset_track = Vec3Track {
                                path: Some(path),
                                from: live_off,
                                to: target_off,
                                start_us: now_us,
                                duration_us: span_us,
                            };
                        } else {
                            let _ = existing.sprite.StopAnimation(&HSTRING::from("Offset"));
                            existing.sprite.SetOffset(target_off)?;
                            existing.offset_track = Vec3Track::static_at(target_off, now_us);
                        }
                    } else {
                        let _ = existing.sprite.StopAnimation(&HSTRING::from("Offset"));
                        existing.sprite.SetOffset(target_off)?;
                        existing.offset_track = Vec3Track::static_at(target_off, now_us);
                    }
                    any_changed = true;
                }

                let skip_sprite_size_anim = is_slider_bar;
                let resized = vec2_changed(existing.size_track.to, target_sz);
                if resized
                    || (animate_ms == 0 && existing.size_track.is_in_flight(now_us))
                    || was_hidden
                {
                    if !was_hidden
                        && !is_scrub_target
                        && !skip_sprite_size_anim
                        && item.id.animates_size()
                    {
                        if animate_ms > 0 {
                            if existing.size_track.is_in_flight(now_us) {
                                CounterBank::inc(&counters.reversal_retargets);
                            }
                            let anim = &self.size;
                            let old = existing.size_track;
                            let path = Path::new(
                                motion,
                                [live_sz.x, live_sz.y],
                                [target_sz.x, target_sz.y],
                                old.path
                                    .filter(|_| old.is_in_flight(now_us))
                                    .map(|p| (p, old.start_us)),
                                now_us,
                            );
                            for (t, [x, y]) in path.frames(animate_ms) {
                                anim.InsertKeyFrameWithEasingFunction(
                                    t,
                                    Vector2 {
                                        x: x.max(0.),
                                        y: y.max(0.),
                                    },
                                    &self.linear,
                                )?;
                            }
                            let mut dur = anim.Duration()?;
                            dur.duration = span_ticks;
                            anim.SetDuration(dur)?;
                            existing.sprite.SetSize(target_sz)?;
                            existing
                                .sprite
                                .StartAnimation(&HSTRING::from("Size"), anim)?;
                            CounterBank::inc(&counters.animation_starts);
                            existing.size_track = Vec2Track {
                                path: Some(path),
                                to: target_sz,
                                start_us: now_us,
                                duration_us: span_us,
                            };
                        } else {
                            let _ = existing.sprite.StopAnimation(&HSTRING::from("Size"));
                            existing.sprite.SetSize(target_sz)?;
                            existing.size_track = Vec2Track::static_at(target_sz, now_us);
                        }
                    } else {
                        let _ = existing.sprite.StopAnimation(&HSTRING::from("Size"));
                        existing.sprite.SetSize(target_sz)?;
                        existing.size_track = Vec2Track::static_at(target_sz, now_us);
                    }
                    any_changed = true;
                }

                // Coordinated reveal when coming back from hidden pool or opacity changes
                newly_visible = was_hidden;
                let start_op = if was_hidden { 0.0 } else { live_op };
                let dot_pulse_owns_opacity = item.id == ElementId::TimeStatusDot
                    && !was_hidden
                    && existing.loop_active
                    && status_dot_pulse_active(ui);
                if !dot_pulse_owns_opacity
                    && (was_hidden
                        || (animate_ms == 0 && live_op != item.opacity)
                        || (existing.opacity_track.to - item.opacity).abs() > 0.01)
                {
                    let timing = entrance(ui, item.id, item.reveal, motion, &room);
                    reveal_timing = Some(timing);
                    existing.opacity_track = self.reveals.show(
                        &existing.sprite,
                        &mut existing.pulse,
                        &mut pass,
                        start_op,
                        item.opacity,
                        item.reveal,
                        timing,
                        was_hidden,
                        now_us,
                        animate_ms,
                        counters,
                    )?;
                    any_changed = true;
                }
                CounterBank::add(
                    &counters.stage_anim_submit_us,
                    anim_t0.elapsed().as_micros() as u64,
                );

                self.layers.insert(item.id, existing);
            } else {
                // First-time creation for this ElementId: insert into pooled container.
                let sprite = c.CreateSpriteVisual()?;
                sprite.SetOffset(target_off)?;
                sprite.SetSize(target_sz)?;
                CounterBank::inc(&counters.layer_creations);

                let mut owned_surface = None;
                if !is_capsule_bar(item.id) {
                    self.apply_ink(
                        c,
                        graphics,
                        d2d_factory,
                        write,
                        &sprite,
                        item.id,
                        &mut owned_surface,
                        &item.ink,
                        px_dim,
                        dpi,
                        counters,
                    )?;
                }
                children.InsertAtTop(&sprite)?;

                let anim_t0 = std::time::Instant::now();
                let mut pulse = None;
                newly_visible = true;
                let timing = entrance(ui, item.id, item.reveal, motion, &room);
                reveal_timing = Some(timing);
                let opacity_track = self.reveals.show(
                    &sprite,
                    &mut pulse,
                    &mut pass,
                    0.,
                    item.opacity,
                    item.reveal,
                    timing,
                    true,
                    now_us,
                    animate_ms,
                    counters,
                )?;
                CounterBank::add(
                    &counters.stage_anim_submit_us,
                    anim_t0.elapsed().as_micros() as u64,
                );

                self.layers.insert(
                    item.id,
                    RetainedLayer {
                        strips: Vec::new(),
                        previous: None,
                        fade_overlay: None,
                        fade_overlay_end_us: None,
                        countdown_size: None,
                        feedback: None,
                        spatial_reveal_active: false,
                        loop_active: false,
                        pulse,
                        sprite,
                        visible: true,
                        exiting: false,
                        exit_end_us: None,
                        owned_surface,
                        ink: item.ink,
                        px_dim,
                        dpi,
                        offset_track: Vec3Track::static_at(target_off, now_us),
                        size_track: Vec2Track::static_at(target_sz, now_us),
                        opacity_track,
                    },
                );
                any_changed = true;
            }
            if let Some(layer) = self.layers.get_mut(&item.id) {
                let ctrl = control(item.id, ui);
                let pressed = ctrl == Some(ui.pressed);
                let pivot_center = (ctrl == Some(crate::core::layout::HitZone::TimerToggle))
                    .then_some(toggle_pivot)
                    .flatten()
                    .map(|p| Vector3 {
                        x: p.x - target_off.x,
                        y: p.y - target_off.y,
                        z: 0.0,
                    });
                let press_changed = layer.press(
                    pressed,
                    now_us,
                    motion,
                    animate_ms == 0,
                    pivot_center,
                    &self.press_anim,
                    &self.linear,
                    counters,
                )?;
                any_changed |= press_changed;
                if press_changed {
                    layer.spatial_reveal_active = false;
                }
                let loop_owns_scale =
                    !ui.reduced_motion && matches!(item.id, ElementId::MascotEye(_));
                if animate_ms == 0 || ui.reduced_motion {
                    if item.id != ElementId::TimeMainDisplay
                        && !pressed
                        && !loop_owns_scale
                        && (layer.spatial_reveal_active
                            || (newly_visible
                                && should_spatial_reveal(item.id, item.reveal, false)))
                    {
                        layer.sprite.StopAnimation(&HSTRING::from("Scale"))?;
                        layer.sprite.SetScale(Vector3 {
                            x: 1.0,
                            y: 1.0,
                            z: 1.0,
                        })?;
                        layer.spatial_reveal_active = false;
                        any_changed = true;
                    }
                } else if newly_visible
                    && !pressed
                    && !loop_owns_scale
                    && !matches!(item.id, ElementId::VisualizerBar(_))
                    && should_spatial_reveal(item.id, item.reveal, ui.reduced_motion)
                {
                    let timing = reveal_timing
                        .unwrap_or_else(|| entrance(ui, item.id, item.reveal, motion, &room));
                    layer.spatial_reveal(c, target_sz, timing, &self.reveals.easing, counters)?;
                    any_changed = true;
                }
                let sprite = &layer.sprite;
                // GPU-clipped Cover corner radius morph (8 <-> 16 DIP)
                if item.id == ElementId::Cover {
                    if let Ink::Cover { radius, .. } = layer.ink {
                        let target_r = radius * dpi;
                        if !self.cover_clip_attached {
                            let bind_sz = c.CreateExpressionAnimationWithExpression(
                                &HSTRING::from("cov.Size"),
                            )?;
                            bind_sz.SetReferenceParameter(&HSTRING::from("cov"), sprite)?;
                            self.cover_clip_geom
                                .StartAnimation(&HSTRING::from("Size"), &bind_sz)?;
                            sprite.SetClip(&self.cover_clip)?;
                            self.cover_clip_attached = true;
                            self.cover_clip_geom.SetCornerRadius(Vector2 {
                                x: target_r,
                                y: target_r,
                            })?;
                            self.cover_radius_track = ScalarTrack::static_at(target_r, now_us);
                        } else {
                            let live_r = self.cover_radius_track.sample(now_us);
                            if (self.cover_radius_track.to - target_r).abs() > 0.1
                                || (animate_ms == 0 && (live_r - target_r).abs() > 0.1)
                            {
                                if animate_ms > 0 && !newly_visible {
                                    self.bar_anim.InsertKeyFrame(0.0, live_r)?;
                                    self.bar_anim.InsertKeyFrameWithEasingFunction(
                                        1.0,
                                        target_r,
                                        &self.reveals.easing,
                                    )?;
                                    let mut rspan = self.bar_anim.Duration()?;
                                    rspan.duration = span_ticks;
                                    self.bar_anim.SetDuration(rspan)?;
                                    self.bar_anim.SetDelayTime(TimeSpan { duration: 0 })?;
                                    self.cover_clip_geom.StartAnimation(
                                        &HSTRING::from("CornerRadius.X"),
                                        &self.bar_anim,
                                    )?;
                                    self.cover_clip_geom.StartAnimation(
                                        &HSTRING::from("CornerRadius.Y"),
                                        &self.bar_anim,
                                    )?;
                                    CounterBank::add(&counters.animation_starts, 2);
                                    self.cover_radius_track = ScalarTrack {
                                        from: live_r,
                                        to: target_r,
                                        start_us: now_us,
                                        duration_us: span_us,
                                    };
                                } else {
                                    for prop in ["CornerRadius.X", "CornerRadius.Y"] {
                                        let _ = self
                                            .cover_clip_geom
                                            .StopAnimation(&HSTRING::from(prop));
                                    }
                                    self.cover_clip_geom.SetCornerRadius(Vector2 {
                                        x: target_r,
                                        y: target_r,
                                    })?;
                                    self.cover_radius_track =
                                        ScalarTrack::static_at(target_r, now_us);
                                }
                            }
                        }
                    }
                }
                // GPU-backed slider tracks/fills & VisualizerBar capsules
                if is_slider_bar {
                    let fill_rgba = match layer.ink {
                        Ink::Pill { fill, .. } => fill,
                        _ => (255, 255, 255, 255),
                    };
                    let animate_thick = !ui.reduced_motion && animate_ms > 0 && !newly_visible;
                    let bar = match self.bars.entry(item.id) {
                        std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                        std::collections::hash_map::Entry::Vacant(e) => e.insert(CapsuleBar::new(
                            c,
                            sprite,
                            fill_rgba,
                            w_px,
                            h_px,
                            slider_host_h,
                            target_sz.y,
                            dpi,
                            now_us,
                        )?),
                    };
                    bar.set_color(fill_rgba)?;
                    if (bar.dpi - dpi).abs() > 0.01 || (bar.host_h - slider_host_h).abs() > 0.1 {
                        bar.dpi = dpi;
                        bar.host_h = slider_host_h;
                        bar.visual.SetSize(Vector2 {
                            x: w_px.max(1.0),
                            y: slider_host_h,
                        })?;
                        bar.visual.SetOffset(Vector3 {
                            x: 0.0,
                            y: (target_sz.y - slider_host_h) * 0.5,
                            z: 0.0,
                        })?;
                        bar.seek_running = None;
                        bar.timer_prog_running = None;
                    }
                    bar.animate_thickness(
                        h_px,
                        animate_thick,
                        &self.bar_anim,
                        &self.reveals.easing,
                        now_us,
                        counters,
                    )?;
                    if item.id == ElementId::SeekFill {
                        let track_w_px = (ui.layout.seek_track.w * dpi).max(1.0);
                        if seek_playing {
                            let duration_ms = ui.duration_sec as u64 * 1_000;
                            let elapsed_us = if ui.position_anchor_us > 0 {
                                now_us.saturating_sub(ui.position_anchor_us)
                            } else {
                                0
                            };
                            let live_pos_ms = ui
                                .position_ms
                                .saturating_add(elapsed_us / 1_000)
                                .min(duration_ms);
                            let remaining_ms = duration_ms.saturating_sub(live_pos_ms);
                            let end_us = now_us.saturating_add(remaining_ms.saturating_mul(1_000));
                            let live_w = (live_pos_ms as f32 / duration_ms as f32 * track_w_px)
                                .clamp(0.0, track_w_px);
                            let already_synced =
                                bar.seek_running
                                    .is_some_and(|(prev_end, prev_tw, prev_dur)| {
                                        prev_dur == ui.duration_sec
                                            && (prev_tw - track_w_px).abs() < 0.5
                                            && prev_end.abs_diff(end_us) < 150_000
                                    });
                            if !already_synced || newly_visible {
                                let _ = bar.geom.StopAnimation(&HSTRING::from("Size.X"));
                                bar.visual.SetSize(Vector2 {
                                    x: track_w_px,
                                    y: slider_host_h,
                                })?;
                                if remaining_ms > 0 {
                                    self.seek_linear_anim.InsertKeyFrame(0.0, live_w)?;
                                    self.seek_linear_anim.InsertKeyFrameWithEasingFunction(
                                        1.0,
                                        track_w_px,
                                        &self.linear,
                                    )?;
                                    let mut sspan = self.seek_linear_anim.Duration()?;
                                    sspan.duration = remaining_ms as i64 * TICKS_PER_MS;
                                    self.seek_linear_anim.SetDuration(sspan)?;
                                    self.seek_linear_anim
                                        .SetDelayTime(TimeSpan { duration: 0 })?;
                                    bar.geom.StartAnimation(
                                        &HSTRING::from("Size.X"),
                                        &self.seek_linear_anim,
                                    )?;
                                    CounterBank::inc(&counters.animation_starts);
                                } else {
                                    bar.geom.SetSize(Vector2 {
                                        x: track_w_px,
                                        y: bar.cur_h,
                                    })?;
                                }
                                bar.seek_running = Some((end_us, track_w_px, ui.duration_sec));
                                bar.cur_w = track_w_px;
                            }
                        } else {
                            if bar.seek_running.is_some()
                                || (bar.cur_w - w_px).abs() > 0.25
                                || newly_visible
                            {
                                let _ = bar.geom.StopAnimation(&HSTRING::from("Size.X"));
                                bar.seek_running = None;
                                bar.visual.SetSize(Vector2 {
                                    x: w_px.max(1.0),
                                    y: slider_host_h,
                                })?;
                                bar.geom.SetSize(Vector2 {
                                    x: w_px,
                                    y: bar.cur_h,
                                })?;
                                bar.cur_w = w_px;
                            }
                        }
                    } else if item.id == ElementId::TimeProgressFill {
                        let track_w_px = (ui.layout.timer_progress_track.w * dpi).max(1.0);
                        let configured_ms = (ui.timer_minutes.max(1) as u64) * 60_000;
                        let timer_live =
                            ui.timer_running && !ui.reduced_motion && ui.timer_remaining_ms > 0;
                        let _ = bar.geom.SetCornerRadius(Vector2 {
                            x: bar.cur_h * 0.5,
                            y: bar.cur_h * 0.5,
                        });
                        if timer_live {
                            let remaining_ms = ui.timer_remaining_ms.min(configured_ms);
                            let end_us = now_us.saturating_add(remaining_ms.saturating_mul(1_000));
                            let live_w = ((1.0 - remaining_ms as f32 / configured_ms as f32)
                                * track_w_px)
                                .clamp(0.0, track_w_px);
                            let already_synced = bar.timer_prog_running.is_some_and(
                                |(prev_end, prev_tw, prev_min, prev_brk)| {
                                    prev_min == ui.timer_minutes as u32
                                        && prev_brk == ui.break_mode
                                        && (prev_tw - track_w_px).abs() < 0.5
                                        && prev_end.abs_diff(end_us) < 150_000
                                },
                            );
                            if !already_synced || newly_visible {
                                let _ = bar.geom.StopAnimation(&HSTRING::from("Size.X"));
                                bar.visual.SetSize(Vector2 {
                                    x: track_w_px,
                                    y: slider_host_h,
                                })?;
                                self.seek_linear_anim.InsertKeyFrame(0.0, live_w)?;
                                self.seek_linear_anim.InsertKeyFrameWithEasingFunction(
                                    1.0,
                                    track_w_px,
                                    &self.linear,
                                )?;
                                let mut sspan = self.seek_linear_anim.Duration()?;
                                sspan.duration = remaining_ms as i64 * TICKS_PER_MS;
                                self.seek_linear_anim.SetDuration(sspan)?;
                                self.seek_linear_anim
                                    .SetDelayTime(TimeSpan { duration: 0 })?;
                                bar.geom.StartAnimation(
                                    &HSTRING::from("Size.X"),
                                    &self.seek_linear_anim,
                                )?;
                                CounterBank::inc(&counters.animation_starts);
                                bar.timer_prog_running = Some((
                                    end_us,
                                    track_w_px,
                                    ui.timer_minutes as u32,
                                    ui.break_mode,
                                ));
                                bar.cur_w = track_w_px;
                            }
                        } else if bar.timer_prog_running.is_some()
                            || (bar.cur_w - w_px).abs() > 0.25
                            || newly_visible
                        {
                            let _ = bar.geom.StopAnimation(&HSTRING::from("Size.X"));
                            bar.timer_prog_running = None;
                            bar.visual.SetSize(Vector2 {
                                x: w_px.max(1.0),
                                y: slider_host_h,
                            })?;
                            bar.geom.SetSize(Vector2 {
                                x: w_px,
                                y: bar.cur_h,
                            })?;
                            bar.cur_w = w_px;
                        }
                    } else if (bar.cur_w - w_px).abs() > 0.25 || newly_visible {
                        let _ = bar.geom.StopAnimation(&HSTRING::from("Size.X"));
                        bar.visual.SetSize(Vector2 {
                            x: w_px.max(1.0),
                            y: slider_host_h,
                        })?;
                        bar.geom.SetSize(Vector2 {
                            x: w_px,
                            y: bar.cur_h,
                        })?;
                        bar.cur_w = w_px;
                    }
                }
                if item.id == ElementId::SeekThumb && seek_playing {
                    if let Some(fill_bar) = self.bars.get(&ElementId::SeekFill) {
                        let track_x = (ui.body_x + ui.layout.seek_track.x) * dpi;
                        self.seek_thumb_expr
                            .SetReferenceParameter(&HSTRING::from("fillGeom"), &fill_bar.geom)?;
                        self.seek_thumb_expr
                            .SetScalarParameter(&HSTRING::from("trackX"), track_x)?;
                        self.seek_thumb_expr
                            .SetScalarParameter(&HSTRING::from("halfThumb"), w_px * 0.5)?;
                        self.seek_thumb_expr
                            .SetScalarParameter(&HSTRING::from("thumbY"), target_off.y)?;
                        sprite.StartAnimation(&HSTRING::from("Offset"), &self.seek_thumb_expr)?;
                        self.seek_thumb_bound = true;
                    }
                }
                let handoff = match item.id {
                    ElementId::HeaderDate if header_clock => clock_anchor,
                    ElementId::HeaderClock if header_clock => clock_anchor,
                    ElementId::ClockDigits(_) | ElementId::CompactColon if split_clock => {
                        clock_anchor
                    }
                    ElementId::Cover if slide != 0. => ring_anchor.filter(|a| a.2 > 0.25),
                    ElementId::TimeRing if slide != 0. => art_anchor.filter(|a| a.2 > 0.25),
                    _ => None,
                };
                if let Some((center, prior, alpha)) = handoff.filter(|_| entering && animate_ms > 0)
                {
                    let mut from = Vector3 {
                        x: center.x - target_sz.x / 2.,
                        y: center.y - target_sz.y / 2.,
                        z: 0.,
                    };
                    if item.id == ElementId::HeaderDate {
                        from.x = target_off.x + center.x - clock_center.unwrap_or(center.x);
                    }
                    if matches!(
                        item.id,
                        ElementId::ClockDigits(_)
                            | ElementId::CompactColon
                            | ElementId::HeaderClock
                    ) {
                        if item.id != ElementId::HeaderClock {
                            from.x += target_off.x + target_sz.x / 2.
                                - (ui.body_x + ui.body_w / 2.) * dpi;
                        }
                        sprite.StopAnimation(&self.reveals.opacity)?;
                        sprite.SetOpacity(alpha)?;
                        layer.pulse = None;
                        layer.opacity_track = self.reveals.show(
                            sprite,
                            &mut layer.pulse,
                            &mut pass,
                            alpha,
                            1.,
                            item.reveal,
                            entrance(ui, item.id, item.reveal, motion, &room),
                            false,
                            now_us,
                            animate_ms,
                            counters,
                        )?;
                    }
                    let path = Path::new(
                        motion,
                        [from.x, from.y],
                        [target_off.x, target_off.y],
                        prior
                            .path
                            .filter(|_| prior.is_in_flight(now_us))
                            .map(|p| (p, prior.start_us)),
                        now_us,
                    );
                    let anim = &self.offset;
                    for (t, [x, y]) in path.frames(animate_ms) {
                        anim.InsertKeyFrameWithEasingFunction(
                            t,
                            Vector3 { x, y, z: 0. },
                            &self.linear,
                        )?;
                    }
                    let mut span = anim.Duration()?;
                    span.duration = span_ticks;
                    anim.SetDuration(span)?;
                    sprite.StartAnimation(&HSTRING::from("Offset"), anim)?;
                    layer.offset_track = Vec3Track {
                        path: Some(path),
                        from,
                        to: target_off,
                        start_us: now_us,
                        duration_us: span_us,
                    };
                    CounterBank::inc(&counters.animation_starts);
                }
                if item.id == ElementId::TimeRing {
                    if self
                        .ring
                        .as_ref()
                        .is_none_or(|r| (r.dpi - dpi).abs() > 0.01)
                    {
                        self.ring = Some(ProgressRing::new(c, sprite, dpi)?);
                    }
                    if let Some(ring) = &mut self.ring {
                        ring.sync(ui, now_us)?;
                    }
                }
                if ui.reduced_motion {
                    sprite.StopAnimation(&HSTRING::from("Offset"))?;
                    sprite.SetOffset(target_off)?;
                }
                if slide != 0.
                    && !layer.offset_track.is_in_flight(now_us)
                    && layer.opacity_track.from == 0.
                    && layer.opacity_track.start_us >= now_us
                    && !matches!(
                        item.id,
                        ElementId::HeaderSettingsIcon
                            | ElementId::HeaderPinIcon
                            | ElementId::HeaderDate
                            | ElementId::HeaderClock
                            | ElementId::HeaderModeDot(_)
                            | ElementId::FooterPill
                            | ElementId::FooterIcon(_)
                            | ElementId::FooterLiveDot
                    )
                {
                    let anim = &self.offset;
                    let from = Vector3 {
                        x: target_off.x + slide,
                        ..target_off
                    };
                    let path = Path::new(
                        motion,
                        [from.x, from.y],
                        [target_off.x, target_off.y],
                        None,
                        now_us,
                    );
                    for (t, [x, y]) in path.frames(animate_ms) {
                        anim.InsertKeyFrameWithEasingFunction(
                            t,
                            Vector3 { x, y, z: 0. },
                            &self.linear,
                        )?;
                    }
                    let mut span = anim.Duration()?;
                    span.duration = span_ticks;
                    anim.SetDuration(span)?;
                    sprite.StartAnimation(&HSTRING::from("Offset"), anim)?;
                    layer.offset_track = Vec3Track {
                        path: Some(path),
                        from,
                        to: target_off,
                        start_us: now_us,
                        duration_us: span_us,
                    };
                    CounterBank::inc(&counters.animation_starts);
                }
                if let ElementId::VisualizerBar(i) = item.id {
                    let active = !ui.reduced_motion && ui.playing;
                    let fill_rgba = match layer.ink {
                        Ink::Pill { fill, .. } => fill,
                        _ => (255, 255, 255, 255),
                    };
                    let s_px = (w_px / 2.4).max(0.5);
                    let host_h = (16.0 * s_px).max(h_px);
                    let bar = match self.bars.entry(item.id) {
                        std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                        std::collections::hash_map::Entry::Vacant(e) => e.insert(CapsuleBar::new(
                            c, sprite, fill_rgba, w_px, h_px, host_h, h_px, dpi, now_us,
                        )?),
                    };
                    bar.set_color(fill_rgba)?;
                    let geom_changed = (bar.dpi - dpi).abs() > 0.01
                        || (bar.cur_w - w_px).abs() > 0.1
                        || (bar.host_h - host_h).abs() > 0.1;
                    if geom_changed {
                        bar.dpi = dpi;
                        bar.cur_w = w_px;
                        bar.host_h = host_h;
                        bar.visual.SetSize(Vector2 {
                            x: w_px.max(1.0),
                            y: host_h,
                        })?;
                        bar.visual.SetOffset(Vector3 {
                            x: 0.0,
                            y: (h_px - host_h) * 0.5,
                            z: 0.0,
                        })?;
                        bar.geom.SetSize(Vector2 { x: w_px, y: h_px })?;
                        bar.geom.SetCornerRadius(Vector2 {
                            x: w_px * 0.5,
                            y: w_px * 0.5,
                        })?;
                    }
                    if bar.eq_active != active || geom_changed || newly_visible {
                        let was_playing = bar.eq_active;
                        bar.eq_active = active;
                        bar.visual.SetOffset(Vector3 {
                            x: 0.0,
                            y: (h_px - host_h) * 0.5,
                            z: 0.0,
                        })?;
                        if active {
                            let idx = (i as usize) % EQ_WAVE_MS.len();
                            let dur = EQ_WAVE_MS[idx] * TICKS_PER_MS;
                            let mut sspan = self.eq_size_anim.Duration()?;
                            sspan.duration = dur;
                            self.eq_size_anim.SetDuration(sspan)?;
                            self.eq_off_anim.SetDuration(sspan)?;
                            self.eq_size_anim
                                .SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                            self.eq_off_anim
                                .SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                            for (t, h_dip) in EQ_WAVE_CURVES[idx] {
                                let bh = (h_dip * s_px).max(w_px);
                                self.eq_size_anim.InsertKeyFrameWithEasingFunction(
                                    t,
                                    bh,
                                    &self.eq_ease,
                                )?;
                                self.eq_off_anim.InsertKeyFrameWithEasingFunction(
                                    t,
                                    (host_h - bh) * 0.5,
                                    &self.eq_ease,
                                )?;
                            }
                            bar.geom
                                .StartAnimation(&HSTRING::from("Size.Y"), &self.eq_size_anim)?;
                            bar.geom
                                .StartAnimation(&HSTRING::from("Offset.Y"), &self.eq_off_anim)?;
                            CounterBank::add(&counters.animation_starts, 2);
                        } else if was_playing && !ui.reduced_motion && animate_ms > 0 {
                            // Smoothly settle from live GPU height down to resting [4, 6, 4] over 260 ms.
                            let mut sspan = self.eq_settle_anim.Duration()?;
                            sspan.duration = EQ_SETTLE_MS * TICKS_PER_MS;
                            self.eq_settle_anim.SetDuration(sspan)?;
                            self.eq_settle_anim.InsertKeyFrameWithEasingFunction(
                                1.0,
                                h_px,
                                &self.eq_settle_ease,
                            )?;
                            bar.geom
                                .StartAnimation(&HSTRING::from("Size.Y"), &self.eq_settle_anim)?;
                            self.eq_settle_anim.InsertKeyFrameWithEasingFunction(
                                1.0,
                                (host_h - h_px) * 0.5,
                                &self.eq_settle_ease,
                            )?;
                            bar.geom
                                .StartAnimation(&HSTRING::from("Offset.Y"), &self.eq_settle_anim)?;
                            CounterBank::add(&counters.animation_starts, 2);
                        } else {
                            for prop in ["Size.Y", "Offset.Y"] {
                                let _ = bar.geom.StopAnimation(&HSTRING::from(prop));
                            }
                            bar.geom.SetSize(Vector2 { x: w_px, y: h_px })?;
                            bar.geom.SetOffset(Vector2 {
                                x: 0.0,
                                y: (host_h - h_px) * 0.5,
                            })?;
                        }
                        bar.cur_h = h_px;
                    }
                } else if matches!(item.id, ElementId::MascotEye(_)) {
                    let active = !ui.reduced_motion;
                    if layer.loop_active == active {
                        continue;
                    }
                    layer.loop_active = active;
                    layer.spatial_reveal_active = false;
                    let scale = HSTRING::from("Scale");
                    sprite.StopAnimation(&scale)?;
                    sprite.SetScale(Vector3 {
                        x: 1.,
                        y: 1.,
                        z: 1.,
                    })?;
                    let gaze = HSTRING::from("AnchorPoint");
                    sprite.StopAnimation(&gaze)?;
                    sprite.SetAnchorPoint(Vector2::default())?;
                    if !ui.reduced_motion && mood(ui) == Mood::Idle {
                        let glance = c.CreateVector2KeyFrameAnimation()?;
                        for (t, x) in [
                            (0., 0.),
                            (0.45, 0.),
                            (0.47, -0.12),
                            (0.56, -0.12),
                            (0.58, 0.),
                            (1., 0.),
                        ] {
                            glance.InsertKeyFrame(t, Vector2 { x, y: 0. })?;
                        }
                        let mut span = glance.Duration()?;
                        span.duration = 6800 * TICKS_PER_MS;
                        glance.SetDuration(span)?;
                        glance.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                        sprite.StartAnimation(&gaze, &glance)?;
                    }
                    sprite.SetCenterPoint(Vector3 {
                        x: w_px / 2.,
                        y: h_px / 2.,
                        z: 0.,
                    })?;
                    if active {
                        let anim = c.CreateVector3KeyFrameAnimation()?;
                        let mut span = anim.Duration()?;
                        span.duration = 4800 * TICKS_PER_MS;
                        anim.SetDuration(span)?;
                        let frames = [(0., 1.), (0.95, 1.), (0.975, 0.12), (1., 1.)];
                        for (t, y) in frames {
                            anim.InsertKeyFrame(t, Vector3 { x: 1., y, z: 1. })?;
                        }
                        anim.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                        sprite.StartAnimation(&scale, &anim)?;
                    }
                } else if item.id == ElementId::TimeStatusDot {
                    let active = status_dot_pulse_active(ui);
                    if layer.loop_active != active || newly_visible {
                        layer.loop_active = active;
                        let op = &self.reveals.opacity;
                        let _ = sprite.StopAnimation(op);
                        layer.pulse = None;
                        if active {
                            let anim = &self.dot_pulse_anim;
                            let mut span = anim.Duration()?;
                            span.duration = STATUS_DOT_PULSE_MS * TICKS_PER_MS;
                            anim.SetDuration(span)?;
                            anim.SetDelayTime(TimeSpan { duration: 0 })?;
                            anim.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                            anim.InsertKeyFrame(0.0, 1.0)?;
                            anim.InsertKeyFrameWithEasingFunction(
                                0.5,
                                STATUS_DOT_MIN_OPACITY,
                                &self.eq_ease,
                            )?;
                            anim.InsertKeyFrameWithEasingFunction(1.0, 1.0, &self.eq_ease)?;
                            sprite.StartAnimation(op, anim)?;
                            layer.opacity_track = ScalarTrack::static_at(1.0, now_us);
                            CounterBank::inc(&counters.animation_starts);
                        } else {
                            sprite.SetOpacity(item.opacity)?;
                            layer.opacity_track = ScalarTrack::static_at(item.opacity, now_us);
                        }
                    }
                }
            }
        }
        // Coordinated exit for secondary layers on animated collapse/mode switch,
        // and immediate hide on reduced-motion/snap or once an exit fade finishes.
        let mut exit_pulse = if self.layers.values().any(|l| {
            l.visible
                && l.exiting
                && l.pulse == Some(4)
                && l.exit_end_us.is_some_and(|e| now_us < e)
        }) {
            PulseState::Occupied
        } else {
            PulseState::Free
        };
        for (&id, layer) in &mut self.layers {
            if !active_ids.contains(&id) && layer.visible {
                if layer.loop_active {
                    if id == ElementId::TimeStatusDot {
                        let _ = layer.sprite.StopAnimation(&self.reveals.opacity);
                        let _ = layer.sprite.SetOpacity(1.0);
                    } else {
                        layer.sprite.StopAnimation(&HSTRING::from("Scale"))?;
                        layer.sprite.StopAnimation(&HSTRING::from("AnchorPoint"))?;
                    }
                    layer.loop_active = false;
                }
                if id == ElementId::SeekThumb && self.seek_thumb_bound {
                    let _ = layer.sprite.StopAnimation(&HSTRING::from("Offset"));
                    self.seek_thumb_bound = false;
                }
                if let Some(bar) = self.bars.get_mut(&id) {
                    if bar.eq_active {
                        for prop in ["Size.Y", "Offset.Y"] {
                            let _ = bar.geom.StopAnimation(&HSTRING::from(prop));
                        }
                        bar.eq_active = false;
                    }
                    if bar.seek_running.is_some() {
                        let _ = bar.geom.StopAnimation(&HSTRING::from("Size.X"));
                        bar.seek_running = None;
                    }
                    if bar.timer_prog_running.is_some() {
                        let _ = bar.geom.StopAnimation(&HSTRING::from("Size.X"));
                        bar.timer_prog_running = None;
                    }
                }
                if id == ElementId::TrackTitle && !layer.exiting {
                    if let Some((_, brush, _)) = layer.owned_surface.as_ref() {
                        brush.StopAnimation(&HSTRING::from("Offset"))?;
                    }
                }
                if id == ElementId::TimeRing && !layer.exiting {
                    if let Some(ring) = &mut self.ring {
                        ring.running_until = None;
                        ring.arc.StopAnimation(&HSTRING::from("TrimEnd"))?;
                    }
                }
                if id.contains_note_content() {
                    layer.sprite.SetBrush(None::<&CompositionBrush>)?;
                    layer.ink = Ink::Solid((0, 0, 0, 0));
                    layer.owned_surface = None;
                }
                if id.contains_note_content()
                    || animate_ms == 0
                    || (header_clock
                        && matches!(id, ElementId::ClockDigits(_) | ElementId::CompactColon))
                    || (split_clock && id == ElementId::HeaderClock)
                    || (layer.exiting && layer.exit_end_us.is_none_or(|e| now_us >= e))
                {
                    if layer.pulse.is_none() {
                        let _ = layer.sprite.StopAnimation(&self.reveals.opacity);
                    }
                    layer.sprite.SetIsVisible(false)?;
                    layer.visible = false;
                    layer.exiting = false;
                    layer.exit_end_us = None;
                    layer.opacity_track = ScalarTrack::static_at(0.0, now_us);
                    CounterBank::inc(&counters.layer_hides);
                    any_changed = true;
                } else if !layer.exiting {
                    if matches!(id, ElementId::MascotEye(_)) && ui.hover && !ui.reduced_motion {
                        let perk = c.CreateVector3KeyFrameAnimation()?;
                        perk.InsertKeyFrame(
                            1.,
                            Vector3 {
                                x: 1.,
                                y: 1.16,
                                z: 1.,
                            },
                        )?;
                        let mut duration = perk.Duration()?;
                        duration.duration = 60 * TICKS_PER_MS;
                        perk.SetDuration(duration)?;
                        layer
                            .sprite
                            .StartAnimation(&HSTRING::from("Scale"), &perk)?;
                    }
                    let live_op = layer.opacity_track.sample(now_us);
                    if live_op <= 0. {
                        if layer.pulse.is_none() {
                            let _ = layer.sprite.StopAnimation(&self.reveals.opacity);
                        }
                        layer.sprite.SetIsVisible(false)?;
                        layer.visible = false;
                        layer.exiting = false;
                        layer.exit_end_us = None;
                        layer.opacity_track = ScalarTrack::static_at(0.0, now_us);
                        CounterBank::inc(&counters.layer_hides);
                    } else {
                        let anim_t0 = std::time::Instant::now();
                        let (exit_ms, independent_pulse) = exit_timing(id, motion, live_op);
                        let mut independent = PulseState::Occupied;
                        layer.opacity_track = self.reveals.fade_out(
                            &layer.sprite,
                            &mut layer.pulse,
                            if independent_pulse {
                                &mut independent
                            } else {
                                &mut exit_pulse
                            },
                            live_op,
                            now_us,
                            exit_ms,
                            counters,
                        )?;
                        if slide != 0.
                            && !matches!(
                                id,
                                ElementId::HeaderSettingsIcon
                                    | ElementId::HeaderPinIcon
                                    | ElementId::HeaderDate
                                    | ElementId::HeaderClock
                                    | ElementId::HeaderModeDot(_)
                                    | ElementId::FooterPill
                                    | ElementId::FooterIcon(_)
                                    | ElementId::FooterLiveDot
                                    | ElementId::HoverPill(_)
                                    | ElementId::FocusRing
                                    | ElementId::Cover
                                    | ElementId::TimeRing
                            )
                        {
                            let live_off = layer.offset_track.sample(now_us);
                            self.slide_anim.InsertKeyFrame(0.0, live_off.x)?;
                            self.slide_anim.InsertKeyFrameWithEasingFunction(
                                1.0,
                                live_off.x - slide,
                                &self.reveals.easing,
                            )?;
                            let mut sspan = self.slide_anim.Duration()?;
                            sspan.duration = exit_ms as i64 * TICKS_PER_MS;
                            self.slide_anim.SetDuration(sspan)?;
                            self.slide_anim.SetDelayTime(TimeSpan { duration: 0 })?;
                            layer
                                .sprite
                                .StartAnimation(&HSTRING::from("Offset.X"), &self.slide_anim)?;
                            CounterBank::inc(&counters.animation_starts);
                        }
                        CounterBank::add(
                            &counters.stage_anim_submit_us,
                            anim_t0.elapsed().as_micros() as u64,
                        );
                        layer.exiting = true;
                        layer.exit_end_us =
                            Some(now_us.saturating_add(exit_ms.saturating_mul(1_000)));
                    }
                    any_changed = true;
                }
            }
        }

        self.active_count = active_ids.len();
        CounterBank::add(
            &counters.stage_content_sync_us,
            sync_t0.elapsed().as_micros() as u64,
        );
        Ok(any_changed)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_ink(
        &mut self,
        c: &Compositor,
        graphics: &CompositionGraphicsDevice,
        d2d_factory: &ID2D1Factory1,
        write: &IDWriteFactory,
        sprite: &SpriteVisual,
        id: ElementId,
        owned_surface: &mut Option<(
            CompositionDrawingSurface,
            CompositionSurfaceBrush,
            (i32, i32),
        )>,
        ink: &Ink,
        px_dim: (i32, i32),
        dpi: f32,
        counters: &CounterBank,
    ) -> Result<()> {
        if id == ElementId::TimeRing {
            return Ok(());
        }
        match ink {
            Ink::Solid(rgba) => {
                let brush = self.brush_cache.get_or_create(c, *rgba, counters)?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
            Ink::Cover {
                image,
                accent,
                seed,
                ..
            } => {
                if let Some(cov) = image.as_ref().filter(|cv| cv.is_valid()) {
                    // Single shared square bitmap keyed solely by `(cov.hash, side)`;
                    // corner rounding (8 <-> 16 DIP) is driven by GPU `cover_clip`.
                    let side = (108. * dpi).ceil().min(cov.w.min(cov.h) as f32).max(1.);
                    let key = {
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::DefaultHasher::new();
                        (cov.hash, side.to_bits()).hash(&mut h);
                        h.finish()
                    };
                    if let Some(brush) = self.cover_lru.get(key) {
                        sprite.SetBrush(&brush)?;
                        CounterBank::inc(&counters.surface_reuses);
                        crate::runtime::metrics::record_artwork_cache_hit();
                        return Ok(());
                    }
                    let surface = graphics.CreateDrawingSurface(
                        Size {
                            Width: side,
                            Height: side,
                        },
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        DirectXAlphaMode::Premultiplied,
                    )?;
                    CounterBank::inc(&counters.surface_creations);
                    upload_rgba_cover_surface(&surface, cov, d2d_factory, side, 0.0, counters)?;
                    let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
                    brush.SetStretch(CompositionStretch::UniformToFill)?;
                    brush.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
                    sprite.SetBrush(&brush)?;
                    let cover_bytes = (side.ceil() as usize)
                        .saturating_mul(side.ceil() as usize)
                        .saturating_mul(4);
                    self.cover_lru.insert(key, surface, brush, cover_bytes);
                    crate::runtime::metrics::record_artwork_conversion();
                    return Ok(());
                }
                let side = (108. * dpi).ceil().max(1.);
                let side_i = side as i32;
                let key = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    (5u8, accent, seed, side_i).hash(&mut h);
                    h.finish()
                };
                let brush = self.surface_cache.get_or_paint(
                    c,
                    graphics,
                    key,
                    (side_i, side_i),
                    counters,
                    |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96.0, 96.0);
                            dc.Clear(None);
                        }
                        super::capture::paint_cover_bitmap_dc(
                            dc,
                            d2d_factory,
                            ox,
                            oy,
                            side,
                            side,
                            &super::components::procedural_cover(*seed, *accent),
                            0.0,
                        )
                    },
                )?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
            Ink::Pill {
                fill,
                radius,
                border,
                border_width,
            } => {
                let key = ink.surface_cache_key(px_dim, dpi).unwrap_or(0);
                let w = px_dim.0.max(1) as f32;
                let h = px_dim.1.max(1) as f32;
                let r = *radius * dpi;
                let bw = *border_width;
                let brush = self.surface_cache.get_or_paint(
                    c,
                    graphics,
                    key,
                    px_dim,
                    counters,
                    |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96.0, 96.0);
                            dc.Clear(None);
                        }
                        paint_pill_dc(dc, ox, oy, w, h, *fill, r, *border, bw, dpi)
                    },
                )?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
            Ink::GradientTile {
                top,
                bottom,
                radius,
                border,
            } => {
                let key = ink.surface_cache_key(px_dim, dpi).unwrap_or(0);
                let w = px_dim.0.max(1) as f32;
                let h = px_dim.1.max(1) as f32;
                let r = *radius * dpi;
                let brush = self.surface_cache.get_or_paint(
                    c,
                    graphics,
                    key,
                    px_dim,
                    counters,
                    |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96.0, 96.0);
                            dc.Clear(None);
                        }
                        paint_gradient_tile_dc(dc, ox, oy, w, h, *top, *bottom, r, *border, dpi)
                    },
                )?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
            Ink::NoteText(note, color) => paint_owned_text(
                c,
                graphics,
                sprite,
                owned_surface,
                px_dim,
                counters,
                |dc, ox, oy| paint_note_dc(write, dc, ox, oy, px_dim, note, *color, dpi),
            ),
            Ink::ComposerField(field, color) => paint_owned_text(
                c,
                graphics,
                sprite,
                owned_surface,
                px_dim,
                counters,
                |dc, ox, oy| paint_composer_field_dc(write, dc, ox, oy, px_dim, field, *color, dpi),
            ),
            Ink::Text {
                text,
                size,
                weight,
                tracking,
                color,
                align,
                wrap,
            } => {
                let fmt =
                    self.text_formats
                        .get_or_create(write, *size * dpi, *weight, *align, *wrap)?;
                let w = px_dim.0.max(1) as f32;
                let h = px_dim.1.max(1) as f32;
                if id == ElementId::TrackTitle {
                    *owned_surface = None;
                    let pad_left = 2.5 * dpi;
                    if !self.reduced_motion {
                        let mut metrics =
                            windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
                        let layout = unsafe {
                            write.CreateTextLayout(
                                &text.encode_utf16().collect::<Vec<_>>(),
                                &fmt,
                                65536.,
                                h,
                            )
                        }?;
                        crate::shell::geometry::apply_text_features(
                            write,
                            &layout,
                            text,
                            *tracking,
                            unsafe { fmt.GetFontSize() },
                        )?;
                        unsafe { layout.GetMetrics(&mut metrics)? };
                        if metrics.width + pad_left > w {
                            let fade = (12. * dpi).min(w * 0.2);
                            let width = (metrics.width.ceil() + pad_left + fade).min(8192.);
                            let surface = graphics.CreateDrawingSurface(
                                Size {
                                    Width: width,
                                    Height: h,
                                },
                                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                                DirectXAlphaMode::Premultiplied,
                            )?;
                            CounterBank::inc(&counters.surface_creations);
                            super::d2d::with_surface_dc(&surface, counters, |dc, ox, oy| {
                                unsafe {
                                    dc.SetDpi(96., 96.);
                                    dc.Clear(None);
                                }
                                paint_text_dc(
                                    write,
                                    dc,
                                    ox + pad_left,
                                    oy,
                                    width - pad_left - fade,
                                    h,
                                    text,
                                    &fmt,
                                    *tracking,
                                    *color,
                                )
                            })?;
                            let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
                            brush.SetStretch(CompositionStretch::None)?;
                            brush.SetHorizontalAlignmentRatio(0.)?;
                            let mask = c.CreateLinearGradientBrush()?;
                            mask.SetStartPoint(Vector2::default())?;
                            mask.SetEndPoint(Vector2 { x: 1., y: 0. })?;
                            let stops = mask.ColorStops()?;
                            let left_edge = c.CreateColorGradientStopWithOffsetAndColor(
                                0.,
                                Color {
                                    A: 255,
                                    R: 255,
                                    G: 255,
                                    B: 255,
                                },
                            )?;
                            stops.Append(&left_edge)?;
                            for (pos, alpha) in [(fade / w, 255), (1. - fade / w, 255), (1., 0)] {
                                stops.Append(&c.CreateColorGradientStopWithOffsetAndColor(
                                    pos,
                                    Color {
                                        A: alpha,
                                        R: 255,
                                        G: 255,
                                        B: 255,
                                    },
                                )?)?;
                            }
                            let clipped = c.CreateMaskBrush()?;
                            clipped.SetSource(&brush)?;
                            clipped.SetMask(&mask)?;
                            let scroll = c.CreateVector2KeyFrameAnimation()?;
                            let linear = c.CreateLinearEasingFunction()?;
                            let distance = (width - w).max(0.);
                            for (t, x) in [
                                (0., 0.),
                                (0.1, 0.),
                                (0.5, -distance),
                                (0.6, -distance),
                                (1., 0.),
                            ] {
                                scroll.InsertKeyFrameWithEasingFunction(
                                    t,
                                    Vector2 { x, y: 0. },
                                    &linear,
                                )?;
                            }
                            let mut span = scroll.Duration()?;
                            span.duration =
                                ((distance / dpi / 28. * 2500.).max(5500.) as i64) * TICKS_PER_MS;
                            scroll.SetDuration(span)?;
                            scroll.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                            // Feather the left edge only while scrolling so resting titles stay
                            // razor crisp without hard-cutting exiting letters next to cover art.
                            let left_fade_anim = c.CreateColorKeyFrameAnimation()?;
                            let ramp = (0.4 * (fade / distance.max(1.))).clamp(0.01, 0.12);
                            let opaque = Color {
                                A: 255,
                                R: 255,
                                G: 255,
                                B: 255,
                            };
                            let clear = Color {
                                A: 0,
                                R: 255,
                                G: 255,
                                B: 255,
                            };
                            for (t, col) in [
                                (0., opaque),
                                (0.1, opaque),
                                (0.1 + ramp, clear),
                                (1. - ramp, clear),
                                (1., opaque),
                            ] {
                                left_fade_anim.InsertKeyFrameWithEasingFunction(t, col, &linear)?;
                            }
                            left_fade_anim.SetDuration(span)?;
                            left_fade_anim
                                .SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                            brush.StartAnimation(&HSTRING::from("Offset"), &scroll)?;
                            left_edge.StartAnimation(&HSTRING::from("Color"), &left_fade_anim)?;
                            sprite.SetBrush(&clipped)?;
                            *owned_surface = Some((surface, brush, (width as i32, px_dim.1)));
                            return Ok(());
                        }
                    }
                }
                // Two pre-rendered strips advance at wall-clock boundaries on the
                // compositor. No Win32 clock deadline is needed while compact.
                if let ElementId::ClockDigits(hour) = id {
                    let lt = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
                    #[cfg(test)]
                    let lt = self.clock_fixture.unwrap_or(lt);
                    let (count, step, first) = if hour {
                        (24, 3600000i64, lt.wHour as i32)
                    } else {
                        (60, 60000i64, lt.wMinute as i32)
                    };
                    let elapsed = lt.wMilliseconds as i64
                        + 1000 * lt.wSecond as i64
                        + if hour { 60000 * lt.wMinute as i64 } else { 0 };
                    let surface = graphics.CreateDrawingSurface(
                        Size {
                            Width: w,
                            Height: h * count as f32,
                        },
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        DirectXAlphaMode::Premultiplied,
                    )?;
                    CounterBank::inc(&counters.surface_creations);
                    super::d2d::with_surface_dc(&surface, counters, |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96., 96.);
                            dc.Clear(None);
                        }
                        for i in 0..count {
                            paint_text_dc(
                                write,
                                dc,
                                ox,
                                oy + i as f32 * h,
                                w,
                                h,
                                &format!("{:02}", (first + i) % count),
                                &fmt,
                                *tracking,
                                *color,
                            )?;
                        }
                        Ok(())
                    })?;
                    let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
                    brush.SetStretch(CompositionStretch::None)?;
                    brush.SetVerticalAlignmentRatio(0.)?;
                    let ticks = c.CreateVector2KeyFrameAnimation()?;
                    let hold = c.CreateStepEasingFunctionWithStepCount(1)?;
                    hold.SetIsFinalStepSingleFrame(true)?;
                    ticks.InsertKeyFrame(0., Vector2::default())?;
                    let period = step * count as i64;
                    for i in 1..=count {
                        let fraction = (step * i as i64 - elapsed) as f32 / period as f32;
                        let y = -h * (i % count) as f32;
                        let settle = fraction + 165. / period as f32;
                        let slide = !self.reduced_motion && settle < 1.;
                        ticks.InsertKeyFrameWithEasingFunction(
                            fraction,
                            Vector2 {
                                x: 0.,
                                y: if slide { y - 0.065 * size * dpi } else { y },
                            },
                            &hold,
                        )?;
                        if slide {
                            ticks.InsertKeyFrameWithEasingFunction(
                                settle,
                                Vector2 { x: 0., y },
                                &self.reveals.easing,
                            )?;
                        }
                    }
                    let mut duration = ticks.Duration()?;
                    duration.duration = period * TICKS_PER_MS;
                    ticks.SetDuration(duration)?;
                    ticks.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                    brush.StartAnimation(&HSTRING::from("Offset"), &ticks)?;
                    sprite.SetBrush(&brush)?;
                    *owned_surface = Some((surface, brush, (px_dim.0, px_dim.1 * count)));
                    return Ok(());
                }
                if id.is_volatile_text() {
                    return paint_owned_text(
                        c,
                        graphics,
                        sprite,
                        owned_surface,
                        px_dim,
                        counters,
                        |dc, ox, oy| {
                            paint_text_dc(write, dc, ox, oy, w, h, text, &fmt, *tracking, *color)
                        },
                    );
                }
                let key = ink.surface_cache_key(px_dim, dpi).unwrap_or(0);
                let pad_left = if id == ElementId::TrackTitle {
                    2.5 * dpi
                } else {
                    0.0
                };
                let brush = self.surface_cache.get_or_paint(
                    c,
                    graphics,
                    key,
                    px_dim,
                    counters,
                    |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96.0, 96.0);
                            dc.Clear(None);
                        }
                        paint_text_dc(
                            write,
                            dc,
                            ox + pad_left,
                            oy,
                            (w - pad_left).max(1.0),
                            h,
                            text,
                            &fmt,
                            *tracking,
                            *color,
                        )
                    },
                )?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
            Ink::Glyph(kind, color) => {
                let key = ink.surface_cache_key(px_dim, dpi).unwrap_or(0);
                let w = px_dim.0.max(1) as f32;
                let h = px_dim.1.max(1) as f32;
                let brush = self.surface_cache.get_or_paint(
                    c,
                    graphics,
                    key,
                    px_dim,
                    counters,
                    |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96.0, 96.0);
                            dc.Clear(None);
                        }
                        paint_glyph_dc(dc, d2d_factory, ox, oy, w, h, *kind, *color, dpi)
                    },
                )?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
        }
    }
}

#[allow(clippy::type_complexity)]
fn paint_owned_text(
    compositor: &Compositor,
    graphics: &CompositionGraphicsDevice,
    sprite: &SpriteVisual,
    owned_surface: &mut Option<(
        CompositionDrawingSurface,
        CompositionSurfaceBrush,
        (i32, i32),
    )>,
    px_dim: (i32, i32),
    counters: &CounterBank,
    paint: impl FnOnce(&windows::Win32::Graphics::Direct2D::ID2D1DeviceContext, f32, f32) -> Result<()>,
) -> Result<()> {
    if owned_surface
        .as_ref()
        .is_none_or(|(_, _, dim)| *dim != px_dim)
    {
        let surface = graphics.CreateDrawingSurface(
            Size {
                Width: px_dim.0 as f32,
                Height: px_dim.1 as f32,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        CounterBank::inc(&counters.surface_creations);
        let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        brush.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        *owned_surface = Some((surface, brush, px_dim));
    } else {
        CounterBank::inc(&counters.surface_reuses);
    }
    if let Some((surface, brush, _)) = owned_surface {
        super::d2d::with_surface_dc(surface, counters, |dc, ox, oy| {
            unsafe {
                dc.SetDpi(96., 96.);
                dc.Clear(None);
            }
            paint(dc, ox, oy)
        })?;
        sprite.SetBrush(&*brush)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lyric_motion_timing() {
        use ElementId::*;
        for (id, ms) in [
            (CompactLyric, 300),
            (LyricsPrev, 380),
            (LyricsActive, 380),
            (LyricsNext, 380),
        ] {
            assert_eq!(lyric_motion(id, false, true), Some(ms));
            assert_eq!(lyric_motion(id, true, true), None);
            assert_eq!(lyric_motion(id, false, false), None);
        }
        assert_eq!(lyric_motion(TimeMainDisplay, false, true), None);
    }
    #[test]
    fn only_changed_text_animates() {
        use ElementId::*;
        for id in [
            CompactLyric,
            LyricsPrev,
            LyricsActive,
            LyricsNext,
            HeaderDate,
        ] {
            assert_eq!(swap_columns(id, "one", "two", true), Some(vec![true]));
            assert_eq!(swap_columns(id, "one", "one", true), None);
            assert_eq!(swap_columns(id, "one", "two", false), None);
        }
        for id in [HeaderClock, TimeMainDisplay] {
            assert_eq!(
                swap_columns(id, "09:54", "09:53", true),
                Some(vec![false, false, false, false, true])
            );
            assert_eq!(
                swap_columns(id, "09:59", "10:00", true),
                Some(vec![true, true, false, true, true])
            );
            assert_eq!(swap_columns(id, "09:54", "09:53", false), None);
        }
    }
    #[test]
    fn interrupted_opacity_samples_quadratic_reveal() {
        let start_us = 1_000_000u64;
        let fade = ScalarTrack {
            from: 0.,
            to: 1.,
            start_us,
            duration_us: 144_000,
        };
        assert!((fade.sample(start_us + 72_000) - 0.75).abs() < 0.0001);
    }
    #[test]
    fn notification_anchors_follow_moving_shell() {
        for id in [
            ElementId::Indicator(super::super::components::GlyphKind::Mic(false)),
            ElementId::HudAvatar,
            ElementId::BatteryRing(0),
            ElementId::TimeRing,
        ] {
            assert!(id.is_shared());
        }
    }
    #[test]
    fn groups_wait_for_room_and_shared_elements_keep_their_stagger() {
        use super::super::components::RevealGroup::*;
        let ui = UiState {
            visual_state: crate::ui::view_model::visual_state::EXPANDED,
            ..Default::default()
        };
        let m = Motion::default();
        let room = |_: f32| 103;
        assert_eq!(
            entrance(&ui, ElementId::PlaybackBtnIcon(2), Controls, m, &room).delay,
            103
        );
        assert_eq!(entrance(&ui, ElementId::Cover, Shared, m, &room).delay, 30);
        assert_eq!(
            entrance(&ui, ElementId::HoverPill(12), Shared, m, &room).delay,
            0
        );
        assert_eq!(
            entrance(&ui, ElementId::HeaderDate, Shared, m, &room).delay,
            68
        );
    }
    #[test]
    fn low_battery_has_no_press_feedback() {
        use crate::core::model::HudKind;
        let ui = UiState {
            hud: Some(crate::ui::view_model::HudView {
                kind: HudKind::LowBattery,
                value_pct: 5,
                flag: false,
            }),
            ..Default::default()
        };
        for i in 0..2 {
            for id in [ElementId::DoneLabel(i), ElementId::DoneAction(i)] {
                assert_eq!(control(id, &ui), None);
            }
        }
    }
    #[test]
    fn unrelated_indicators_never_share_a_retained_layer() {
        use super::super::components::GlyphKind::*;
        let id = |g| Ink::Glyph(g, (255, 255, 255, 255)).retained_id(ElementId::HudIcon);
        assert_ne!(id(Pause), id(Mic(true)));
        assert_ne!(id(Battery), id(ClosingRing(2)));
        assert_eq!(id(Mic(true)), id(Mic(false)));
        assert_eq!(id(Battery), id(Cell(35, true)));
    }
    #[test]
    fn ring_metrics_separate_expanded_and_compact_ratios() {
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.001, "{a} != {b}");
        let (large, sw, r) = super::super::components::ring_metrics(96., 1.);
        assert!(large);
        near(sw, 7.2);
        near(r, 0.452 * 96. - 3.6);
        let (large_2x, sw_2x, r_2x) = super::super::components::ring_metrics(96. * 2., 2.);
        assert!(large_2x);
        near(sw_2x, 14.4);
        near(r_2x, (0.452 * 96. - 3.6) * 2.);
        let (compact, csw, cr) = super::super::components::ring_metrics(17., 1.);
        assert!(!compact);
        near(csw, 17. * 0.125);
        near(cr, 0.452 * 17. - csw * 0.5);
    }
    #[test]
    fn retarget_shared_anchor_carries_both_velocity_components() {
        let t_us = 1_000_000u64;
        let p = Path::new(Motion::default(), [10., 36.], [100., 18.], None, t_us);
        let next = Path::new(
            Motion::default(),
            p.at(73),
            [10., 36.],
            Some((p, t_us)),
            t_us + 73_000,
        );
        for i in 0..2 {
            assert_eq!(p.0[i].eval_at(73), next.0[i].eval_at(0));
        }
    }

    #[test]
    fn vec3_track_samples_mid_flight_for_continuous_reversal() {
        let t0_us = 1_000_000u64;
        let tr = Vec3Track {
            path: None,
            from: Vector3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            to: Vector3 {
                x: 200.0,
                y: 100.0,
                z: 0.0,
            },
            start_us: t0_us,
            duration_us: 240_000,
        };
        let now_us = t0_us + 100_000;
        assert!(tr.is_in_flight(now_us));
        let mid = tr.sample(now_us);
        assert!(mid.x > 10.0 && mid.x < 195.0, "mid.x={}", mid.x);
        assert!(mid.y > 5.0 && mid.y < 98.0, "mid.y={}", mid.y);
    }

    #[test]
    fn digit_strip_edges_respect_alignment() {
        let left = digit_strip_edges(79.0, 8.0, 3.0, TextAlign::Left);
        assert_eq!(left, [0.0, 8.0, 16.0, 19.0, 27.0, 79.0]);

        let center = digit_strip_edges(80.0, 8.0, 4.0, TextAlign::Center);
        assert_eq!(center, [0.0, 30.0, 38.0, 42.0, 50.0, 80.0]);

        let right = digit_strip_edges(80.0, 8.0, 4.0, TextAlign::Right);
        assert_eq!(right, [0.0, 52.0, 60.0, 64.0, 72.0, 80.0]);
    }

    #[test]
    fn press_key_times_are_41_front_loaded_samples() {
        let grid = press_key_times(240);
        assert_eq!(grid.len(), 41);
        assert_eq!(grid[0], (0.0, 0));
        assert_eq!(grid[40], (1.0, 240));
        assert!(grid[1].1 < grid[40].1 - grid[39].1);
        for w in grid.windows(2) {
            assert!(w[1].0 > w[0].0);
            assert!(w[1].1 >= w[0].1);
        }
    }

    #[test]
    fn hover_pill_exits_responsively_and_independently_of_panel_motion() {
        let silky = Motion {
            profile: Profile::SILKY,
            ..Default::default()
        };
        let (hover_ms, hover_indep) = exit_timing(ElementId::HoverPill(12), silky, 1.0);
        assert!(hover_indep);
        assert_eq!(hover_ms, 47);

        let (focus_ms, focus_indep) = exit_timing(ElementId::FocusRing, silky, 1.0);
        assert!(focus_indep);
        assert_eq!(focus_ms, 47);

        // Non-hover content continues using the active transition profile.
        let (body_ms, body_indep) = exit_timing(ElementId::TrackArtist, silky, 1.0);
        assert!(!body_indep);
        assert!(body_ms > hover_ms);

        // Slow motion stretches hover exit consistently.
        let slow = Motion {
            slow: true,
            ..silky
        };
        assert_eq!(exit_timing(ElementId::HoverPill(0), slow, 1.0).0, 189);
    }

    #[test]
    fn geometry_change_helpers_ignore_sub_quarter_pixel_noise() {
        let a = Vector2 { x: 20.0, y: 20.0 };
        let jitter = Vector2 { x: 20.1, y: 19.85 };
        let moved = Vector2 { x: 20.3, y: 20.0 };
        assert!(!vec2_changed(a, jitter));
        assert!(vec2_changed(a, moved));

        let p = Vector3 {
            x: 10.0,
            y: 20.0,
            z: 0.0,
        };
        let p_jitter = Vector3 {
            x: 10.2,
            y: 19.8,
            z: 0.0,
        };
        let p_moved = Vector3 {
            x: 10.0,
            y: 20.4,
            z: 0.0,
        };
        assert!(!vec3_changed(p, p_jitter));
        assert!(vec3_changed(p, p_moved));
    }

    #[test]
    fn spatial_reveal_targets_only_non_shared_content_without_reduced_motion() {
        use super::super::components::RevealGroup::*;
        use ElementId::*;

        // Primary, Controls, and Chrome reveal spatially when motion is enabled.
        assert!(should_spatial_reveal(TrackTitle, Primary, false));
        assert!(should_spatial_reveal(PlaybackBtnIcon(2), Controls, false));
        assert!(should_spatial_reveal(HeaderSettingsIcon, Chrome, false));

        // Shared anchors morph via Offset/Size rather than micro-scale reveal.
        assert!(!should_spatial_reveal(Cover, Shared, false));
        assert!(!should_spatial_reveal(TimeRing, Shared, false));

        // Excluded IDs never use spatial reveal regardless of group.
        for group in [Shared, Primary, Controls, Chrome] {
            assert!(!should_spatial_reveal(HoverPill(0), group, false));
            assert!(!should_spatial_reveal(FocusRing, group, false));
            assert!(!should_spatial_reveal(TimeMainDisplay, group, false));
        }

        // Reduced motion disables spatial reveal for every element and group.
        for group in [Shared, Primary, Controls, Chrome] {
            for id in [
                TrackTitle,
                PlaybackBtnIcon(2),
                HeaderSettingsIcon,
                Cover,
                HoverPill(12),
                FocusRing,
                TimeMainDisplay,
            ] {
                assert!(!should_spatial_reveal(id, group, true));
            }
        }
    }

    #[test]
    fn eq_wave_curves_are_calm_seamless_and_non_harmonic() {
        assert_eq!(EQ_SETTLE_MS, 260);
        // Periods sit inside the calm 1680..=2240 ms breathing range and are distinct.
        for (i, &ms) in EQ_WAVE_MS.iter().enumerate() {
            assert!(
                (1680..=2240).contains(&ms),
                "bar {i} period {ms}ms out of range"
            );
            for &other in &EQ_WAVE_MS[i + 1..] {
                assert_ne!(ms, other, "EQ wave periods must be distinct");
            }
        }
        // First 3 compact bars share identical normalized times, wrap seamlessly,
        // start near resting heights [4.0, 6.0, 4.0], and span gentle valley..peak bounds.
        let times: Vec<f32> = EQ_WAVE_CURVES[0].iter().map(|(t, _)| *t).collect();
        assert_eq!(times, vec![0.0, 0.25, 0.50, 0.75, 1.0]);
        for (i, curve) in EQ_WAVE_CURVES.iter().enumerate() {
            let curve_times: Vec<f32> = curve.iter().map(|(t, _)| *t).collect();
            assert_eq!(curve_times, times, "bar {i} times must match shared slots");
            assert_eq!(
                curve[0].1, curve[4].1,
                "bar {i} must wrap seamlessly (start == end)"
            );
            let min_h = curve.iter().map(|(_, h)| *h).fold(f32::INFINITY, f32::min);
            let max_h = curve
                .iter()
                .map(|(_, h)| *h)
                .fold(f32::NEG_INFINITY, f32::max);
            assert!(
                (3.8..=5.2).contains(&min_h),
                "bar {i} valley {min_h} outside calm ~0.24..0.32 of 16 DIP"
            );
            assert!(
                (12.5..=16.0).contains(&max_h),
                "bar {i} peak {max_h} outside gentle ~0.78..1.0 of 16 DIP"
            );
        }
    }

    #[test]
    fn status_dot_breathing_pulse_timing_and_guards() {
        assert_eq!(STATUS_DOT_PULSE_MS, 3400);
        assert!((STATUS_DOT_MIN_OPACITY - 0.42).abs() < 0.001);

        let mut ui = UiState {
            timer_running: false,
            reduced_motion: false,
            ..Default::default()
        };
        assert!(!status_dot_pulse_active(&ui));

        ui.timer_running = true;
        ui.reduced_motion = false;
        assert!(status_dot_pulse_active(&ui));

        ui.timer_running = true;
        ui.reduced_motion = true;
        assert!(!status_dot_pulse_active(&ui));
    }
}
