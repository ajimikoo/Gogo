/// Generates procedural local album artwork ("Pasang" / "Ranu") in RGBA format.
/// Represents a warm rising sun over deep indigo ocean waves with zero external network assets.
pub fn generate_simulated_pasang_cover(size: u32) -> Vec<u8> {
    let s = size.max(1);
    let mut out = vec![0u8; (s * s * 4) as usize];

    for py in 0..s {
        for px in 0..s {
            let u = (px as f32 + 0.5) / s as f32;
            let v = (py as f32 + 0.5) / s as f32;

            // Warm cream sky gradient
            let mut r = 247.0 - v * 28.0;
            let mut g = 232.0 - v * 46.0;
            let mut b = 210.0 - v * 52.0;

            // Coral-vermilion sun disc
            let dx = u - 0.54;
            let dy = v - 0.36;
            let dist_sun = (dx * dx + dy * dy).sqrt();
            if dist_sun < 0.25 {
                let t = ((0.25 - dist_sun) / 0.02).clamp(0.0, 1.0);
                let sr = 232.0 - v * 24.0;
                let sg = 98.0 - v * 22.0;
                let sb = 54.0;
                r = r * (1.0 - t) + sr * t;
                g = g * (1.0 - t) + sg * t;
                b = b * (1.0 - t) + sb * t;
            }

            // Layered stylized wave bands in the lower half
            let crest = 0.56 - 0.14 * (-((u - 0.35) * 3.8).powi(2)).exp() + 0.05 * (u * 9.0).sin();
            if v > crest {
                let depth = ((v - crest) / (1.0 - crest)).clamp(0.0, 1.0);
                let band = ((v * 24.0 + (u * 12.0).sin() * 0.8).sin() * 0.5 + 0.5) > 0.72;
                if v < crest + 0.032 {
                    // Foam crest
                    r = 242.0;
                    g = 234.0;
                    b = 220.0;
                } else if band {
                    r = 46.0;
                    g = 84.0;
                    b = 128.0;
                } else {
                    r = 16.0 + (1.0 - depth) * 18.0;
                    g = 38.0 + (1.0 - depth) * 34.0;
                    b = 72.0 + (1.0 - depth) * 42.0;
                }
            }

            let idx = ((py * s + px) * 4) as usize;
            out[idx] = r.round().clamp(0.0, 255.0) as u8;
            out[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
            out[idx + 2] = b.round().clamp(0.0, 255.0) as u8;
            out[idx + 3] = 255;
        }
    }

    out
}
