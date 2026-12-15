use gogoisland_core::{layout::OverlayGeometry, model::OverlayShape};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContourMetrics {
    pub shape: OverlayShape,
    pub visible: bool,
    pub dpi_scale: f32,
    pub left_dip: f32,
    pub top_dip: f32,
    pub right_dip: f32,
    pub bottom_dip: f32,
    pub corner_radius_dip: f32,
    pub shoulder_dip: f32,
}

impl ContourMetrics {
    pub fn from_geometry(geom: &OverlayGeometry) -> Self {
        Self {
            shape: geom.shape,
            visible: geom.visible,
            dpi_scale: geom.dpi_scale,
            left_dip: geom.body_dip.x - geom.surface_dip.x,
            top_dip: geom.body_dip.y - geom.surface_dip.y,
            right_dip: geom.body_dip.right() - geom.surface_dip.x,
            bottom_dip: geom.body_dip.bottom() - geom.surface_dip.y,
            corner_radius_dip: geom.corner_radius_dip,
            shoulder_dip: geom.shoulder_dip,
        }
    }
}

pub fn build_contour_polygon_px(
    metrics: &ContourMetrics,
    offset_px: (f32, f32),
) -> Vec<(i32, i32)> {
    if !metrics.visible {
        return Vec::new();
    }
    let scale = metrics.dpi_scale;
    let ox = offset_px.0;
    let oy = offset_px.1;
    let to_px = |x_dip: f32, y_dip: f32| -> (i32, i32) {
        (
            (x_dip * scale + ox).round() as i32,
            (y_dip * scale + oy).round() as i32,
        )
    };

    let l = metrics.left_dip;
    let t = metrics.top_dip;
    let r = metrics.right_dip;
    let b = metrics.bottom_dip;
    let cr = metrics
        .corner_radius_dip
        .min((r - l) * 0.5)
        .min((b - t) * 0.5);
    let s = metrics.shoulder_dip.min(b - t);

    let mut pts = Vec::with_capacity(64);
    const ARC_STEPS: usize = 10;

    match metrics.shape {
        OverlayShape::Notch => {
            // Start at top-left shoulder wing tip and trace clockwise.
            pts.push(to_px(l - s, t));
            pts.push(to_px(r + s, t));

            // Right concave shoulder arc: center (r + s, t + s), from -90 deg to 180 deg.
            if s > 0.0 {
                for i in 1..=ARC_STEPS {
                    let frac = i as f32 / ARC_STEPS as f32;
                    let ang = -std::f32::consts::FRAC_PI_2 - frac * std::f32::consts::FRAC_PI_2;
                    pts.push(to_px(r + s + s * ang.cos(), t + s + s * ang.sin()));
                }
            } else {
                pts.push(to_px(r, t));
            }

            // Right bottom corner arc: center (r - cr, b - cr), from 0 to +90 deg.
            for i in 0..=ARC_STEPS {
                let frac = i as f32 / ARC_STEPS as f32;
                let ang = frac * std::f32::consts::FRAC_PI_2;
                pts.push(to_px(r - cr + cr * ang.cos(), b - cr + cr * ang.sin()));
            }

            // Left bottom corner arc: center (l + cr, b - cr), from +90 to +180 deg.
            for i in 0..=ARC_STEPS {
                let frac = i as f32 / ARC_STEPS as f32;
                let ang = std::f32::consts::FRAC_PI_2 + frac * std::f32::consts::FRAC_PI_2;
                pts.push(to_px(l + cr + cr * ang.cos(), b - cr + cr * ang.sin()));
            }

            // Left concave shoulder arc: center (l - s, t + s), from 0 to -90 deg.
            if s > 0.0 {
                for i in 0..ARC_STEPS {
                    let frac = i as f32 / ARC_STEPS as f32;
                    let ang = -frac * std::f32::consts::FRAC_PI_2;
                    pts.push(to_px(l - s + s * ang.cos(), t + s + s * ang.sin()));
                }
            }
        }
        OverlayShape::Capsule => {
            // Rounded rectangle traced clockwise: top-right, bottom-right, bottom-left, top-left.
            for i in 0..=ARC_STEPS {
                let ang = -std::f32::consts::FRAC_PI_2
                    + (i as f32 / ARC_STEPS as f32) * std::f32::consts::FRAC_PI_2;
                pts.push(to_px(r - cr + cr * ang.cos(), t + cr + cr * ang.sin()));
            }
            for i in 0..=ARC_STEPS {
                let ang = (i as f32 / ARC_STEPS as f32) * std::f32::consts::FRAC_PI_2;
                pts.push(to_px(r - cr + cr * ang.cos(), b - cr + cr * ang.sin()));
            }
            for i in 0..=ARC_STEPS {
                let ang = std::f32::consts::FRAC_PI_2
                    + (i as f32 / ARC_STEPS as f32) * std::f32::consts::FRAC_PI_2;
                pts.push(to_px(l + cr + cr * ang.cos(), b - cr + cr * ang.sin()));
            }
            for i in 0..=ARC_STEPS {
                let ang = std::f32::consts::PI
                    + (i as f32 / ARC_STEPS as f32) * std::f32::consts::FRAC_PI_2;
                pts.push(to_px(l + cr + cr * ang.cos(), t + cr + cr * ang.sin()));
            }
        }
    }

    pts
}
