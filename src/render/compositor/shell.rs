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
    layout::StateMetricsDip, model::OverlayShape, model::SurfaceSkin, motion::ShellMotionModel,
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
pub(super) fn spring_progress(u: f32) -> f32 {
    if u >= 1. {
        return 1.;
    }
    let x = u * 8.5;
    1. - (1. + x) * (-x).exp()
}
pub(super) fn surface_color(skin: SurfaceSkin) -> super::d2d::Rgba {
    match skin {
        SurfaceSkin::AppleOled => (0, 0, 0, 255),
        SurfaceSkin::WarmPaper => (245, 243, 238, 255),
        SurfaceSkin::FrostedGlass => (20, 21, 26, 204),
        SurfaceSkin::FrostLight => (245, 245, 247, 209),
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

struct ShellAnimTrack {
    motion: ShellMotionModel,
    to: ShellTarget,
    start: Instant,
    duration_ms: u64,
}
impl ShellTarget {
    fn metrics(self) -> StateMetricsDip {
        StateMetricsDip {
            width: self.w,
            height: self.h,
            corner_radius: self.r,
            shoulder: self.s,
            top_gap: self.y,
        }
    }
}
impl ShellAnimTrack {
    fn at(&self, ms: u64) -> ShellTarget {
        if ms >= self.duration_ms {
            return self.to;
        }
        let m = self.motion.sample(ms);
        ShellTarget {
            x: self.to.x + (self.to.w - m.width) / 2.,
            y: m.top_gap,
            w: m.width,
            h: m.height,
            r: m.corner_radius,
            s: m.shoulder,
            ..self.to
        }
    }
    fn sample(&self, now: Instant) -> ShellTarget {
        self.at(now.saturating_duration_since(self.start).as_millis() as u64)
    }
    fn is_done(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start).as_millis() as u64 >= self.duration_ms
    }
}
/// Retained GPU-composited shell: 1 `ShapeVisual` body + 2 DPI-cached concave shoulder sprites,
/// all bound via persistent `ExpressionAnimation`s to `props`.
pub(super) struct RetainedShell {
    linear: LinearEasingFunction,
    epoch: Instant,
    pub(super) props: CompositionPropertySet,
    pub(super) notch_body: SpriteVisual,
    pub(super) body_visual: ShapeVisual,
    pub(super) body_geom: CompositionRoundedRectangleGeometry,
    pub(super) body_brush: CompositionColorBrush,
    body_stroke_brush: CompositionColorBrush,
    pub(super) left_shoulder: SpriteVisual,
    pub(super) right_shoulder: SpriteVisual,
    pub(super) content_clip: InsetClip,
    shoulder_surfaces: Option<(CompositionDrawingSurface, CompositionDrawingSurface)>,
    shoulder_cache_key: Option<(u32, SurfaceSkin)>,
    body_shape: CompositionSpriteShape,
    current_stroke: Option<((u8, u8, u8, u8), u32)>,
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
        let body_stroke_brush = c.CreateColorBrushWithColor(Color {
            A: 38,
            R: 255,
            G: 255,
            B: 255,
        })?;
        let body_shape = c.CreateSpriteShapeWithGeometry(&body_geom)?;
        body_shape.SetFillBrush(&body_brush)?;
        body_shape.SetStrokeBrush(&body_stroke_brush)?;
        body_shape.SetStrokeThickness(0.)?;
        let body_visual = c.CreateShapeVisual()?;
        body_visual.Shapes()?.Append(&body_shape)?;

        let left_shoulder = c.CreateSpriteVisual()?;
        let right_shoulder = c.CreateSpriteVisual()?;
        let content_clip = c.CreateInsetClip()?;

        CounterBank::inc(&counters.geometry_recreations);

        let shell = Self {
            linear: c.CreateLinearEasingFunction()?,
            epoch: Instant::now(),
            props,
            notch_body: c.CreateSpriteVisual()?,
            body_visual,
            body_geom,
            body_brush,
            body_stroke_brush,
            left_shoulder,
            right_shoulder,
            content_clip,
            shoulder_surfaces: None,
            shoulder_cache_key: None,
            body_shape,
            current_stroke: None,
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

        // The capsule remains circular. The notch uses a cached split cubic path.
        self.body_visual
            .StartAnimation(&HSTRING::from("Opacity"), &bind("1.0 - m.Notch")?)?;
        self.body_geom
            .StartAnimation(&HSTRING::from("Offset"), &bind("Vector2(m.X,m.Y)")?)?;
        self.body_geom
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.W,m.H)")?)?;
        self.body_geom
            .StartAnimation(&HSTRING::from("CornerRadius"), &bind("Vector2(m.R,m.R)")?)?;
        self.notch_body
            .StartAnimation(&HSTRING::from("Opacity"), &bind("m.Notch")?)?;
        self.notch_body
            .StartAnimation(&HSTRING::from("Offset"), &bind("Vector3(m.X,0.0,0.0)")?)?;
        // Inverse size keeps the outer bounds unchanged as the corner tiles scale.
        let extent = "Max(1.0,Min(1.35*m.R,Min(0.5*m.W,m.H-m.S)))";
        self.notch_body.StartAnimation(
            &HSTRING::from("Size"),
            &bind(&format!("Vector2(m.W,m.H)*(64.0/{extent})"))?,
        )?;
        self.notch_body.StartAnimation(
            &HSTRING::from("Scale"),
            &bind(&format!("Vector3({extent}/64.0,{extent}/64.0,1.0)"))?,
        )?;
        // Concave shoulders: anchored flush against top-left and top-right of Notch body
        // with 0.5px opaque overlap to guarantee zero hairline seams at any DPI.
        self.left_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(m.X - m.S + 0.5, 0.0, 0.0)")?,
        )?;
        self.left_shoulder
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.S, m.S)")?)?;
        self.left_shoulder.StartAnimation(
            &HSTRING::from("Opacity"),
            &bind("m.Notch > 0.5 && m.S > 0.5 ? 1.0 : 0.0")?,
        )?;

        self.right_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(m.X + m.W - 0.5, 0.0, 0.0)")?,
        )?;
        self.right_shoulder
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.S, m.S)")?)?;
        self.right_shoulder.StartAnimation(
            &HSTRING::from("Opacity"),
            &bind("m.Notch > 0.5 && m.S > 0.5 ? 1.0 : 0.0")?,
        )?;

        // Content clip follows the animated shell bounds continuously on the GPU.
        self.content_clip
            .StartAnimation(&HSTRING::from("LeftInset"), &bind("Max(0.0, m.X)")?)?;
        self.content_clip.StartAnimation(
            &HSTRING::from("RightInset"),
            &bind("Max(0.0, m.CanvasW - (m.X + m.W))")?,
        )?;
        self.content_clip
            .StartAnimation(&HSTRING::from("TopInset"), &bind("Max(0.0, m.Y)")?)?;
        self.content_clip.StartAnimation(
            &HSTRING::from("BottomInset"),
            &bind("Max(0.0, m.CanvasH - (m.Y + m.H))")?,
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
        // Invalidate cached key-line stroke so `set_key_line` re-applies for the new skin.
        self.current_stroke = None;
        let dim = (32.0 * dpi).round().clamp(32.0, 128.0);
        let surface = graphics.CreateDrawingSurface(
            Size {
                Width: 132.,
                Height: 68.,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        CounterBank::inc(&counters.surface_creations);
        CounterBank::inc(&counters.shell_raster_ops);
        with_surface_dc(&surface, counters, |dc, ox, oy| unsafe {
            dc.SetDpi(96., 96.);
            dc.Clear(None);
            let path = d2d_factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let pt = |x: f32, y: f32| Vector2 {
                x: ox + x,
                y: oy + y,
            };
            sink.BeginFigure(pt(0., 0.), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(0., 4.));
            for side in [false, true] {
                if side {
                    sink.AddLine(pt(68., 68.));
                }
                let map = |(x, y): (f32, f32)| {
                    if side {
                        pt(68. + 64. * x, 68. - 64. * y)
                    } else {
                        pt(64. * y, 4. + 64. * x)
                    }
                };
                for [a, b, c] in crate::core::layout::CORNER {
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: map(a),
                        point2: map(b),
                        point3: map(c),
                    });
                }
            }
            sink.AddLine(pt(132., 0.));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            let brush =
                dc.CreateSolidColorBrush(&super::d2d::d2d_color(surface_color(skin)), None)?;
            dc.FillGeometry(&path, &brush, None);
            Ok(())
        })?;
        let grid = c.CreateNineGridBrush()?;
        let source = c.CreateSurfaceBrushWithSurface(&surface)?;
        source.SetStretch(CompositionStretch::Fill)?;
        grid.SetSource(&source)?;
        grid.SetInsetsWithValues(64., 0., 64., 64.)?;
        self.notch_body.SetBrush(&grid)?;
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

    pub(super) fn set_key_line(
        &mut self,
        skin: SurfaceSkin,
        accent: Option<(u8, u8, u8)>,
        smart_peek: bool,
    ) -> Result<()> {
        let (rgba, thickness) = key_line_style(skin, accent, smart_peek);
        let key = (rgba, (thickness * 100.0).round() as u32);
        if self.current_stroke == Some(key) {
            return Ok(());
        }
        let (r, g, b, a) = rgba;
        self.body_stroke_brush.SetColor(Color {
            A: a,
            R: r,
            G: g,
            B: b,
        })?;
        self.body_shape.SetStrokeThickness(thickness)?;
        self.current_stroke = Some(key);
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
            self.current_stroke = Some(((0, 0, 0, 0), 0));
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
            self.current_stroke = None;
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
                let visibility =
                    c.CreateExpressionAnimationWithExpression(&HSTRING::from("1.0 - m.Notch"))?;
                visibility.SetReferenceParameter(&HSTRING::from("m"), &self.props)?;
                self.body_visual
                    .StartAnimation(&opacity_prop, &visibility)?;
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
        rate: Option<f64>,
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

        // Sample the same analytical model used by hit testing. Only the compositor
        // interpolates between submission and the next change of destination.
        let duration_ms = if from.approx_eq(target) {
            0
        } else {
            duration_ms
        };
        let mut motion = self.track.take().map(|t| t.motion).unwrap_or_default();
        let shape = if target.notch > 0.5 {
            OverlayShape::Notch
        } else {
            OverlayShape::Capsule
        };
        let start = now.saturating_duration_since(self.epoch).as_millis() as u64;
        if duration_ms == 0 {
            motion.snap_to(&target.metrics(), shape, true, start);
        } else {
            if let Some(rate) = rate {
                motion.set_next_rate(rate);
            }
            motion.retarget(
                &target.metrics(),
                shape,
                true,
                target.expand > from.expand,
                target.expand < from.expand,
                false,
                false,
                start,
            );
        }
        let track = ShellAnimTrack {
            motion,
            to: target,
            start: self.epoch,
            duration_ms: start + duration_ms,
        };
        let values = |s: ShellTarget| [s.x, s.y, s.w, s.h, s.r, s.s];
        for (i, name) in ["X", "Y", "W", "H", "R", "S"].into_iter().enumerate() {
            let key = HSTRING::from(name);
            self.props.StopAnimation(&key)?;
            self.props.InsertScalar(&key, values(target)[i])?;
            if duration_ms == 0
                || (values(from)[i] - values(target)[i]).abs() < 0.001 && !was_in_flight
            {
                continue;
            }
            let tween = self.props.Compositor()?.CreateScalarKeyFrameAnimation()?;
            CounterBank::inc(&counters.animation_creations);
            let mut span = tween.Duration()?;
            span.duration = duration_ms as i64 * TICKS_PER_MS;
            tween.SetDuration(span)?;
            for step in 0..=100 {
                let offset = duration_ms * step / 100;
                tween.InsertKeyFrameWithEasingFunction(
                    offset as f32 / duration_ms as f32,
                    values(track.at(start + offset))[i],
                    &self.linear,
                )?;
            }
            self.props.StartAnimation(&key, &tween)?;
            CounterBank::inc(&counters.animation_starts);
        }
        CounterBank::inc(&counters.property_updates);
        self.track = Some(track);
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
        let pt = |x: f32, y: f32| Vector2 {
            x: ox + dim * if is_left { x } else { 1. - x },
            y: oy + dim * y,
        };
        sink.BeginFigure(pt(0., 0.), D2D1_FIGURE_BEGIN_FILLED);
        for [(a, b), (c, d), (e, f)] in crate::core::layout::CORNER {
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(a, b),
                point2: pt(c, d),
                point3: pt(e, f),
            });
        }
        sink.AddLine(pt(1., 0.));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        dc.FillGeometry(&path, &brush, None);
        Ok(())
    })?;
    Ok(surface)
}

/// Apple HIG Dynamic Island key-line style: subtle tinted 1 DIP outline on dark
/// surfaces so the island stays cleanly separated from dark desktop windows.
pub(super) fn key_line_style(
    skin: SurfaceSkin,
    accent: Option<(u8, u8, u8)>,
    smart_peek: bool,
) -> ((u8, u8, u8, u8), f32) {
    if smart_peek {
        return ((0, 0, 0, 0), 0.0);
    }
    match skin {
        SurfaceSkin::AppleOled => match accent {
            Some((r, g, b)) => ((r, g, b, 56), 1.0),
            None => ((255, 255, 255, 38), 1.0),
        },
        SurfaceSkin::FrostedGlass => match accent {
            Some((r, g, b)) => ((r, g, b, 52), 1.0),
            None => ((255, 255, 255, 36), 0.75),
        },
        SurfaceSkin::FrostLight => ((29, 29, 31, 28), 0.75),
        SurfaceSkin::WarmPaper => ((0, 0, 0, 0), 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_line_tints_dark_skins_and_disables_in_smart_peek() {
        assert_eq!(
            key_line_style(SurfaceSkin::AppleOled, Some((250, 92, 124)), false),
            ((250, 92, 124, 56), 1.0)
        );
        assert_eq!(
            key_line_style(SurfaceSkin::AppleOled, None, false),
            ((255, 255, 255, 38), 1.0)
        );
        assert_eq!(
            key_line_style(SurfaceSkin::AppleOled, Some((250, 92, 124)), true),
            ((0, 0, 0, 0), 0.0)
        );
        assert_eq!(
            key_line_style(SurfaceSkin::WarmPaper, Some((250, 92, 124)), false),
            ((0, 0, 0, 0), 0.0)
        );
    }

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
    fn content_curve_is_monotone_and_settles() {
        let mut prev = 0.;
        for i in 0..=100 {
            let v = spring_progress(i as f32 / 100.);
            assert!(v >= prev && v <= 1.);
            prev = v;
        }
        assert_eq!(prev, 1.);
        assert!((spring_progress(4.744 / 8.5) - 0.95).abs() < 0.001);
    }
}
