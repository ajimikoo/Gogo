use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crc32fast::Hasher as Crc32;
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use sha2::{Digest, Sha256};

const REQUIRED_PORTABLE_DOCS: [&str; 6] = [
    "LICENSE",
    "THIRD_PARTY_NOTICES.md",
    "README.md",
    "CHANGELOG.md",
    "PROTOTYPE_LIMITATIONS.md",
    "BUILD_FROM_SOURCE.md",
];

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("Gagal membuka {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("Gagal membaca {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

struct ZipEntryRecord {
    name: String,
    crc32: u32,
    comp_size: u32,
    uncomp_size: u32,
    local_header_offset: u32,
}

pub fn create_portable_bundle(
    exe_path: &Path,
    repo_root: &Path,
    zip_out: &Path,
) -> Result<(), String> {
    if !exe_path.exists() {
        return Err(format!(
            "Executable tidak ditemukan: {}",
            exe_path.display()
        ));
    }
    if let Some(parent) = zip_out.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Gagal membuat folder {}: {e}", parent.display()))?;
    }

    let mut entries_to_pack: Vec<(String, PathBuf)> = Vec::new();
    entries_to_pack.push(("gogoisland.exe".to_string(), exe_path.to_path_buf()));

    for doc in REQUIRED_PORTABLE_DOCS {
        let src = repo_root.join(doc);
        if !src.exists() {
            return Err(format!("Berkas rilis wajib hilang: {}", src.display()));
        }
        entries_to_pack.push((doc.to_string(), src));
    }

    for rel in [
        "assets/logo.svg",
        "assets/logo-mono.svg",
        "assets/gogoisland.ico",
    ] {
        let p = repo_root.join(rel);
        if p.exists() {
            entries_to_pack.push((rel.to_string(), p));
        }
    }

    let mut out = Vec::new();
    let mut records = Vec::with_capacity(entries_to_pack.len());

    for (entry_name, src_path) in entries_to_pack {
        let raw = fs::read(&src_path)
            .map_err(|e| format!("Gagal membaca {}: {e}", src_path.display()))?;
        let mut crc = Crc32::new();
        crc.update(&raw);
        let crc32 = crc.finalize();

        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&raw).map_err(|e| e.to_string())?;
        let compressed = enc.finish().map_err(|e| e.to_string())?;

        let name_bytes = entry_name.as_bytes();
        let local_off = out.len() as u32;

        // Local file header (30 bytes + name)
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        out.extend_from_slice(&8u16.to_le_bytes()); // method 8 = deflate
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0x5421u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc32.to_le_bytes());
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&compressed);

        records.push(ZipEntryRecord {
            name: entry_name,
            crc32,
            comp_size: compressed.len() as u32,
            uncomp_size: raw.len() as u32,
            local_header_offset: local_off,
        });
    }

    let cd_offset = out.len() as u32;
    for rec in &records {
        let name_bytes = rec.name.as_bytes();
        out.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x5421u16.to_le_bytes());
        out.extend_from_slice(&rec.crc32.to_le_bytes());
        out.extend_from_slice(&rec.comp_size.to_le_bytes());
        out.extend_from_slice(&rec.uncomp_size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&rec.local_header_offset.to_le_bytes());
        out.extend_from_slice(name_bytes);
    }

    let cd_size = out.len() as u32 - cd_offset;
    let total_entries = records.len() as u16;
    // End of central directory
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&total_entries.to_le_bytes());
    out.extend_from_slice(&total_entries.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    fs::write(zip_out, &out)
        .map_err(|e| format!("Gagal menulis zip {}: {e}", zip_out.display()))?;
    Ok(())
}

pub fn write_sha256_sums(files: &[&Path], out_path: &Path) -> Result<String, String> {
    let mut content = String::new();
    for path in files {
        let digest = sha256_file(path)?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| "Nama file tidak valid".to_string())?;
        content.push_str(&format!("{digest} *{name}\n"));
    }
    fs::write(out_path, &content).map_err(|e| format!("Gagal menulis SHA256SUMS: {e}"))?;
    Ok(content)
}

pub fn verify_portable_bundle(
    zip_path: &Path,
    sums_path: &Path,
    expected_version: &str,
) -> Result<(), String> {
    let sums_text =
        fs::read_to_string(sums_path).map_err(|e| format!("Gagal membaca SHA256SUMS: {e}"))?;
    let zip_name = zip_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Nama zip tidak valid".to_string())?;
    let actual_zip_sha = sha256_file(zip_path)?;

    let recorded = sums_text
        .lines()
        .find_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let (hash, rest) = line.split_once(' ')?;
            let name = rest.trim_start_matches('*').trim();
            (name == zip_name).then_some(hash.trim().to_string())
        })
        .ok_or_else(|| format!("Entri checksum untuk '{zip_name}' tidak ditemukan."))?;

    if !recorded.eq_ignore_ascii_case(&actual_zip_sha) {
        return Err(format!(
            "Checksum rusak untuk '{zip_name}': tercatat {recorded}, aktual {actual_zip_sha}."
        ));
    }

    let zip_bytes = fs::read(zip_path).map_err(|e| format!("Gagal membaca zip: {e}"))?;
    let extracted = parse_and_extract_zip_in_memory(&zip_bytes)?;

    // Also verify extraction onto real filesystem directory
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp_root =
        std::env::temp_dir().join(format!("gogoisland-verify-{}-{unique}", std::process::id()));
    fs::create_dir_all(&temp_root).map_err(|e| e.to_string())?;
    for (name, data) in &extracted {
        let dest = temp_root.join(name);
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        fs::write(&dest, data).map_err(|e| e.to_string())?;
    }

    let check_res = (|| -> Result<(), String> {
        for doc in REQUIRED_PORTABLE_DOCS {
            let p = temp_root.join(doc);
            let meta = fs::metadata(&p)
                .map_err(|_| format!("Dokumen wajib '{doc}' hilang di dalam paket zip."))?;
            if meta.len() == 0 {
                return Err(format!("Dokumen wajib '{doc}' kosong di dalam paket zip."));
            }
        }
        let exe_bytes = fs::read(temp_root.join("gogoisland.exe"))
            .map_err(|_| "gogoisland.exe hilang di dalam paket zip.".to_string())?;
        verify_pe_x64_and_version(&exe_bytes, expected_version)
    })();

    let _ = fs::remove_dir_all(&temp_root);
    check_res
}

fn parse_and_extract_zip_in_memory(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut pos = 0usize;
    let mut out = Vec::new();
    while pos + 4 <= bytes.len() {
        let sig = u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
        if sig == 0x0201_4B50 || sig == 0x0605_4B50 {
            break;
        }
        if sig != 0x0403_4B50 || pos + 30 > bytes.len() {
            return Err("Header lokal ZIP tidak valid.".into());
        }
        let method = u16::from_le_bytes([bytes[pos + 8], bytes[pos + 9]]);
        let expected_crc = u32::from_le_bytes([
            bytes[pos + 14],
            bytes[pos + 15],
            bytes[pos + 16],
            bytes[pos + 17],
        ]);
        let comp_size = u32::from_le_bytes([
            bytes[pos + 18],
            bytes[pos + 19],
            bytes[pos + 20],
            bytes[pos + 21],
        ]) as usize;
        let uncomp_size = u32::from_le_bytes([
            bytes[pos + 22],
            bytes[pos + 23],
            bytes[pos + 24],
            bytes[pos + 25],
        ]) as usize;
        let name_len = u16::from_le_bytes([bytes[pos + 26], bytes[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
        let name_start = pos + 30;
        let data_start = name_start + name_len + extra_len;
        let data_end = data_start + comp_size;
        if data_end > bytes.len() {
            return Err("Ukuran entri ZIP korup / terpotong.".into());
        }
        let name = std::str::from_utf8(&bytes[name_start..name_start + name_len])
            .map_err(|_| "Nama entri ZIP bukan UTF-8.".to_string())?
            .to_string();
        if name.contains("..") || name.starts_with('/') || name.starts_with('\\') {
            return Err(format!("Path traversal ZIP ditolak: {name}"));
        }
        let comp_slice = &bytes[data_start..data_end];
        let raw = match method {
            0 => comp_slice.to_vec(),
            8 => {
                let mut dec = DeflateDecoder::new(comp_slice);
                let mut buf = Vec::with_capacity(uncomp_size);
                dec.read_to_end(&mut buf)
                    .map_err(|e| format!("Gagal mendekompresi '{name}': {e}"))?;
                buf
            }
            other => return Err(format!("Metode kompresi ZIP tidak didukung: {other}")),
        };
        if raw.len() != uncomp_size {
            return Err(format!("Ukuran hasil ekstrak '{name}' tidak cocok."));
        }
        let mut crc = Crc32::new();
        crc.update(&raw);
        if crc.finalize() != expected_crc {
            return Err(format!("CRC32 rusak pada entri '{name}'."));
        }
        out.push((name, raw));
        pos = data_end;
    }
    if out.is_empty() {
        return Err("Arsip ZIP kosong.".into());
    }
    Ok(out)
}

pub fn verify_pe_x64_and_version(pe: &[u8], expected_version: &str) -> Result<(), String> {
    if pe.len() < 0x88 || &pe[0..2] != b"MZ" {
        return Err("gogoisland.exe bukan berkas PE/MZ yang valid.".into());
    }
    let lfanew = u32::from_le_bytes([pe[0x3C], pe[0x3D], pe[0x3E], pe[0x3F]]) as usize;
    if lfanew + 6 > pe.len() || &pe[lfanew..lfanew + 4] != b"PE\0\0" {
        return Err("Header PE\\0\\0 tidak ditemukan pada gogoisland.exe.".into());
    }
    let machine = u16::from_le_bytes([pe[lfanew + 4], pe[lfanew + 5]]);
    if machine != 0x8664 {
        return Err(format!(
            "Arsitektur EXE bukan x64 (0x8664), ditemukan 0x{machine:04X}."
        ));
    }

    let needle_utf16: Vec<u8> = expected_version
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    if !pe
        .windows(needle_utf16.len())
        .any(|w| w == needle_utf16.as_slice())
    {
        return Err(format!(
            "Versi '{expected_version}' tidak ditemukan pada metadata resource gogoisland.exe."
        ));
    }
    Ok(())
}
