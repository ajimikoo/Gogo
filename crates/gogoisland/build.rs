use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use gogoisland_graphics::branding::{
    FORK_PLACEHOLDER_SVG, MASTER_COLOR_SVG, MASTER_MONO_SVG, build_color_ico, build_mono_ico,
};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../Cargo.toml");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");
    let assets_dir = repo_root.join("assets");

    let color_ico = build_color_ico();
    let mono_ico = build_mono_ico();

    write_if_changed(&assets_dir.join("logo.svg"), MASTER_COLOR_SVG.as_bytes());
    write_if_changed(
        &assets_dir.join("logo-mono.svg"),
        MASTER_MONO_SVG.as_bytes(),
    );
    write_if_changed(
        &assets_dir
            .join("fork-placeholder")
            .join("logo-placeholder.svg"),
        FORK_PLACEHOLDER_SVG.as_bytes(),
    );
    write_if_changed(&assets_dir.join("gogoisland.ico"), &color_ico);
    write_if_changed(&assets_dir.join("gogoisland-mono.ico"), &mono_ico);

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    fs::write(out_dir.join("gogoisland.ico"), &color_ico).unwrap();
    fs::write(out_dir.join("gogoisland-mono.ico"), &mono_ico).unwrap();

    let major: u16 = env::var("CARGO_PKG_VERSION_MAJOR")
        .unwrap()
        .parse()
        .unwrap();
    let minor: u16 = env::var("CARGO_PKG_VERSION_MINOR")
        .unwrap()
        .parse()
        .unwrap();
    let patch: u16 = env::var("CARGO_PKG_VERSION_PATCH")
        .unwrap()
        .parse()
        .unwrap();
    let ver_str = env::var("CARGO_PKG_VERSION").unwrap();

    let rsrc_obj = out_dir.join("gogoisland_rsrc.o");
    let obj_bytes = build_win64_coff_rsrc(&color_ico, (major, minor, patch, 0), &ver_str);
    fs::write(&rsrc_obj, obj_bytes).unwrap();
    println!("cargo:rustc-link-arg-bins={}", rsrc_obj.display());
}

fn write_if_changed(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(existing) = fs::read(path)
        && existing == bytes
    {
        return;
    }
    fs::write(path, bytes).unwrap();
}

// Emits a minimal x86_64 COFF object with a .rsrc section (RT_ICON, RT_GROUP_ICON, RT_VERSION)
// so both MSVC (link.exe) and GNU (rust-lld) embed EXE icon + metadata without rc.exe/windres.exe.
fn build_win64_coff_rsrc(ico: &[u8], version: (u16, u16, u16, u16), ver_str: &str) -> Vec<u8> {
    let icon_entries = parse_ico_images(ico);
    let mut group_icon_dir = Vec::new();
    group_icon_dir.extend_from_slice(&0u16.to_le_bytes()); // idReserved
    group_icon_dir.extend_from_slice(&1u16.to_le_bytes()); // idType = 1 (icon)
    group_icon_dir.extend_from_slice(&(icon_entries.len() as u16).to_le_bytes());
    for (idx, entry) in icon_entries.iter().enumerate() {
        group_icon_dir.push(entry.width_byte);
        group_icon_dir.push(entry.height_byte);
        group_icon_dir.push(entry.color_count);
        group_icon_dir.push(0);
        group_icon_dir.extend_from_slice(&entry.planes.to_le_bytes());
        group_icon_dir.extend_from_slice(&entry.bit_count.to_le_bytes());
        group_icon_dir.extend_from_slice(&(entry.data.len() as u32).to_le_bytes());
        group_icon_dir.extend_from_slice(&((idx + 1) as u16).to_le_bytes()); // nID
    }

    let version_blob = build_vs_version_info(version, ver_str);

    // Resource tree layout:
    // Type 3 (RT_ICON): IDs 1..=N -> lang 0x0409
    // Type 14 (RT_GROUP_ICON): ID 1 -> lang 0x0409
    // Type 16 (RT_VERSION): ID 1 -> lang 0x0409
    let n_icons = icon_entries.len();
    let total_leaves = n_icons + 2;

    // Sizes:
    // Root Dir: 16 + 3 * 8 = 40
    // 3 Type Subdirs: (16 + n_icons*8) + (16 + 8) + (16 + 8)
    // total_leaves Lang Subdirs: total_leaves * (16 + 8)
    // total_leaves Data Entries: total_leaves * 16
    let root_off = 0usize;
    let icon_type_dir_off = root_off + 40;
    let group_type_dir_off = icon_type_dir_off + 16 + n_icons * 8;
    let ver_type_dir_off = group_type_dir_off + 24;
    let lang_dirs_off = ver_type_dir_off + 24;
    let data_entries_off = lang_dirs_off + total_leaves * 24;
    let payload_start = align4(data_entries_off + total_leaves * 16);

    let mut rsrc = vec![0u8; payload_start];
    let mut relocations = Vec::with_capacity(total_leaves);

    // Root directory (3 type entries sorted ascending: 3, 14, 16)
    write_dir_header(&mut rsrc, root_off, 0, 3);
    write_dir_entry(
        &mut rsrc,
        root_off + 16,
        3,
        0x8000_0000 | icon_type_dir_off as u32,
    );
    write_dir_entry(
        &mut rsrc,
        root_off + 24,
        14,
        0x8000_0000 | group_type_dir_off as u32,
    );
    write_dir_entry(
        &mut rsrc,
        root_off + 32,
        16,
        0x8000_0000 | ver_type_dir_off as u32,
    );

    // Type 3 (RT_ICON) subdir
    write_dir_header(&mut rsrc, icon_type_dir_off, 0, n_icons as u16);
    for i in 0..n_icons {
        let lang_off = lang_dirs_off + i * 24;
        write_dir_entry(
            &mut rsrc,
            icon_type_dir_off + 16 + i * 8,
            (i + 1) as u32,
            0x8000_0000 | lang_off as u32,
        );
    }

    // Type 14 (RT_GROUP_ICON) subdir
    write_dir_header(&mut rsrc, group_type_dir_off, 0, 1);
    let group_lang_off = lang_dirs_off + n_icons * 24;
    write_dir_entry(
        &mut rsrc,
        group_type_dir_off + 16,
        1,
        0x8000_0000 | group_lang_off as u32,
    );

    // Type 16 (RT_VERSION) subdir
    write_dir_header(&mut rsrc, ver_type_dir_off, 0, 1);
    let ver_lang_off = lang_dirs_off + (n_icons + 1) * 24;
    write_dir_entry(
        &mut rsrc,
        ver_type_dir_off + 16,
        1,
        0x8000_0000 | ver_lang_off as u32,
    );

    // Leaf lang subdirs + data entries + raw blobs
    let mut all_blobs: Vec<&[u8]> = icon_entries.iter().map(|e| e.data).collect();
    all_blobs.push(&group_icon_dir);
    all_blobs.push(&version_blob);

    for (idx, blob) in all_blobs.iter().enumerate() {
        let lang_off = lang_dirs_off + idx * 24;
        let data_entry_off = data_entries_off + idx * 16;
        write_dir_header(&mut rsrc, lang_off, 0, 1);
        write_dir_entry(&mut rsrc, lang_off + 16, 0x0409, data_entry_off as u32);

        let blob_off = align4(rsrc.len());
        rsrc.resize(blob_off, 0);
        rsrc.extend_from_slice(blob);

        // IMAGE_RESOURCE_DATA_ENTRY (OffsetToData gets relocated via ADDR32NB)
        rsrc[data_entry_off..data_entry_off + 4].copy_from_slice(&(blob_off as u32).to_le_bytes());
        rsrc[data_entry_off + 4..data_entry_off + 8]
            .copy_from_slice(&(blob.len() as u32).to_le_bytes());
        rsrc[data_entry_off + 8..data_entry_off + 12].copy_from_slice(&0u32.to_le_bytes()); // UTF-8/CP
        rsrc[data_entry_off + 12..data_entry_off + 16].copy_from_slice(&0u32.to_le_bytes());

        relocations.push(data_entry_off as u32);
    }

    let aligned_rsrc_len = align4(rsrc.len());
    rsrc.resize(aligned_rsrc_len, 0);

    // Build x86_64 COFF file
    let ptr_raw = 20u32 + 40u32;
    let ptr_reloc = ptr_raw + rsrc.len() as u32;
    let ptr_symtab = ptr_reloc + (relocations.len() as u32) * 10;

    let mut obj = Vec::with_capacity(ptr_symtab as usize + 18 + 4);
    // IMAGE_FILE_HEADER
    obj.extend_from_slice(&0x8664u16.to_le_bytes()); // AMD64
    obj.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    obj.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    obj.extend_from_slice(&ptr_symtab.to_le_bytes());
    obj.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    obj.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    obj.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

    // IMAGE_SECTION_HEADER (.rsrc)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    obj.extend_from_slice(&(rsrc.len() as u32).to_le_bytes());
    obj.extend_from_slice(&ptr_raw.to_le_bytes());
    obj.extend_from_slice(&ptr_reloc.to_le_bytes());
    obj.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    obj.extend_from_slice(&(relocations.len() as u16).to_le_bytes());
    obj.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    obj.extend_from_slice(&0x4000_0040u32.to_le_bytes()); // CNT_INITIALIZED_DATA | MEM_READ

    obj.extend_from_slice(&rsrc);

    // COFF relocations: IMAGE_REL_AMD64_ADDR32NB (0x0003) referencing symbol 0 (.rsrc)
    for rva_off in relocations {
        obj.extend_from_slice(&rva_off.to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex = 0
        obj.extend_from_slice(&0x0003u16.to_le_bytes()); // ADDR32NB
    }

    // Symbol 0: ".rsrc\0\0\0" (section 1, STATIC)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // Value
    obj.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber
    obj.extend_from_slice(&0u16.to_le_bytes()); // Type
    obj.push(3); // IMAGE_SYM_CLASS_STATIC
    obj.push(0); // NumberOfAuxSymbols

    // Empty COFF string table (4 bytes)
    obj.extend_from_slice(&4u32.to_le_bytes());

    obj
}

fn align4(n: usize) -> usize {
    (n + 3) & !3
}

fn write_dir_header(buf: &mut [u8], off: usize, named: u16, id_entries: u16) {
    buf[off..off + 12].fill(0);
    buf[off + 12..off + 14].copy_from_slice(&named.to_le_bytes());
    buf[off + 14..off + 16].copy_from_slice(&id_entries.to_le_bytes());
}

fn write_dir_entry(buf: &mut [u8], off: usize, id: u32, offset_to_data: u32) {
    buf[off..off + 4].copy_from_slice(&id.to_le_bytes());
    buf[off + 4..off + 8].copy_from_slice(&offset_to_data.to_le_bytes());
}

struct IcoEntry<'a> {
    width_byte: u8,
    height_byte: u8,
    color_count: u8,
    planes: u16,
    bit_count: u16,
    data: &'a [u8],
}

fn parse_ico_images(ico: &[u8]) -> Vec<IcoEntry<'_>> {
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = 6 + i * 16;
        let width_byte = ico[off];
        let height_byte = ico[off + 1];
        let color_count = ico[off + 2];
        let planes = u16::from_le_bytes([ico[off + 4], ico[off + 5]]);
        let bit_count = u16::from_le_bytes([ico[off + 6], ico[off + 7]]);
        let size =
            u32::from_le_bytes([ico[off + 8], ico[off + 9], ico[off + 10], ico[off + 11]]) as usize;
        let img_off =
            u32::from_le_bytes([ico[off + 12], ico[off + 13], ico[off + 14], ico[off + 15]])
                as usize;
        out.push(IcoEntry {
            width_byte,
            height_byte,
            color_count,
            planes,
            bit_count,
            data: &ico[img_off..img_off + size],
        });
    }
    out
}

fn build_vs_version_info(version: (u16, u16, u16, u16), ver_str: &str) -> Vec<u8> {
    let mut fixed = Vec::with_capacity(52);
    fixed.extend_from_slice(&0xFEEF_04BDu32.to_le_bytes()); // dwSignature
    fixed.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // dwStrucVersion
    fixed.extend_from_slice(&(((version.0 as u32) << 16) | version.1 as u32).to_le_bytes());
    fixed.extend_from_slice(&(((version.2 as u32) << 16) | version.3 as u32).to_le_bytes());
    fixed.extend_from_slice(&(((version.0 as u32) << 16) | version.1 as u32).to_le_bytes());
    fixed.extend_from_slice(&(((version.2 as u32) << 16) | version.3 as u32).to_le_bytes());
    fixed.extend_from_slice(&0x3Fu32.to_le_bytes()); // dwFileFlagsMask
    fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileFlags
    fixed.extend_from_slice(&0x0004_0004u32.to_le_bytes()); // VOS_NT_WINDOWS32
    fixed.extend_from_slice(&0x0000_0001u32.to_le_bytes()); // VFT_APP
    fixed.extend_from_slice(&0u32.to_le_bytes()); // dwFileSubtype
    fixed.extend_from_slice(&0u32.to_le_bytes());
    fixed.extend_from_slice(&0u32.to_le_bytes());

    let ver_full = format!("{ver_str}.0");
    let strings = [
        ("CompanyName", "GogoIsland Contributors"),
        ("FileDescription", "GogoIsland Native Overlay"),
        ("FileVersion", ver_full.as_str()),
        ("InternalName", "gogoisland"),
        ("LegalCopyright", "GPL-3.0-only"),
        ("OriginalFilename", "gogoisland.exe"),
        ("ProductName", "GogoIsland"),
        ("ProductVersion", ver_str),
    ];

    let mut string_table_children = Vec::new();
    for (k, v) in strings {
        let mut val_utf16: Vec<u8> = Vec::new();
        for u in v.encode_utf16().chain(std::iter::once(0)) {
            val_utf16.extend_from_slice(&u.to_le_bytes());
        }
        let child = version_node(k, 1, v.encode_utf16().count() as u16 + 1, &val_utf16, &[]);
        pad_align4(&mut string_table_children);
        string_table_children.extend_from_slice(&child);
    }

    let string_table = version_node("040904B0", 1, 0, &[], &string_table_children);
    let string_file_info = version_node("StringFileInfo", 1, 0, &[], &string_table);

    let translation: [u8; 4] = [0x09, 0x04, 0xB0, 0x04];
    let var_node = version_node("Translation", 0, 4, &translation, &[]);
    let var_file_info = version_node("VarFileInfo", 1, 0, &[], &var_node);

    let mut root_children = Vec::new();
    root_children.extend_from_slice(&string_file_info);
    pad_align4(&mut root_children);
    root_children.extend_from_slice(&var_file_info);

    version_node(
        "VS_VERSION_INFO",
        0,
        fixed.len() as u16,
        &fixed,
        &root_children,
    )
}

fn version_node(key: &str, wtype: u16, value_len: u16, value: &[u8], children: &[u8]) -> Vec<u8> {
    let mut node = Vec::new();
    node.extend_from_slice(&0u16.to_le_bytes()); // wLength placeholder
    node.extend_from_slice(&value_len.to_le_bytes());
    node.extend_from_slice(&wtype.to_le_bytes());
    for u in key.encode_utf16().chain(std::iter::once(0)) {
        node.extend_from_slice(&u.to_le_bytes());
    }
    pad_align4(&mut node);
    node.extend_from_slice(value);
    if !children.is_empty() {
        pad_align4(&mut node);
        node.extend_from_slice(children);
    }
    let len = node.len() as u16;
    node[0..2].copy_from_slice(&len.to_le_bytes());
    node
}

fn pad_align4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}
