//! Overlay PNG capture helper for `--snapshot-dir` visual parity audits.

use std::fs;
use std::path::Path;

use crate::render::Backend;
use crate::shell::geometry::OverlayGeometry;

/// Write the current software or window capture buffer to `path` as an
/// RGB PNG composited over `#FFFFFF` and cropped tightly around `geom.local_body`
/// with symmetric margin matching the C++ `save_screen_rect_png` light-backdrop shots.
pub fn save_overlay_png(host: &Backend, geom: &OverlayGeometry, path: &Path) -> Result<(), String> {
    let (buf_w, buf_h, bgra) = host.copy_bgra_pixels();
    if buf_w <= 0 || buf_h <= 0 || bgra.len() < (buf_w as usize) * (buf_h as usize) * 4 {
        return Err("overlay capture surface is empty".into());
    }
    let sf = geom.dpi_scale.max(0.5);
    let pad_dip = 14.0f32;
    let shoulder = geom.metrics.shoulder;
    let top_pad_dip = if geom.shape == crate::core::model::OverlayShape::Notch {
        0.0
    } else {
        crate::core::layout::CAPSULE_TOP_GAP_DIP
    };
    let x0 = ((geom.local_body.x - shoulder - pad_dip) * sf)
        .floor()
        .clamp(0.0, (buf_w - 1) as f32) as usize;
    let y0 = ((geom.local_body.y - top_pad_dip) * sf)
        .floor()
        .clamp(0.0, (buf_h - 1) as f32) as usize;
    let x1 = ((geom.local_body.right() + shoulder + pad_dip) * sf)
        .ceil()
        .clamp((x0 + 1) as f32, buf_w as f32) as usize;
    let y1 = ((geom.local_body.bottom() + pad_dip) * sf)
        .ceil()
        .clamp((y0 + 1) as f32, buf_h as f32) as usize;

    let crop_w = x1 - x0;
    let crop_h = y1 - y0;
    let mut mask = Vec::with_capacity(crop_w * crop_h * 3);
    let mut rgb = vec![255u8; crop_w * crop_h * 3];

    for row in 0..crop_h {
        let src_row = (y0 + row) * (buf_w as usize);
        let dst_row = row * crop_w * 3;
        for col in 0..crop_w {
            let si = (src_row + x0 + col) * 4;
            let b = bgra[si] as u16;
            let g = bgra[si + 1] as u16;
            let r = bgra[si + 2] as u16;
            let a = bgra[si + 3] as u16;
            mask.extend_from_slice(&[a as u8; 3]);
            let inv_a = 255u16.saturating_sub(a);
            // Source is premultiplied BGRA over #FFFFFF background: out = fg + bg*(1 - alpha)
            let di = dst_row + col * 3;
            rgb[di] = (r + inv_a).min(255) as u8;
            rgb[di + 1] = (g + inv_a).min(255) as u8;
            rgb[di + 2] = (b + inv_a).min(255) as u8;
        }
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create_dir_all failed: {e}"))?;
    }
    let masks = path.parent().unwrap_or(Path::new(".")).join("alpha");
    fs::create_dir_all(&masks).map_err(|e| e.to_string())?;
    fs::write(
        masks.join(path.file_name().ok_or("missing snapshot filename")?),
        encode_rgb_png(crop_w as u32, crop_h as u32, &mask),
    )
    .map_err(|e| e.to_string())?;
    let png = encode_rgb_png(crop_w as u32, crop_h as u32, &rgb);
    fs::write(path, png).map_err(|e| format!("write PNG failed: {e}"))
}

pub(crate) fn encode_rgb_png(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    let row_bytes = (width as usize) * 3;
    let mut raw = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for y in 0..height as usize {
        raw.push(0); // filter type 0 (None)
        let start = y * row_bytes;
        raw.extend_from_slice(&rgb[start..start + row_bytes]);
    }

    let zlib = zlib_stored(&raw);
    let mut png = Vec::with_capacity(zlib.len() + 128);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(2); // color type: RGB
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &zlib);
    push_chunk(&mut png, b"IEND", &[]);
    png
}

fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let max_block = 65535usize;
    let blocks = (data.len() / max_block) + 1;
    let mut out = Vec::with_capacity(data.len() + blocks * 5 + 6);
    // Zlib header: CM=8 (deflate), CINFO=7 (32K window), FCHECK
    out.push(0x78);
    out.push(0x01);

    if data.is_empty() {
        out.push(0x01);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(!0u16).to_le_bytes());
    } else {
        let mut offset = 0usize;
        while offset < data.len() {
            let len = (data.len() - offset).min(max_block);
            let is_final = offset + len == data.len();
            out.push(if is_final { 0x01 } else { 0x00 });
            let len_u16 = len as u16;
            out.extend_from_slice(&len_u16.to_le_bytes());
            out.extend_from_slice(&(!len_u16).to_le_bytes());
            out.extend_from_slice(&data[offset..offset + len]);
            offset += len;
        }
    }

    let adler = adler32(data);
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(payload);
    let mut crc = crc32_update(0xFFFF_FFFF, tag);
    crc = crc32_update(crc, payload);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + b as u32) % MOD_ADLER;
        s2 = (s2 + s1) % MOD_ADLER;
    }
    (s2 << 16) | s1
}
