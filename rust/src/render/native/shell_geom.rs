//! Anti-aliased Direct2D shell geometry and zero-allocation HWND input region builder.
//!
//! Separates visual rendering (subpixel-accurate, per-primitive antialiased D2D path
//! geometry drawn onto a reusable `CompositionDrawingSurface`) from cross-process Win32
//! input routing (`CreatePolygonRgn` + `SetWindowRgn` with a 1 px AA margin so GDI
//! never clips the antialiased outer fringe).

use windows::{
    core::Result,
    Win32::{
        Foundation::POINT,
        Graphics::{
            Direct2D::{Common::*, *},
            Gdi::*,
        },
    },
};
use windows_numerics::Vector2;

/// Visual contour parameters in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ShellContourPx {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    pub shoulder: f32,
    pub is_notch: bool,
    pub high_contrast: bool,
    pub dpi: f32,
}

impl ShellContourPx {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn from_dip(
        body_x: f32,
        body_y: f32,
        body_w: f32,
        body_h: f32,
        corner_radius: f32,
        shoulder: f32,
        is_notch: bool,
        high_contrast: bool,
        dpi: f32,
    ) -> Self {
        let w = (body_w * dpi).max(0.0);
        let h = (body_h * dpi).max(0.0);
        let r =
            (corner_radius * dpi).clamp(0.0, (w * 0.5).min(h * if is_notch { 1.0 } else { 0.5 }));
        let s = if is_notch {
            (shoulder * dpi).clamp(0.0, (h - r).max(0.0))
        } else {
            0.0
        };
        Self {
            x: body_x * dpi,
            y: body_y * dpi,
            w,
            h,
            radius: r,
            shoulder: s,
            is_notch,
            high_contrast,
            dpi,
        }
    }

    /// Quantized integer key for HWND input region deduplication.
    pub(super) fn region_key(self) -> [i32; 6] {
        [
            self.x.round() as i32,
            self.y.round() as i32,
            self.w.round() as i32,
            self.h.round() as i32,
            self.radius.round() as i32,
            if self.is_notch {
                self.shoulder.round() as i32
            } else {
                -1
            },
        ]
    }

    /// Bounding box in physical pixels (including shoulders and 2 px AA pad),
    /// clamped to `(canvas_w, canvas_h)`.
    pub(super) fn bounds_rect(
        self,
        canvas_w: i32,
        canvas_h: i32,
    ) -> windows::Win32::Foundation::RECT {
        let s = if self.is_notch { self.shoulder } else { 0.0 };
        let left = (self.x - s - 2.0).floor().max(0.0) as i32;
        let top = (self.y - 2.0).floor().max(0.0) as i32;
        let right = (self.x + self.w + s + 2.0).ceil().min(canvas_w as f32) as i32;
        let bottom = (self.y + self.h + 2.0).ceil().min(canvas_h as f32) as i32;
        windows::Win32::Foundation::RECT {
            left: left.min(canvas_w.max(1) - 1),
            top: top.min(canvas_h.max(1) - 1),
            right: right.max(left + 1).min(canvas_w.max(1)),
            bottom: bottom.max(top + 1).min(canvas_h.max(1)),
        }
    }

    /// True if two contours differ by less than 0.25 physical pixels and share style flags.
    pub(super) fn approx_eq(self, other: Self) -> bool {
        self.is_notch == other.is_notch
            && self.high_contrast == other.high_contrast
            && (self.x - other.x).abs() < 0.25
            && (self.y - other.y).abs() < 0.25
            && (self.w - other.w).abs() < 0.25
            && (self.h - other.h).abs() < 0.25
            && (self.radius - other.radius).abs() < 0.25
            && (self.shoulder - other.shoulder).abs() < 0.25
    }
}

/// Paints the anti-aliased shell contour onto the active Direct2D device context.
/// `origin_offset` is `(p.x - dirty_rect.left, p.y - dirty_rect.top)`.
pub(super) fn paint_shell(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    origin_offset: (f32, f32),
    c: ShellContourPx,
) -> Result<()> {
    // SAFETY: `dc` is inside an active BeginDraw/EndDraw transaction on the UI thread.
    unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.Clear(None);

        if c.w <= 0.5 || c.h <= 0.5 {
            return Ok(());
        }

        let fill_color = if c.high_contrast {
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
        let fill_brush = dc.CreateSolidColorBrush(&fill_color, None)?;

        let ox = origin_offset.0 + c.x;
        let oy = origin_offset.1 + c.y;

        if !c.is_notch || c.shoulder <= 0.5 {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: ox,
                    top: oy,
                    right: ox + c.w,
                    bottom: oy + c.h,
                },
                radiusX: c.radius,
                radiusY: c.radius,
            };
            dc.FillRoundedRectangle(&rr, &fill_brush);
            if c.high_contrast {
                let border = dc.CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 1.0,
                    },
                    None,
                )?;
                dc.DrawRoundedRectangle(&rr, &border, 1.5 * c.dpi, None);
            }
            return Ok(());
        }

        // Single continuous closed path for Notch (concave shoulders + rounded bottom corners).
        // Zero seams between shoulders and body, exact left/right symmetry.
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let s = c.shoulder;
        let r = c.radius;

        sink.BeginFigure(Vector2 { x: ox - s, y: oy }, D2D1_FIGURE_BEGIN_FILLED);
        // Top edge spanning left shoulder tip to right shoulder tip.
        sink.AddLine(Vector2 {
            x: ox + c.w + s,
            y: oy,
        });
        // Right concave shoulder arc.
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: Vector2 {
                x: ox + c.w,
                y: oy + s,
            },
            size: D2D_SIZE_F {
                width: s,
                height: s,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        // Right vertical edge down to bottom-right corner arc.
        if c.h - r > s {
            sink.AddLine(Vector2 {
                x: ox + c.w,
                y: oy + c.h - r,
            });
        }
        // Bottom-right convex corner arc.
        if r > 0.25 {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 {
                    x: ox + c.w - r,
                    y: oy + c.h,
                },
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        // Bottom horizontal edge.
        sink.AddLine(Vector2 {
            x: ox + r,
            y: oy + c.h,
        });
        // Bottom-left convex corner arc.
        if r > 0.25 {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 {
                    x: ox,
                    y: oy + c.h - r,
                },
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        // Left vertical edge up to left concave shoulder base.
        if c.h - r > s {
            sink.AddLine(Vector2 { x: ox, y: oy + s });
        }
        // Left concave shoulder arc back to start.
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: Vector2 { x: ox - s, y: oy },
            size: D2D_SIZE_F {
                width: s,
                height: s,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
            arcSize: D2D1_ARC_SIZE_SMALL,
        });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;

        dc.FillGeometry(&path, &fill_brush, None);
        if c.high_contrast {
            let border = dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            dc.DrawGeometry(&path, &border, 1.5 * c.dpi, None);
        }
        Ok(())
    }
}

/// Evaluates symmetric horizontal inset for the HWND input region, omitting
/// redundant collinear vertical-edge rows while preserving exact arc contours.
/// Uses a 1-pixel outward AA guard margin (`aa_pad = 1`) so `SetWindowRgn` never
/// hard-clips the antialiased outer pixels rendered by Direct2D.
pub(super) fn fill_input_region_points(points: &mut Vec<POINT>, [x, y, w, h, r, s]: [i32; 6]) {
    points.clear();
    if w <= 0 || h <= 0 {
        return;
    }
    let aa_pad = 1;
    let total_h = h + aa_pad;
    let row_inset = |row: i32| -> i32 {
        let clamped_row = row.min(h - 1);
        let t = clamped_row as f32 + 0.5;
        let arc = |rad: i32, d: f32| {
            let rf = rad as f32;
            rf - (rf * rf - d * d).max(0.0).sqrt()
        };
        let inset = if t > (h - r) as f32 {
            arc(r, t - (h - r) as f32)
        } else if s < 0 && t < r as f32 {
            arc(r, r as f32 - t)
        } else if s > 0 && t < s as f32 {
            -arc(s, s as f32 - t)
        } else {
            0.0
        };
        inset.round() as i32
    };

    for side in [false, true] {
        let mut prev_px: Option<i32> = None;
        for i in 0..total_h {
            let row = if side { total_h - i - 1 } else { i };
            let inset_px = row_inset(row);
            let px = if side {
                x + w - inset_px + aa_pad
            } else {
                x + inset_px - aa_pad
            };
            let next_same = i + 1 < total_h && {
                let next_row = if side { total_h - (i + 1) - 1 } else { i + 1 };
                let next_inset = row_inset(next_row);
                let next_px = if side {
                    x + w - next_inset + aa_pad
                } else {
                    x + next_inset - aa_pad
                };
                next_px == px
            };
            // Skip interior rows of a straight vertical run (identical x before and after).
            if prev_px == Some(px) && next_same {
                continue;
            }
            prev_px = Some(px);
            for offset in [side as i32, (!side) as i32] {
                points.push(POINT {
                    x: px,
                    y: y + row + offset,
                });
            }
        }
    }
}

pub(super) fn apply_input_region(
    hwnd: windows::Win32::Foundation::HWND,
    points: &mut Vec<POINT>,
    key: [i32; 6],
) -> Result<()> {
    let [x, y, w, h, r, s] = key;
    if w <= 0 || h <= 0 {
        return Ok(());
    }
    // SAFETY: GDI takes ownership of the region handle only on SetWindowRgn success.
    // `bRedraw = false` because visual output is purely DirectComposition (WS_EX_NOREDIRECTIONBITMAP).
    unsafe {
        let region = if s < 0 {
            let d = (r * 2 + 2).max(2);
            CreateRoundRectRgn(x - 1, y - 1, x + w + 2, y + h + 2, d, d)
        } else {
            fill_input_region_points(points, key);
            if points.is_empty() {
                return Ok(());
            }
            CreatePolygonRgn(points, WINDING)
        };
        if region.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        if SetWindowRgn(hwnd, Some(region), false) == 0 {
            let _ = DeleteObject(region.into());
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notch_and_capsule_input_region_points_are_perfectly_symmetric() {
        let mut pts = Vec::new();
        for key in [
            [60, 0, 120, 30, 11, 10],   // Idle notch
            [64, 0, 392, 182, 28, 16],  // Expanded music notch
            [64, 10, 392, 182, 28, -1], // Expanded music capsule
            [80, 10, 192, 30, 15, -1],  // Compact music capsule
        ] {
            fill_input_region_points(&mut pts, key);
            assert!(!pts.is_empty());
            let center_2x = 2 * key[0] + key[2];
            // For every y-row present, min_x + max_x must equal 2*center_x.
            let mut by_y = std::collections::BTreeMap::<i32, (i32, i32)>::new();
            for p in &pts {
                by_y.entry(p.y)
                    .and_modify(|(mn, mx)| {
                        *mn = (*mn).min(p.x);
                        *mx = (*mx).max(p.x);
                    })
                    .or_insert((p.x, p.x));
            }
            for (y, (mn, mx)) in by_y {
                assert_eq!(
                    mn + mx,
                    center_2x,
                    "asymmetry at y={y} for key={key:?}: min={mn}, max={mx}"
                );
            }
        }
    }

    #[test]
    fn shell_contour_clamps_extreme_radii_and_shoulders_cleanly() {
        for dpi in [1.0, 1.25, 1.5, 2.0] {
            let notch =
                ShellContourPx::from_dip(44.0, 0.0, 120.0, 30.0, 11.0, 10.0, true, false, dpi);
            assert!((notch.w - 120.0 * dpi).abs() < 0.01);
            assert!((notch.h - 30.0 * dpi).abs() < 0.01);
            assert!(notch.shoulder <= notch.h - notch.radius + 0.01);

            let capsule =
                ShellContourPx::from_dip(44.0, 10.0, 192.0, 30.0, 20.0, 10.0, false, false, dpi);
            assert_eq!(capsule.shoulder, 0.0);
            assert!(capsule.radius <= capsule.h * 0.5 + 0.01);
        }
    }
}
