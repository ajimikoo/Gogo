//! Retained GPU-driven island shell geometry using `ShapeVisual`,
//! `CompositionRoundedRectangleGeometry`, DPI-cached concave shoulder surfaces,
//! and persistent `ExpressionAnimation`s bound to a shared `CompositionPropertySet`.
//!
//! Normal expansion, collapse, and reversal perform **zero** Direct2D shell
//! `BeginDraw`/`EndDraw` calls and **zero** geometry recreations.
//! All shoulder rasterization uses the centralized RAII `D2dDrawGuard`.

use super::counters::CounterBank;
use super::d2d::with_surface_dc;
use crate::core::{
    model::SurfaceSkin,
    motion::{SpringScalar, CRITICAL, ELASTIC},
};
use std::time::Instant;
use windows::{
    core::{Result, HSTRING},
    Foundation::Size,
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Win32::Graphics::Direct2D::{Common::*, *},
    UI::{Color, Composition::*},
};
use windows_numerics::Vector2;

const TICKS_PER_MS: i64 = 10_000;

fn eval_cubic_bezier(u: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let x_target = u.clamp(0.0, 1.0);
    if x_target <= 0.0 {
        return 0.0;
    }
    if x_target >= 1.0 {
        return 1.0;
    }
    let mut t = x_target;
    for _ in 0..6 {
        let mt = 1.0 - t;
        let bx = 3.0 * mt * mt * t * x1 + 3.0 * mt * t * t * x2 + t * t * t;
        let dbx = 3.0 * mt * mt * x1 + 6.0 * mt * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2);
        if dbx.abs() < 1e-5 {
            break;
        }
        t = (t - (bx - x_target) / dbx).clamp(0.0, 1.0);
    }
    let mt = 1.0 - t;
    (3.0 * mt * mt * t * y1 + 3.0 * mt * t * t * y2 + t * t * t).clamp(0.0, 1.0)
}

/// Restrained Apple-inspired cubic-bezier(0.22, 1.0, 0.36, 1.0) evaluator
/// for analytical mid-flight retargeting (matches `CreateCubicBezierEasingFunction`).
pub(super) fn eval_ease_out(u: f32) -> f32 {
    eval_cubic_bezier(u, 0.22, 1.0, 0.36, 1.0)
}

pub(super) const SETTLE_MS: u64 = 650;
pub(super) fn spring_progress(u: f32, critical: bool) -> f32 {
    if u >= 1. {
        return 1.;
    }
    let tuning = if critical { CRITICAL } else { ELASTIC };
    let mut spring = SpringScalar::default();
    spring.set_target(0, 1., tuning, false, false);
    spring.position((u * SETTLE_MS as f32).round() as u64)
}
pub(super) fn surface_color(skin: SurfaceSkin) -> super::d2d::Rgba {
    match skin {
        SurfaceSkin::AppleOled => (0, 0, 0, 255),
        SurfaceSkin::WarmPaper => (247, 246, 242, 255),
        SurfaceSkin::FrostedGlass => (20, 22, 28, 218),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ShellTarget {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
    pub s: f32,
    pub notch: f32,
    pub expand: f32,
}

impl ShellTarget {
    pub(super) fn approx_eq(self, other: Self) -> bool {
        (self.x - other.x).abs() < 0.25
            && (self.y - other.y).abs() < 0.25
            && (self.w - other.w).abs() < 0.25
            && (self.h - other.h).abs() < 0.25
            && (self.r - other.r).abs() < 0.25
            && (self.s - other.s).abs() < 0.25
            && (self.notch - other.notch).abs() < 0.01
            && (self.expand - other.expand).abs() < 0.01
    }

    pub(super) fn lerp(a: Self, b: Self, k: f32) -> Self {
        let l = |u: f32, v: f32| u + (v - u) * k;
        Self {
            x: l(a.x, b.x),
            y: l(a.y, b.y),
            w: l(a.w, b.w),
            h: l(a.h, b.h),
            r: l(a.r, b.r),
            s: l(a.s, b.s),
            notch: b.notch,
            expand: l(a.expand, b.expand),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ShellAnimTrack {
    from: ShellTarget,
    to: ShellTarget,
    start: Instant,
    duration_ms: u64,
    critical: bool,
}

impl ShellAnimTrack {
    fn sample(&self, now: Instant) -> ShellTarget {
        if self.duration_ms == 0 {
            return self.to;
        }
        let elapsed_ms = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0;
        let u = elapsed_ms / self.duration_ms as f32;
        let mut sample = ShellTarget::lerp(self.from, self.to, spring_progress(u, self.critical));
        if !self.critical {
            let width = ShellTarget::lerp(self.from, self.to, spring_progress(u * 1.04, false));
            sample.w = width.w;
            sample.x = width.x;
        }
        sample
    }

    fn is_done(&self, now: Instant) -> bool {
        self.duration_ms == 0
            || now.saturating_duration_since(self.start).as_millis() as u64 >= self.duration_ms
    }
}

/// Retained GPU-composited shell: 1 `ShapeVisual` body + 2 DPI-cached concave shoulder sprites,
/// all bound via persistent `ExpressionAnimation`s to `props`.
pub(super) struct RetainedShell {
    tween: ScalarKeyFrameAnimation,
    critical_tween: ScalarKeyFrameAnimation,
    progress: HSTRING,
    pub(super) props: CompositionPropertySet,
    pub(super) body_visual: ShapeVisual,
    pub(super) body_geom: CompositionRoundedRectangleGeometry,
    pub(super) body_brush: CompositionColorBrush,
    pub(super) left_shoulder: SpriteVisual,
    pub(super) right_shoulder: SpriteVisual,
    pub(super) content_clip: InsetClip,
    shoulder_surfaces: Option<(CompositionDrawingSurface, CompositionDrawingSurface)>,
    shoulder_cache_key: Option<(u32, SurfaceSkin)>,
    body_shape: CompositionSpriteShape,
    smart_peek_visual: bool,
    track: Option<ShellAnimTrack>,
    current_target: Option<ShellTarget>,
}

impl RetainedShell {
    pub(super) fn new(c: &Compositor, counters: &CounterBank) -> Result<Self> {
        let props = c.CreatePropertySet()?;
        for (name, val) in [
            ("X", 0.0f32),
            ("Y", 0.0),
            ("W", 120.0),
            ("H", 30.0),
            ("R", 11.0),
            ("S", 10.0),
            ("Notch", 1.0),
            ("WidthProgress", 1.),
            ("Progress", 1.0),
            ("FromX", 0.),
            ("FromY", 0.),
            ("FromW", 120.),
            ("FromH", 30.),
            ("FromR", 11.),
            ("FromS", 10.),
            ("CanvasW", 480.0),
            ("CanvasH", 272.0),
        ] {
            props.InsertScalar(&HSTRING::from(name), val)?;
        }

        let body_geom = c.CreateRoundedRectangleGeometry()?;
        let body_brush = c.CreateColorBrushWithColor(Color {
            A: 255,
            R: 3,
            G: 3,
            B: 5,
        })?;
        let body_shape = c.CreateSpriteShapeWithGeometry(&body_geom)?;
        body_shape.SetFillBrush(&body_brush)?;
        body_shape.SetStrokeBrush(&c.CreateColorBrushWithColor(Color {
            A: 31,
            R: 255,
            G: 255,
            B: 255,
        })?)?;
        body_shape.SetStrokeThickness(0.)?;
        let body_visual = c.CreateShapeVisual()?;
        body_visual.Shapes()?.Append(&body_shape)?;

        let left_shoulder = c.CreateSpriteVisual()?;
        let right_shoulder = c.CreateSpriteVisual()?;
        let content_clip = c.CreateInsetClip()?;

        CounterBank::inc(&counters.geometry_recreations);

        CounterBank::add(&counters.animation_creations, 2);
        let linear = c.CreateLinearEasingFunction()?;
        let curve = |critical| -> Result<ScalarKeyFrameAnimation> {
            let tween = c.CreateScalarKeyFrameAnimation()?;
            for i in 0..=80 {
                let u = i as f32 / 80.;
                tween.InsertKeyFrameWithEasingFunction(u, spring_progress(u, critical), &linear)?;
            }
            Ok(tween)
        };
        let tween = curve(false)?;
        let critical_tween = curve(true)?;
        let shell = Self {
            tween,
            critical_tween,
            progress: HSTRING::from("Progress"),
            props,
            body_visual,
            body_geom,
            body_brush,
            left_shoulder,
            right_shoulder,
            content_clip,
            shoulder_surfaces: None,
            shoulder_cache_key: None,
            body_shape,
            smart_peek_visual: false,
            track: None,
            current_target: None,
        };
        shell.bind_expressions(c, counters)?;
        Ok(shell)
    }

    fn bind_expressions(&self, c: &Compositor, counters: &CounterBank) -> Result<()> {
        let bind = |expr_str: &str| -> Result<ExpressionAnimation> {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(expr_str))?;
            e.SetReferenceParameter(&HSTRING::from("m"), &self.props)?;
            CounterBank::inc(&counters.animation_creations);
            Ok(e)
        };

        // Central body: for Notch, extend upward by -R so top edge is clipped flat at y=0
        // while bottom corners retain dynamic GPU-antialiased radius R.
        self.body_geom.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector2(Lerp(m.FromX,m.X,m.WidthProgress), m.Notch > 0.5 ? -Lerp(m.FromR,m.R,m.Progress) : Lerp(m.FromY,m.Y,m.Progress))")?,
        )?;
        self.body_geom.StartAnimation(
            &HSTRING::from("Size"),
            &bind("Vector2(Lerp(m.FromW,m.W,m.WidthProgress), m.Notch > 0.5 ? Lerp(m.FromH,m.H,m.Progress) + Lerp(m.FromR,m.R,m.Progress) : Lerp(m.FromH,m.H,m.Progress))")?,
        )?;
        self.body_geom.StartAnimation(
            &HSTRING::from("CornerRadius"),
            &bind("Vector2(Lerp(m.FromR,m.R,m.Progress), Lerp(m.FromR,m.R,m.Progress))")?,
        )?;

        // Concave shoulders: anchored flush against top-left and top-right of Notch body
        // with 0.5px opaque overlap to guarantee zero hairline seams at any DPI.
        self.left_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(Lerp(m.FromX,m.X,m.WidthProgress) - Lerp(m.FromS,m.S,m.Progress) + 0.5, 0.0, 0.0)")?,
        )?;
        self.left_shoulder.StartAnimation(
            &HSTRING::from("Size"),
            &bind("Vector2(Lerp(m.FromS,m.S,m.Progress), Lerp(m.FromS,m.S,m.Progress))")?,
        )?;
        self.left_shoulder.StartAnimation(
            &HSTRING::from("Opacity"),
            &bind("m.Notch > 0.5 && Lerp(m.FromS,m.S,m.Progress) > 0.5 ? 1.0 : 0.0")?,
        )?;

        self.right_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(Lerp(m.FromX,m.X,m.WidthProgress) + Lerp(m.FromW,m.W,m.WidthProgress) - 0.5, 0.0, 0.0)")?,
        )?;
        self.right_shoulder.StartAnimation(
            &HSTRING::from("Size"),
            &bind("Vector2(Lerp(m.FromS,m.S,m.Progress), Lerp(m.FromS,m.S,m.Progress))")?,
        )?;
        self.right_shoulder.StartAnimation(
            &HSTRING::from("Opacity"),
            &bind("m.Notch > 0.5 && Lerp(m.FromS,m.S,m.Progress) > 0.5 ? 1.0 : 0.0")?,
        )?;

        // Content clip follows the animated shell bounds continuously on the GPU.
        self.content_clip.StartAnimation(
            &HSTRING::from("LeftInset"),
            &bind("Max(0.0, Lerp(m.FromX,m.X,m.WidthProgress))")?,
        )?;
        self.content_clip.StartAnimation(
            &HSTRING::from("RightInset"),
            &bind("Max(0.0, m.CanvasW - (Lerp(m.FromX,m.X,m.WidthProgress) + Lerp(m.FromW,m.W,m.WidthProgress)))")?,
        )?;
        self.content_clip.StartAnimation(
            &HSTRING::from("TopInset"),
            &bind("Max(0.0, Lerp(m.FromY,m.Y,m.Progress))")?,
        )?;
        self.content_clip.StartAnimation(
            &HSTRING::from("BottomInset"),
            &bind("Max(0.0, m.CanvasH - (Lerp(m.FromY,m.Y,m.Progress) + Lerp(m.FromH,m.H,m.Progress)))")?,
        )?;

        Ok(())
    }

    pub(super) fn set_canvas_size(
        &self,
        w_px: f32,
        h_px: f32,
        counters: &CounterBank,
    ) -> Result<()> {
        self.body_visual.SetSize(Vector2 { x: w_px, y: h_px })?;
        self.props.InsertScalar(&HSTRING::from("CanvasW"), w_px)?;
        self.props.InsertScalar(&HSTRING::from("CanvasH"), h_px)?;
        CounterBank::inc(&counters.property_updates);
        Ok(())
    }

    /// Rasterizes the two concave quarter-arc shoulder masks **once per DPI/theme**.
    /// Never called during normal expansion, collapse, or reversal.
    pub(super) fn ensure_shoulder_surfaces(
        &mut self,
        c: &Compositor,
        graphics: &CompositionGraphicsDevice,
        d2d_factory: &ID2D1Factory1,
        dpi: f32,
        skin: SurfaceSkin,
        counters: &CounterBank,
    ) -> Result<()> {
        let dpi_key = (dpi * 100.0).round() as u32;
        if self.shoulder_cache_key == Some((dpi_key, skin)) && self.shoulder_surfaces.is_some() {
            return Ok(());
        }

        let (r, g, b, a) = surface_color(skin);
        self.body_brush.SetColor(Color {
            A: a,
            R: r,
            G: g,
            B: b,
        })?;
        self.body_shape
            .SetStrokeThickness(if skin == SurfaceSkin::FrostedGlass {
                0.75
            } else {
                0.
            })?;
        let dim = (32.0 * dpi).round().clamp(32.0, 128.0);
        let left = build_shoulder_surface(graphics, d2d_factory, dim, true, skin, counters)?;
        let right = build_shoulder_surface(graphics, d2d_factory, dim, false, skin, counters)?;

        let lb = c.CreateSurfaceBrushWithSurface(&left)?;
        lb.SetStretch(CompositionStretch::Fill)?;
        lb.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        self.left_shoulder.SetBrush(&lb)?;

        let rb = c.CreateSurfaceBrushWithSurface(&right)?;
        rb.SetStretch(CompositionStretch::Fill)?;
        rb.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        self.right_shoulder.SetBrush(&rb)?;

        self.shoulder_surfaces = Some((left, right));
        self.shoulder_cache_key = Some((dpi_key, skin));
        Ok(())
    }

    pub(super) fn set_smart_peek_visual(
        &mut self,
        c: &Compositor,
        active: bool,
        skin: SurfaceSkin,
        duration_ms: u64,
    ) -> Result<()> {
        let opacity_prop = HSTRING::from("Opacity");
        if active {
            self.body_brush.SetColor(Color {
                A: 255,
                R: 210,
                G: 210,
                B: 218,
            })?;
            self.body_shape.SetStrokeThickness(0.0)?;
            self.body_visual.StopAnimation(&opacity_prop)?;
            if duration_ms > 0 && !self.smart_peek_visual {
                let anim = c.CreateScalarKeyFrameAnimation()?;
                anim.InsertKeyFrame(0.0, 0.85)?;
                anim.InsertKeyFrame(1.0, 0.42)?;
                let mut span = anim.Duration()?;
                span.duration = duration_ms as i64 * TICKS_PER_MS;
                anim.SetDuration(span)?;
                self.body_visual.StartAnimation(&opacity_prop, &anim)?;
            } else {
                self.body_visual.SetOpacity(0.42)?;
            }
            self.smart_peek_visual = true;
        } else if self.smart_peek_visual {
            let (r, g, b, a) = surface_color(skin);
            self.body_brush.SetColor(Color {
                A: a,
                R: r,
                G: g,
                B: b,
            })?;
            self.body_shape
                .SetStrokeThickness(if skin == SurfaceSkin::FrostedGlass {
                    0.75
                } else {
                    0.0
                })?;
            self.body_visual.StopAnimation(&opacity_prop)?;
            if duration_ms > 0 {
                let anim = c.CreateScalarKeyFrameAnimation()?;
                anim.InsertKeyFrame(0.0, 0.42)?;
                anim.InsertKeyFrame(1.0, 1.0)?;
                let mut span = anim.Duration()?;
                span.duration = (duration_ms.min(180)) as i64 * TICKS_PER_MS;
                anim.SetDuration(span)?;
                self.body_visual.StartAnimation(&opacity_prop, &anim)?;
            } else {
                self.body_visual.SetOpacity(1.0)?;
            }
            self.smart_peek_visual = false;
        }
        Ok(())
    }

    pub(super) fn invalidate_surfaces(&mut self) {
        self.shoulder_surfaces = None;
        self.shoulder_cache_key = None;
        self.smart_peek_visual = false;
    }

    /// Submits a one-shot compositor animation from the current live state to `target`.
    /// When `duration_ms == 0` (initial snap or reduced motion), writes scalars immediately.
    pub(super) fn animate_to(
        &mut self,
        target: ShellTarget,
        critical: bool,
        duration_ms: u64,
        counters: &CounterBank,
    ) -> Result<bool> {
        let t0 = Instant::now();
        if self.current_target.is_some_and(|t| t.approx_eq(target))
            && (duration_ms > 0 || !self.is_animating())
        {
            return Ok(false);
        }
        let now = Instant::now();
        let was_in_flight = self.track.as_ref().is_some_and(|tr| !tr.is_done(now));
        let from = self
            .track
            .as_ref()
            .map(|tr| tr.sample(now))
            .or(self.current_target)
            .unwrap_or(target);

        if was_in_flight && duration_ms > 0 {
            CounterBank::inc(&counters.reversal_retargets);
        }

        self.props
            .InsertScalar(&HSTRING::from("Notch"), target.notch)?;
        CounterBank::inc(&counters.property_updates);

        // One compositor clock coordinates all geometry and the content clip.
        let duration_ms = if from.approx_eq(target) {
            0
        } else {
            duration_ms
        };
        let width_progress = HSTRING::from("WidthProgress");
        self.props.StopAnimation(&width_progress)?;
        self.props.InsertScalar(&width_progress, 1.)?;
        self.props.StopAnimation(&self.progress)?;
        for (name, origin, a, b) in [
            ("X", "FromX", from.x, target.x),
            ("Y", "FromY", from.y, target.y),
            ("W", "FromW", from.w, target.w),
            ("H", "FromH", from.h, target.h),
            ("R", "FromR", from.r, target.r),
            ("S", "FromS", from.s, target.s),
        ] {
            if duration_ms > 0 {
                self.props.InsertScalar(&HSTRING::from(origin), a)?;
            }
            self.props.InsertScalar(&HSTRING::from(name), b)?;
        }
        self.props.InsertScalar(&self.progress, 1.)?;
        if duration_ms > 0 {
            let active_tween = if critical {
                &self.critical_tween
            } else {
                &self.tween
            };
            let mut span = active_tween.Duration()?;
            span.duration = duration_ms as i64 * TICKS_PER_MS;
            active_tween.SetDuration(span)?;
            self.props.StartAnimation(&self.progress, active_tween)?;
            if !critical {
                span.duration = (span.duration as f64 / 1.04) as i64;
                active_tween.SetDuration(span)?;
            }
            self.props.StartAnimation(&width_progress, active_tween)?;
            CounterBank::inc(&counters.animation_starts);
        }
        CounterBank::inc(&counters.property_updates);
        self.track = Some(ShellAnimTrack {
            from,
            to: target,
            start: now,
            duration_ms,
            critical,
        });
        self.current_target = Some(target);
        CounterBank::add(&counters.stage_shell_us, t0.elapsed().as_micros() as u64);
        Ok(true)
    }

    pub(super) fn is_animating(&self) -> bool {
        self.track
            .as_ref()
            .is_some_and(|t| !t.is_done(Instant::now()))
    }

    /// Predicted live shell geometry from the analytical cubic-bezier track.
    pub(super) fn current_live(&self) -> Option<ShellTarget> {
        self.track.as_ref().map(|t| t.sample(Instant::now()))
    }

    /// Last submitted destination target sent to `CompositionPropertySet`.
    pub(super) fn current_target(&self) -> Option<ShellTarget> {
        self.current_target
    }
}

fn build_shoulder_surface(
    graphics: &CompositionGraphicsDevice,
    factory: &ID2D1Factory1,
    dim: f32,
    is_left: bool,
    skin: SurfaceSkin,
    counters: &CounterBank,
) -> Result<CompositionDrawingSurface> {
    let surface = graphics.CreateDrawingSurface(
        Size {
            Width: dim,
            Height: dim,
        },
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        DirectXAlphaMode::Premultiplied,
    )?;
    CounterBank::inc(&counters.surface_creations);
    CounterBank::inc(&counters.shell_raster_ops);

    with_surface_dc(&surface, counters, |dc, ox, oy| unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.Clear(None);
        let color = super::d2d::d2d_color(surface_color(skin));
        let brush = dc.CreateSolidColorBrush(&color, None)?;
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        if is_left {
            sink.BeginFigure(Vector2 { x: ox, y: oy }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(Vector2 { x: ox + dim, y: oy });
            sink.AddLine(Vector2 {
                x: ox + dim,
                y: oy + dim,
            });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { x: ox, y: oy },
                size: D2D_SIZE_F {
                    width: dim,
                    height: dim,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        } else {
            sink.BeginFigure(Vector2 { x: ox, y: oy }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(Vector2 { x: ox + dim, y: oy });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { x: ox, y: oy + dim },
                size: D2D_SIZE_F {
                    width: dim,
                    height: dim,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(Vector2 { x: ox, y: oy });
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        dc.FillGeometry(&path, &brush, None);
        Ok(())
    })?;
    Ok(surface)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_is_monotonic_and_bounded() {
        assert_eq!(eval_ease_out(0.0), 0.0);
        assert_eq!(eval_ease_out(1.0), 1.0);
        let mut prev = 0.0f32;
        for i in 1..=20 {
            let v = eval_ease_out(i as f32 / 20.0);
            assert!(v >= prev && v <= 1.0);
            prev = v;
        }
    }

    #[test]
    fn shell_target_lerp_preserves_mid_flight_continuity() {
        let a = ShellTarget {
            x: 100.0,
            y: 0.0,
            w: 192.0,
            h: 30.0,
            r: 11.0,
            s: 10.0,
            notch: 1.0,
            expand: 0.0,
        };
        let b = ShellTarget {
            x: 0.0,
            y: 0.0,
            w: 392.0,
            h: 182.0,
            r: 28.0,
            s: 16.0,
            notch: 1.0,
            expand: 1.0,
        };
        let mid = ShellTarget::lerp(a, b, 0.5);
        assert!((mid.w - 292.0).abs() < 0.01);
        assert!((mid.h - 106.0).abs() < 0.01);
        assert!((mid.r - 19.5).abs() < 0.01);
        assert!((mid.s - 13.0).abs() < 0.01);
    }

    #[test]
    fn critical_is_monotone_and_elastic_overshoots() {
        let mut prev = 0.;
        for i in 0..=100 {
            let v = spring_progress(i as f32 / 100., true);
            assert!(v >= prev && v <= 1.);
            prev = v;
        }
        assert!(spring_progress(0.38, false) > 1.05);
    }
}
