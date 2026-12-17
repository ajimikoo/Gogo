//! One analytical trajectory. Composition interpolates the sampled envelope
//! and reveal. The HWND region follows the same spring for interprocess input.
use super::*;
use crate::core::motion::ShellMotionModel;
use windows_numerics::Vector4;
pub(super) fn body(canvas: f32, w: f32, h: f32, gap: f32, shoulder: f32, dpi: f32) -> Vector4 {
    let pad = shoulder.max(0.) * dpi + 2.;
    Vector4 {
        x: (canvas - w) * dpi * 0.5 - pad,
        y: gap * dpi - 1.,
        z: w * dpi + 2. * pad,
        w: h * dpi + 2.,
    }
}
pub(super) fn bind_shell(c: &Compositor, shell: &SpriteVisual) -> Result<CompositionPropertySet> {
    let bounds = c.CreatePropertySet()?;
    bounds.InsertVector4(&HSTRING::from("Body"), Vector4::default())?;
    for (property, formula) in [
        ("Size", "Vector2(m.Body.Z, m.Body.W)"),
        ("Offset", "Vector3(m.Body.X, m.Body.Y, 0.0)"),
    ] {
        let expression = c.CreateExpressionAnimationWithExpression(&HSTRING::from(formula))?;
        expression.SetReferenceParameter(&HSTRING::from("m"), &bounds)?;
        shell.StartAnimation(&HSTRING::from(property), &expression)?;
    }
    Ok(bounds)
}
pub(super) fn bind_reveal(
    c: &Compositor,
    bounds: &CompositionPropertySet,
    sprite: &SpriteVisual,
    (edge, bottom): (f32, f32),
) -> Result<()> {
    let expr = c.CreateExpressionAnimationWithExpression(&HSTRING::from(
        "Clamp(Min(m.Body.Z * 0.5 - edge, m.Body.W - bottom) / 12.0, 0.0, 1.0)",
    ))?;
    expr.SetReferenceParameter(&HSTRING::from("m"), bounds)?;
    expr.SetScalarParameter(&HSTRING::from("edge"), edge)?;
    expr.SetScalarParameter(&HSTRING::from("bottom"), bottom - 12.)?;
    sprite.StartAnimation(&HSTRING::from("Opacity"), &expr)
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
