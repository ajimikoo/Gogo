pub const SURFACE_BLACK: (u8, u8, u8) = (0x00, 0x00, 0x00);
pub const CONTROL_SECONDARY: (u8, u8, u8) = (0x20, 0x20, 0x24);
pub const TEXT_PRIMARY: (u8, u8, u8) = (0xF5, 0xF5, 0xF7);
pub const TEXT_SECONDARY: (u8, u8, u8) = (0xB3, 0xB3, 0xBB);
pub const TIME_WHITE: (u8, u8, u8) = (0xFF, 0xFF, 0xFF);
pub const FALLBACK_ACCENT: (u8, u8, u8) = (0x80, 0xC7, 0xFF);
pub const WARNING_AMBER: (u8, u8, u8) = (0xFF, 0xB4, 0x5C);
pub const DARK_GLYPH: (u8, u8, u8) = (0x0B, 0x0D, 0x12);

fn linearize_channel(channel: u8) -> f32 {
    let c = channel as f32 / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(rgb: (u8, u8, u8)) -> f32 {
    0.2126 * linearize_channel(rgb.0)
        + 0.7152 * linearize_channel(rgb.1)
        + 0.0722 * linearize_channel(rgb.2)
}

pub fn contrast_ratio(a: (u8, u8, u8), b: (u8, u8, u8)) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (l1, l2) = if la >= lb { (la, lb) } else { (lb, la) };
    (l1 + 0.05) / (l2 + 0.05)
}

pub fn extract_adaptive_accent(rgba: &[u8]) -> (u8, u8, u8) {
    if rgba.len() < 4 {
        return FALLBACK_ACCENT;
    }

    let mut weighted_r = 0.0_f64;
    let mut weighted_g = 0.0_f64;
    let mut weighted_b = 0.0_f64;
    let mut total_weight = 0.0_f64;

    for px in rgba.as_chunks::<4>().0 {
        if px[3] < 64 {
            continue;
        }
        let r = px[0] as f64;
        let g = px[1] as f64;
        let b = px[2] as f64;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let chroma = max_c - min_c;
        let lum = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;

        // Ignore near-black and monochrome noise so accent reflects chromatic cover hue.
        if chroma < 18.0 || lum < 0.08 {
            continue;
        }
        let weight = (chroma / 255.0).powi(2) * (0.4 + lum.min(0.85));
        weighted_r += r * weight;
        weighted_g += g * weight;
        weighted_b += b * weight;
        total_weight += weight;
    }

    if total_weight <= 1e-6 {
        return FALLBACK_ACCENT;
    }

    let mut candidate = (
        (weighted_r / total_weight).round().clamp(0.0, 255.0) as u8,
        (weighted_g / total_weight).round().clamp(0.0, 255.0) as u8,
        (weighted_b / total_weight).round().clamp(0.0, 255.0) as u8,
    );

    // Lift brightness gently if the dominant chromatic tone is too dark on #000000.
    for _ in 0..8 {
        if contrast_ratio(candidate, SURFACE_BLACK) >= 4.5
            && contrast_ratio(candidate, DARK_GLYPH) >= 3.0
        {
            return candidate;
        }
        candidate = (
            candidate.0.saturating_add(16),
            candidate.1.saturating_add(16),
            candidate.2.saturating_add(16),
        );
    }

    if contrast_ratio(candidate, SURFACE_BLACK) >= 4.5
        && contrast_ratio(candidate, DARK_GLYPH) >= 3.0
    {
        candidate
    } else {
        FALLBACK_ACCENT
    }
}
