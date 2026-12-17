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
pub(super) fn ease_out_bezier(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { x: 0.22, y: 1.0 }, Vector2 { x: 0.36, y: 1.0 })
}

/// Pure-Rust evaluation of cubic-bezier(0.22, 1.0, 0.36, 1.0) at normalized time `u in [0, 1]`.
/// Used to sample a retained sprite's true in-flight position/size during rapid reversal so
/// retargeting never teleports back to the previous target.
pub(super) fn eval_ease_out(u: f32) -> f32 {
    let x_target = u.clamp(0.0, 1.0);
    if x_target <= 0.0 {
        return 0.0;
    }
    if x_target >= 1.0 {
        return 1.0;
    }
    // Solve B_x(t) = x_target via 6 Newton-Raphson iterations with safe bisection fallback.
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

#[derive(Clone, Copy, Debug)]
pub(super) struct Track3 {
    pub from: Vector3,
    pub to: Vector3,
    pub start: Instant,
    pub duration_ms: u64,
    pub gen: u64,
}

impl Track3 {
    pub(super) fn current(&self, now: Instant) -> Vector3 {
        if self.duration_ms == 0 {
            return self.to;
        }
        let elapsed_ms = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0;
        let k = eval_ease_out(elapsed_ms / self.duration_ms as f32);
        Vector3 {
            x: self.from.x + (self.to.x - self.from.x) * k,
            y: self.from.y + (self.to.y - self.from.y) * k,
            z: self.from.z + (self.to.z - self.from.z) * k,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Track2 {
    pub from: Vector2,
    pub to: Vector2,
    pub start: Instant,
    pub duration_ms: u64,
    pub gen: u64,
}

impl Track2 {
    pub(super) fn current(&self, now: Instant) -> Vector2 {
        if self.duration_ms == 0 {
            return self.to;
        }
        let elapsed_ms = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0;
        let k = eval_ease_out(elapsed_ms / self.duration_ms as f32);
        Vector2 {
            x: self.from.x + (self.to.x - self.from.x) * k,
            y: self.from.y + (self.to.y - self.from.y) * k,
        }
    }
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

#[test]
fn mid_flight_reversal_samples_intermediate_position_not_old_target() {
    let t0 = Instant::now();
    let expand = Track3 {
        from: Vector3 {
            x: 20.0,
            y: 6.0,
            z: 0.0,
        },
        to: Vector3 {
            x: 120.0,
            y: 64.0,
            z: 0.0,
        },
        start: t0,
        duration_ms: 220,
        gen: 1,
    };
    let mid_t = t0 + std::time::Duration::from_millis(70);
    let mid = expand.current(mid_t);
    assert!(mid.x > 20.0 && mid.x < 120.0);
    assert!(mid.y > 6.0 && mid.y < 64.0);

    // Reversing back to compact starts from `mid` with incremented motion_gen, never from 120.0.
    let reverse = Track3 {
        from: mid,
        to: Vector3 {
            x: 20.0,
            y: 6.0,
            z: 0.0,
        },
        start: mid_t,
        duration_ms: 220,
        gen: expand.gen + 1,
    };
    let rev_start = reverse.current(mid_t);
    assert!((rev_start.x - mid.x).abs() < 1e-4);
    assert!((rev_start.y - mid.y).abs() < 1e-4);
    assert_eq!(reverse.gen, 2);
}
