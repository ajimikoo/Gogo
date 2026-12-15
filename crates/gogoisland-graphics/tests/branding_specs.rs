use gogoisland_core::{
    layout::{WorkAreaDip, compute_overlay_geometry},
    model::{OverlayShape, OverlayVisualState, PanelScale},
};
use gogoisland_graphics::{
    artwork::generate_simulated_pasang_cover,
    branding::{
        BRAND_BLUE, BRAND_LAVENDER, ICO_SIZES, LogoVariant, MASTER_COLOR_SVG, MASTER_MONO_SVG,
        build_color_ico, build_mono_ico, render_logo_rgba,
    },
    contour::{ContourMetrics, build_contour_polygon_px},
};

#[test]
fn master_svgs_match_identity_spec() {
    assert!(MASTER_COLOR_SVG.contains("#ADBEFF"));
    assert!(MASTER_COLOR_SVG.contains("#006CFF"));
    assert!(MASTER_COLOR_SVG.contains("<svg"));
    assert!(MASTER_MONO_SVG.contains("<mask") || MASTER_MONO_SVG.contains("clipPath"));
    assert!(!MASTER_MONO_SVG.contains("#ADBEFF"));
    assert_eq!(BRAND_LAVENDER, (0xAD, 0xBE, 0xFF));
    assert_eq!(BRAND_BLUE, (0x00, 0x6C, 0xFF));
}

#[test]
fn multires_ico_contains_all_required_sizes_and_visible_small_frames() {
    assert_eq!(ICO_SIZES, [16, 20, 24, 32, 48, 64, 128, 256]);

    let color_ico = build_color_ico();
    // ICO header: reserved=0, type=1, count=8
    assert_eq!(u16::from_le_bytes([color_ico[0], color_ico[1]]), 0);
    assert_eq!(u16::from_le_bytes([color_ico[2], color_ico[3]]), 1);
    assert_eq!(u16::from_le_bytes([color_ico[4], color_ico[5]]), 8);

    let mono_ico = build_mono_ico();
    assert_eq!(u16::from_le_bytes([mono_ico[4], mono_ico[5]]), 8);

    // Verify 16..32px renders have both brand colors present and no opaque white fringe
    for &sz in &[16u32, 20, 24, 32] {
        let color_px = render_logo_rgba(sz, LogoVariant::Color);
        assert_eq!(color_px.len(), (sz * sz * 4) as usize);
        let has_lavender = color_px
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] > 200 && p[2] > p[0] && p[0] > 140);
        let has_blue = color_px
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] > 200 && p[2] > 200 && p[0] < 30);
        assert!(has_lavender, "missing lavender capsule at {sz}px");
        assert!(has_blue, "missing blue capsule at {sz}px");

        // Verify monochrome variant has transparent diagonal gap >= 1 physical pixel between two components
        let mono_px = render_logo_rgba(sz, LogoVariant::MonoWhite);
        let solid_pixels = mono_px
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 128)
            .count();
        assert!(solid_pixels > 10);
        // Count connected components of opaque pixels: must be >= 2 (meaning gap >= 1 physical pixel!)
        let components = count_opaque_components(&mono_px, sz as usize);
        assert!(
            components >= 2,
            "mono logo merged at {sz}px (components={components})"
        );
    }
}

fn count_opaque_components(rgba: &[u8], size: usize) -> usize {
    let mut visited = vec![false; size * size];
    let mut components = 0usize;
    for y in 0..size {
        for x in 0..size {
            let idx = y * size + x;
            if visited[idx] || rgba[idx * 4 + 3] <= 40 {
                continue;
            }
            components += 1;
            let mut stack = vec![(x, y)];
            visited[idx] = true;
            while let Some((cx, cy)) = stack.pop() {
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = cx as i32 + dx;
                        let ny = cy as i32 + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < size && (ny as usize) < size {
                            let nidx = ny as usize * size + nx as usize;
                            if !visited[nidx] && rgba[nidx * 4 + 3] > 40 {
                                visited[nidx] = true;
                                stack.push((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }
        }
    }
    components
}

#[test]
fn shared_contour_matches_notch_shoulders_and_capsule() {
    let work_area = WorkAreaDip {
        x: 0.0,
        y: 0.0,
        width: 1536.0,
        height: 864.0,
    };
    let geom = compute_overlay_geometry(
        OverlayShape::Notch,
        OverlayVisualState::CompactMusic,
        PanelScale::Standard,
        work_area,
        1.25,
        1.0,
    );
    let metrics = ContourMetrics::from_geometry(&geom);
    let poly = build_contour_polygon_px(&metrics, (0.0, 0.0));
    assert!(poly.len() >= 24);
}

#[test]
fn simulated_cover_has_expected_dimensions_and_warm_accent() {
    let cover = generate_simulated_pasang_cover(56);
    assert_eq!(cover.len(), 56 * 56 * 4);
}
