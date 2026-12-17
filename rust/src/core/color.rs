//! Local accent color extraction from album art.

use super::model::Rgb;

pub const SURFACE_BLACK: Rgb = Rgb {
    r: 0x00,
    g: 0x00,
    b: 0x00,
};
pub const CONTROL_SECONDARY: Rgb = Rgb {
    r: 0x1A,
    g: 0x22,
    b: 0x31,
};
pub const TEXT_PRIMARY: Rgb = Rgb {
    r: 0xF5,
    g: 0xF5,
    b: 0xF7,
};
pub const TEXT_SECONDARY: Rgb = Rgb {
    r: 0xB3,
    g: 0xC1,
    b: 0xD6,
};
pub const TIME_WHITE: Rgb = Rgb {
    r: 0xFF,
    g: 0xFF,
    b: 0xFF,
};
pub const LAGUNA_CYAN: Rgb = Rgb {
    r: 0x05,
    g: 0xCE,
    b: 0xEC,
};
pub const LAGUNA_BLUE: Rgb = Rgb {
    r: 0x14,
    g: 0x6E,
    b: 0xFF,
};
pub const FALLBACK_ACCENT: Rgb = LAGUNA_CYAN;
pub const WARNING_AMBER: Rgb = Rgb {
    r: 0xFF,
    g: 0xB4,
    b: 0x5C,
};
pub const DARK_GLYPH: Rgb = Rgb {
    r: 0x0B,
    g: 0x0D,
    b: 0x12,
};

fn linearize_channel(channel: u8) -> f64 {
    let c = channel as f64 / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG relative luminance of an sRGB color.
pub fn relative_luminance(rgb: Rgb) -> f64 {
    0.2126 * linearize_channel(rgb.r)
        + 0.7152 * linearize_channel(rgb.g)
        + 0.0722 * linearize_channel(rgb.b)
}

/// WCAG contrast ratio between two sRGB colors.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let l1 = la.max(lb);
    let l2 = la.min(lb);
    (l1 + 0.05) / (l2 + 0.05)
}

fn accent_acceptable(candidate: Rgb) -> bool {
    contrast_ratio(candidate, SURFACE_BLACK) >= 4.5 && contrast_ratio(candidate, DARK_GLYPH) >= 3.0
}

/// Extract a readable accent color from RGBA8 pixels.
///
/// Calm, dark or greyscale pixels are ignored; the remaining chromatic pixels
/// are averaged with a chroma/luminance weight. The result is brightened in
/// deterministic steps until it meets contrast targets on the black surface
/// and dark glyphs, falling back to `FALLBACK_ACCENT` (#05CEEC) otherwise.
pub fn accent_from_rgba(rgba: &[u8], width: i32, height: i32) -> Rgb {
    if rgba.len() < 4 {
        return FALLBACK_ACCENT;
    }
    let max_pixels = rgba.len() / 4;
    let pixel_count = if width > 0 && height > 0 {
        ((width as usize).saturating_mul(height as usize)).min(max_pixels)
    } else {
        max_pixels
    };

    let mut wr = 0.0f64;
    let mut wg = 0.0f64;
    let mut wb = 0.0f64;
    let mut total_w = 0.0f64;

    for i in 0..pixel_count {
        let base = i * 4;
        if rgba[base + 3] < 64 {
            continue;
        }
        let r = rgba[base] as f64;
        let g = rgba[base + 1] as f64;
        let b = rgba[base + 2] as f64;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let chroma = max_c - min_c;
        let lum = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
        if chroma < 18.0 || lum < 0.08 {
            continue;
        }
        let weight = (chroma / 255.0).powi(2) * (0.4 + lum.min(0.85));
        wr += r * weight;
        wg += g * weight;
        wb += b * weight;
        total_w += weight;
    }

    if total_w <= 1e-6 {
        return FALLBACK_ACCENT;
    }

    let mut candidate = Rgb {
        r: (wr / total_w).round().clamp(0.0, 255.0) as u8,
        g: (wg / total_w).round().clamp(0.0, 255.0) as u8,
        b: (wb / total_w).round().clamp(0.0, 255.0) as u8,
    };

    for _ in 0..8 {
        if accent_acceptable(candidate) {
            return candidate;
        }
        candidate.r = (candidate.r as i32 + 16).min(255) as u8;
        candidate.g = (candidate.g as i32 + 16).min(255) as u8;
        candidate.b = (candidate.b as i32 + 16).min(255) as u8;
    }

    if accent_acceptable(candidate) {
        return candidate;
    }
    FALLBACK_ACCENT
}
