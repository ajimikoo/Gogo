use crate::layout::OverlayGeometry;
use crate::model::{OverlayShape, PanelTab};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitZone {
    Outside,
    Body,
    PlayPause,
    Prev,
    Next,
    SeekBar,
    Tab(PanelTab),
    ClosePanel,
}

pub fn point_in_overlay_contour(geom: &OverlayGeometry, x_dip: f32, y_dip: f32) -> bool {
    if !geom.visible || geom.body_dip.width <= 0.0 || geom.body_dip.height <= 0.0 {
        return false;
    }

    let b = geom.body_dip;
    let r = geom
        .corner_radius_dip
        .min(b.width * 0.5)
        .min(b.height * 0.5);

    match geom.shape {
        OverlayShape::Capsule => {
            if !b.contains(x_dip, y_dip) {
                return false;
            }
            point_in_rounded_rect(b.x, b.y, b.right(), b.bottom(), r, x_dip, y_dip)
        }
        OverlayShape::Notch => {
            let s = geom.shoulder_dip.min(b.height);
            // Main body rectangle (top edge flat against work area, bottom corners rounded).
            if b.contains(x_dip, y_dip) {
                if y_dip > b.bottom() - r {
                    if x_dip < b.x + r {
                        let dx = x_dip - (b.x + r);
                        let dy = y_dip - (b.bottom() - r);
                        return dx * dx + dy * dy <= r * r;
                    }
                    if x_dip > b.right() - r {
                        let dx = x_dip - (b.right() - r);
                        let dy = y_dip - (b.bottom() - r);
                        return dx * dx + dy * dy <= r * r;
                    }
                }
                return true;
            }

            // Concave top-left shoulder wing: solid only above the concave quarter-circle arc.
            if s > 0.0 && y_dip >= b.y && y_dip <= b.y + s {
                if x_dip >= b.x - s && x_dip < b.x {
                    let dx = x_dip - (b.x - s);
                    let dy = y_dip - (b.y + s);
                    return dx * dx + dy * dy >= s * s;
                }
                if x_dip > b.right() && x_dip <= b.right() + s {
                    let dx = x_dip - (b.right() + s);
                    let dy = y_dip - (b.y + s);
                    return dx * dx + dy * dy >= s * s;
                }
            }

            false
        }
    }
}

fn point_in_rounded_rect(
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    r: f32,
    x: f32,
    y: f32,
) -> bool {
    if x < left || x > right || y < top || y > bottom {
        return false;
    }
    let cx = if x < left + r {
        Some(left + r)
    } else if x > right - r {
        Some(right - r)
    } else {
        None
    };
    let cy = if y < top + r {
        Some(top + r)
    } else if y > bottom - r {
        Some(bottom - r)
    } else {
        None
    };
    match (cx, cy) {
        (Some(cx), Some(cy)) => {
            let dx = x - cx;
            let dy = y - cy;
            dx * dx + dy * dy <= r * r
        }
        _ => true,
    }
}

pub fn hit_test_overlay(geom: &OverlayGeometry, x_dip: f32, y_dip: f32) -> HitZone {
    if !point_in_overlay_contour(geom, x_dip, y_dip) {
        return HitZone::Outside;
    }

    if geom.close_rect_dip.contains(x_dip, y_dip) {
        return HitZone::ClosePanel;
    }
    if geom.tab_music_rect_dip.contains(x_dip, y_dip) {
        return HitZone::Tab(PanelTab::Music);
    }
    if geom.tab_time_rect_dip.contains(x_dip, y_dip) {
        return HitZone::Tab(PanelTab::Time);
    }
    if geom.tab_device_rect_dip.contains(x_dip, y_dip) {
        return HitZone::Tab(PanelTab::Device);
    }
    if geom.play_pause_rect_dip.contains(x_dip, y_dip) {
        return HitZone::PlayPause;
    }
    if geom.prev_rect_dip.contains(x_dip, y_dip) {
        return HitZone::Prev;
    }
    if geom.next_rect_dip.contains(x_dip, y_dip) {
        return HitZone::Next;
    }
    if geom.seek_bar_rect_dip.contains(x_dip, y_dip) {
        return HitZone::SeekBar;
    }

    HitZone::Body
}
