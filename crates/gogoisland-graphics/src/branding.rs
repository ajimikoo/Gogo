use std::io::Cursor;

pub const BRAND_LAVENDER: (u8, u8, u8) = (0xAD, 0xBE, 0xFF);
pub const BRAND_BLUE: (u8, u8, u8) = (0x00, 0x6C, 0xFF);
pub const ICO_SIZES: [u32; 8] = [16, 20, 24, 32, 48, 64, 128, 256];

pub const MASTER_COLOR_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256" fill="none">
  <title>GogoIsland Brand Mark</title>
  <g transform="translate(103 111) rotate(-36)">
    <rect x="-74" y="-33" width="148" height="66" rx="33" fill="#ADBEFF"/>
  </g>
  <g transform="translate(153 145) rotate(-36)">
    <rect x="-74" y="-33" width="148" height="66" rx="33" fill="#006CFF"/>
  </g>
</svg>
"##;

pub const MASTER_MONO_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256" fill="none">
  <title>GogoIsland Brand Mark (Monochrome)</title>
  <defs>
    <mask id="mono-cutout">
      <rect x="0" y="0" width="256" height="256" fill="#FFFFFF"/>
      <g transform="translate(153 145) rotate(-36)">
        <rect x="-86" y="-45" width="172" height="90" rx="45" fill="#000000"/>
      </g>
    </mask>
  </defs>
  <g transform="translate(103 111) rotate(-36)" mask="url(#mono-cutout)">
    <rect x="-74" y="-33" width="148" height="66" rx="33" fill="currentColor"/>
  </g>
  <g transform="translate(153 145) rotate(-36)">
    <rect x="-74" y="-33" width="148" height="66" rx="33" fill="currentColor"/>
  </g>
</svg>
"##;

pub const FORK_PLACEHOLDER_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256" fill="none">
  <title>Fork Replacement Placeholder Icon</title>
  <rect x="28" y="88" width="200" height="80" rx="40" stroke="#9AA3B2" stroke-width="18"/>
  <circle cx="92" cy="128" r="18" fill="#9AA3B2"/>
  <rect x="132" y="114" width="60" height="28" rx="14" fill="#9AA3B2"/>
</svg>
"##;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogoVariant {
    Color,
    MonoWhite,
    MonoBlack,
}

#[derive(Debug, Clone, Copy)]
struct CapsuleSpec {
    cx: f32,
    cy: f32,
    half_spine: f32,
    radius: f32,
    cos_a: f32,
    sin_a: f32,
}

impl CapsuleSpec {
    fn signed_distance(self, x: f32, y: f32) -> f32 {
        let dx = x - self.cx;
        let dy = y - self.cy;
        // Rotate into capsule local coordinates where spine lies along local X.
        let lx = dx * self.cos_a + dy * self.sin_a;
        let ly = -dx * self.sin_a + dy * self.cos_a;
        let clamped_x = lx.clamp(-self.half_spine, self.half_spine);
        let qx = lx - clamped_x;
        (qx * qx + ly * ly).sqrt() - self.radius
    }
}

fn capsules_for_size(size: u32, variant: LogoVariant) -> (CapsuleSpec, CapsuleSpec, f32, f32) {
    let angle_rad = (-36.0_f32).to_radians();
    let cos_a = angle_rad.cos();
    let sin_a = angle_rad.sin();

    // Small tray sizes get optical adjustments so both capsules and the diagonal gap stay legible.
    let (canvas_span, radius, half_spine, sep_shift, min_gap_px) = match size {
        0..=16 => (194.0_f32, 24.0_f32, 35.0_f32, 1.32_f32, 2.45_f32),
        17..=20 => (196.0, 26.0, 36.0, 1.24, 2.45),
        21..=24 => (196.0, 27.0, 37.0, 1.18, 2.35),
        25..=32 => (198.0, 28.0, 38.0, 1.12, 2.15),
        _ => (244.0, 33.0, 41.0, 1.00, 1.60),
    };
    let dx = 25.0 * sep_shift;
    let dy = 17.0 * sep_shift;

    let back = CapsuleSpec {
        cx: 128.0 - dx,
        cy: 128.0 - dy,
        half_spine,
        radius,
        cos_a,
        sin_a,
    };
    let front = CapsuleSpec {
        cx: 128.0 + dx,
        cy: 128.0 + dy,
        half_spine,
        radius,
        cos_a,
        sin_a,
    };

    let px_per_unit = size as f32 / canvas_span;
    let mono_gap_units = match variant {
        LogoVariant::Color => 0.0,
        LogoVariant::MonoWhite | LogoVariant::MonoBlack => (min_gap_px / px_per_unit).max(11.0),
    };

    (back, front, canvas_span, mono_gap_units)
}

pub fn render_logo_rgba(size: u32, variant: LogoVariant) -> Vec<u8> {
    let s = size.max(1);
    let mut out = vec![0u8; (s * s * 4) as usize];
    let (back, front, span, mono_gap_units) = capsules_for_size(s, variant);

    let (back_rgb, front_rgb) = match variant {
        LogoVariant::Color => (BRAND_LAVENDER, BRAND_BLUE),
        LogoVariant::MonoWhite => ((255, 255, 255), (255, 255, 255)),
        LogoVariant::MonoBlack => ((16, 18, 22), (16, 18, 22)),
    };

    // 4x4 stratified supersampling per pixel eliminates aliasing and edge fringing.
    const SS: usize = 4;
    let inv_ss = 1.0 / SS as f32;
    let aa_units = (0.75 * span / s as f32).max(0.5);
    let view_min = 128.0 - span * 0.5;

    for py in 0..s {
        for px in 0..s {
            let mut acc_r = 0.0_f32;
            let mut acc_g = 0.0_f32;
            let mut acc_b = 0.0_f32;
            let mut acc_a = 0.0_f32;

            for sy in 0..SS {
                for sx in 0..SS {
                    let fx = px as f32 + (sx as f32 + 0.5) * inv_ss;
                    let fy = py as f32 + (sy as f32 + 0.5) * inv_ss;
                    let vx = view_min + (fx / s as f32) * span;
                    let vy = view_min + (fy / s as f32) * span;

                    let sd_front = front.signed_distance(vx, vy);
                    let cov_front = ((aa_units * 0.5 - sd_front) / aa_units).clamp(0.0, 1.0);

                    let sd_back_raw = back.signed_distance(vx, vy);
                    let sd_back = if mono_gap_units > 0.0 {
                        // Subtract dilated front capsule from back capsule for diagonal gap.
                        sd_back_raw.max(-(sd_front - mono_gap_units))
                    } else {
                        sd_back_raw
                    };
                    let cov_back = ((aa_units * 0.5 - sd_back) / aa_units).clamp(0.0, 1.0);

                    // Porter-Duff "front OVER back" in linear/premultiplied coverage space.
                    let back_contrib = cov_back * (1.0 - cov_front);
                    let sample_a = cov_front + back_contrib;
                    let sample_r =
                        front_rgb.0 as f32 * cov_front + back_rgb.0 as f32 * back_contrib;
                    let sample_g =
                        front_rgb.1 as f32 * cov_front + back_rgb.1 as f32 * back_contrib;
                    let sample_b =
                        front_rgb.2 as f32 * cov_front + back_rgb.2 as f32 * back_contrib;

                    acc_r += sample_r;
                    acc_g += sample_g;
                    acc_b += sample_b;
                    acc_a += sample_a;
                }
            }

            let samples = (SS * SS) as f32;
            let a = (acc_a / samples).clamp(0.0, 1.0);
            let idx = ((py * s + px) * 4) as usize;
            if a > 1e-4 {
                out[idx] = (acc_r / acc_a).round().clamp(0.0, 255.0) as u8;
                out[idx + 1] = (acc_g / acc_a).round().clamp(0.0, 255.0) as u8;
                out[idx + 2] = (acc_b / acc_a).round().clamp(0.0, 255.0) as u8;
                out[idx + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    out
}

pub fn encode_rgba_png(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<Vec<u8>, png::EncodingError> {
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(Cursor::new(&mut buf), width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(rgba)?;
    }
    Ok(buf)
}

fn encode_bmp_dib_entry(size: u32, rgba: &[u8]) -> Vec<u8> {
    // Standard 32-bit BGRA DIB + 1bpp AND mask expected by all Win32 icon APIs.
    let mask_stride = size.div_ceil(32) * 4;
    let pixel_bytes = (size * size * 4) as usize;
    let mask_bytes = (mask_stride * size) as usize;
    let mut dib = Vec::with_capacity(40 + pixel_bytes + mask_bytes);

    // BITMAPINFOHEADER (40 bytes)
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(size as i32).to_le_bytes());
    dib.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // height doubled for XOR+AND
    dib.extend_from_slice(&1u16.to_le_bytes()); // planes
    dib.extend_from_slice(&32u16.to_le_bytes()); // bpp
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&((pixel_bytes + mask_bytes) as u32).to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());

    // Bottom-up BGRA rows
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            dib.push(rgba[i + 2]);
            dib.push(rgba[i + 1]);
            dib.push(rgba[i]);
            dib.push(rgba[i + 3]);
        }
    }

    // Bottom-up 1bpp AND mask (1 = transparent where alpha == 0)
    for y in (0..size).rev() {
        let mut row = vec![0u8; mask_stride as usize];
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            if rgba[i + 3] == 0 {
                row[(x / 8) as usize] |= 1 << (7 - (x % 8));
            }
        }
        dib.extend_from_slice(&row);
    }

    dib
}

pub fn build_ico(variant: LogoVariant) -> Vec<u8> {
    let entries: Vec<(u32, Vec<u8>)> = ICO_SIZES
        .iter()
        .map(|&sz| {
            let rgba = render_logo_rgba(sz, variant);
            let data = if sz >= 256 {
                encode_rgba_png(sz, sz, &rgba).expect("PNG icon encode")
            } else {
                encode_bmp_dib_entry(sz, &rgba)
            };
            (sz, data)
        })
        .collect();

    let count = entries.len() as u16;
    let mut ico = Vec::new();
    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (entries.len() as u32) * 16;
    for (sz, data) in &entries {
        let dim_byte = if *sz >= 256 { 0u8 } else { *sz as u8 };
        ico.push(dim_byte);
        ico.push(dim_byte);
        ico.push(0); // color count
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }

    for (_, data) in entries {
        ico.extend_from_slice(&data);
    }

    ico
}

pub fn build_color_ico() -> Vec<u8> {
    build_ico(LogoVariant::Color)
}

pub fn build_mono_ico() -> Vec<u8> {
    build_ico(LogoVariant::MonoWhite)
}

pub fn render_tray_contact_sheet_png() -> Vec<u8> {
    // Visual QA sheet: 16, 20, 24, 32px icons on light, dark, and high-contrast surfaces.
    let width = 320u32;
    let height = 180u32;
    let mut canvas = vec![0u8; (width * height * 4) as usize];
    let bands: [((u8, u8, u8), LogoVariant); 3] = [
        ((0xF3, 0xF5, 0xF9), LogoVariant::Color),
        ((0x1C, 0x23, 0x31), LogoVariant::Color),
        ((0x00, 0x00, 0x00), LogoVariant::MonoWhite),
    ];
    let band_h = height / 3;

    for (bi, &(bg, variant)) in bands.iter().enumerate() {
        let y0 = bi as u32 * band_h;
        for y in y0..(y0 + band_h) {
            for x in 0..width {
                let i = ((y * width + x) * 4) as usize;
                canvas[i] = bg.0;
                canvas[i + 1] = bg.1;
                canvas[i + 2] = bg.2;
                canvas[i + 3] = 255;
            }
        }
        let sizes = [16u32, 20, 24, 32];
        for (si, &sz) in sizes.iter().enumerate() {
            let icon = render_logo_rgba(sz, variant);
            let ox = 28 + si as u32 * 72;
            let oy = y0 + (band_h - sz) / 2;
            for iy in 0..sz {
                for ix in 0..sz {
                    let src = ((iy * sz + ix) * 4) as usize;
                    let dst = (((oy + iy) * width + (ox + ix)) * 4) as usize;
                    let a = icon[src + 3] as f32 / 255.0;
                    canvas[dst] =
                        ((icon[src] as f32 * a) + canvas[dst] as f32 * (1.0 - a)).round() as u8;
                    canvas[dst + 1] = ((icon[src + 1] as f32 * a)
                        + canvas[dst + 1] as f32 * (1.0 - a))
                        .round() as u8;
                    canvas[dst + 2] = ((icon[src + 2] as f32 * a)
                        + canvas[dst + 2] as f32 * (1.0 - a))
                        .round() as u8;
                }
            }
        }
    }

    encode_rgba_png(width, height, &canvas).expect("contact sheet PNG encode")
}
