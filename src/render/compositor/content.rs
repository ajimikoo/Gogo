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
use super::d2d::{BrushCache, CoverLru, SurfaceCache, TextFormatCache, MAX_SURFACE_CACHE};
use super::widgets::{build_full_scene, mood, Mood};
use crate::core::motion::{Motion, Profile, SpringScalar};
use crate::ui::UiState;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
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
#[derive(Clone, Copy, Debug)]
struct Path([SpringScalar; 2]);
impl Path {
    fn new(
        m: Motion,
        from: [f32; 2],
        to: [f32; 2],
        prior: Option<(Self, Instant)>,
        now: Instant,
    ) -> Self {
        Self(std::array::from_fn(|i| {
            let velocity = prior.map(|(path, start)| {
                path.0[i]
                    .eval_at(now.saturating_duration_since(start).as_millis() as u64)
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
    start: Instant,
    duration_ms: u64,
}

impl Vec3Track {
    fn static_at(v: Vector3, now: Instant) -> Self {
        Self {
            path: None,
            from: v,
            to: v,
            start: now,
            duration_ms: 0,
        }
    }

    fn is_in_flight(&self, now: Instant) -> bool {
        self.duration_ms > 0
            && (now.saturating_duration_since(self.start).as_millis() as u64) < self.duration_ms
    }

    fn sample(&self, now: Instant) -> Vector3 {
        if !self.is_in_flight(now) {
            return self.to;
        }
        if let Some(path) = self.path {
            let [x, y] = path.at(now.saturating_duration_since(self.start).as_millis() as u64);
            return Vector3 { x, y, z: 0. };
        }
        let elapsed_ms = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0;
        let k = 1. - (1. - elapsed_ms / self.duration_ms as f32).powi(2);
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
    start: Instant,
    duration_ms: u64,
}

impl Vec2Track {
    fn static_at(v: Vector2, now: Instant) -> Self {
        Self {
            path: None,
            to: v,
            start: now,
            duration_ms: 0,
        }
    }

    fn is_in_flight(&self, now: Instant) -> bool {
        self.duration_ms > 0
            && (now.saturating_duration_since(self.start).as_millis() as u64) < self.duration_ms
    }

    fn sample(&self, now: Instant) -> Vector2 {
        if !self.is_in_flight(now) {
            return self.to;
        }
        let [x, y] = self
            .path
            .unwrap()
            .at(now.saturating_duration_since(self.start).as_millis() as u64);
        Vector2 { x, y }
    }
}

#[derive(Clone, Copy, Debug)]
struct ScalarTrack {
    from: f32,
    to: f32,
    start: Instant,
    duration_ms: u64,
}

impl ScalarTrack {
    fn static_at(v: f32, now: Instant) -> Self {
        Self {
            from: v,
            to: v,
            start: now,
            duration_ms: 0,
        }
    }

    fn sample(&self, now: Instant) -> f32 {
        if self.duration_ms == 0 {
            return self.to;
        }
        let elapsed_ms = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0;
        let t = (elapsed_ms / self.duration_ms as f32).min(1.);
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
        now: Instant,
        ms: u64,
        counters: &CounterBank,
    ) -> Result<ScalarTrack> {
        if ms == 0 {
            sprite.StopAnimation(&self.opacity)?;
            *slot = None;
            sprite.SetOpacity(to)?;
            return Ok(ScalarTrack::static_at(to, now));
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
            start: now + std::time::Duration::from_millis(delay),
            duration_ms: span,
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn fade_out(
        &self,
        sprite: &SpriteVisual,
        slot: &mut Option<usize>,
        exit_pulse: &mut PulseState,
        from: f32,
        now: Instant,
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
            start: now,
            duration_ms: exit_ms,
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

// The ring's geometry stays on the compositor between countdown ticks.
struct ProgressRing {
    large: bool,
    running_until: Option<(Instant, u32, bool)>,
    arc: CompositionEllipseGeometry,
    track_brush: CompositionColorBrush,
    brush: CompositionColorBrush,
}
impl ProgressRing {
    fn new(c: &Compositor, sprite: &SpriteVisual, size: Vector2, dpi: f32) -> Result<Self> {
        let (large, stroke, radius_scalar) = super::components::ring_metrics(size.x, dpi);
        let host = c.CreateShapeVisual()?;
        let scale = c.CreateExpressionAnimationWithExpression(&HSTRING::from(
            "Vector3(parentRing.Size.X/baseSize,parentRing.Size.Y/baseSize,1.0)",
        ))?;
        scale.SetReferenceParameter(&HSTRING::from("parentRing"), sprite)?;
        scale.SetScalarParameter(&HSTRING::from("baseSize"), size.x)?;
        host.SetSize(size)?;
        let center = Vector2 {
            x: size.x / 2.,
            y: size.y / 2.,
        };
        let radius = Vector2 {
            x: radius_scalar,
            y: radius_scalar,
        };
        host.SetCenterPoint(Vector3 {
            x: center.x,
            y: center.y,
            z: 0.,
        })?;
        host.SetRotationAngleInDegrees(-90.)?;
        let circle = |color: Color| -> Result<_> {
            let arc = c.CreateEllipseGeometry()?;
            arc.SetCenter(center)?;
            arc.SetRadius(radius)?;
            let shape = c.CreateSpriteShapeWithGeometry(&arc)?;
            let brush = c.CreateColorBrushWithColor(color)?;
            shape.SetStrokeBrush(&brush)?;
            shape.SetStrokeThickness(stroke)?;
            shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            host.Shapes()?.Append(&shape)?;
            Ok((arc, brush))
        };
        let (_, track_brush) = circle(Color::default())?;
        let (arc, brush) = circle(Color::default())?;
        sprite.Children()?.RemoveAll()?;
        let wrapper = c.CreateContainerVisual()?;
        wrapper.Children()?.InsertAtTop(&host)?;
        wrapper.StartAnimation(&HSTRING::from("Scale"), &scale)?;
        sprite.Children()?.InsertAtTop(&wrapper)?;
        Ok(Self {
            large,
            arc,
            track_brush,
            brush,
            running_until: None,
        })
    }
    fn sync(&mut self, c: &Compositor, ui: &UiState) -> Result<()> {
        let deadline = Instant::now() + std::time::Duration::from_millis(ui.timer_remaining_ms);
        let running = ui.timer_running && !ui.reduced_motion && ui.timer_remaining_ms > 0;
        if running
            && self.running_until.is_some_and(|(end, minutes, rest)| {
                minutes == ui.timer_minutes as u32
                    && rest == ui.break_mode
                    && end
                        .max(deadline)
                        .duration_since(end.min(deadline))
                        .as_millis()
                        < 100
            })
        {
            return Ok(());
        }
        self.running_until = running.then_some((deadline, ui.timer_minutes as u32, ui.break_mode));
        let (r, g, b, a) = if ui.break_mode {
            super::components::BATTERY_GREEN
        } else {
            super::components::FOCUS_AMBER
        };
        self.track_brush.SetColor(Color {
            A: 48,
            R: r,
            G: g,
            B: b,
        })?;
        self.brush.SetColor(Color {
            A: a,
            R: r,
            G: g,
            B: b,
        })?;
        let remaining_frac = (ui.timer_remaining_ms as f32
            / (ui.timer_minutes.max(1) as f32 * 60000.))
            .clamp(0., 1.);
        let property = HSTRING::from("TrimEnd");
        self.arc.StopAnimation(&property)?;
        self.arc.SetTrimEnd(remaining_frac)?;
        if running {
            let anim = c.CreateScalarKeyFrameAnimation()?;
            anim.InsertKeyFrame(0., remaining_frac)?;
            anim.InsertKeyFrameWithEasingFunction(1., 0., &c.CreateLinearEasingFunction()?)?;
            let mut duration = anim.Duration()?;
            duration.duration = ui.timer_remaining_ms as i64 * TICKS_PER_MS;
            anim.SetDuration(duration)?;
            self.arc.StartAnimation(&property, &anim)?;
        }
        Ok(())
    }
}

type TextSurface = (
    CompositionDrawingSurface,
    CompositionSurfaceBrush,
    (i32, i32),
);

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
    countdown_size: Option<(SpringScalar, Instant)>,
    feedback: Option<(SpringScalar, Instant)>,
    spatial_reveal_active: bool,
    loop_active: bool,
    pulse: Option<usize>,
    sprite: SpriteVisual,
    visible: bool,
    exiting: bool,
    exit_end: Option<Instant>,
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
        HoverPill(i @ 10..=14) => return control(PlaybackBtnIcon(i - 10), ui),
        PlaybackBtnIcon(i) => *[
            Z::MusicLyric,
            Z::Prev,
            Z::PlayPause,
            Z::Next,
            Z::MusicVolume,
        ]
        .get(i as usize)?,
        ResetIcon | HoverPill(20) => Z::TimerReset,
        TimeModePill(0) | TimeBtnLabel(0) => Z::FocusMode,
        TimeModePill(1) | TimeBtnLabel(1) => Z::BreakMode,
        TimeToggleBg | TimeBtnLabel(2) => Z::TimerToggle,
        TimePreset(i) | TimePresetText(i) => Z::FocusPreset(i),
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
        now: Instant,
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
        let (start, velocity) = self.countdown_size.map_or((*from, None), |(s, t)| {
            let (x, v) = s.eval_at(now.saturating_duration_since(t).as_millis() as u64);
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
        self.countdown_size = Some((s, now));
        CounterBank::inc(&counters.animation_creations);
        CounterBank::inc(&counters.animation_starts);
        Ok(())
    }
    fn reset_text(&mut self) -> Result<()> {
        if !self.strips.is_empty() {
            self.sprite.Children()?.RemoveAll()?;
            self.strips.clear();
            if let Some((_, brush, _)) = &self.owned_surface {
                self.sprite.SetBrush(brush)?;
            }
        }
        self.previous = None;
        Ok(())
    }

    // Keep the parent available for shell motion. Only its children crossfade.
    fn swap_text(
        &mut self,
        c: &Compositor,
        changed: &[bool],
        line: Option<LineMotion>,
        easing: &CubicBezierEasingFunction,
        counters: &CounterBank,
    ) -> Result<()> {
        let (Ink::Text { size, .. }, Some((_, old, _)), Some((_, brush, (w, h)))) =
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
                let mid = width / 2.;
                vec![
                    0.,
                    (mid - colon / 2. - digit).round(),
                    (mid - colon / 2.).round(),
                    (mid + colon / 2.).round(),
                    (mid + colon / 2. + digit).round(),
                    width,
                ]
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
                    x: (*w - self.px_dim.0) as f32 * 0.5,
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
                let animation = c.CreateScalarKeyFrameAnimation()?;
                animation.InsertKeyFrame(0., from)?;
                animation.InsertKeyFrameWithEasingFunction(1., to, easing)?;
                let mut duration = animation.Duration()?;
                duration.duration =
                    line.map_or(if digits { 165 } else { 170 }, |l| l.ms as i64) * TICKS_PER_MS;
                animation.SetDuration(duration)?;
                strip.StartAnimation(&HSTRING::from(key), &animation)?;
                CounterBank::inc(&counters.animation_creations);
                CounterBank::inc(&counters.animation_starts);
            }
        }
        Ok(())
    }
    fn press(
        &mut self,
        pressed: bool,
        now: Instant,
        motion: Motion,
        instant: bool,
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
        let (x, v) = self.feedback.map_or((1., 0.), |(s, start)| {
            let t = now.saturating_duration_since(start).as_millis() as u64;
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
        let anim = self.sprite.Compositor()?.CreateVector3KeyFrameAnimation()?;
        for i in 0..=20 {
            let value = if i == 20 {
                scale
            } else {
                spring.position(duration * i / 20)
            };
            anim.InsertKeyFrameWithEasingFunction(i as f32 / 20., vector(value), linear)?;
        }
        let mut span = anim.Duration()?;
        span.duration = duration as i64 * TICKS_PER_MS;
        anim.SetDuration(span)?;
        self.sprite.SetCenterPoint(Vector3 {
            x: self.size_track.to.x / 2.,
            y: self.size_track.to.y / 2.,
            z: 0.,
        })?;
        self.sprite.SetScale(vector(scale))?;
        self.sprite.StartAnimation(&key, &anim)?;
        self.feedback = Some((spring, now));
        CounterBank::inc(&counters.animation_creations);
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
    reduced_motion: bool,
    previous_tab: Option<usize>,
    reveals: Reveals,
    offset: Vector3KeyFrameAnimation,
    size: Vector2KeyFrameAnimation,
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
        CounterBank::add(&counters.animation_creations, 2);
        Ok(Self {
            ring: None,
            lyric_track_key: String::new(),
            lyric_index: -1,
            #[cfg(test)]
            clock_fixture: None,
            reduced_motion: false,
            previous_tab: None,
            reveals: Reveals::new(c, counters)?,
            offset: c.CreateVector3KeyFrameAnimation()?,
            size: c.CreateVector2KeyFrameAnimation()?,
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
        let now = Instant::now();
        self.layers
            .values()
            .filter(|l| l.visible && l.exiting)
            .filter_map(|l| l.exit_end)
            .max()
            .map(|end| end.saturating_duration_since(now).as_millis() as u64 + 16)
    }

    /// Hides exiting layers whose coordinated fade-out has completed.
    pub(super) fn finish_exiting(&mut self, now: Instant, counters: &CounterBank) -> Result<bool> {
        let mut hid_any = false;
        for layer in self.layers.values_mut() {
            if layer.visible && layer.exiting && layer.exit_end.is_none_or(|end| now >= end) {
                if layer.pulse.is_none() {
                    let _ = layer.sprite.StopAnimation(&self.reveals.opacity);
                }
                layer.sprite.SetIsVisible(false)?;
                layer.visible = false;
                layer.exiting = false;
                layer.exit_end = None;
                layer.opacity_track = ScalarTrack::static_at(0.0, now);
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
        animate_ms: u64,
        motion: Motion,
        room: impl Fn(f32) -> u64,
        counters: &CounterBank,
    ) -> Result<bool> {
        let sync_t0 = Instant::now();
        CounterBank::inc(&counters.layer_sync_calls);

        let build_t0 = Instant::now();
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

        let now = Instant::now();
        let anchor = |id| {
            self.layers
                .get(&id)
                .filter(|l| l.visible && l.opacity_track.sample(now) > 0.)
                .map(|l| {
                    let off = l.offset_track.sample(now);
                    let sz = l.size_track.sample(now);
                    (
                        Vector3 {
                            x: off.x + sz.x / 2.,
                            y: off.y + sz.y / 2.,
                            z: 0.,
                        },
                        l.offset_track,
                        l.opacity_track.sample(now),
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
                .is_none_or(|l| !l.visible || l.opacity_track.sample(now) == 0.);
            let (ox, oy, w_px, h_px) = super::components::canvas_rect(ui, item.rect, dpi);
            let px_dim = if matches!(
                item.ink,
                Ink::Text { .. } | Ink::NoteText(..) | Ink::ComposerField(..)
            ) {
                (w_px.ceil().max(1.0) as i32, h_px.ceil().max(1.0) as i32)
            } else {
                (w_px.round().max(1.0) as i32, h_px.round().max(1.0) as i32)
            };
            // Snap settled text & glyph sprites to integer physical pixels so fractional DPI
            // (125%, 150%) renders 1:1 without bilinear resampling blur.
            let snap_px = !item.id.animates_size()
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
                y: if snap_px { oy.round() } else { oy },
                z: 0.0,
            };
            let target_sz = Vector2 {
                x: if snap_px { px_dim.0 as f32 } else { w_px },
                y: if snap_px { px_dim.1 as f32 } else { h_px },
            };

            let tile = match item.id {
                ElementId::ModeGridIcon(i)
                | ElementId::ModeGridTile(i)
                | ElementId::ModeGridLabel(i) => Some(i as i32),
                _ => None,
            };
            let drag = ui.dragged_widget.filter(|(kind, _)| Some(*kind) == tile);
            let newly_visible;
            let mut reveal_timing = None;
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
                    existing.exit_end = None;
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
                let ink_changed = (motion_changed && matches!(item.id, ElementId::ClockDigits(_)))
                    || ((motion_changed || was_hidden || was_exiting)
                        && item.id == ElementId::TrackTitle)
                    || existing.ink != item.ink
                    || (existing.dpi - dpi).abs() > 0.01;
                let size_repaint = !item.id.animates_size()
                    && !matches!(item.ink, Ink::Solid(_))
                    && existing.px_dim != px_dim;

                let reset_digits = animate_ms == 0
                    || was_hidden
                    || was_exiting
                    || (size_repaint
                        && !matches!(item.id, ElementId::CompactLyric | ElementId::HeaderDate))
                    || existing.dpi != dpi;
                let line = lyric_motion(item.id, ui.reduced_motion, adjacent).map(|ms| {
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
                });
                let can_swap = line.is_some() || lyric_motion(item.id, false, true).is_none();
                let swap = match (&existing.ink, &item.ink) {
                    (
                        Ink::Text {
                            text: old, size: a, ..
                        },
                        Ink::Text {
                            text: new, size: b, ..
                        },
                    ) => swap_columns(item.id, old, new, can_swap && !reset_digits && a == b),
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
                    existing.resize_countdown(&item.ink, now, motion, instant, counters)?;
                }
                if ink_changed || size_repaint {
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
                    if let Some(changed) = swap {
                        existing.swap_text(c, &changed, line, &self.reveals.easing, counters)?;
                    }
                    existing.ink = item.ink;
                    existing.px_dim = px_dim;
                    existing.dpi = dpi;
                    any_changed = true;
                }

                let anim_t0 = Instant::now();
                let mut live_off = existing.offset_track.sample(now);
                let live_sz = existing.size_track.sample(now);
                if item.id.is_shared() && !item.id.animates_size() && !was_hidden {
                    live_off.x += (live_sz.x - target_sz.x) * 0.5;
                    live_off.y += (live_sz.y - target_sz.y) * 0.5;
                }
                let live_op = existing.opacity_track.sample(now);

                let moved = vec3_changed(existing.offset_track.to, target_off)
                    || (item.id.is_shared()
                        && !item.id.animates_size()
                        && vec2_changed(live_sz, target_sz));
                if moved
                    || (animate_ms == 0 && existing.offset_track.is_in_flight(now))
                    || was_hidden
                {
                    if drag.is_none() && !was_hidden && item.id.is_shared() {
                        if animate_ms > 0 {
                            if existing.offset_track.is_in_flight(now) {
                                CounterBank::inc(&counters.reversal_retargets);
                            }
                            let anim = &self.offset;
                            let old = existing.offset_track;
                            let path = Path::new(
                                motion,
                                [live_off.x, live_off.y],
                                [target_off.x, target_off.y],
                                old.path
                                    .filter(|_| old.is_in_flight(now))
                                    .map(|p| (p, old.start)),
                                now,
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
                                start: now,
                                duration_ms: animate_ms,
                            };
                        } else {
                            let _ = existing.sprite.StopAnimation(&HSTRING::from("Offset"));
                            existing.sprite.SetOffset(target_off)?;
                            existing.offset_track = Vec3Track::static_at(target_off, now);
                        }
                    } else {
                        let _ = existing.sprite.StopAnimation(&HSTRING::from("Offset"));
                        existing.sprite.SetOffset(target_off)?;
                        existing.offset_track = Vec3Track::static_at(target_off, now);
                    }
                    any_changed = true;
                }

                let resized = vec2_changed(existing.size_track.to, target_sz);
                if resized
                    || (animate_ms == 0 && existing.size_track.is_in_flight(now))
                    || was_hidden
                {
                    if !was_hidden && item.id.animates_size() {
                        if animate_ms > 0 {
                            if existing.size_track.is_in_flight(now) {
                                CounterBank::inc(&counters.reversal_retargets);
                            }
                            let anim = &self.size;
                            let old = existing.size_track;
                            let path = Path::new(
                                motion,
                                [live_sz.x, live_sz.y],
                                [target_sz.x, target_sz.y],
                                old.path
                                    .filter(|_| old.is_in_flight(now))
                                    .map(|p| (p, old.start)),
                                now,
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
                                start: now,
                                duration_ms: animate_ms,
                            };
                        } else {
                            let _ = existing.sprite.StopAnimation(&HSTRING::from("Size"));
                            existing.sprite.SetSize(target_sz)?;
                            existing.size_track = Vec2Track::static_at(target_sz, now);
                        }
                    } else {
                        let _ = existing.sprite.StopAnimation(&HSTRING::from("Size"));
                        existing.sprite.SetSize(target_sz)?;
                        existing.size_track = Vec2Track::static_at(target_sz, now);
                    }
                    any_changed = true;
                }

                // Coordinated reveal when coming back from hidden pool or opacity changes
                newly_visible = was_hidden;
                let start_op = if was_hidden { 0.0 } else { live_op };
                if was_hidden
                    || (animate_ms == 0 && live_op != item.opacity)
                    || (existing.opacity_track.to - item.opacity).abs() > 0.01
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
                        now,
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
                children.InsertAtTop(&sprite)?;

                let anim_t0 = Instant::now();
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
                    now,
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
                        countdown_size: None,
                        feedback: None,
                        spatial_reveal_active: false,
                        loop_active: false,
                        pulse,
                        sprite,
                        visible: true,
                        exiting: false,
                        exit_end: None,
                        owned_surface,
                        ink: item.ink,
                        px_dim,
                        dpi,
                        offset_track: Vec3Track::static_at(target_off, now),
                        size_track: Vec2Track::static_at(target_sz, now),
                        opacity_track,
                    },
                );
                any_changed = true;
            }
            if let Some(layer) = self.layers.get_mut(&item.id) {
                let pressed = control(item.id, ui) == Some(ui.pressed);
                let press_changed = layer.press(
                    pressed,
                    now,
                    motion,
                    animate_ms == 0,
                    &self.linear,
                    counters,
                )?;
                any_changed |= press_changed;
                if press_changed {
                    layer.spatial_reveal_active = false;
                }
                let loop_owns_scale = !ui.reduced_motion
                    && matches!(
                        item.id,
                        ElementId::MascotEye(_) | ElementId::VisualizerBar(_)
                    )
                    && (!matches!(item.id, ElementId::VisualizerBar(_)) || ui.playing);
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
                    && should_spatial_reveal(item.id, item.reveal, ui.reduced_motion)
                {
                    let timing = reveal_timing
                        .unwrap_or_else(|| entrance(ui, item.id, item.reveal, motion, &room));
                    layer.spatial_reveal(c, target_sz, timing, &self.reveals.easing, counters)?;
                    any_changed = true;
                }
                let sprite = &layer.sprite;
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
                            now,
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
                            .filter(|_| prior.is_in_flight(now))
                            .map(|p| (p, prior.start)),
                        now,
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
                        start: now,
                        duration_ms: animate_ms,
                    };
                    CounterBank::inc(&counters.animation_starts);
                }
                if item.id == ElementId::TimeRing {
                    let large = super::components::ring_metrics(target_sz.x, dpi).0;
                    if self.ring.as_ref().is_none_or(|r| r.large != large) {
                        self.ring = Some(ProgressRing::new(c, sprite, target_sz, dpi)?);
                    }
                    if let Some(ring) = &mut self.ring {
                        ring.sync(c, ui)?;
                    }
                }
                if ui.reduced_motion {
                    sprite.StopAnimation(&HSTRING::from("Offset"))?;
                    sprite.SetOffset(target_off)?;
                }
                if slide != 0.
                    && !layer.offset_track.is_in_flight(now)
                    && layer.opacity_track.from == 0.
                    && layer.opacity_track.start >= now
                    && !matches!(
                        item.id,
                        ElementId::HeaderSettingsIcon
                            | ElementId::HeaderPinIcon
                            | ElementId::HeaderDate
                            | ElementId::HeaderClock
                            | ElementId::HeaderModeDot(_)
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
                        now,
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
                        start: now,
                        duration_ms: animate_ms,
                    };
                    CounterBank::inc(&counters.animation_starts);
                }
                if matches!(
                    item.id,
                    ElementId::MascotEye(_) | ElementId::VisualizerBar(_)
                ) {
                    let active = !ui.reduced_motion
                        && (!matches!(item.id, ElementId::VisualizerBar(_)) || ui.playing);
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
                    if !ui.reduced_motion
                        && matches!(item.id, ElementId::MascotEye(_))
                        && mood(ui) == Mood::Idle
                    {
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
                        if let ElementId::VisualizerBar(i) = item.id {
                            const WAVE_MS: [i64; 4] = [1450, 1720, 1320, 1580];
                            const WAVE_CURVES: [[(f32, f32); 5]; 4] = [
                                [
                                    (0.0, 0.30),
                                    (0.28, 0.96),
                                    (0.56, 0.38),
                                    (0.80, 0.76),
                                    (1.0, 0.30),
                                ],
                                [
                                    (0.0, 0.94),
                                    (0.26, 0.34),
                                    (0.54, 0.88),
                                    (0.78, 0.42),
                                    (1.0, 0.94),
                                ],
                                [
                                    (0.0, 0.34),
                                    (0.24, 0.86),
                                    (0.50, 0.30),
                                    (0.76, 1.00),
                                    (1.0, 0.34),
                                ],
                                [
                                    (0.0, 0.84),
                                    (0.30, 0.32),
                                    (0.60, 0.92),
                                    (0.82, 0.40),
                                    (1.0, 0.84),
                                ],
                            ];
                            let idx = (i as usize) % WAVE_MS.len();
                            span.duration = WAVE_MS[idx] * TICKS_PER_MS;
                            anim.SetDuration(span)?;
                            let smooth_ease = c.CreateCubicBezierEasingFunction(
                                Vector2 { x: 0.37, y: 0.0 },
                                Vector2 { x: 0.63, y: 1.0 },
                            )?;
                            for (t, y) in WAVE_CURVES[idx] {
                                anim.InsertKeyFrameWithEasingFunction(
                                    t,
                                    Vector3 { x: 1., y, z: 1. },
                                    &smooth_ease,
                                )?;
                            }
                        } else {
                            span.duration = 4800 * TICKS_PER_MS;
                            anim.SetDuration(span)?;
                            let frames = [(0., 1.), (0.95, 1.), (0.975, 0.12), (1., 1.)];
                            for (t, y) in frames {
                                anim.InsertKeyFrame(t, Vector3 { x: 1., y, z: 1. })?;
                            }
                        }
                        anim.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                        sprite.StartAnimation(&scale, &anim)?;
                    }
                }
            }
        }
        // Coordinated exit for secondary layers on animated collapse/mode switch,
        // and immediate hide on reduced-motion/snap or once an exit fade finishes.
        let mut exit_pulse = if self.layers.values().any(|l| {
            l.visible && l.exiting && l.pulse == Some(4) && l.exit_end.is_some_and(|e| now < e)
        }) {
            PulseState::Occupied
        } else {
            PulseState::Free
        };
        for (&id, layer) in &mut self.layers {
            if !active_ids.contains(&id) && layer.visible {
                if layer.loop_active {
                    layer.sprite.StopAnimation(&HSTRING::from("Scale"))?;
                    layer.sprite.StopAnimation(&HSTRING::from("AnchorPoint"))?;
                    layer.loop_active = false;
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
                    || (layer.exiting && layer.exit_end.is_none_or(|e| now >= e))
                {
                    if layer.pulse.is_none() {
                        let _ = layer.sprite.StopAnimation(&self.reveals.opacity);
                    }
                    layer.sprite.SetIsVisible(false)?;
                    layer.visible = false;
                    layer.exiting = false;
                    layer.exit_end = None;
                    layer.opacity_track = ScalarTrack::static_at(0.0, now);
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
                    let live_op = layer.opacity_track.sample(now);
                    if live_op <= 0. {
                        if layer.pulse.is_none() {
                            let _ = layer.sprite.StopAnimation(&self.reveals.opacity);
                        }
                        layer.sprite.SetIsVisible(false)?;
                        layer.visible = false;
                        layer.exiting = false;
                        layer.exit_end = None;
                        layer.opacity_track = ScalarTrack::static_at(0.0, now);
                        CounterBank::inc(&counters.layer_hides);
                    } else {
                        let anim_t0 = Instant::now();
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
                            now,
                            exit_ms,
                            counters,
                        )?;
                        CounterBank::add(
                            &counters.stage_anim_submit_us,
                            anim_t0.elapsed().as_micros() as u64,
                        );
                        layer.exiting = true;
                        layer.exit_end = Some(now + std::time::Duration::from_millis(exit_ms));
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
                radius,
            } => {
                if let Some(cov) = image.as_ref().filter(|cv| cv.is_valid()) {
                    // Cache by image and normalized corner radius. Use a square crop just
                    // large enough for the expanded cover, including when compact appears first.
                    let side = (108. * dpi).ceil().min(cov.w.min(cov.h) as f32).max(1.);
                    let r = side * radius * dpi / px_dim.0.max(1) as f32;
                    let key = {
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::DefaultHasher::new();
                        (cov.hash, side.to_bits(), r.to_bits()).hash(&mut h);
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
                    upload_rgba_cover_surface(&surface, cov, d2d_factory, side, r, counters)?;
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
                let key = ink.surface_cache_key(px_dim, dpi).expect("cover cache key");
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
                        super::capture::paint_cover_bitmap_dc(
                            dc,
                            d2d_factory,
                            ox,
                            oy,
                            w,
                            h,
                            &super::components::procedural_cover(*seed, *accent),
                            r,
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
                            for (pos, alpha) in [(0., 255), (1. - fade / w, 255), (1., 0)] {
                                mask.ColorStops()?.Append(
                                    &c.CreateColorGradientStopWithOffsetAndColor(
                                        pos,
                                        Color {
                                            A: alpha,
                                            R: 255,
                                            G: 255,
                                            B: 255,
                                        },
                                    )?,
                                )?;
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
                            brush.StartAnimation(&HSTRING::from("Offset"), &scroll)?;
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
    use std::time::Duration;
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
        let start = Instant::now();
        let fade = ScalarTrack {
            from: 0.,
            to: 1.,
            start,
            duration_ms: 144,
        };
        assert!((fade.sample(start + Duration::from_millis(72)) - 0.75).abs() < 0.0001);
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
        let t = Instant::now();
        let p = Path::new(Motion::default(), [10., 36.], [100., 18.], None, t);
        let next = Path::new(
            Motion::default(),
            p.at(73),
            [10., 36.],
            Some((p, t)),
            t + Duration::from_millis(73),
        );
        for i in 0..2 {
            assert_eq!(p.0[i].eval_at(73), next.0[i].eval_at(0));
        }
    }

    #[test]
    fn vec3_track_samples_mid_flight_for_continuous_reversal() {
        let t0 = Instant::now() - Duration::from_millis(100);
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
            start: t0,
            duration_ms: 240,
        };
        let now = Instant::now();
        assert!(tr.is_in_flight(now));
        let mid = tr.sample(now);
        assert!(mid.x > 10.0 && mid.x < 195.0, "mid.x={}", mid.x);
        assert!(mid.y > 5.0 && mid.y < 98.0, "mid.y={}", mid.y);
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
}
