//! Export a photo across the first preset album, plus a calibration set.
//! Usage: cargo run --release --example export_spread -- <image> <out_dir> [dpi] [window|split]
use std::time::Instant;

use tile_core::compose::{Composition, GapMode, ImageGroup};
use tile_core::export::{ExportSettings, OutputFormat, export_calibration, export_composition};
use tile_core::layout::{album_presets, resolve};

fn main() {
    let mut args = std::env::args().skip(1);
    let image = args
        .next()
        .expect("usage: export_spread <image> <out_dir> [dpi] [window|split]");
    let out = args.next().expect("out_dir");
    let dpi: u32 = args.next().map_or(300, |s| s.parse().expect("dpi"));
    let mode = match args.next().as_deref() {
        Some("split") => GapMode::Split,
        _ => GapMode::Window,
    };

    let template = album_presets().remove(0);
    let ids = resolve(&template)
        .unwrap()
        .slots
        .into_iter()
        .map(|s| s.id)
        .collect();
    let comp = Composition {
        template: template.clone(),
        groups: vec![ImageGroup {
            image_path: image,
            slot_ids: ids,
            placement: None,
            mode,
        }],
    };
    let settings = |dir: &str, prefix: &str| ExportSettings {
        out_dir: format!("{out}/{dir}"),
        dpi,
        format: OutputFormat::Jpeg,
        jpeg_quality: 95,
        file_prefix: prefix.into(),
        photos_at_once: tile_core::export::DEFAULT_PHOTOS_AT_ONCE,
    };

    let t = Instant::now();
    let report = export_composition(&comp, &settings("photo", "s01"), |_, _| {}).expect("export");
    println!("photo: {} files in {:?}", report.files.len(), t.elapsed());
    for w in &report.warnings {
        println!("  warning: {w}");
    }

    let t = Instant::now();
    let report =
        export_calibration(&template, &settings("calibration", "calib")).expect("calibration");
    println!(
        "calibration: {} files in {:?}",
        report.files.len(),
        t.elapsed()
    );
}
