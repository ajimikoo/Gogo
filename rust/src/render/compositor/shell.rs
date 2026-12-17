//! Retained GPU-driven island shell geometry using `ShapeVisual`,
//! `CompositionRoundedRectangleGeometry`, DPI-cached concave shoulder surfaces,
//! and persistent `ExpressionAnimation`s bound to a shared `CompositionPropertySet`.
//!
//! Normal expansion, collapse, and reversal perform **zero** Direct2D shell
//! `BeginDraw`/`EndDraw` calls and **zero** geometry recreations.

use super::counters::CounterBank;
use std::time::Instant;
use windows::{
    core::{Interface, Result, HSTRING},
    Foundation::Size,
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Win32::{
        Foundation::POINT,
        Graphics::Direct2D::{Common::*, *},
        System::WinRT::Composition::ICompositionDrawingSurfaceInterop,
    },
    UI::{Color, Composition::*},
};
use windows_numerics::Vector2;

const TICKS_PER_MS: i64 = 10_000;

/// Restrained Apple-inspired cubic-bezier(0.22, 1.0, 0.36, 1.0) evaluator
/// for analytical mid-flight retargeting (matches `CreateCubicBezierEasingFunction`).
pub(super) fn eval_ease_out(u: f32) -> f32 {
    let x_target = u.clamp(0.0, 1.0);
    if x_target <= 0.0 {
        return 0.0;
    }
    if x_target >= 1.0 {
        return 1.0;
    }
    let (x1, y1, x2, y2) = (0.22f32, 1.0f32, 0.36f32, 1.0f32);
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
}

impl ShellAnimTrack {
    fn sample(&self, now: Instant) -> ShellTarget {
        if self.duration_ms == 0 {
            return self.to;
        }
        let elapsed_ms = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0;
        let k = eval_ease_out(elapsed_ms / self.duration_ms as f32);
        ShellTarget::lerp(self.from, self.to, k)
    }

    fn is_done(&self, now: Instant) -> bool {
        self.duration_ms == 0
            || now.saturating_duration_since(self.start).as_millis() as u64 >= self.duration_ms
    }
}

/// Retained GPU-composited shell: 1 `ShapeVisual` body + 2 DPI-cached concave shoulder sprites,
/// all bound via persistent `ExpressionAnimation`s to `props`.
pub(super) struct RetainedShell {
    pub(super) props: CompositionPropertySet,
    pub(super) body_visual: ShapeVisual,
    pub(super) body_geom: CompositionRoundedRectangleGeometry,
    pub(super) body_brush: CompositionColorBrush,
    pub(super) left_shoulder: SpriteVisual,
    pub(super) right_shoulder: SpriteVisual,
    pub(super) content_clip: InsetClip,
    shoulder_surfaces: Option<(CompositionDrawingSurface, CompositionDrawingSurface)>,
    shoulder_cache_key: Option<(u32, bool)>,
    high_contrast: bool,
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
            ("Expand", 0.0),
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
        let body_visual = c.CreateShapeVisual()?;
        body_visual.Shapes()?.Append(&body_shape)?;

        let left_shoulder = c.CreateSpriteVisual()?;
        let right_shoulder = c.CreateSpriteVisual()?;
        let content_clip = c.CreateInsetClip()?;

        CounterBank::inc(&counters.geometry_recreations);

        let shell = Self {
            props,
            body_visual,
            body_geom,
            body_brush,
            left_shoulder,
            right_shoulder,
            content_clip,
            shoulder_surfaces: None,
            shoulder_cache_key: None,
            high_contrast: false,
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
            &bind("Vector2(m.X, m.Notch > 0.5 ? -m.R : m.Y)")?,
        )?;
        self.body_geom.StartAnimation(
            &HSTRING::from("Size"),
            &bind("Vector2(m.W, m.Notch > 0.5 ? m.H + m.R : m.H)")?,
        )?;
        self.body_geom
            .StartAnimation(&HSTRING::from("CornerRadius"), &bind("Vector2(m.R, m.R)")?)?;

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
        high_contrast: bool,
        counters: &CounterBank,
    ) -> Result<()> {
        if self.high_contrast != high_contrast {
            self.high_contrast = high_contrast;
            self.body_brush.SetColor(if high_contrast {
                Color {
                    A: 255,
                    R: 0,
                    G: 0,
                    B: 0,
                }
            } else {
                Color {
                    A: 255,
                    R: 3,
                    G: 3,
                    B: 5,
                }
            })?;
        }
        let dpi_key = (dpi * 100.0).round() as u32;
        if self.shoulder_cache_key == Some((dpi_key, high_contrast))
            && self.shoulder_surfaces.is_some()
        {
            return Ok(());
        }

        // 2x supersampled shoulder mask (32 DIP * dpi) so GPU bilinear downscaling
        // between 10 DIP (resting) and 16 DIP (expanded) stays razor-sharp.
        let dim = (32.0 * dpi).round().clamp(32.0, 128.0);
        let left =
            build_shoulder_surface(graphics, d2d_factory, dim, true, high_contrast, counters)?;
        let right =
            build_shoulder_surface(graphics, d2d_factory, dim, false, high_contrast, counters)?;

        let lb = c.CreateSurfaceBrushWithSurface(&left)?;
        lb.SetStretch(CompositionStretch::Fill)?;
        lb.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        self.left_shoulder.SetBrush(&lb)?;

        let rb = c.CreateSurfaceBrushWithSurface(&right)?;
        rb.SetStretch(CompositionStretch::Fill)?;
        rb.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        self.right_shoulder.SetBrush(&rb)?;

        self.shoulder_surfaces = Some((left, right));
        self.shoulder_cache_key = Some((dpi_key, high_contrast));
        Ok(())
    }

    pub(super) fn invalidate_surfaces(&mut self) {
        self.shoulder_surfaces = None;
        self.shoulder_cache_key = None;
    }

    /// Submits a one-shot compositor animation from the current live state to `target`.
    /// When `duration_ms == 0` (initial snap or reduced motion), writes scalars immediately.
    pub(super) fn animate_to(
        &mut self,
        c: &Compositor,
        target: ShellTarget,
        duration_ms: u64,
        counters: &CounterBank,
    ) -> Result<bool> {
        if self.current_target.is_some_and(|t| t.approx_eq(target)) {
            return Ok(false);
        }
        let now = Instant::now();
        let from = self
            .track
            .as_ref()
            .map(|tr| tr.sample(now))
            .or(self.current_target)
            .unwrap_or(target);

        self.props
            .InsertScalar(&HSTRING::from("Notch"), target.notch)?;
        CounterBank::inc(&counters.property_updates);

        if duration_ms == 0 || from.approx_eq(target) {
            for (name, val) in [
                ("X", target.x),
                ("Y", target.y),
                ("W", target.w),
                ("H", target.h),
                ("R", target.r),
                ("S", target.s),
                ("Expand", target.expand),
            ] {
                let h = HSTRING::from(name);
                let _ = self.props.StopAnimation(&h);
                self.props.InsertScalar(&h, val)?;
            }
            CounterBank::inc(&counters.property_updates);
            self.track = Some(ShellAnimTrack {
                from: target,
                to: target,
                start: now,
                duration_ms: 0,
            });
            self.current_target = Some(target);
            return Ok(true);
        }

        let easing = c.CreateCubicBezierEasingFunction(
            Vector2 { x: 0.22, y: 1.0 },
            Vector2 { x: 0.36, y: 1.0 },
        )?;
        let span_ticks = (duration_ms.max(1) as i64) * TICKS_PER_MS;

        for (name, a, b) in [
            ("X", from.x, target.x),
            ("Y", from.y, target.y),
            ("W", from.w, target.w),
            ("H", from.h, target.h),
            ("R", from.r, target.r),
            ("S", from.s, target.s),
            ("Expand", from.expand, target.expand),
        ] {
            let h = HSTRING::from(name);
            let _ = self.props.StopAnimation(&h);
            if (a - b).abs() < 0.05 {
                self.props.InsertScalar(&h, b)?;
                continue;
            }
            let anim = c.CreateScalarKeyFrameAnimation()?;
            anim.InsertKeyFrame(0.0, a)?;
            anim.InsertKeyFrameWithEasingFunction(1.0, b, &easing)?;
            let mut dur = anim.Duration()?;
            dur.duration = span_ticks;
            anim.SetDuration(dur)?;
            self.props.InsertScalar(&h, b)?;
            self.props.StartAnimation(&h, &anim)?;
            CounterBank::inc(&counters.animation_creations);
        }
        CounterBank::inc(&counters.property_updates);

        self.track = Some(ShellAnimTrack {
            from,
            to: target,
            start: now,
            duration_ms,
        });
        self.current_target = Some(target);
        Ok(true)
    }

    pub(super) fn is_animating(&self) -> bool {
        self.track
            .as_ref()
            .is_some_and(|t| !t.is_done(Instant::now()))
    }

    pub(super) fn current_live(&self) -> Option<ShellTarget> {
        self.track.as_ref().map(|t| t.sample(Instant::now()))
    }
}

fn build_shoulder_surface(
    graphics: &CompositionGraphicsDevice,
    factory: &ID2D1Factory1,
    dim: f32,
    is_left: bool,
    high_contrast: bool,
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

    let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
    let mut pt = POINT::default();
    // SAFETY: single BeginDraw/EndDraw transaction on UI thread.
    let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut pt)? };
    CounterBank::inc(&counters.d2d_begin_draw_calls);
    let paint_res: Result<()> = unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.Clear(None);
        let ox = pt.x as f32;
        let oy = pt.y as f32;
        let color = if high_contrast {
            D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }
        } else {
            D2D1_COLOR_F {
                r: 3.0 / 255.0,
                g: 3.0 / 255.0,
                b: 5.0 / 255.0,
                a: 1.0,
            }
        };
        let brush = dc.CreateSolidColorBrush(&color, None)?;
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        if is_left {
            // Concave fillet tucked on the left side of the Notch body:
            // fills top-right triangle bounded by top edge, right edge, and concave quarter-arc.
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
            // Concave fillet tucked on the right side of the Notch body.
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
    };
    drop(dc);
    // SAFETY: pairs BeginDraw above.
    unsafe {
        interop.EndDraw()?;
    }
    CounterBank::inc(&counters.d2d_end_draw_calls);
    CounterBank::inc(&counters.surface_uploads);
    paint_res?;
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
}
