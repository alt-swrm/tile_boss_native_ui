//! Windows: embeds the application manifest (Common Controls 6, per-monitor
//! DPI v2, UTF-8 code page, long paths, segment heap), the program icon
//! (`data/mac/icon/*.png`, stored as PNG images in the icon resource, which
//! Windows reads since Vista) and the version information Explorer's
//! Properties and Task Manager show. Nothing to do on other platforms.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    use embed_manifest::manifest::{HeapType, MaxVersionTested};
    let manifest = embed_manifest::new_manifest("TileBoss.TileBoss")
        .max_version_tested(MaxVersionTested::Windows11Version22H2)
        // Gives freed memory back to the system (Windows 10 2004+; the
        // default heap elsewhere), like the glibc tuning on Linux.
        .heap_type(HeapType::SegmentHeap);
    embed_manifest::embed_manifest(manifest).expect("cannot embed the Windows manifest");
    icon();
}

/// Sizes in the icon, smallest first (Explorer picks per DPI and view).
const SIZES: [u32; 5] = [16, 32, 64, 128, 256];

/// The icon as a compiled resource file (`.res`), which the MSVC linker
/// (and lld-link) takes as an input: one `RT_ICON` per size and the
/// `RT_GROUP_ICON` 1 listing them.
fn icon() {
    let dir =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../data/mac/icon");
    let mut res = Vec::new();
    // A .res file starts with an empty entry.
    res_entry(&mut res, 0, 0, 0, &[]);
    let mut group = vec![0, 0, 1, 0];
    group.extend_from_slice(&(SIZES.len() as u16).to_le_bytes());
    for (i, size) in SIZES.iter().enumerate() {
        let src = dir.join(format!("app_icon_{size}.png"));
        println!("cargo:rerun-if-changed={}", src.display());
        let png = std::fs::read(&src).unwrap_or_else(|e| panic!("icon {}: {e}", src.display()));
        let id = i as u16 + 1;
        res_entry(&mut res, 3, id, 0x1010, &png); // RT_ICON, moveable | discardable
        // GRPICONDIRENTRY: width, height (0 = 256), colours, reserved,
        // planes, bit count, bytes, resource id.
        let side = if *size >= 256 { 0 } else { *size as u8 };
        group.extend_from_slice(&[side, side, 0, 0]);
        group.extend_from_slice(&1u16.to_le_bytes());
        group.extend_from_slice(&32u16.to_le_bytes());
        group.extend_from_slice(&(png.len() as u32).to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
    }
    res_entry(&mut res, 14, 1, 0x1030, &group); // RT_GROUP_ICON, + pure
    res_entry(&mut res, 16, 1, 0x0030, &version_info()); // RT_VERSION
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&out, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// `VS_VERSIONINFO` from the package version: the fixed part (numbers)
/// and US English strings (description, product, copyright).
fn version_info() -> Vec<u8> {
    let num = |k: &str| -> u32 {
        std::env::var(format!("CARGO_PKG_VERSION_{k}"))
            .unwrap()
            .parse()
            .unwrap()
    };
    let (major, minor, patch) = (num("MAJOR"), num("MINOR"), num("PATCH"));
    let ms = (major << 16) | minor;
    let ls = patch << 16;
    let mut fixed = Vec::new();
    for v in [
        0xFEEF04BD,  // signature
        0x0001_0000, // structure version
        ms,
        ls, // file version
        ms,
        ls,          // product version
        0x3F,        // flags mask
        0,           // flags
        0x0004_0004, // VOS_NT_WINDOWS32
        1,           // VFT_APP
        0,           // subtype
        0,
        0, // date
    ] {
        fixed.extend_from_slice(&u32::to_le_bytes(v));
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let strings = [
        ("CompanyName", "alt-swrm"),
        ("FileDescription", "Tile Boss"),
        ("FileVersion", &version),
        ("InternalName", "tile-boss"),
        (
            "LegalCopyright",
            "Copyright 2026 alt-swrm. Apache License 2.0",
        ),
        ("OriginalFilename", "TileBoss.exe"),
        ("ProductName", "Tile Boss"),
        ("ProductVersion", &version),
    ];
    let table: Vec<Vec<u8>> = strings
        .iter()
        .map(|(k, v)| {
            let text = utf16z(v);
            ver_node(k, 1, &text, (text.len() / 2) as u16, &[])
        })
        .collect();
    let string_info = ver_node(
        "StringFileInfo",
        1,
        &[],
        0,
        &[ver_node("040904B0", 1, &[], 0, &table)],
    );
    // US English, Unicode code page (1200), matching the table's name.
    let translation = [0x09, 0x04, 0xB0, 0x04];
    let var_info = ver_node(
        "VarFileInfo",
        1,
        &[],
        0,
        &[ver_node("Translation", 0, &translation, 4, &[])],
    );
    ver_node(
        "VS_VERSION_INFO",
        0,
        &fixed,
        fixed.len() as u16,
        &[string_info, var_info],
    )
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// One version block: length, value length (bytes, or characters for
/// text), type (1 = text), key, value and children, each DWORD-aligned.
fn ver_node(key: &str, kind: u16, value: &[u8], value_len: u16, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0; 6];
    b.extend(utf16z(key));
    b.resize(b.len().div_ceil(4) * 4, 0);
    b.extend_from_slice(value);
    for c in children {
        b.resize(b.len().div_ceil(4) * 4, 0);
        b.extend_from_slice(c);
    }
    let len = b.len() as u16;
    b[0..2].copy_from_slice(&len.to_le_bytes());
    b[2..4].copy_from_slice(&value_len.to_le_bytes());
    b[4..6].copy_from_slice(&kind.to_le_bytes());
    b
}

/// One resource: header with numeric type and name, US English, then the
/// data, DWORD-aligned.
fn res_entry(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes()); // header size
    for v in [0xFFFF, kind, 0xFFFF, name] {
        res.extend_from_slice(&u16::to_le_bytes(v));
    }
    res.extend_from_slice(&0u32.to_le_bytes()); // data version
    let lang: u16 = if kind == 0 { 0 } else { 0x0409 };
    res.extend_from_slice(&flags.to_le_bytes());
    res.extend_from_slice(&lang.to_le_bytes());
    res.extend_from_slice(&[0; 8]); // version, characteristics
    res.extend_from_slice(data);
    res.resize(res.len().div_ceil(4) * 4, 0);
}
