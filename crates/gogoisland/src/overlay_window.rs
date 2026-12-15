use gogoisland_core::{
    hit_test::{HitZone, hit_test_overlay},
    layout::OverlayGeometry,
    model::ResizeStrategy,
};
use gogoisland_graphics::contour::{ContourMetrics, build_contour_polygon_px};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    ALTERNATE, CombineRgn, CreatePolygonRgn, CreateRectRgn, DeleteObject, HRGN, RGN_DIFF,
    SetWindowRgn,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow,
};

pub fn apply_window_geometry(
    hwnd: HWND,
    geom: &OverlayGeometry,
    strategy: ResizeStrategy,
) -> (i32, i32) {
    if !geom.visible {
        unsafe {
            let empty = CreateRectRgn(0, 0, 0, 0);
            let _ = SetWindowRgn(hwnd, empty, true);
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        return (geom.surface_px.x, geom.surface_px.y);
    }

    let (win_x, win_y, win_w, win_h) = match strategy {
        ResizeStrategy::FixedMaxSurface => (
            geom.surface_px.x,
            geom.surface_px.y,
            geom.surface_px.width.max(16),
            geom.surface_px.height.max(16),
        ),
        ResizeStrategy::PerStateResize => {
            let pad_x = ((geom.shoulder_dip + 2.0) * geom.dpi_scale).ceil() as i32;
            let top_gap = (geom.top_gap_dip * geom.dpi_scale).floor() as i32;
            (
                geom.body_px.x - pad_x,
                geom.body_px.y - top_gap,
                (geom.body_px.width + pad_x * 2).max(32),
                (geom.body_px.height + top_gap + 4).max(32),
            )
        }
    };

    unsafe {
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            win_x,
            win_y,
            win_w,
            win_h,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNA);
    }

    let origin_dip_x = win_x as f32 / geom.dpi_scale;
    let origin_dip_y = win_y as f32 / geom.dpi_scale;
    let metrics = ContourMetrics {
        shape: geom.shape,
        visible: geom.visible,
        dpi_scale: geom.dpi_scale,
        left_dip: geom.body_dip.x - origin_dip_x,
        top_dip: geom.body_dip.y - origin_dip_y,
        right_dip: geom.body_dip.right() - origin_dip_x,
        bottom_dip: geom.body_dip.bottom() - origin_dip_y,
        corner_radius_dip: geom.corner_radius_dip,
        shoulder_dip: geom.shoulder_dip,
    };

    let pts = build_contour_polygon_px(&metrics, (0.0, 0.0));
    unsafe {
        if pts.len() >= 3 {
            let win_pts: Vec<POINT> = pts.iter().map(|&(x, y)| POINT { x, y }).collect();
            let hrgn: HRGN = CreatePolygonRgn(&win_pts, ALTERNATE);
            if !hrgn.is_invalid() {
                // SetWindowRgn takes ownership of hrgn on success; delete only if call fails.
                if SetWindowRgn(hwnd, hrgn, true) == 0 {
                    let _ = DeleteObject(hrgn);
                }
            }
        } else {
            let empty_a = CreateRectRgn(0, 0, 1, 1);
            let empty_b = CreateRectRgn(0, 0, 1, 1);
            let _ = CombineRgn(empty_a, empty_a, empty_b, RGN_DIFF);
            let _ = DeleteObject(empty_b);
            let _ = SetWindowRgn(hwnd, empty_a, true);
        }
    }

    (win_x, win_y)
}

pub fn hit_zone_from_client_px(
    geom: &OverlayGeometry,
    win_origin_px: (i32, i32),
    client_x_px: i32,
    client_y_px: i32,
) -> HitZone {
    let dip_x = (win_origin_px.0 + client_x_px) as f32 / geom.dpi_scale;
    let dip_y = (win_origin_px.1 + client_y_px) as f32 / geom.dpi_scale;
    hit_test_overlay(geom, dip_x, dip_y)
}
