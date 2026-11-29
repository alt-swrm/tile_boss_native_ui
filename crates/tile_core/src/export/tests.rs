use std::path::Path;

use image::{DynamicImage, ImageFormat, Rgb, RgbImage};

use super::*;
use crate::compose::{GapMode, ImageGroup, Project, SpreadPlan, auto_placement, tile_mappings};
use crate::layout::{AlbumTemplate, album_presets, resolve};

const W: u32 = 3000;
const H: u32 = 2000;
const DIAG_K: f64 = 0.5;
const DIAG_B: f64 = 100.0;
const VERT_U: f64 = 1700.0;

/// Analytic test photo: red above a diagonal, blue right of a vertical line.
fn analytic(u: f64, v: f64) -> [u8; 3] {
    let r = if v < DIAG_K * u + DIAG_B { 255 } else { 0 };
    let b = if u > VERT_U { 255 } else { 0 };
    [r, 40, b]
}

fn test_photo() -> DynamicImage {
    DynamicImage::ImageRgb8(RgbImage::from_fn(W, H, |x, y| {
        Rgb(analytic(x as f64 + 0.5, y as f64 + 0.5))
    }))
}

fn reference() -> AlbumTemplate {
    album_presets().remove(0)
}

fn all_ids(t: &AlbumTemplate) -> Vec<String> {
    resolve(t)
        .unwrap()
        .slots
        .into_iter()
        .map(|s| s.id)
        .collect()
}

/// Every output pixel well away from an edge must show the colour of the
/// analytic photo at the mapped source position.
fn assert_matches_geometry(mode: GapMode, rotation_deg: f64, zoom: f64) {
    let t = reference();
    let spread = resolve(&t).unwrap();
    let mappings = tile_mappings(&spread, &all_ids(&t), mode);
    let mut p = auto_placement(&mappings, W, H).unwrap();
    p.rotation_deg = rotation_deg;
    p.mm_per_px /= zoom;
    let img = test_photo();
    let dpi = 72.0;
    let ppm = dpi / 25.4;
    let out_px_per_src = ppm * p.mm_per_px;

    let mut checked = 0;
    for m in &mappings {
        let tile = render_tile(&img, &p, m.print_image, dpi).unwrap();
        assert_eq!(
            (tile.width(), tile.height()),
            output_size(m.print_image, dpi)
        );
        for y in (0..tile.height()).step_by(3) {
            for x in (0..tile.width()).step_by(3) {
                let mx = m.print_image.x + (x as f64 + 0.5) / ppm;
                let my = m.print_image.y + (y as f64 + 0.5) / ppm;
                let (u, v) = p.mm_to_source(W as f64, H as f64, mx, my);
                if u < 0.0 || v < 0.0 || u > W as f64 || v > H as f64 {
                    continue; // edge-extended area
                }
                let d_diag = (v - DIAG_K * u - DIAG_B).abs() / (1.0 + DIAG_K * DIAG_K).sqrt();
                let d_vert = (u - VERT_U).abs();
                if d_diag.min(d_vert) * out_px_per_src < 3.0 {
                    continue;
                }
                let want = analytic(u, v);
                let got = tile.get_pixel(x, y).0;
                for c in 0..3 {
                    assert!(
                        (want[c] as i32 - got[c] as i32).abs() <= 24,
                        "{mode:?} rot {rotation_deg}: {} px ({x},{y}) want {want:?} got {got:?}",
                        m.slot_id
                    );
                }
                checked += 1;
            }
        }
    }
    assert!(checked > 10_000, "too few pixels checked: {checked}");
}

#[test]
fn window_mode_tiles_match_geometry() {
    assert_matches_geometry(GapMode::Window, 0.0, 1.0);
}

#[test]
fn split_mode_tiles_match_geometry() {
    assert_matches_geometry(GapMode::Split, 0.0, 1.0);
}

#[test]
fn rotated_and_zoomed_tiles_match_geometry() {
    assert_matches_geometry(GapMode::Window, 23.0, 1.7);
    assert_matches_geometry(GapMode::Window, 90.0, 1.2);
}

#[test]
fn lines_continue_across_the_spine_in_window_mode() {
    // The diagonal enters R-c1-r1 exactly where it would be if the spine
    // were part of the photo: same source line on both sides.
    let t = reference();
    let spread = resolve(&t).unwrap();
    let ids = all_ids(&t);
    let m = tile_mappings(&spread, &ids, GapMode::Window);
    let p = auto_placement(&m, W, H).unwrap();
    let l = m.iter().find(|x| x.slot_id == "L-c2-r1").unwrap();
    let r = m.iter().find(|x| x.slot_id == "R-c1-r1").unwrap();
    let edge_y = |x_mm: f64| {
        // y (mm) where the diagonal crosses spread x = x_mm
        let (u, _) = p.mm_to_source(W as f64, H as f64, x_mm, 0.0);
        let v = DIAG_K * u + DIAG_B;
        p.source_to_mm(W as f64, H as f64, u, v).1
    };
    let slope = (edge_y(r.window_spread.x) - edge_y(l.window_spread.right()))
        / (r.window_spread.x - l.window_spread.right());
    let expected = DIAG_K; // same slope in mm as in source px (uniform scale)
    assert!((slope - expected).abs() < 1e-9);
}

fn settings(dir: &Path, format: OutputFormat, dpi: u32) -> ExportSettings {
    ExportSettings {
        out_dir: dir.to_string_lossy().into_owned(),
        dpi,
        format,
        jpeg_quality: 90,
        file_prefix: "s01".into(),
        photos_at_once: DEFAULT_PHOTOS_AT_ONCE,
    }
}

fn write_photo(dir: &Path) -> String {
    let path = dir.join("photo.jpg");
    let small = test_photo().resize_exact(600, 400, image::imageops::FilterType::Triangle);
    small.save_with_format(&path, ImageFormat::Jpeg).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn export_writes_one_file_per_pocket_grouped_by_size() {
    let dir = tempfile::tempdir().unwrap();
    let t = reference();
    let comp = Composition {
        groups: vec![ImageGroup {
            image_path: write_photo(dir.path()),
            slot_ids: all_ids(&t),
            placement: None,
            mode: GapMode::Window,
        }],
        template: t,
    };
    let out = dir.path().join("out");
    let calls = std::sync::Mutex::new(Vec::new());
    let report = export_composition(&comp, &settings(&out, OutputFormat::Jpeg, 60), |d, n| {
        calls.lock().unwrap().push((d, n))
    })
    .unwrap();

    assert_eq!(report.files.len(), 10);
    let portrait = out.join("10x15").join("s01_L-c1-r1.jpg");
    assert!(portrait.exists());
    let img = image::open(&portrait).unwrap();
    // 102×152 mm at 60 DPI
    assert_eq!((img.width(), img.height()), (241, 359));
    let landscape = image::open(out.join("10x15").join("s01_R-c1-r2.jpg")).unwrap();
    assert_eq!((landscape.width(), landscape.height()), (359, 241));

    // 600 px over ~546 mm ≈ 28 DPI → low-resolution warning
    assert!(
        report.warnings.iter().any(|w| w.contains("DPI")),
        "{:?}",
        report.warnings
    );
    let calls = calls.into_inner().unwrap();
    assert_eq!(calls.first(), Some(&(0, 10)));
    assert!(calls.contains(&(10, 10)));
}

#[test]
fn png_records_dpi() {
    let dir = tempfile::tempdir().unwrap();
    let t = reference();
    let comp = Composition {
        groups: vec![ImageGroup {
            image_path: write_photo(dir.path()),
            slot_ids: vec!["L-c1-r1".into()],
            placement: None,
            mode: GapMode::Window,
        }],
        template: t,
    };
    let report = export_composition(
        &comp,
        &settings(dir.path(), OutputFormat::Png, 300),
        |_, _| {},
    )
    .unwrap();
    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(&report.files[0].path).unwrap(),
    ));
    let reader = decoder.read_info().unwrap();
    let dims = reader.info().pixel_dims.unwrap();
    assert_eq!(dims.xppu, 11811); // 300 DPI in px/m
    assert_eq!(report.files[0].width_px, 1205);
}

#[test]
fn two_photos_on_one_spread() {
    let dir = tempfile::tempdir().unwrap();
    let photo = write_photo(dir.path());
    let t = reference();
    let (left, right): (Vec<String>, Vec<String>) =
        all_ids(&t).into_iter().partition(|id| id.starts_with('L'));
    let comp = Composition {
        groups: vec![
            ImageGroup {
                image_path: photo.clone(),
                slot_ids: left,
                placement: None,
                mode: GapMode::Window,
            },
            ImageGroup {
                image_path: photo,
                slot_ids: right,
                placement: None,
                mode: GapMode::Split,
            },
        ],
        template: t,
    };
    let report = export_composition(
        &comp,
        &settings(dir.path(), OutputFormat::Jpeg, 50),
        |_, _| {},
    )
    .unwrap();
    assert_eq!(report.files.len(), 10);
}

#[test]
fn export_validation() {
    let dir = tempfile::tempdir().unwrap();
    let photo = write_photo(dir.path());
    let s = settings(dir.path(), OutputFormat::Jpeg, 300);
    let group = |ids: &[&str]| ImageGroup {
        image_path: photo.clone(),
        slot_ids: ids.iter().map(|s| s.to_string()).collect(),
        placement: None,
        mode: GapMode::Window,
    };
    let comp = |groups| Composition {
        template: reference(),
        groups,
    };
    let run =
        |c: Composition, s: &ExportSettings| export_composition(&c, s, |_, _| {}).unwrap_err();

    assert!(matches!(
        run(comp(vec![group(&[])]), &s),
        ExportError::EmptyGroup {
            spread: 1,
            group: 1
        }
    ));
    assert!(matches!(
        run(comp(vec![group(&["X"])]), &s),
        ExportError::UnknownSlot { .. }
    ));
    assert!(matches!(
        run(comp(vec![group(&["L-c1-r1"]), group(&["L-c1-r1"])]), &s),
        ExportError::SlotInTwoGroups { .. }
    ));
    let mut bad = settings(dir.path(), OutputFormat::Jpeg, 10);
    assert!(matches!(
        run(comp(vec![group(&["L-c1-r1"])]), &bad),
        ExportError::InvalidDpi(10)
    ));
    bad.dpi = 300;
    let mut missing = group(&["L-c1-r1"]);
    missing.image_path = "/nonexistent.jpg".into();
    assert!(matches!(
        run(comp(vec![missing]), &bad),
        ExportError::Image { .. }
    ));
    let mut zero = group(&["L-c1-r1"]);
    zero.placement = Some(crate::compose::Placement {
        center_x_mm: 0.0,
        center_y_mm: 0.0,
        mm_per_px: 0.0,
        rotation_deg: 0.0,
    });
    assert!(matches!(
        run(comp(vec![zero]), &bad),
        ExportError::InvalidPlacement {
            spread: 1,
            group: 1
        }
    ));
}

#[test]
fn calibration_shades_hidden_edges() {
    let dir = tempfile::tempdir().unwrap();
    let t = reference();
    let dpi = 100.0;
    let report =
        export_calibration(&t, &settings(dir.path(), OutputFormat::Png, dpi as u32)).unwrap();
    assert_eq!(report.files.len(), 10);

    let spread = resolve(&t).unwrap();
    let slot = spread.slot("L-c1-r1").unwrap();
    let file = report
        .files
        .iter()
        .find(|f| f.slot_id == "L-c1-r1")
        .unwrap();
    let img = image::open(&file.path).unwrap().to_rgb8();
    let px = |mx: f64, my: f64| {
        let ppm = dpi / 25.4;
        img.get_pixel(
            ((mx - slot.print.x) * ppm) as u32,
            ((my - slot.print.y) * ppm) as u32,
        )
        .0
    };
    // hidden band (1 mm into the 2 mm inset, away from lines)
    assert_eq!(
        px(slot.print.x + 1.0, slot.window.y + 25.0),
        [190, 190, 190]
    );
    // plain white inside the window, away from grid/diagonal/edge
    assert_eq!(px(5.0, 6.5), [255, 255, 255]);
}

#[test]
fn tile_paths_are_sanitised() {
    let s = ExportSettings {
        out_dir: "/out".into(),
        dpi: 300,
        format: OutputFormat::Jpeg,
        jpeg_quality: 90,
        file_prefix: "my album/1".into(),
        photos_at_once: 1,
    };
    assert_eq!(
        tile_path(&s, "10x15", "L-c1-r2"),
        Path::new("/out/10x15/my_album_1_L-c1-r2.jpg")
    );
    assert_eq!(
        tile_path(&s, "../x", "a"),
        Path::new("/out/.._x/my_album_1_a.jpg")
    );
    assert_eq!(
        tile_path(&s, "..", "a"),
        Path::new("/out/_/my_album_1_a.jpg")
    );
}

#[test]
fn photos_at_once_does_not_change_the_output() {
    let dir = tempfile::tempdir().unwrap();
    let mut photos = Vec::new();
    for (i, gray) in [40u8, 120, 200].into_iter().enumerate() {
        let p = dir.path().join(format!("p{i}.png"));
        image::RgbImage::from_pixel(300, 200, image::Rgb([gray, gray, gray]))
            .save(&p)
            .unwrap();
        photos.push(p.to_string_lossy().into_owned());
    }
    let t = reference();
    let ids = all_ids(&t);
    let groups: Vec<ImageGroup> = ids
        .chunks(ids.len().div_ceil(3))
        .zip(&photos)
        .map(|(ids, p)| ImageGroup {
            image_path: p.clone(),
            slot_ids: ids.to_vec(),
            placement: None,
            mode: GapMode::Window,
        })
        .collect();
    let comp = Composition {
        groups,
        template: t,
    };
    let run = |n: u32| {
        let out = dir.path().join(format!("out{n}"));
        let mut s = settings(&out, OutputFormat::Png, 50);
        s.photos_at_once = n;
        let last = std::sync::Mutex::new((0, 0));
        let report = export_composition(&comp, &s, |d, t| *last.lock().unwrap() = (d, t)).unwrap();
        let total = report.files.len() as u32;
        assert_eq!(*last.lock().unwrap(), (total, total));
        report
            .files
            .iter()
            .map(|f| {
                let rel = Path::new(&f.path).strip_prefix(&out).unwrap().to_owned();
                (rel, std::fs::read(&f.path).unwrap())
            })
            .collect::<Vec<_>>()
    };
    let one = run(1);
    assert_eq!(one.len(), ids.len());
    assert_eq!(one, run(2));
    assert_eq!(one, run(MAX_PHOTOS_AT_ONCE));
    // 0 means 1, not "nothing".
    assert_eq!(one, run(0));
}

#[test]
fn project_export_numbers_spreads_and_skips_empty_ones() {
    let dir = tempfile::tempdir().unwrap();
    let photo = write_photo(dir.path());
    let t = reference();
    let group = |ids: &[&str]| ImageGroup {
        image_path: photo.clone(),
        slot_ids: ids.iter().map(|s| s.to_string()).collect(),
        placement: None,
        mode: GapMode::Window,
    };
    let project = Project {
        template: t,
        spreads: vec![
            SpreadPlan {
                groups: vec![group(&["L-c1-r1", "L-c1-r2"])],
            },
            SpreadPlan::default(),
            SpreadPlan {
                groups: vec![group(&["R-c2-r1"])],
            },
        ],
    };
    let mut s = settings(dir.path(), OutputFormat::Jpeg, 50);
    s.file_prefix = "s".into();
    let report = export_project(&project, &s, |_, _| {}).unwrap();
    let names: Vec<String> = report
        .files
        .iter()
        .map(|f| {
            Path::new(&f.path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        names,
        ["s01_L-c1-r1.jpg", "s01_L-c1-r2.jpg", "s03_R-c2-r1.jpg"]
    );
    assert_eq!(report.files[2].spread, 3);
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.starts_with("Spread 1, photo 1")),
        "{:?}",
        report.warnings
    );
}

#[test]
fn project_errors_name_the_spread() {
    let project = Project {
        template: reference(),
        spreads: vec![
            SpreadPlan::default(),
            SpreadPlan {
                groups: vec![ImageGroup {
                    image_path: "/x.jpg".into(),
                    slot_ids: vec!["nope".into()],
                    placement: None,
                    mode: GapMode::Window,
                }],
            },
        ],
    };
    let s = settings(Path::new("/tmp"), OutputFormat::Jpeg, 300);
    let err = export_project(&project, &s, |_, _| {}).unwrap_err();
    assert!(
        matches!(err, ExportError::UnknownSlot { spread: 2, .. }),
        "{err}"
    );
    assert!(err.to_string().starts_with("spread 2:"));

    let empty = Project {
        template: reference(),
        spreads: vec![SpreadPlan::default()],
    };
    assert!(matches!(
        export_project(&empty, &s, |_, _| {}),
        Err(ExportError::NothingToExport)
    ));
}

#[test]
fn assembled_spread_shows_visible_parts_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let t = reference();
    let report = export_calibration(&t, &settings(dir.path(), OutputFormat::Png, 100)).unwrap();
    let tiles: Vec<AssemblyTile> = report
        .files
        .iter()
        .filter(|f| f.slot_id != "R-c2-r2")
        .map(|f| AssemblyTile {
            slot_id: f.slot_id.clone(),
            path: f.path.clone(),
        })
        .collect();
    let ppm = 2.0;
    let img = assemble_spread(&t, &tiles, ppm).unwrap();
    let spread = resolve(&t).unwrap();
    let m = ASSEMBLY_MARGIN_MM;
    assert_eq!(
        img.width(),
        ((spread.width_mm + 2.0 * m) * ppm).round() as u32
    );

    let at = |x: f64, y: f64| {
        img.get_pixel(((x + m) * ppm) as u32, ((y + m) * ppm) as u32)
            .0
    };
    // Inside L-c1-r1 window, away from lines: white (hidden grey band cropped off).
    assert_eq!(at(5.0, 6.5), [255, 255, 255, 255]);
    // Just inside the window edge is not the grey hidden band.
    let edge = at(0.8, 30.0);
    assert!(edge[0] > 200 || edge[0] < 100, "grey band leaked: {edge:?}");
    // Album margin and the spine.
    assert_eq!(at(-6.0, -6.0), [58, 59, 63, 255]);
    let sp = spread.spine.unwrap();
    assert_eq!(at(sp.x + sp.width / 2.0, 150.0), [38, 39, 42, 255]);
    // Missing tile drawn as empty pocket.
    let w = spread.slot("R-c2-r2").unwrap().window;
    assert_eq!(at(w.x + 10.0, w.y + 10.0), [78, 80, 86, 255]);
}

#[test]
fn assemble_rejects_unknown_pocket() {
    let t = reference();
    let tiles = [AssemblyTile {
        slot_id: "zz".into(),
        path: "/x.png".into(),
    }];
    assert!(matches!(
        assemble_spread(&t, &tiles, 1.0),
        Err(ExportError::UnknownSlot { .. })
    ));
}
