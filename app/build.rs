//! Windows: embeds the application manifest (Common Controls 6, per-monitor
//! DPI v2, UTF-8 code page, long paths, segment heap) and the program icon
//! (`data/mac/icon/*.png`, stored as PNG images in the icon resource, which
//! Windows reads since Vista). Nothing to do on other platforms.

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
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&out, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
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
