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
    core::{Interface, Result, HSTRING},
    Foundation::Size,
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Win32::Graphics::Direct2D::{Common::*, *},
    UI::{Color, Composition::*},
};
use windows_numerics::Vector2;

const TICKS_PER_MS: i64 = 10_000;

pub(super) fn surface_color(skin: SurfaceSkin) -> super::d2d::Rgba {
    let m = skin.material();
    (m.tint_rgb.0, m.tint_rgb.1, m.tint_rgb.2, m.alpha)
}

/// Higher-opacity fallback tint when OS transparency or backdrop blur is unavailable.
pub(super) fn fallback_surface_color(skin: SurfaceSkin) -> super::d2d::Rgba {
    let m = skin.material();
    (m.tint_rgb.0, m.tint_rgb.1, m.tint_rgb.2, m.fallback_alpha)
}

/// Splits a skin's `surface_color` into an opaque RGB fill (for children inside
/// `notch_layer`, preventing double-blended overlap seams) and the layer opacity
/// (`alpha / 255.0`) applied once to the flattened `LayerVisual`.
pub(super) fn notch_opaque_color(skin: SurfaceSkin) -> (super::d2d::Rgba, f32) {
    let (r, g, b, a) = surface_color(skin);
    ((r, g, b, 255), a as f32 / 255.0)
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
/// Retained GPU-composited shell: 1 `ShapeVisual` body + 1 flattened `LayerVisual`
/// holding the opaque notch body and 2 DPI-cached concave shoulder sprites,
/// all bound via persistent `ExpressionAnimation`s to `props`.
pub(super) struct RetainedShell {
    linear: LinearEasingFunction,
    epoch: Instant,
    pub(super) props: CompositionPropertySet,
    pub(super) notch_backdrop_layer: ContainerVisual,
    backdrop_left_shoulder: SpriteVisual,
    backdrop_right_shoulder: SpriteVisual,
    backdrop_notch_body: SpriteVisual,
    pub(super) notch_layer: LayerVisual,
    pub(super) notch_body: SpriteVisual,
    left_rim: SpriteVisual,
    right_rim: SpriteVisual,
    notch_rim_brush: CompositionColorBrush,
    pub(super) smart_peek_hit: SpriteVisual,
    pub(super) backdrop_body_visual: SpriteVisual,
    pub(super) body_visual: ShapeVisual,
    pub(super) body_geom: CompositionRoundedRectangleGeometry,
    pub(super) body_brush: CompositionColorBrush,
    body_stroke_brush: CompositionColorBrush,
    pub(super) left_shoulder: SpriteVisual,
    pub(super) right_shoulder: SpriteVisual,
    pub(super) content_clip: InsetClip,
    shoulder_surfaces: Option<(CompositionDrawingSurface, CompositionDrawingSurface)>,
    notch_masks: Option<(CompositionBrush, CompositionBrush, CompositionBrush)>,
    shoulder_cache_key: Option<(u32, SurfaceSkin, bool)>,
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
            ("NotchAlpha", 1.0),
            ("BackdropActive", 0.0),
            ("RimT", 0.0),
            ("CapsuleOpacity", 1.0),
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
        let backdrop_body_visual = c.CreateSpriteVisual()?;
        let backdrop_body_clip = c.CreateGeometricClipWithGeometry(&body_geom)?;
        backdrop_body_visual.SetClip(&backdrop_body_clip)?;
        let body_shape = c.CreateSpriteShapeWithGeometry(&body_geom)?;
        body_shape.SetFillBrush(&body_brush)?;
        body_shape.SetStrokeBrush(&body_stroke_brush)?;
        body_shape.SetStrokeThickness(0.)?;
        let body_visual = c.CreateShapeVisual()?;
        body_visual.Shapes()?.Append(&body_shape)?;

        let backdrop_left_shoulder = c.CreateSpriteVisual()?;
        let backdrop_right_shoulder = c.CreateSpriteVisual()?;
        let backdrop_notch_body = c.CreateSpriteVisual()?;
        // Use a plain ContainerVisual (not LayerVisual) so HostBackdropBrush is not
        // trapped behind an offscreen flattening intermediate surface.
        let notch_backdrop_layer = c.CreateContainerVisual()?;
        let backdrop_children = notch_backdrop_layer.Children()?;
        backdrop_children.InsertAtTop(&backdrop_left_shoulder)?;
        backdrop_children.InsertAtTop(&backdrop_right_shoulder)?;
        backdrop_children.InsertAtTop(&backdrop_notch_body)?;

        let left_shoulder = c.CreateSpriteVisual()?;
        let right_shoulder = c.CreateSpriteVisual()?;
        let notch_body = c.CreateSpriteVisual()?;
        let notch_rim_brush = c.CreateColorBrushWithColor(Color {
            A: 0,
            R: 255,
            G: 255,
            B: 255,
        })?;
        let left_rim = c.CreateSpriteVisual()?;
        left_rim.SetBrush(&notch_rim_brush)?;
        let right_rim = c.CreateSpriteVisual()?;
        right_rim.SetBrush(&notch_rim_brush)?;
        let notch_layer = c.CreateLayerVisual()?;
        let notch_children = notch_layer.Children()?;
        notch_children.InsertAtTop(&left_shoulder)?;
        notch_children.InsertAtTop(&right_shoulder)?;
        notch_children.InsertAtTop(&notch_body)?;
        notch_children.InsertAtTop(&left_rim)?;
        notch_children.InsertAtTop(&right_rim)?;
        let smart_peek_hit = c.CreateSpriteVisual()?;
        // Visually invisible (1/255 alpha), 100% hit-testable by DWM on WS_EX_NOREDIRECTIONBITMAP.
        let smart_peek_hit_brush = c.CreateColorBrushWithColor(Color {
            A: 1,
            R: 0,
            G: 0,
            B: 0,
        })?;
        smart_peek_hit.SetBrush(&smart_peek_hit_brush)?;
        smart_peek_hit.SetIsVisible(false)?;
        let content_clip = c.CreateInsetClip()?;

        CounterBank::inc(&counters.geometry_recreations);

        let shell = Self {
            linear: c.CreateLinearEasingFunction()?,
            epoch: Instant::now(),
            props,
            notch_backdrop_layer,
            backdrop_left_shoulder,
            backdrop_right_shoulder,
            backdrop_notch_body,
            notch_layer,
            notch_body,
            left_rim,
            right_rim,
            notch_rim_brush,
            smart_peek_hit,
            backdrop_body_visual,
            body_visual,
            body_geom,
            body_brush,
            body_stroke_brush,
            left_shoulder,
            right_shoulder,
            content_clip,
            shoulder_surfaces: None,
            notch_masks: None,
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

        // Keep the shape gate bound while Smart Peek animates the capsule's opacity.
        self.backdrop_body_visual.StartAnimation(
            &HSTRING::from("Opacity"),
            &bind("(1.0 - m.Notch) * m.CapsuleOpacity * m.BackdropActive")?,
        )?;
        self.body_visual.StartAnimation(
            &HSTRING::from("Opacity"),
            &bind("(1.0 - m.Notch) * m.CapsuleOpacity")?,
        )?;
        self.body_geom
            .StartAnimation(&HSTRING::from("Offset"), &bind("Vector2(m.X,m.Y)")?)?;
        self.body_geom
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.W,m.H)")?)?;
        self.body_geom
            .StartAnimation(&HSTRING::from("CornerRadius"), &bind("Vector2(m.R,m.R)")?)?;
        self.notch_backdrop_layer.StartAnimation(
            &HSTRING::from("Opacity"),
            &bind("m.Notch * m.BackdropActive")?,
        )?;
        self.notch_layer
            .StartAnimation(&HSTRING::from("Opacity"), &bind("m.Notch * m.NotchAlpha")?)?;
        self.notch_body
            .StartAnimation(&HSTRING::from("Offset"), &bind("Vector3(m.X,0.0,0.0)")?)?;
        self.backdrop_notch_body
            .StartAnimation(&HSTRING::from("Offset"), &bind("Vector3(m.X,0.0,0.0)")?)?;
        // Inverse size keeps the outer bounds unchanged as the corner tiles scale.
        let extent = "Max(1.0,Min(1.35*m.R,Min(0.5*m.W,m.H-m.S)))";
        let body_size_expr = format!("Vector2(m.W,m.H)*(64.0/{extent})");
        let body_scale_expr = format!("Vector3({extent}/64.0,{extent}/64.0,1.0)");
        self.notch_body
            .StartAnimation(&HSTRING::from("Size"), &bind(&body_size_expr)?)?;
        self.notch_body
            .StartAnimation(&HSTRING::from("Scale"), &bind(&body_scale_expr)?)?;
        self.backdrop_notch_body
            .StartAnimation(&HSTRING::from("Size"), &bind(&body_size_expr)?)?;
        self.backdrop_notch_body
            .StartAnimation(&HSTRING::from("Scale"), &bind(&body_scale_expr)?)?;
        // Concave shoulders: anchored flush against top-left and top-right of Notch body
        // with 0.5px opaque overlap inside `notch_layer` to guarantee zero hairline seams
        // and zero translucent double-blending at any DPI.
        self.left_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(m.X - m.S + 0.5, 0.0, 0.0)")?,
        )?;
        self.left_shoulder
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.S, m.S)")?)?;
        self.left_shoulder
            .StartAnimation(&HSTRING::from("Opacity"), &bind("m.S > 0.5 ? 1.0 : 0.0")?)?;
        self.backdrop_left_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(m.X - m.S + 0.5, 0.0, 0.0)")?,
        )?;
        self.backdrop_left_shoulder
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.S, m.S)")?)?;
        self.backdrop_left_shoulder
            .StartAnimation(&HSTRING::from("Opacity"), &bind("m.S > 0.5 ? 1.0 : 0.0")?)?;

        self.right_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(m.X + m.W - 0.5, 0.0, 0.0)")?,
        )?;
        self.right_shoulder
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.S, m.S)")?)?;
        self.right_shoulder
            .StartAnimation(&HSTRING::from("Opacity"), &bind("m.S > 0.5 ? 1.0 : 0.0")?)?;
        self.backdrop_right_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(m.X + m.W - 0.5, 0.0, 0.0)")?,
        )?;
        self.backdrop_right_shoulder
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.S, m.S)")?)?;
        self.backdrop_right_shoulder
            .StartAnimation(&HSTRING::from("Opacity"), &bind("m.S > 0.5 ? 1.0 : 0.0")?)?;

        // Straight vertical rim segments between concave shoulder tangent (y = m.S)
        // and bottom corner start (y = m.H - extent), avoiding any seam along y = 0..m.S.
        let side_h = format!("Max(0.0, m.H - {extent} - m.S)");
        self.left_rim
            .StartAnimation(&HSTRING::from("Offset"), &bind("Vector3(m.X, m.S, 0.0)")?)?;
        self.left_rim.StartAnimation(
            &HSTRING::from("Size"),
            &bind(&format!("Vector2(m.RimT, {side_h})"))?,
        )?;
        self.left_rim.StartAnimation(
            &HSTRING::from("Opacity"),
            &bind(&format!("(m.RimT > 0.01 && {side_h} > 0.5) ? 1.0 : 0.0"))?,
        )?;
        self.right_rim.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(m.X + m.W - m.RimT, m.S, 0.0)")?,
        )?;
        self.right_rim.StartAnimation(
            &HSTRING::from("Size"),
            &bind(&format!("Vector2(m.RimT, {side_h})"))?,
        )?;
        self.right_rim.StartAnimation(
            &HSTRING::from("Opacity"),
            &bind(&format!("(m.RimT > 0.01 && {side_h} > 0.5) ? 1.0 : 0.0"))?,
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
        self.backdrop_body_visual
            .SetSize(Vector2 { x: w_px, y: h_px })?;
        self.body_visual.SetSize(Vector2 { x: w_px, y: h_px })?;
        self.notch_layer.SetSize(Vector2 { x: w_px, y: h_px })?;
        self.notch_backdrop_layer
            .SetSize(Vector2 { x: w_px, y: h_px })?;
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
        let transparency = super::backdrop::is_windows_transparency_enabled();
        if self.shoulder_cache_key == Some((dpi_key, skin, transparency))
            && self.shoulder_surfaces.is_some()
        {
            return Ok(());
        }

        let (notch_opaque, _) = notch_opaque_color(skin);
        let (rim_rgba, rim_thickness) = notch_rim_style(skin);
        let (rr, rg, rb, ra) = rim_rgba;
        let notch_layer_alpha =
            if let Some(params) = super::backdrop::backdrop_blur_params(skin, transparency) {
                params.tint_alpha as f32 / 255.0
            } else {
                fallback_surface_color(skin).3 as f32 / 255.0
            };
        let rim_rgba_comp = (
            rr,
            rg,
            rb,
            compensated_notch_rim_alpha(ra, notch_layer_alpha),
        );
        let side_rim_t =
            (rim_thickness * dpi * 0.90).max(if rim_thickness > 0.0 { 1.0 } else { 0.0 });
        self.props
            .InsertScalar(&HSTRING::from("RimT"), side_rim_t)?;
        self.notch_rim_brush.SetColor(Color {
            A: side_rim_alpha(rim_rgba_comp.3),
            R: rr,
            G: rg,
            B: rb,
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
            let brush = dc.CreateSolidColorBrush(&super::d2d::d2d_color(notch_opaque), None)?;
            dc.FillGeometry(&path, &brush, None);
            if ra > 0 && rim_thickness > 0.0 {
                // Open bottom + rounded-corner rim strictly in y >= 4.0 so nothing leaks
                // into the stretched vertical band (y = 0..4); straight sides come from
                // `left_rim`/`right_rim` below the concave shoulders.
                let rim_path = d2d_factory.CreatePathGeometry()?;
                let rim_sink = rim_path.Open()?;
                rim_sink.BeginFigure(pt(0., 4.), D2D1_FIGURE_BEGIN_HOLLOW);
                for side in [false, true] {
                    if side {
                        rim_sink.AddLine(pt(68., 68.));
                    }
                    let map = |(x, y): (f32, f32)| {
                        if side {
                            pt(68. + 64. * x, 68. - 64. * y)
                        } else {
                            pt(64. * y, 4. + 64. * x)
                        }
                    };
                    for [a, b, c] in crate::core::layout::CORNER {
                        rim_sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: map(a),
                            point2: map(b),
                            point3: map(c),
                        });
                    }
                }
                rim_sink.EndFigure(D2D1_FIGURE_END_OPEN);
                rim_sink.Close()?;
                stroke_inner_rim(
                    dc,
                    &path,
                    &rim_path,
                    D2D_RECT_F {
                        left: ox,
                        top: oy,
                        right: ox + 132.,
                        bottom: oy + 68.,
                    },
                    rim_rgba_comp,
                    4.2 * rim_thickness,
                )?;
            }
            Ok(())
        })?;
        let grid = c.CreateNineGridBrush()?;
        let source = c.CreateSurfaceBrushWithSurface(&surface)?;
        source.SetStretch(CompositionStretch::Fill)?;
        grid.SetSource(&source)?;
        grid.SetInsetsWithValues(64., 0., 64., 64.)?;
        self.notch_body.SetBrush(&grid)?;
        let left = build_shoulder_surface(
            graphics,
            d2d_factory,
            dim,
            true,
            skin,
            notch_layer_alpha,
            counters,
        )?;
        let right = build_shoulder_surface(
            graphics,
            d2d_factory,
            dim,
            false,
            skin,
            notch_layer_alpha,
            counters,
        )?;

        let lb = c.CreateSurfaceBrushWithSurface(&left)?;
        lb.SetStretch(CompositionStretch::Fill)?;
        lb.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        self.left_shoulder.SetBrush(&lb)?;

        let rb = c.CreateSurfaceBrushWithSurface(&right)?;
        rb.SetStretch(CompositionStretch::Fill)?;
        rb.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        self.right_shoulder.SetBrush(&rb)?;

        self.shoulder_surfaces = Some((left, right));
        self.notch_masks = Some((grid.cast()?, lb.cast()?, rb.cast()?));
        if self.smart_peek_visual {
            self.clear_backdrop()?;
        } else {
            self.apply_backdrop(c, skin, transparency, dpi)?;
        }
        self.shoulder_cache_key = Some((dpi_key, skin, transparency));
        Ok(())
    }

    fn clear_backdrop(&self) -> Result<()> {
        self.backdrop_body_visual
            .SetBrush(None::<&CompositionBrush>)?;
        self.backdrop_notch_body
            .SetBrush(None::<&CompositionBrush>)?;
        self.backdrop_left_shoulder
            .SetBrush(None::<&CompositionBrush>)?;
        self.backdrop_right_shoulder
            .SetBrush(None::<&CompositionBrush>)?;
        self.props
            .InsertScalar(&HSTRING::from("BackdropActive"), 0.0)?;
        Ok(())
    }

    fn apply_backdrop(
        &self,
        c: &Compositor,
        skin: SurfaceSkin,
        transparency: bool,
        dpi: f32,
    ) -> Result<()> {
        let (r, g, b, fallback_a) = fallback_surface_color(skin);
        let fallback_notch_alpha = fallback_a as f32 / 255.0;
        // Composition GaussianBlur runs in physical pixels, whereas D2D preview runs in DIPs.
        let blur = super::backdrop::backdrop_blur_params(skin, transparency).and_then(|params| {
            super::backdrop::create_backdrop_blur_brush(c, params.sigma * dpi.max(0.5))
                .ok()
                .map(|brush| (params, brush))
        });

        if let Some((params, blur_brush)) = blur {
            let capsule_ok = self.backdrop_body_visual.SetBrush(&blur_brush).is_ok();
            let notch_ok = if let Some((grid_mask, left_mask, right_mask)) = &self.notch_masks {
                let make_masked = |mask: &CompositionBrush| -> Result<CompositionMaskBrush> {
                    let masked = c.CreateMaskBrush()?;
                    masked.SetSource(&blur_brush)?;
                    masked.SetMask(mask)?;
                    Ok(masked)
                };
                match (
                    make_masked(grid_mask),
                    make_masked(left_mask),
                    make_masked(right_mask),
                ) {
                    (Ok(nb), Ok(lb), Ok(rb)) => {
                        self.backdrop_notch_body.SetBrush(&nb).is_ok()
                            && self.backdrop_left_shoulder.SetBrush(&lb).is_ok()
                            && self.backdrop_right_shoulder.SetBrush(&rb).is_ok()
                    }
                    _ => false,
                }
            } else {
                false
            };

            if capsule_ok && notch_ok {
                self.body_brush.SetColor(Color {
                    A: params.tint_alpha,
                    R: r,
                    G: g,
                    B: b,
                })?;
                self.props
                    .InsertScalar(&HSTRING::from("BackdropActive"), 1.0)?;
                self.props.InsertScalar(
                    &HSTRING::from("NotchAlpha"),
                    params.tint_alpha as f32 / 255.0,
                )?;
                return Ok(());
            }
            self.clear_backdrop()?;
            self.body_brush.SetColor(Color {
                A: fallback_a,
                R: r,
                G: g,
                B: b,
            })?;
            self.props
                .InsertScalar(&HSTRING::from("NotchAlpha"), fallback_notch_alpha)?;
        } else {
            self.clear_backdrop()?;
            self.body_brush.SetColor(Color {
                A: fallback_a,
                R: r,
                G: g,
                B: b,
            })?;
            self.props
                .InsertScalar(&HSTRING::from("NotchAlpha"), fallback_notch_alpha)?;
        }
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

    pub(super) fn set_smart_peek_hit_zone(
        &self,
        visible: bool,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> Result<()> {
        self.smart_peek_hit.SetIsVisible(visible)?;
        if visible {
            self.smart_peek_hit
                .SetOffset(windows_numerics::Vector3 { x, y, z: 0.0 })?;
            self.smart_peek_hit.SetSize(Vector2 {
                x: w.max(1.0),
                y: h.max(1.0),
            })?;
        }
        Ok(())
    }

    pub(super) fn set_smart_peek_visual(
        &mut self,
        c: &Compositor,
        active: bool,
        skin: SurfaceSkin,
        dpi: f32,
        duration_ms: u64,
    ) -> Result<()> {
        let opacity_prop = HSTRING::from("CapsuleOpacity");
        if active {
            self.clear_backdrop()?;
            self.body_brush.SetColor(Color {
                A: 255,
                R: 210,
                G: 210,
                B: 218,
            })?;
            self.body_shape.SetStrokeThickness(0.0)?;
            self.current_stroke = Some(((0, 0, 0, 0), 0));
            self.props.StopAnimation(&opacity_prop)?;
            if duration_ms > 0 && !self.smart_peek_visual {
                let anim = c.CreateScalarKeyFrameAnimation()?;
                anim.InsertKeyFrame(0.0, 0.85)?;
                anim.InsertKeyFrame(1.0, 0.42)?;
                let mut span = anim.Duration()?;
                span.duration = duration_ms as i64 * TICKS_PER_MS;
                anim.SetDuration(span)?;
                self.props.StartAnimation(&opacity_prop, &anim)?;
            } else {
                self.props.InsertScalar(&opacity_prop, 0.42)?;
            }
            self.smart_peek_visual = true;
        } else if self.smart_peek_visual {
            self.smart_peek_visual = false;
            self.shoulder_cache_key = None;
            self.apply_backdrop(
                c,
                skin,
                super::backdrop::is_windows_transparency_enabled(),
                dpi,
            )?;
            self.current_stroke = None;
            self.props.StopAnimation(&opacity_prop)?;
            self.props.InsertScalar(&opacity_prop, 1.0)?;
            if duration_ms > 0 {
                let anim = c.CreateScalarKeyFrameAnimation()?;
                anim.InsertKeyFrame(0.0, 0.42)?;
                anim.InsertKeyFrame(1.0, 1.0)?;
                let mut span = anim.Duration()?;
                span.duration = (duration_ms.min(180)) as i64 * TICKS_PER_MS;
                anim.SetDuration(span)?;
                self.props.StartAnimation(&opacity_prop, &anim)?;
            }
        }
        Ok(())
    }

    pub(super) fn invalidate_surfaces(&mut self) {
        self.shoulder_surfaces = None;
        self.notch_masks = None;
        self.shoulder_cache_key = None;
    }

    /// Submits a one-shot compositor animation from the current live state to `target`.
    /// When `duration_ms == 0` (initial snap or reduced motion), writes scalars immediately.
    pub(super) fn animate_to(
        &mut self,
        target: ShellTarget,
        cue: crate::core::motion::Motion,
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
        let duration_ms = if from.approx_eq(target) && !was_in_flight {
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
            motion.set_motion(cue);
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
        let target_vals = values(target);
        let samples = crate::core::motion::Motion::key_times(duration_ms)
            .map(|(fraction, offset)| (fraction, values(track.at(start + offset))));
        for (i, name) in ["X", "Y", "W", "H", "R", "S"].into_iter().enumerate() {
            let key = HSTRING::from(name);
            let is_static = duration_ms == 0
                || samples
                    .iter()
                    .all(|(_, s)| (s[i] - target_vals[i]).abs() < 0.001);
            if is_static {
                self.props.StopAnimation(&key)?;
                self.props.InsertScalar(&key, target_vals[i])?;
                continue;
            }
            let tween = self.props.Compositor()?.CreateScalarKeyFrameAnimation()?;
            CounterBank::inc(&counters.animation_creations);
            let mut span = tween.Duration()?;
            span.duration = duration_ms as i64 * TICKS_PER_MS;
            tween.SetDuration(span)?;
            for &(fraction, sample) in &samples {
                tween.InsertKeyFrameWithEasingFunction(fraction, sample[i], &self.linear)?;
            }
            // StartAnimation atomically replaces any running animation on the
            // compositor thread without a 1-frame snap to the destination value.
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

    pub(super) fn room_delay(&self, min_height: f32) -> u64 {
        let Some(track) = &self.track else { return 0 };
        let start = self.epoch.elapsed().as_millis() as u64;
        if track.at(start).h >= min_height {
            return 0;
        }
        let (mut lo, mut hi) = (start, track.duration_ms);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if track.at(mid).h >= min_height {
                hi = mid
            } else {
                lo = mid + 1
            }
        }
        lo - start
    }
    /// Predicted presentation geometry from the same spring samples as the compositor.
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
    notch_layer_alpha: f32,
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
        let (notch_opaque, _) = notch_opaque_color(skin);
        let color = super::d2d::d2d_color(notch_opaque);
        let brush = dc.CreateSolidColorBrush(&color, None)?;
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let pt = |x: f32, y: f32| Vector2 {
            x: ox + dim * if is_left { x } else { 1. - x },
            y: oy + dim * y,
        };
        sink.BeginFigure(pt(0., 0.), D2D1_FIGURE_BEGIN_FILLED);
        let [a, b, c] = crate::core::layout::SHOULDER_CURVE;
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(a.0, a.1),
            point2: pt(b.0, b.1),
            point3: pt(c.0, c.1),
        });
        sink.AddLine(pt(1., 0.));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        dc.FillGeometry(&path, &brush, None);
        let (rim_rgba, rim_thickness) = notch_rim_style(skin);
        if rim_rgba.3 > 0 && rim_thickness > 0.0 {
            let rim_rgba_comp = (
                rim_rgba.0,
                rim_rgba.1,
                rim_rgba.2,
                compensated_notch_rim_alpha(rim_rgba.3, notch_layer_alpha),
            );
            let rim_path = factory.CreatePathGeometry()?;
            let rim_sink = rim_path.Open()?;
            rim_sink.BeginFigure(pt(0., 0.), D2D1_FIGURE_BEGIN_HOLLOW);
            rim_sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(a.0, a.1),
                point2: pt(b.0, b.1),
                point3: pt(c.0, c.1),
            });
            rim_sink.EndFigure(D2D1_FIGURE_END_OPEN);
            rim_sink.Close()?;
            stroke_inner_rim(
                dc,
                &path,
                &rim_path,
                D2D_RECT_F {
                    left: ox,
                    top: oy,
                    right: ox + dim,
                    bottom: oy + dim,
                },
                rim_rgba_comp,
                2.0 * dim * (rim_thickness / crate::core::layout::NOTCH_SHOULDER_DIP),
            )?;
        }
        Ok(())
    })?;
    Ok(surface)
}

/// Strokes `rim_path` strictly inside `mask` so the specular rim never bleeds
/// outside the filled silhouette or triggers Win32 `SetWindowRgn` clipping.
unsafe fn stroke_inner_rim(
    dc: &ID2D1DeviceContext,
    mask: &ID2D1PathGeometry,
    rim_path: &ID2D1PathGeometry,
    bounds: D2D_RECT_F,
    rgba: super::d2d::Rgba,
    stroke_width: f32,
) -> Result<()> {
    let rim_brush = dc.CreateSolidColorBrush(&super::d2d::d2d_color(rgba), None)?;
    let mask_geom: ID2D1Geometry = mask.cast()?;
    let mut layer_params = D2D1_LAYER_PARAMETERS1 {
        contentBounds: bounds,
        geometricMask: std::mem::ManuallyDrop::new(Some(mask_geom)),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: windows_numerics::Matrix3x2::identity(),
        opacity: 1.0,
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    dc.PushLayer(&layer_params, None::<&ID2D1Layer>);
    dc.DrawGeometry(
        rim_path,
        &rim_brush,
        stroke_width,
        None::<&ID2D1StrokeStyle>,
    );
    dc.PopLayer();
    std::mem::ManuallyDrop::drop(&mut layer_params.geometricMask);
    Ok(())
}

/// Compensates rim alpha drawn inside `notch_layer` so `notch_layer`'s
/// `NotchAlpha` opacity does not dim the specular edge relative to the preview.
fn compensated_notch_rim_alpha(alpha: u8, layer_alpha: f32) -> u8 {
    if layer_alpha <= 0.01 {
        return alpha;
    }
    ((alpha as f32) / layer_alpha).round().clamp(0.0, 255.0) as u8
}

/// Compensates un-antialiased solid `SpriteVisual` side walls (`left_rim` / `right_rim`)
/// against D2D edge antialiasing and bilinear filtering on the concave shoulders and
/// NineGrid bottom/corner rim.
fn side_rim_alpha(alpha: u8) -> u8 {
    ((alpha as f32) * 0.72).round() as u8
}

/// Apple HIG specular rim style for Notch mode (drawn once per DPI/skin inside
/// the flattened `notch_layer` silhouette: concave shoulders, vertical side walls,
/// and bottom rounded corners/edge — never along the top screen bezel).
pub(super) fn notch_rim_style(skin: SurfaceSkin) -> (super::d2d::Rgba, f32) {
    let m = skin.material();
    (m.rim_rgba, m.rim_thickness)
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
    let m = skin.material();
    match skin {
        SurfaceSkin::AppleOled => match accent {
            Some((r, g, b)) => ((r, g, b, 56), 1.0),
            None => (m.capsule_rim_rgba, m.capsule_rim_thickness),
        },
        SurfaceSkin::FrostedGlass => match accent {
            Some((r, g, b)) => ((r, g, b, 52), 1.0),
            None => (m.capsule_rim_rgba, m.capsule_rim_thickness),
        },
        SurfaceSkin::FrostLight | SurfaceSkin::WarmPaper => {
            (m.capsule_rim_rgba, m.capsule_rim_thickness)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notch_opaque_color_extracts_alpha_for_all_skins() {
        for (skin, expected_rgb, expected_alpha_u8) in [
            (SurfaceSkin::AppleOled, (0, 0, 0), 255u8),
            (SurfaceSkin::WarmPaper, (245, 243, 238), 255),
            (SurfaceSkin::FrostedGlass, (0x28, 0x25, 0x36), 0xA3),
            (SurfaceSkin::FrostLight, (0xFF, 0xFF, 0xFF), 0x99),
        ] {
            let (rgba, alpha) = notch_opaque_color(skin);
            assert_eq!(rgba, (expected_rgb.0, expected_rgb.1, expected_rgb.2, 255));
            assert!((alpha - expected_alpha_u8 as f32 / 255.0).abs() < 1e-6);
        }
    }

    #[test]
    fn compensated_notch_rim_alpha_restores_full_edge_opacity() {
        assert_eq!(compensated_notch_rim_alpha(38, 1.0), 38);
        assert_eq!(compensated_notch_rim_alpha(48, 0xA3 as f32 / 255.0), 75);
        assert_eq!(compensated_notch_rim_alpha(30, 0x99 as f32 / 255.0), 50);
        assert_eq!(compensated_notch_rim_alpha(200, 0.5), 255);
    }

    #[test]
    fn notch_rim_style_matches_apple_hig_per_skin() {
        assert_eq!(
            notch_rim_style(SurfaceSkin::AppleOled),
            ((255, 255, 255, 38), 1.0)
        );
        assert_eq!(
            notch_rim_style(SurfaceSkin::FrostedGlass),
            ((255, 255, 255, 48), 0.9)
        );
        assert_eq!(
            notch_rim_style(SurfaceSkin::FrostLight),
            ((0x20, 0x1E, 0x29, 30), 0.75)
        );
        assert_eq!(notch_rim_style(SurfaceSkin::WarmPaper), ((0, 0, 0, 0), 0.0));
    }

    #[test]
    fn frost_materials_meet_wcag_aa_contrast_with_and_without_blur() {
        use crate::core::color::contrast_ratio;
        use crate::core::model::Rgb;
        let blend = |tint: (u8, u8, u8), alpha: u8, bg: (u8, u8, u8)| {
            let a = alpha as f32 / 255.0;
            let ch = |f: u8, b: u8| (f as f32 * a + b as f32 * (1.0 - a)).round() as u8;
            Rgb {
                r: ch(tint.0, bg.0),
                g: ch(tint.1, bg.1),
                b: ch(tint.2, bg.2),
            }
        };
        for skin in [SurfaceSkin::FrostedGlass, SurfaceSkin::FrostLight] {
            let m = skin.material();
            let fg = Rgb {
                r: m.fg_primary.0,
                g: m.fg_primary.1,
                b: m.fg_primary.2,
            };
            assert!(m.fallback_alpha > m.alpha);
            for bg in [(0, 0, 0), (255, 255, 255)] {
                let over_blur = contrast_ratio(fg, blend(m.tint_rgb, m.alpha, bg));
                let over_fallback = contrast_ratio(fg, blend(m.tint_rgb, m.fallback_alpha, bg));
                assert!(
                    over_blur >= 4.5,
                    "{skin:?} blur contrast {over_blur:.2} < 4.5 over {bg:?}"
                );
                assert!(
                    over_fallback >= 4.5,
                    "{skin:?} fallback contrast {over_fallback:.2} < 4.5 over {bg:?}"
                );
            }
        }
    }

    #[test]
    fn notch_rim_corner_width_matches_side_rim_in_expanded_mode() {
        let ((_, _, _, alpha), thickness) = notch_rim_style(SurfaceSkin::AppleOled);
        let inner_surface_units = 2.1 * thickness;
        let expanded_extent = 1.35 * 28.0_f32;
        let compact_extent = (1.35 * 18.0_f32).min(36.0 - 14.0);
        let expanded_dip = inner_surface_units * (expanded_extent / 64.0);
        let compact_dip = inner_surface_units * (compact_extent / 64.0);
        assert!((expanded_dip - thickness).abs() < 0.3);
        assert!(compact_dip > 0.5 && compact_dip < thickness);
        assert_eq!(side_rim_alpha(alpha), ((alpha as f32) * 0.72).round() as u8);
        assert!(side_rim_alpha(alpha) < alpha);
    }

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
    fn presentation_samples_keep_center_through_reversals() {
        for dpi in [1., 1.25, 1.5, 1.75, 2.] {
            let mut motion = ShellMotionModel::default();
            let mut to = ShellTarget {
                x: 300. * dpi,
                y: 0.,
                w: 116. * dpi,
                h: 36. * dpi,
                r: 18. * dpi,
                s: 14. * dpi,
                notch: 1.,
                expand: 0.,
            };
            motion.snap_to(&to.metrics(), OverlayShape::Notch, true, 0);
            for i in 0..100 {
                let start = i * 31;
                to.w = if i % 2 == 0 { 412. } else { 116. } * dpi;
                to.x = 358. * dpi - to.w / 2.;
                motion.retarget(
                    &to.metrics(),
                    OverlayShape::Notch,
                    true,
                    i % 2 == 0,
                    i % 2 == 1,
                    false,
                    false,
                    start,
                );
                let track = ShellAnimTrack {
                    motion,
                    to,
                    start: Instant::now(),
                    duration_ms: start + 1000,
                };
                for dt in 0..31 {
                    let s = track.at(start + dt);
                    assert!((s.x + s.w / 2. - 358. * dpi).abs() < 0.001);
                }
                motion = track.motion;
            }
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
    fn responsive_button_matches_240ms_reference() {
        let motion = crate::core::motion::Motion {
            profile: crate::core::motion::Profile::RESPONSIVE,
            ..Default::default()
        };
        let spring = motion.spring(1., 0.93, None, false);
        assert!(spring.position(12) < 1.);
        assert!((spring.position(240) - 0.93).abs() < 0.001);
    }
}
