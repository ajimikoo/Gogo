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
use crate::runtime::clock::{now_us as clock_now_us, us_to_ms};
use windows::{
    core::{Interface, Result, HSTRING},
    Foundation::Size,
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Win32::Graphics::Direct2D::{Common::*, *},
    UI::{Color, Composition::*},
};
use windows_numerics::Vector2;

const TICKS_PER_MS: i64 = 10_000;
const SHELL_KEY_SAMPLES: usize = 65;
const SHELL_PROP_NAMES: [&str; 7] = ["X", "Y", "W", "H", "R", "S", "SH"];

/// Front-loaded normalized keyframe grid over `duration_ms` (`u * (1 + 2u) / 3`).
/// Fixed 65-sample grid enables safe reuse of cached `ScalarKeyFrameAnimation` objects
/// while concentrating resolution at launch where acceleration is highest.
pub(super) fn shell_key_times(duration_ms: u64) -> [(f32, u64); SHELL_KEY_SAMPLES] {
    const LAST: u64 = (SHELL_KEY_SAMPLES - 1) as u64;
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

#[derive(Clone, Copy, Debug)]
struct ScalarAnimTrack {
    from: f32,
    to: f32,
    start_us: u64,
    duration_us: u64,
}

impl ScalarAnimTrack {
    const fn static_at(val: f32) -> Self {
        Self {
            from: val,
            to: val,
            start_us: 0,
            duration_us: 0,
        }
    }

    fn is_active(self, now_us: u64) -> bool {
        self.duration_us > 0 && now_us.saturating_sub(self.start_us) < self.duration_us
    }

    fn sample(self, now_us: u64) -> f32 {
        if self.duration_us == 0 {
            return self.to;
        }
        let elapsed = now_us.saturating_sub(self.start_us);
        if elapsed >= self.duration_us {
            return self.to;
        }
        let t = (elapsed as f32 / self.duration_us as f32).clamp(0.0, 1.0);
        // Smooth cubic ease-out approximation matching our compositor curve.
        let eased = 1.0 - (1.0 - t).powi(3);
        self.from + (self.to - self.from) * eased
    }
}

#[derive(Clone, Copy, Debug)]
struct ColorAnimTrack {
    from: Color,
    to: Color,
    start_us: u64,
    duration_us: u64,
}

impl ColorAnimTrack {
    const fn static_at(color: Color) -> Self {
        Self {
            from: color,
            to: color,
            start_us: 0,
            duration_us: 0,
        }
    }

    fn sample(self, now_us: u64) -> Color {
        if self.duration_us == 0 {
            return self.to;
        }
        let elapsed = now_us.saturating_sub(self.start_us);
        if elapsed >= self.duration_us {
            return self.to;
        }
        let t = (elapsed as f32 / self.duration_us as f32).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        let ch = |a: u8, b: u8| -> u8 {
            (a as f32 + (b as f32 - a as f32) * eased)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Color {
            A: ch(self.from.A, self.to.A),
            R: ch(self.from.R, self.to.R),
            G: ch(self.from.G, self.to.G),
            B: ch(self.from.B, self.to.B),
        }
    }
}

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
    pub sh: f32,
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
            && (self.sh - other.sh).abs() < 0.25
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
            sh: l(a.sh, b.sh),
            notch: b.notch,
            expand: l(a.expand, b.expand),
        }
    }
    pub(super) fn max_span_px(self, other: Self) -> f32 {
        (self.x - other.x)
            .abs()
            .max((self.y - other.y).abs())
            .max((self.w - other.w).abs())
            .max((self.h - other.h).abs())
            .max((self.r - other.r).abs())
            .max((self.s - other.s).abs())
            .max((self.sh - other.sh).abs())
    }
}

struct ShellAnimTrack {
    motion: ShellMotionModel,
    to: ShellTarget,
    start_us: u64,
    motion_start_ms: u64,
    duration_us: u64,
}
impl ShellTarget {
    fn metrics(self) -> StateMetricsDip {
        StateMetricsDip {
            width: self.w,
            height: self.h,
            corner_radius: self.r,
            shoulder: self.s,
            shoulder_height: self.sh,
            top_gap: self.y,
        }
    }
}
impl ShellAnimTrack {
    fn at_offset_ms(&self, offset_ms: u64) -> ShellTarget {
        if offset_ms.saturating_mul(1_000) >= self.duration_us {
            return self.to;
        }
        let m = self.motion.sample(self.motion_start_ms + offset_ms);
        ShellTarget {
            x: self.to.x + (self.to.w - m.width) / 2.,
            y: m.top_gap,
            w: m.width,
            h: m.height,
            r: m.corner_radius,
            s: m.shoulder,
            sh: m.shoulder_height,
            ..self.to
        }
    }
    fn sample(&self, now_us: u64) -> ShellTarget {
        let elapsed_us = now_us.saturating_sub(self.start_us);
        if elapsed_us >= self.duration_us {
            return self.to;
        }
        self.at_offset_ms(us_to_ms(elapsed_us))
    }
    fn is_done(&self, now_us: u64) -> bool {
        now_us.saturating_sub(self.start_us) >= self.duration_us
    }
}
/// Retained GPU-composited shell: 1 `ShapeVisual` body + 1 flattened `LayerVisual`
/// holding the opaque notch body and 2 DPI-cached concave shoulder sprites,
/// all bound via persistent `ExpressionAnimation`s to `props`.
pub(super) struct RetainedShell {
    linear: LinearEasingFunction,
    ease_out: CubicBezierEasingFunction,
    shell_anims: [ScalarKeyFrameAnimation; 7],
    shell_prop_keys: [HSTRING; 7],
    fade_anim: ScalarKeyFrameAnimation,
    color_anim: ColorKeyFrameAnimation,
    pub(super) props: CompositionPropertySet,
    pub(super) notch_backdrop_layer: ContainerVisual,
    backdrop_left_shoulder: SpriteVisual,
    backdrop_right_shoulder: SpriteVisual,
    backdrop_notch_body: SpriteVisual,
    pub(super) notch_layer: LayerVisual,
    pub(super) notch_body: SpriteVisual,
    notch_body_compact: SpriteVisual,
    pub(super) smart_peek_hit: SpriteVisual,
    pub(super) backdrop_body_visual: SpriteVisual,
    pub(super) body_visual: ShapeVisual,
    pub(super) body_geom: CompositionRoundedRectangleGeometry,
    pub(super) body_brush: CompositionColorBrush,
    body_stroke_brush: CompositionColorBrush,
    pub(super) left_shoulder: SpriteVisual,
    pub(super) right_shoulder: SpriteVisual,
    capsule_clip: CompositionGeometricClip,
    notch_clip_geom: CompositionRoundedRectangleGeometry,
    notch_clip: CompositionGeometricClip,
    active_clip_is_notch: bool,
    shoulder_surfaces: Option<(CompositionDrawingSurface, CompositionDrawingSurface)>,
    notch_masks: Option<(CompositionBrush, CompositionBrush, CompositionBrush)>,
    shoulder_cache_key: Option<(u32, SurfaceSkin, bool)>,
    body_shape: CompositionSpriteShape,
    current_stroke: Option<((u8, u8, u8, u8), u32)>,
    smart_peek_visual: bool,
    capsule_opacity_track: ScalarAnimTrack,
    notch_track: ScalarAnimTrack,
    color_track: ColorAnimTrack,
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
            ("R", 12.0),
            ("S", 12.0),
            ("SH", 14.0),
            ("Notch", 1.0),
            ("NotchAlpha", 1.0),
            ("BackdropActive", 0.0),
            ("CornerDim", 76.0),
            ("CapsuleOpacity", 1.0),
            ("CanvasW", 480.0),
            ("CanvasH", 272.0),
        ] {
            props.InsertScalar(&HSTRING::from(name), val)?;
        }

        let body_geom = c.CreateRoundedRectangleGeometry()?;
        let initial_body_color = Color {
            A: 255,
            R: 3,
            G: 3,
            B: 5,
        };
        let body_brush = c.CreateColorBrushWithColor(initial_body_color)?;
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
        let notch_body_compact = c.CreateSpriteVisual()?;
        let notch_layer = c.CreateLayerVisual()?;
        let notch_children = notch_layer.Children()?;
        // Render shoulders *above* the notch body so their inward overlap tab seamlessly
        // carries the full-width concave rim into the straight vertical walls with zero
        // gap, zero pinch, and zero double-blending inside the flattened LayerVisual.
        notch_children.InsertAtTop(&notch_body)?;
        notch_children.InsertAtTop(&notch_body_compact)?;
        notch_children.InsertAtTop(&left_shoulder)?;
        notch_children.InsertAtTop(&right_shoulder)?;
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
        let capsule_clip = c.CreateGeometricClipWithGeometry(&body_geom)?;
        let notch_clip_geom = c.CreateRoundedRectangleGeometry()?;
        let notch_clip = c.CreateGeometricClipWithGeometry(&notch_clip_geom)?;
        let shell_anims: [ScalarKeyFrameAnimation; 7] = [
            c.CreateScalarKeyFrameAnimation()?,
            c.CreateScalarKeyFrameAnimation()?,
            c.CreateScalarKeyFrameAnimation()?,
            c.CreateScalarKeyFrameAnimation()?,
            c.CreateScalarKeyFrameAnimation()?,
            c.CreateScalarKeyFrameAnimation()?,
            c.CreateScalarKeyFrameAnimation()?,
        ];
        let shell_prop_keys = SHELL_PROP_NAMES.map(HSTRING::from);
        let fade_anim = c.CreateScalarKeyFrameAnimation()?;
        let color_anim = c.CreateColorKeyFrameAnimation()?;
        let ease_out = c.CreateCubicBezierEasingFunction(
            Vector2 { x: 0.22, y: 1.0 },
            Vector2 { x: 0.36, y: 1.0 },
        )?;
        CounterBank::add(&counters.animation_creations, 9);

        CounterBank::inc(&counters.geometry_recreations);

        let shell = Self {
            linear: c.CreateLinearEasingFunction()?,
            ease_out,
            shell_anims,
            shell_prop_keys,
            fade_anim,
            color_anim,
            props,
            notch_backdrop_layer,
            backdrop_left_shoulder,
            backdrop_right_shoulder,
            backdrop_notch_body,
            notch_layer,
            notch_body,
            notch_body_compact,
            smart_peek_hit,
            backdrop_body_visual,
            body_visual,
            body_geom,
            body_brush,
            body_stroke_brush,
            left_shoulder,
            right_shoulder,
            capsule_clip,
            notch_clip_geom,
            notch_clip,
            active_clip_is_notch: true,
            shoulder_surfaces: None,
            notch_masks: None,
            shoulder_cache_key: None,
            body_shape,
            current_stroke: None,
            smart_peek_visual: false,
            capsule_opacity_track: ScalarAnimTrack::static_at(1.0),
            notch_track: ScalarAnimTrack::static_at(1.0),
            color_track: ColorAnimTrack::static_at(initial_body_color),
            track: None,
            current_target: None,
        };
        shell.bind_expressions(c, counters)?;
        Ok(shell)
    }

    pub(super) fn content_clip(&self, is_notch: bool) -> &CompositionGeometricClip {
        if is_notch {
            &self.notch_clip
        } else {
            &self.capsule_clip
        }
    }

    /// Switches `content_container`'s geometric clip only when Notch/Capsule mode flips.
    pub(super) fn sync_content_clip(
        &mut self,
        container: &ContainerVisual,
        is_notch: bool,
    ) -> Result<()> {
        if self.active_clip_is_notch != is_notch {
            self.active_clip_is_notch = is_notch;
            container.SetClip(self.content_clip(is_notch))?;
        }
        Ok(())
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
        self.notch_body_compact
            .StartAnimation(&HSTRING::from("Offset"), &bind("Vector3(m.X,0.0,0.0)")?)?;
        self.backdrop_notch_body
            .StartAnimation(&HSTRING::from("Offset"), &bind("Vector3(m.X,0.0,0.0)")?)?;
        // Inverse size keeps the outer bounds unchanged as the corner tiles scale.
        let extent = "Max(1.0,Min(1.35*m.R,Min(0.5*m.W,m.H-m.SH)))";
        let body_size_expr = format!("Vector2(m.W,m.H)*(m.CornerDim/{extent})");
        let body_scale_expr = format!("Vector3({extent}/m.CornerDim,{extent}/m.CornerDim,1.0)");
        self.notch_body
            .StartAnimation(&HSTRING::from("Size"), &bind(&body_size_expr)?)?;
        self.notch_body
            .StartAnimation(&HSTRING::from("Scale"), &bind(&body_scale_expr)?)?;
        self.notch_body_compact
            .StartAnimation(&HSTRING::from("Size"), &bind(&body_size_expr)?)?;
        self.notch_body_compact
            .StartAnimation(&HSTRING::from("Scale"), &bind(&body_scale_expr)?)?;
        // DPI- and scale-invariant crossfade keeps the NineGrid rim at ~1 DIP across
        // compact (extent/S = 16.2/12 = 1.35) and expanded (extent/S = 32.4/16 = 2.025).
        let compact_op_expr =
            format!("Clamp((1.95 - ({extent} / Max(1.0, m.S))) / 0.55, 0.0, 1.0)");
        self.notch_body_compact
            .StartAnimation(&HSTRING::from("Opacity"), &bind(&compact_op_expr)?)?;
        self.backdrop_notch_body
            .StartAnimation(&HSTRING::from("Size"), &bind(&body_size_expr)?)?;
        self.backdrop_notch_body
            .StartAnimation(&HSTRING::from("Scale"), &bind(&body_scale_expr)?)?;
        // Drawn shoulders sit above `notch_body` with exact curve endpoints at `m.X` and
        // `m.X + m.W`, plus a 0.25 * m.S inward tab so the opaque fill and inner concave
        // rim seamlessly meet `notch_body`'s vertical walls with zero gap or pinch.
        self.left_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(m.X - m.S, 0.0, 0.0)")?,
        )?;
        self.left_shoulder
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.S * 1.25, m.SH)")?)?;
        self.left_shoulder
            .StartAnimation(&HSTRING::from("Opacity"), &bind("m.S > 0.5 ? 1.0 : 0.0")?)?;
        // Backdrop masks live in a plain ContainerVisual (not flattened), so keep them
        // strictly non-overlapping against `backdrop_notch_body` to avoid double blur.
        self.backdrop_left_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(m.X - m.S, 0.0, 0.0)")?,
        )?;
        self.backdrop_left_shoulder
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.S, m.SH)")?)?;
        self.backdrop_left_shoulder
            .StartAnimation(&HSTRING::from("Opacity"), &bind("m.S > 0.5 ? 1.0 : 0.0")?)?;

        self.right_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(m.X + m.W - m.S * 0.25, 0.0, 0.0)")?,
        )?;
        self.right_shoulder
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.S * 1.25, m.SH)")?)?;
        self.right_shoulder
            .StartAnimation(&HSTRING::from("Opacity"), &bind("m.S > 0.5 ? 1.0 : 0.0")?)?;
        self.backdrop_right_shoulder.StartAnimation(
            &HSTRING::from("Offset"),
            &bind("Vector3(m.X + m.W, 0.0, 0.0)")?,
        )?;
        self.backdrop_right_shoulder
            .StartAnimation(&HSTRING::from("Size"), &bind("Vector2(m.S, m.SH)")?)?;
        self.backdrop_right_shoulder
            .StartAnimation(&HSTRING::from("Opacity"), &bind("m.S > 0.5 ? 1.0 : 0.0")?)?;

        // Rounded geometric clip for Notch mode extends above the top screen edge by `m.R`
        // so the top stays flat against the bezel while bottom corners clip cleanly at `m.R`.
        // Capsule mode reuses `&self.body_geom` directly via `self.capsule_clip`.
        self.notch_clip_geom
            .StartAnimation(&HSTRING::from("Offset"), &bind("Vector2(m.X, m.Y - m.R)")?)?;
        self.notch_clip_geom.StartAnimation(
            &HSTRING::from("Size"),
            &bind("Vector2(m.W, Max(m.H, m.R) + m.R)")?,
        )?;
        self.notch_clip_geom
            .StartAnimation(&HSTRING::from("CornerRadius"), &bind("Vector2(m.R, m.R)")?)?;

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
        // Invalidate cached key-line stroke so `set_key_line` re-applies for the new skin.
        self.current_stroke = None;

        let corner = notch_corner_dim(dpi);
        let dim = notch_shoulder_dim(dpi);
        let dim_h = notch_shoulder_height_dim(dim);
        self.props
            .InsertScalar(&HSTRING::from("CornerDim"), corner)?;

        let expanded_stroke = if ra > 0 && rim_thickness > 0.0 {
            notch_rim_surface_stroke_width(corner, expanded_corner_extent_dip(), rim_thickness)
        } else {
            0.0
        };
        let compact_stroke = if ra > 0 && rim_thickness > 0.0 {
            notch_rim_surface_stroke_width(corner, compact_corner_extent_dip(), rim_thickness)
        } else {
            0.0
        };

        let surface = build_notch_body_surface(
            graphics,
            d2d_factory,
            corner,
            notch_opaque,
            rim_rgba_comp,
            expanded_stroke,
            counters,
        )?;
        let compact_surface = build_notch_body_surface(
            graphics,
            d2d_factory,
            corner,
            notch_opaque,
            rim_rgba_comp,
            compact_stroke,
            counters,
        )?;

        let grid = c.CreateNineGridBrush()?;
        let source = c.CreateSurfaceBrushWithSurface(&surface)?;
        source.SetStretch(CompositionStretch::Fill)?;
        source.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        grid.SetSource(&source)?;
        grid.SetInsetsWithValues(corner, 0., corner, corner)?;
        self.notch_body.SetBrush(&grid)?;

        let compact_grid = c.CreateNineGridBrush()?;
        let compact_source = c.CreateSurfaceBrushWithSurface(&compact_surface)?;
        compact_source.SetStretch(CompositionStretch::Fill)?;
        compact_source.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        compact_grid.SetSource(&compact_source)?;
        compact_grid.SetInsetsWithValues(corner, 0., corner, corner)?;
        self.notch_body_compact.SetBrush(&compact_grid)?;

        let shoulder_rim =
            (ra > 0 && rim_thickness > 0.0).then_some((rim_rgba_comp, rim_thickness));
        let left = build_shoulder_surface(
            graphics,
            d2d_factory,
            ShoulderSpec {
                dim,
                dim_h,
                is_left: true,
                with_tab: true,
                fill: notch_opaque,
                rim: shoulder_rim,
            },
            counters,
        )?;
        let right = build_shoulder_surface(
            graphics,
            d2d_factory,
            ShoulderSpec {
                dim,
                dim_h,
                is_left: false,
                with_tab: true,
                fill: notch_opaque,
                rim: shoulder_rim,
            },
            counters,
        )?;
        // Non-overlapping pure-fill shoulder masks for `HostBackdropBrush` blur.
        let left_mask_surface = build_shoulder_surface(
            graphics,
            d2d_factory,
            ShoulderSpec {
                dim,
                dim_h,
                is_left: true,
                with_tab: false,
                fill: notch_opaque,
                rim: None,
            },
            counters,
        )?;
        let right_mask_surface = build_shoulder_surface(
            graphics,
            d2d_factory,
            ShoulderSpec {
                dim,
                dim_h,
                is_left: false,
                with_tab: false,
                fill: notch_opaque,
                rim: None,
            },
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

        let lb_mask = c.CreateSurfaceBrushWithSurface(&left_mask_surface)?;
        lb_mask.SetStretch(CompositionStretch::Fill)?;
        lb_mask.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        let rb_mask = c.CreateSurfaceBrushWithSurface(&right_mask_surface)?;
        rb_mask.SetStretch(CompositionStretch::Fill)?;
        rb_mask.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;

        self.shoulder_surfaces = Some((left, right));
        self.notch_masks = Some((grid.cast()?, lb_mask.cast()?, rb_mask.cast()?));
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
        &mut self,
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
                let target_color = Color {
                    A: params.tint_alpha,
                    R: r,
                    G: g,
                    B: b,
                };
                self.body_brush.SetColor(target_color)?;
                self.color_track = ColorAnimTrack::static_at(target_color);
                self.props
                    .InsertScalar(&HSTRING::from("BackdropActive"), 1.0)?;
                self.props.InsertScalar(
                    &HSTRING::from("NotchAlpha"),
                    params.tint_alpha as f32 / 255.0,
                )?;
                return Ok(());
            }
        }
        self.clear_backdrop()?;
        let fallback_color = Color {
            A: fallback_a,
            R: r,
            G: g,
            B: b,
        };
        self.body_brush.SetColor(fallback_color)?;
        self.color_track = ColorAnimTrack::static_at(fallback_color);
        self.props
            .InsertScalar(&HSTRING::from("NotchAlpha"), fallback_notch_alpha)?;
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

    #[allow(clippy::too_many_arguments)]
    pub(super) fn set_smart_peek_visual(
        &mut self,
        c: &Compositor,
        active: bool,
        skin: SurfaceSkin,
        dpi: f32,
        duration_ms: u64,
        now_us: u64,
        counters: &CounterBank,
    ) -> Result<()> {
        let opacity_prop = HSTRING::from("CapsuleOpacity");
        let color_prop = HSTRING::from("Color");
        let handle_color = Color {
            A: 255,
            R: 210,
            G: 210,
            B: 218,
        };
        if active {
            self.clear_backdrop()?;
            self.body_shape.SetStrokeThickness(0.0)?;
            self.current_stroke = Some(((0, 0, 0, 0), 0));
            if duration_ms > 0 && !self.smart_peek_visual {
                let live_op = self.capsule_opacity_track.sample(now_us);
                let live_color = self.color_track.sample(now_us);
                let peek_ms = duration_ms.min(240);
                let peek_us = peek_ms.saturating_mul(1_000);

                self.color_anim.InsertKeyFrame(0.0, live_color)?;
                self.color_anim.InsertKeyFrameWithEasingFunction(
                    1.0,
                    handle_color,
                    &self.ease_out,
                )?;
                let mut cspan = self.color_anim.Duration()?;
                cspan.duration = peek_ms as i64 * TICKS_PER_MS;
                self.color_anim.SetDuration(cspan)?;
                self.body_brush.SetColor(handle_color)?;
                self.body_brush
                    .StartAnimation(&color_prop, &self.color_anim)?;
                self.color_track = ColorAnimTrack {
                    from: live_color,
                    to: handle_color,
                    start_us: now_us,
                    duration_us: peek_us,
                };

                self.fade_anim.InsertKeyFrame(0.0, live_op)?;
                self.fade_anim
                    .InsertKeyFrameWithEasingFunction(1.0, 0.42, &self.ease_out)?;
                let mut span = self.fade_anim.Duration()?;
                span.duration = peek_ms as i64 * TICKS_PER_MS;
                self.fade_anim.SetDuration(span)?;
                self.fade_anim
                    .SetDelayTime(windows::Foundation::TimeSpan { duration: 0 })?;
                self.props.InsertScalar(&opacity_prop, 0.42)?;
                self.props.StartAnimation(&opacity_prop, &self.fade_anim)?;
                self.capsule_opacity_track = ScalarAnimTrack {
                    from: live_op,
                    to: 0.42,
                    start_us: now_us,
                    duration_us: peek_us,
                };
                CounterBank::add(&counters.animation_starts, 2);
            } else if !self.smart_peek_visual || duration_ms == 0 {
                self.props.StopAnimation(&opacity_prop)?;
                self.body_brush.StopAnimation(&color_prop)?;
                self.body_brush.SetColor(handle_color)?;
                self.props.InsertScalar(&opacity_prop, 0.42)?;
                self.color_track = ColorAnimTrack::static_at(handle_color);
                self.capsule_opacity_track = ScalarAnimTrack::static_at(0.42);
            }
            self.smart_peek_visual = true;
        } else if self.smart_peek_visual {
            let live_op = self.capsule_opacity_track.sample(now_us);
            let live_color = self.color_track.sample(now_us);
            self.smart_peek_visual = false;
            self.body_brush.StopAnimation(&color_prop)?;
            self.apply_backdrop(
                c,
                skin,
                super::backdrop::is_windows_transparency_enabled(),
                dpi,
            )?;
            let target_color = self.color_track.to;
            self.current_stroke = None;
            self.props.StopAnimation(&opacity_prop)?;
            self.props.InsertScalar(&opacity_prop, 1.0)?;
            if duration_ms > 0 {
                let exit_ms = duration_ms.min(180);
                let exit_us = exit_ms.saturating_mul(1_000);
                self.color_anim.InsertKeyFrame(0.0, live_color)?;
                self.color_anim.InsertKeyFrameWithEasingFunction(
                    1.0,
                    target_color,
                    &self.ease_out,
                )?;
                let mut cspan = self.color_anim.Duration()?;
                cspan.duration = exit_ms as i64 * TICKS_PER_MS;
                self.color_anim.SetDuration(cspan)?;
                self.body_brush
                    .StartAnimation(&color_prop, &self.color_anim)?;
                self.color_track = ColorAnimTrack {
                    from: live_color,
                    to: target_color,
                    start_us: now_us,
                    duration_us: exit_us,
                };

                self.fade_anim.InsertKeyFrame(0.0, live_op)?;
                self.fade_anim
                    .InsertKeyFrameWithEasingFunction(1.0, 1.0, &self.ease_out)?;
                let mut span = self.fade_anim.Duration()?;
                span.duration = exit_ms as i64 * TICKS_PER_MS;
                self.fade_anim.SetDuration(span)?;
                self.fade_anim
                    .SetDelayTime(windows::Foundation::TimeSpan { duration: 0 })?;
                self.props.StartAnimation(&opacity_prop, &self.fade_anim)?;
                self.capsule_opacity_track = ScalarAnimTrack {
                    from: live_op,
                    to: 1.0,
                    start_us: now_us,
                    duration_us: exit_us,
                };
                CounterBank::add(&counters.animation_starts, 2);
            } else {
                self.capsule_opacity_track = ScalarAnimTrack::static_at(1.0);
                self.color_track = ColorAnimTrack::static_at(target_color);
            }
        }
        Ok(())
    }

    pub(super) fn invalidate_surfaces(&mut self) {
        self.shoulder_surfaces = None;
        self.notch_masks = None;
        self.shoulder_cache_key = None;
    }

    pub(super) fn invalidate_system_prefs(&mut self) {
        super::backdrop::invalidate_transparency_cache();
        self.shoulder_cache_key = None;
    }

    /// Submits a one-shot compositor animation from the current live state to `target`.
    /// When `duration_ms == 0` (initial snap or reduced motion), writes scalars immediately.
    pub(super) fn animate_to(
        &mut self,
        target: ShellTarget,
        cue: crate::core::motion::Motion,
        duration_ms: u64,
        now_us: u64,
        counters: &CounterBank,
    ) -> Result<bool> {
        let t0 = std::time::Instant::now();
        if self.current_target.is_some_and(|t| t.approx_eq(target))
            && (duration_ms > 0 || !self.is_animating_at(now_us))
        {
            return Ok(false);
        }
        let was_in_flight = self.track.as_ref().is_some_and(|tr| !tr.is_done(now_us));
        let from = self
            .track
            .as_ref()
            .map(|tr| tr.sample(now_us))
            .or(self.current_target)
            .unwrap_or(target);

        if was_in_flight && duration_ms > 0 {
            CounterBank::inc(&counters.reversal_retargets);
        }

        // Smoothly cross-fade between Notch and Capsule shapes instead of popping in 1 frame.
        let notch_key = HSTRING::from("Notch");
        if duration_ms == 0 {
            self.props.StopAnimation(&notch_key)?;
            self.props.InsertScalar(&notch_key, target.notch)?;
            self.notch_track = ScalarAnimTrack::static_at(target.notch);
        } else if (self.notch_track.to - target.notch).abs() > 0.01 {
            let live_notch = self.notch_track.sample(now_us);
            let fade_ms = duration_ms.clamp(1, 140);
            self.fade_anim.InsertKeyFrame(0.0, live_notch)?;
            self.fade_anim
                .InsertKeyFrameWithEasingFunction(1.0, target.notch, &self.ease_out)?;
            let mut nspan = self.fade_anim.Duration()?;
            nspan.duration = fade_ms as i64 * TICKS_PER_MS;
            self.fade_anim.SetDuration(nspan)?;
            self.fade_anim
                .SetDelayTime(windows::Foundation::TimeSpan { duration: 0 })?;
            self.props.InsertScalar(&notch_key, target.notch)?;
            self.props.StartAnimation(&notch_key, &self.fade_anim)?;
            self.notch_track = ScalarAnimTrack {
                from: live_notch,
                to: target.notch,
                start_us: now_us,
                duration_us: fade_ms.saturating_mul(1_000),
            };
            CounterBank::inc(&counters.animation_starts);
        }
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
        let motion_start_ms = us_to_ms(now_us);
        if duration_ms == 0 {
            motion.snap_to(&target.metrics(), shape, true, motion_start_ms);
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
                motion_start_ms,
            );
        }
        let track = ShellAnimTrack {
            motion,
            to: target,
            start_us: now_us,
            motion_start_ms,
            duration_us: duration_ms.saturating_mul(1_000),
        };
        let values = |s: ShellTarget| [s.x, s.y, s.w, s.h, s.r, s.s, s.sh];
        let target_vals = values(target);
        let grid = shell_key_times(duration_ms);
        let samples: [(f32, [f32; 7]); SHELL_KEY_SAMPLES] = std::array::from_fn(|idx| {
            let (fraction, offset) = grid[idx];
            let vals = if idx + 1 == SHELL_KEY_SAMPLES {
                target_vals
            } else {
                values(track.at_offset_ms(offset))
            };
            (fraction, vals)
        });
        for i in 0..7 {
            let key = &self.shell_prop_keys[i];
            let is_static = duration_ms == 0
                || samples
                    .iter()
                    .all(|(_, s)| (s[i] - target_vals[i]).abs() < 0.001);
            if is_static {
                self.props.StopAnimation(key)?;
                self.props.InsertScalar(key, target_vals[i])?;
                continue;
            }
            let tween = &self.shell_anims[i];
            let mut span = tween.Duration()?;
            span.duration = duration_ms as i64 * TICKS_PER_MS;
            tween.SetDuration(span)?;
            for &(fraction, sample) in &samples {
                tween.InsertKeyFrameWithEasingFunction(fraction, sample[i], &self.linear)?;
            }
            // StartAnimation copies the definition into the compositor commit queue
            // and atomically replaces any running animation without a 1-frame snap.
            self.props.StartAnimation(key, tween)?;
            CounterBank::inc(&counters.animation_starts);
        }
        CounterBank::inc(&counters.property_updates);
        self.track = Some(track);
        self.current_target = Some(target);
        CounterBank::add(&counters.stage_shell_us, t0.elapsed().as_micros() as u64);
        Ok(true)
    }

    pub(super) fn is_animating(&self) -> bool {
        self.is_animating_at(clock_now_us())
    }

    pub(super) fn is_animating_at(&self, now_us: u64) -> bool {
        self.track.as_ref().is_some_and(|t| !t.is_done(now_us))
            || self.capsule_opacity_track.is_active(now_us)
            || self.notch_track.is_active(now_us)
    }

    pub(super) fn room_delay(&self, min_height: f32, now_us: u64) -> u64 {
        let Some(track) = &self.track else { return 0 };
        let elapsed_ms = us_to_ms(now_us.saturating_sub(track.start_us));
        let total_ms = us_to_ms(track.duration_us);
        if elapsed_ms >= total_ms || track.at_offset_ms(elapsed_ms).h >= min_height {
            return 0;
        }
        let (mut lo, mut hi) = (elapsed_ms, total_ms);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if track.at_offset_ms(mid).h >= min_height {
                hi = mid
            } else {
                lo = mid + 1
            }
        }
        lo.saturating_sub(elapsed_ms)
    }
    /// Predicted presentation geometry from the same spring samples as the compositor.
    pub(super) fn current_live(&self) -> Option<ShellTarget> {
        self.current_live_at(clock_now_us())
    }

    pub(super) fn current_live_at(&self, now_us: u64) -> Option<ShellTarget> {
        self.track.as_ref().map(|t| t.sample(now_us))
    }

    /// Last submitted destination target sent to `CompositionPropertySet`.
    pub(super) fn current_target(&self) -> Option<ShellTarget> {
        self.current_target
    }
}

const NOTCH_BODY_STRIP_PX: f32 = 8.0;

fn expanded_corner_extent_dip() -> f32 {
    1.35 * crate::core::layout::EXPANDED_RADIUS_DIP
}

fn compact_corner_extent_dip() -> f32 {
    1.35 * crate::core::layout::COMPACT_NOTCH_RADIUS_DIP
}

/// 2x supersampled NineGrid corner size so rounded corners stay crisp and are
/// never upscaled from 100% through 200%+ monitor DPI.
fn notch_corner_dim(dpi: f32) -> f32 {
    (expanded_corner_extent_dip() * dpi * 2.0)
        .round()
        .clamp(64.0, 256.0)
}

/// 2x supersampled concave shoulder width rounded to a multiple of 4 so the
/// inward `0.25 * dim` overlap tab is an exact integer pixel width at every DPI.
fn notch_shoulder_dim(dpi: f32) -> f32 {
    (((crate::core::layout::NOTCH_EXPANDED_SHOULDER_DIP * dpi * 2.0) / 4.0)
        .round()
        .max(8.0)
        * 4.0)
        .clamp(32.0, 128.0)
}

/// Companion shoulder height preserving the Mac-style `16:18` concave ratio.
fn notch_shoulder_height_dim(dim_w: f32) -> f32 {
    (dim_w
        * (crate::core::layout::NOTCH_EXPANDED_SHOULDER_HEIGHT_DIP
            / crate::core::layout::NOTCH_EXPANDED_SHOULDER_DIP))
        .round()
        .max(dim_w)
}

/// Full `DrawGeometry` stroke width (half clipped to the silhouette mask) so
/// the visible inner hairline matches `rim_thickness * dpi` at `target_extent_dip`.
fn notch_rim_surface_stroke_width(
    corner_dim: f32,
    target_extent_dip: f32,
    rim_thickness: f32,
) -> f32 {
    2.0 * rim_thickness * (corner_dim / target_extent_dip.max(1.0))
}

fn build_notch_body_surface(
    graphics: &CompositionGraphicsDevice,
    factory: &ID2D1Factory1,
    corner: f32,
    notch_opaque: super::d2d::Rgba,
    rim_rgba_comp: super::d2d::Rgba,
    rim_stroke_width: f32,
    counters: &CounterBank,
) -> Result<CompositionDrawingSurface> {
    let strip = NOTCH_BODY_STRIP_PX;
    let w = 2.0 * corner + strip;
    let h = corner + strip;
    let surface = graphics.CreateDrawingSurface(
        Size {
            Width: w,
            Height: h,
        },
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        DirectXAlphaMode::Premultiplied,
    )?;
    CounterBank::inc(&counters.surface_creations);
    CounterBank::inc(&counters.shell_raster_ops);
    with_surface_dc(&surface, counters, |dc, ox, oy| unsafe {
        dc.SetDpi(96., 96.);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.Clear(None);
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let pt = |x: f32, y: f32| Vector2 {
            x: ox + x,
            y: oy + y,
        };
        sink.BeginFigure(pt(0., 0.), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(pt(0., strip));
        for side in [false, true] {
            if side {
                sink.AddLine(pt(corner + strip, h));
            }
            let map = |(x, y): (f32, f32)| {
                if side {
                    pt(corner + strip + corner * x, h - corner * y)
                } else {
                    pt(corner * y, strip + corner * x)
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
        sink.AddLine(pt(w, 0.));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        let brush = dc.CreateSolidColorBrush(&super::d2d::d2d_color(notch_opaque), None)?;
        dc.FillGeometry(&path, &brush, None);
        if rim_rgba_comp.3 > 0 && rim_stroke_width > 0.0 {
            // Stroke left vertical wall, both bottom rounded corners, bottom edge,
            // and right vertical wall in one continuous G1 path so there is zero
            // alpha mismatch, zero thickness step, and zero corner-junction spike.
            let rim_path = factory.CreatePathGeometry()?;
            let rim_sink = rim_path.Open()?;
            rim_sink.BeginFigure(pt(0., 0.), D2D1_FIGURE_BEGIN_HOLLOW);
            rim_sink.AddLine(pt(0., strip));
            for side in [false, true] {
                if side {
                    rim_sink.AddLine(pt(corner + strip, h));
                }
                let map = |(x, y): (f32, f32)| {
                    if side {
                        pt(corner + strip + corner * x, h - corner * y)
                    } else {
                        pt(corner * y, strip + corner * x)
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
            rim_sink.AddLine(pt(w, 0.));
            rim_sink.EndFigure(D2D1_FIGURE_END_OPEN);
            rim_sink.Close()?;
            stroke_inner_rim(
                factory,
                dc,
                &path,
                &rim_path,
                D2D_RECT_F {
                    left: ox,
                    top: oy,
                    right: ox + w,
                    bottom: oy + h,
                },
                rim_rgba_comp,
                rim_stroke_width,
            )?;
        }
        Ok(())
    })?;
    Ok(surface)
}

struct ShoulderSpec {
    dim: f32,
    dim_h: f32,
    is_left: bool,
    with_tab: bool,
    fill: super::d2d::Rgba,
    rim: Option<(super::d2d::Rgba, f32)>,
}

fn build_shoulder_surface(
    graphics: &CompositionGraphicsDevice,
    factory: &ID2D1Factory1,
    spec: ShoulderSpec,
    counters: &CounterBank,
) -> Result<CompositionDrawingSurface> {
    let ShoulderSpec {
        dim,
        dim_h,
        is_left,
        with_tab,
        fill,
        rim,
    } = spec;
    let tab = if with_tab { dim * 0.25 } else { 0.0 };
    let width = dim + tab;
    let surface = graphics.CreateDrawingSurface(
        Size {
            Width: width,
            Height: dim_h,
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
        let color = super::d2d::d2d_color(fill);
        let brush = dc.CreateSolidColorBrush(&color, None)?;
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let pt = |x: f32, y: f32| Vector2 {
            x: ox
                + if is_left {
                    dim * x
                } else {
                    tab + dim * (1. - x)
                },
            y: oy + dim_h * y,
        };
        let inner_edge_x = if is_left { ox + width } else { ox };
        sink.BeginFigure(pt(0., 0.), D2D1_FIGURE_BEGIN_FILLED);
        let [a, b, c] = crate::core::layout::SHOULDER_CURVE;
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(a.0, a.1),
            point2: pt(b.0, b.1),
            point3: pt(c.0, c.1),
        });
        if tab > 0.0 {
            sink.AddLine(Vector2 {
                x: inner_edge_x,
                y: oy + dim_h,
            });
        }
        sink.AddLine(Vector2 {
            x: inner_edge_x,
            y: oy,
        });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        dc.FillGeometry(&path, &brush, None);
        if let Some((rim_rgba_comp, rim_thickness)) = rim {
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
                factory,
                dc,
                &path,
                &rim_path,
                D2D_RECT_F {
                    left: ox,
                    top: oy,
                    right: ox + width,
                    bottom: oy + dim_h,
                },
                rim_rgba_comp,
                2.0 * dim * (rim_thickness / crate::core::layout::NOTCH_EXPANDED_SHOULDER_DIP),
            )?;
        }
        Ok(())
    })?;
    Ok(surface)
}

/// Strokes `rim_path` strictly inside `mask` so the specular rim never bleeds
/// outside the filled silhouette or triggers Win32 `SetWindowRgn` clipping.
unsafe fn stroke_inner_rim(
    factory: &ID2D1Factory1,
    dc: &ID2D1DeviceContext,
    mask: &ID2D1PathGeometry,
    rim_path: &ID2D1PathGeometry,
    bounds: D2D_RECT_F,
    rgba: super::d2d::Rgba,
    stroke_width: f32,
) -> Result<()> {
    let rim_brush = dc.CreateSolidColorBrush(&super::d2d::d2d_color(rgba), None)?;
    let stroke_style = factory.CreateStrokeStyle(
        &D2D1_STROKE_STYLE_PROPERTIES1 {
            startCap: D2D1_CAP_STYLE_FLAT,
            endCap: D2D1_CAP_STYLE_FLAT,
            dashCap: D2D1_CAP_STYLE_FLAT,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 1.0,
            dashStyle: D2D1_DASH_STYLE_SOLID,
            dashOffset: 0.0,
            transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
        },
        None,
    )?;
    let stroke_style_base: ID2D1StrokeStyle = stroke_style.cast()?;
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
    dc.DrawGeometry(rim_path, &rim_brush, stroke_width, &stroke_style_base);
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
    fn notch_rim_widths_match_uniformly_across_dpis_and_states() {
        let (_, thickness) = notch_rim_style(SurfaceSkin::AppleOled);
        for dpi in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
            let corner = notch_corner_dim(dpi);
            let shoulder_dim = notch_shoulder_dim(dpi);
            let expanded_px = expanded_corner_extent_dip() * dpi;
            let compact_px = compact_corner_extent_dip() * dpi;
            // Corner surface is >= ~2x supersampled and never upscaled.
            assert!(
                corner >= expanded_px * 1.95,
                "dpi={dpi}: corner={corner} < 1.95 * {expanded_px}"
            );
            // Shoulder dim is a multiple of 4 so tab = 0.25 * dim is an exact integer.
            assert_eq!(shoulder_dim % 4.0, 0.0);
            assert!(shoulder_dim >= crate::core::layout::NOTCH_EXPANDED_SHOULDER_DIP * dpi * 1.9);

            // Inner visible rim width (half of DrawGeometry stroke_width) matches
            // `thickness * dpi` on screen for both expanded and compact Notch states.
            let exp_surface_stroke =
                notch_rim_surface_stroke_width(corner, expanded_corner_extent_dip(), thickness);
            let exp_screen_px = (exp_surface_stroke * 0.5) * (expanded_px / corner);
            assert!(
                (exp_screen_px - thickness * dpi).abs() < 0.01,
                "dpi={dpi}: expanded rim {exp_screen_px} != {}",
                thickness * dpi
            );

            let cmp_surface_stroke =
                notch_rim_surface_stroke_width(corner, compact_corner_extent_dip(), thickness);
            let cmp_screen_px = (cmp_surface_stroke * 0.5) * (compact_px / corner);
            assert!(
                (cmp_screen_px - thickness * dpi).abs() < 0.01,
                "dpi={dpi}: compact rim {cmp_screen_px} != {}",
                thickness * dpi
            );
        }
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
                w: 96. * dpi,
                h: 36. * dpi,
                r: 12. * dpi,
                s: 12. * dpi,
                sh: 14. * dpi,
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
                    start_us: start * 1_000,
                    motion_start_ms: start,
                    duration_us: 1_000 * 1_000,
                };
                for dt in 0..31 {
                    let s = track.at_offset_ms(dt);
                    assert!((s.x + s.w / 2. - 358. * dpi).abs() < 0.001);
                }
                motion = track.motion;
            }
        }
    }

    #[test]
    fn shell_key_times_65_samples_keep_signature_expand_error_under_quarter_px() {
        let motion = crate::core::motion::Motion {
            profile: crate::core::motion::Profile::SIGNATURE,
            rate: 20.5,
            slow: false,
        };
        let from = 96.0f32;
        let to = 376.0f32; // 280 px SIGNATURE expand
        let duration_ms = motion.settle_horizon_ms((to - from).abs());
        let spring = motion.spring(from, to, None, false);
        let grid = shell_key_times(duration_ms);
        assert_eq!(grid[0].0, 0.0);
        assert_eq!(grid[0].1, 0);
        assert_eq!(grid[SHELL_KEY_SAMPLES - 1].0, 1.0);
        assert_eq!(grid[SHELL_KEY_SAMPLES - 1].1, duration_ms);

        let mut max_interior_err = 0.0f32;
        for w in grid.windows(2) {
            let (f0, t0) = w[0];
            let (f1, t1) = w[1];
            let v0 = spring.position(t0);
            let v1 = spring.position(t1);
            for ms in t0..=t1 {
                let frac = if t1 == t0 {
                    0.0
                } else {
                    (ms - t0) as f32 / (t1 - t0) as f32
                };
                let interp = v0 + (v1 - v0) * frac;
                let exact = spring.position(ms);
                max_interior_err = max_interior_err.max((interp - exact).abs());
            }
            assert!(f1 > f0 || t1 == t0);
        }
        let endpoint_residual = (to - spring.position(duration_ms)).abs();
        let eps = ((to - from).abs() * 0.002).max(0.25);
        assert!(
            max_interior_err < 0.25,
            "max linear-interp error {max_interior_err:.4} px >= 0.25 px over {duration_ms} ms"
        );
        assert!(
            endpoint_residual <= eps,
            "endpoint residual {endpoint_residual:.4} px > {eps:.4} px at {duration_ms} ms"
        );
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
            sh: 12.0,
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
            sh: 18.0,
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
