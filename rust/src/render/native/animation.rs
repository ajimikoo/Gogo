//! Native Composition motion helpers with explicit generation ownership.
//!
//! Shell envelope bounds are driven by the shared analytical `ShellMotionModel`
//! sampled into a `CompositionPropertySet`. Shared elements (artwork, title,
//! header, playback controls) animate smoothly between retained states using
//! restrained cubic-bezier curves without ever fading the entire content tree.

use super::*;
use crate::core::motion::ShellMotionModel;
use windows_numerics::{Vector2, Vector3, Vector4};

/// 100-nanosecond ticks per millisecond for `Windows.Foundation.TimeSpan`.
const TICKS_PER_MS: i64 = 10_000;

/// Restrained Apple-like ease-out curve (fast initial response, gentle settle, zero cartoon bounce).
fn ease_out_bezier(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { x: 0.22, y: 1.0 }, Vector2 { x: 0.36, y: 1.0 })
}

pub(super) fn body(canvas: f32, w: f32, h: f32, gap: f32, shoulder: f32, dpi: f32) -> Vector4 {
    let pad = shoulder.max(0.) * dpi + 2.;
    Vector4 {
        x: (canvas - w) * dpi * 0.5 - pad,
        y: gap * dpi - 1.,
        z: w * dpi + 2. * pad,
        w: h * dpi + 2.,
    }
}

/// Smoothly animates a retained sprite's `Offset` from `from` to `to`,
/// stopping any prior `Offset` animation first so only one owner controls it.
pub(super) fn animate_offset(
    c: &Compositor,
    sprite: &SpriteVisual,
    from: Vector3,
    to: Vector3,
    duration_ms: i64,
) -> Result<()> {
    let prop = HSTRING::from("Offset");
    sprite.StopAnimation(&prop)?;
    if (from.x - to.x).abs() < 0.25 && (from.y - to.y).abs() < 0.25 {
        sprite.SetOffset(to)?;
        return Ok(());
    }
    let easing = ease_out_bezier(c)?;
    let anim = c.CreateVector3KeyFrameAnimation()?;
    anim.InsertKeyFrame(0.0, from)?;
    anim.InsertKeyFrameWithEasingFunction(1.0, to, &easing)?;
    let mut span = anim.Duration()?;
    span.duration = duration_ms.max(1) * TICKS_PER_MS;
    anim.SetDuration(span)?;
    sprite.SetOffset(to)?;
    sprite.StartAnimation(&prop, &anim)
}

/// Smoothly animates a retained sprite's `Size` (used for uniform artwork flight).
pub(super) fn animate_size(
    c: &Compositor,
    sprite: &SpriteVisual,
    from: Vector2,
    to: Vector2,
    duration_ms: i64,
) -> Result<()> {
    let prop = HSTRING::from("Size");
    sprite.StopAnimation(&prop)?;
    if (from.x - to.x).abs() < 0.25 && (from.y - to.y).abs() < 0.25 {
        sprite.SetSize(to)?;
        return Ok(());
    }
    let easing = ease_out_bezier(c)?;
    let anim = c.CreateVector2KeyFrameAnimation()?;
    anim.InsertKeyFrame(0.0, from)?;
    anim.InsertKeyFrameWithEasingFunction(1.0, to, &easing)?;
    let mut span = anim.Duration()?;
    span.duration = duration_ms.max(1) * TICKS_PER_MS;
    anim.SetDuration(span)?;
    sprite.SetSize(to)?;
    sprite.StartAnimation(&prop, &anim)
}

/// Smoothly reveals a newly entering secondary layer (opacity 0 -> 1, optional subtle Y settle).
/// Never used on shared elements whose identity persists across the transition.
pub(super) fn animate_reveal_in(
    c: &Compositor,
    sprite: &SpriteVisual,
    rest_offset: Vector3,
    slide_y_px: f32,
    duration_ms: i64,
) -> Result<()> {
    let opacity_prop = HSTRING::from("Opacity");
    sprite.StopAnimation(&opacity_prop)?;
    let easing = ease_out_bezier(c)?;

    let fade = c.CreateScalarKeyFrameAnimation()?;
    fade.InsertKeyFrame(0.0, 0.0)?;
    fade.InsertKeyFrameWithEasingFunction(1.0, 1.0, &easing)?;
    let mut span = fade.Duration()?;
    span.duration = duration_ms.max(1) * TICKS_PER_MS;
    fade.SetDuration(span)?;
    sprite.SetOpacity(1.0)?;
    sprite.StartAnimation(&opacity_prop, &fade)?;

    if slide_y_px.abs() >= 0.5 {
        let from = Vector3 {
            y: rest_offset.y + slide_y_px,
            ..rest_offset
        };
        animate_offset(c, sprite, from, rest_offset, duration_ms)?;
    } else {
        sprite.SetOffset(rest_offset)?;
    }
    Ok(())
}

/// Immediately snaps a layer to its resting transform and full opacity (reduced motion or settle).
pub(super) fn snap_layer(
    sprite: &SpriteVisual,
    offset: Vector3,
    size: Vector2,
    opacity: f32,
) -> Result<()> {
    let _ = sprite.StopAnimation(&HSTRING::from("Offset"));
    let _ = sprite.StopAnimation(&HSTRING::from("Size"));
    let _ = sprite.StopAnimation(&HSTRING::from("Opacity"));
    sprite.SetOffset(offset)?;
    sprite.SetSize(size)?;
    sprite.SetOpacity(opacity)
}

impl Host {
    pub(in crate::render) fn finish_motion(&mut self) {
        if self.animating {
            let _ = self.bounds.StopAnimation(&HSTRING::from("Body"));
            self.animating = false;
            self.region = None;
            self.geometry_dirty = true;
        }
    }

    pub(in crate::render) fn animate(
        &mut self,
        motion: &ShellMotionModel,
        t: u64,
        canvas: f32,
    ) -> Result<()> {
        self.motion_gen = self.motion_gen.wrapping_add(1);
        self.finish_motion();
        if motion.is_settled(t) {
            return Ok(());
        }
        let keys = self.c.CreateVector4KeyFrameAnimation()?;
        let linear = self.c.CreateLinearEasingFunction()?;
        let steps = (1..=250)
            .find(|i| motion.is_settled(t + i * 8))
            .unwrap_or(250);
        for i in 0..=steps {
            let m = motion.sample(t + i * 8);
            keys.InsertKeyFrameWithEasingFunction(
                i as f32 / steps as f32,
                body(canvas, m.width, m.height, m.top_gap, m.shoulder, self.dpi),
                &linear,
            )?;
        }
        let mut duration = keys.Duration()?;
        duration.duration = steps as i64 * 80_000;
        keys.SetDuration(duration)?;
        self.bounds.StartAnimation(&HSTRING::from("Body"), &keys)?;
        self.animating = true;
        Ok(())
    }
}

#[test]
fn centered_envelope_includes_shoulder_at_every_scale() {
    for dpi in [1., 1.25, 1.5, 2.] {
        for scale in [0.9, 1., 1.15] {
            let v = body(520., 392. * scale, 182. * scale, 0., 10. * scale, dpi);
            assert!((v.x + v.z * 0.5 - 260. * dpi).abs() < 0.01);
            assert!(v.z >= 412. * scale * dpi);
        }
    }
}
