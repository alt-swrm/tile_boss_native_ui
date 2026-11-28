//! Folder listing, cheap image info and fast thumbnails for the built-in
//! photo browser.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;
use std::time::UNIX_EPOCH;

use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::imaging::{self, ImagingError, Result};

/// File extensions the app can open (lower case).
/// AVIF is listed so the browser can explain it is not supported yet.
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "tif", "tiff", "heic", "heif", "hif", "avif",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    /// Milliseconds since the Unix epoch (0 when unknown).
    pub modified_ms: i64,
    /// Real content, sniffed from the first bytes: `folder`, `photo`,
    /// `video`, `unsupported-photo` (AVIF), `empty` or `unknown`.
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirListing {
    pub path: String,
    pub parent: Option<String>,
    /// Folders first, then images; each group in natural name order.
    pub entries: Vec<DirEntry>,
}

/// Upright pixel size and file size, read without decoding pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhotoInfo {
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
}

pub fn is_image_name(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Folders and supported images in `path`. Unreadable entries are skipped.
pub fn list_dir(path: &Path, show_hidden: bool) -> Result<DirListing> {
    let mut entries: Vec<DirEntry> = fs::read_dir(path)?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !show_hidden && name.starts_with('.') {
                return None;
            }
            // Follow symlinks so linked folders and photos show up.
            let meta = fs::metadata(e.path()).ok()?;
            let is_dir = meta.is_dir();
            if !is_dir && !is_image_name(&name) {
                return None;
            }
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            Some(DirEntry {
                path: e.path().to_string_lossy().into_owned(),
                name,
                is_dir,
                size_bytes: if is_dir { 0 } else { meta.len() },
                modified_ms,
                kind: if is_dir {
                    "folder".into()
                } else {
                    String::new()
                },
            })
        })
        .collect();
    // Sniff file contents in parallel (one small read each; folders on a
    // NAS benefit from overlapping the round trips).
    entries.par_iter_mut().filter(|e| !e.is_dir).for_each(|e| {
        e.kind = imaging::sniff(Path::new(&e.path))
            .map_or("unknown", |k| k.code())
            .to_string();
    });
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| natural_cmp(&a.name, &b.name))
    });
    Ok(DirListing {
        path: path.to_string_lossy().into_owned(),
        parent: path.parent().map(|p| p.to_string_lossy().into_owned()),
        entries,
    })
}

/// Case-insensitive order where digit runs compare by value (IMG_2 < IMG_10).
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(&c) = it.peek().filter(|c| c.is_ascii_digit()) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (n, m) = (take(&mut x), take(&mut y));
                let (nt, mt) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let ord = nt.len().cmp(&mt.len()).then_with(|| nt.cmp(mt));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(c), Some(d)) => {
                let ord = c.to_lowercase().cmp(d.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Size as displayed (EXIF orientation applied) plus file size.
pub fn image_info(path: &Path) -> Result<PhotoInfo> {
    let size_bytes = fs::metadata(path)?.len();
    if imaging::ensure_photo(path)? == imaging::FileKind::Heif {
        let (width, height) = imaging::heif::dimensions(path)?;
        return Ok(PhotoInfo {
            width,
            height,
            size_bytes,
        });
    }
    let mut decoder = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    let (w, h) = decoder.dimensions();
    let swap = matches!(
        decoder
            .orientation()
            .unwrap_or(image::metadata::Orientation::NoTransforms),
        image::metadata::Orientation::Rotate90
            | image::metadata::Orientation::Rotate270
            | image::metadata::Orientation::Rotate90FlipH
            | image::metadata::Orientation::Rotate270FlipH
    );
    let (width, height) = if swap { (h, w) } else { (w, h) };
    Ok(PhotoInfo {
        width,
        height,
        size_bytes,
    })
}

/// Upright RGBA thumbnail whose longest side is at most `max_side`.
///
/// JPEGs are decoded at 1/2, 1/4 or 1/8 scale straight from the DCT data,
/// so even 50 MP photos take a few tens of milliseconds.
pub fn thumbnail(path: &Path, max_side: u32) -> Result<RgbaImage> {
    if max_side == 0 {
        return Err(ImagingError::InvalidSize(0));
    }
    if imaging::ensure_photo(path)? == imaging::FileKind::Heif {
        let img = imaging::heif::thumbnail(path, max_side)?;
        return imaging::preview(&img, max_side);
    }
    let mut reader_decoder = ImageReader::open(path)?.with_guessed_format()?;
    let is_jpeg = reader_decoder.format() == Some(image::ImageFormat::Jpeg);
    let mut img = if is_jpeg {
        match scaled_jpeg(path, max_side) {
            Ok(img) => img,
            // Unusual JPEGs (e.g. 12-bit, arithmetic coding): full decode.
            Err(_) => {
                reader_decoder = ImageReader::open(path)?.with_guessed_format()?;
                reader_decoder.decode()?
            }
        }
    } else {
        reader_decoder.decode()?
    };
    let orientation = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()
        .ok()
        .and_then(|mut d| d.orientation().ok())
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    img.apply_orientation(orientation);
    imaging::preview(&img, max_side)
}

fn scaled_jpeg(path: &Path, max_side: u32) -> std::result::Result<DynamicImage, String> {
    let mut d =
        jpeg_decoder::Decoder::new(BufReader::new(File::open(path).map_err(|e| e.to_string())?));
    let req = max_side.min(u16::MAX as u32) as u16;
    let (w, h) = d.scale(req, req).map_err(|e| e.to_string())?;
    let pixels = d.decode().map_err(|e| e.to_string())?;
    let info = d.info().ok_or("no info")?;
    let (w, h) = (w as u32, h as u32);
    let img = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            image::RgbImage::from_raw(w, h, pixels).map(DynamicImage::ImageRgb8)
        }
        jpeg_decoder::PixelFormat::L8 => {
            image::GrayImage::from_raw(w, h, pixels).map(DynamicImage::ImageLuma8)
        }
        jpeg_decoder::PixelFormat::CMYK32 => {
            let rgb: Vec<u8> = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| {
                    let k = 255 - p[3] as u16;
                    [0, 1, 2].map(|i| ((255 - p[i] as u16) * k / 255) as u8)
                })
                .collect();
            image::RgbImage::from_raw(w, h, rgb).map(DynamicImage::ImageRgb8)
        }
        jpeg_decoder::PixelFormat::L16 => None,
    };
    img.ok_or_else(|| "unsupported pixel format".to_string())
}

/// A starting point in the browser's sidebar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserPlace {
    pub label: String,
    pub path: String,
    /// `home`, `pictures`, `desktop`, `downloads`, `drive` or `root`.
    pub kind: String,
}

/// Home, Pictures/Desktop/Downloads (XDG names on Linux), mounted drives and
/// `/`, if present.
pub fn user_places() -> Vec<UserPlace> {
    let mut out = Vec::new();
    let mut add = |label: &str, path: std::path::PathBuf, kind: &str| {
        if path.is_dir() && !out.iter().any(|p: &UserPlace| Path::new(&p.path) == path) {
            out.push(UserPlace {
                label: label.to_string(),
                path: path.to_string_lossy().into_owned(),
                kind: kind.to_string(),
            });
        }
    };
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    if let Some(home) = &home {
        add("Home", home.clone(), "home");
        let dirs = xdg_user_dirs(home);
        for (key, label, kind) in [
            ("PICTURES", "Pictures", "pictures"),
            ("DESKTOP", "Desktop", "desktop"),
            ("DOWNLOAD", "Downloads", "downloads"),
        ] {
            let path = dirs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, p)| p.clone())
                .unwrap_or_else(|| home.join(label));
            add(label, path, kind);
        }
    }
    for d in drives() {
        let label = d
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        add(&label, d, "drive");
    }
    add("Computer", std::path::PathBuf::from("/"), "root");
    out
}

/// Mounted drives, sorted: `/media/$USER/*` and `/run/media/$USER/*` on Linux.
#[cfg(not(target_os = "macos"))]
fn drives() -> Vec<std::path::PathBuf> {
    let Ok(user) = std::env::var("USER") else {
        return Vec::new();
    };
    ["/media", "/run/media"]
        .iter()
        .flat_map(|base| sorted_subdirs(&Path::new(base).join(&user)))
        .collect()
}

/// Mounted drives, sorted: `/Volumes/*` minus the boot volume (a symlink
/// to `/`, already listed as "Computer").
#[cfg(target_os = "macos")]
fn drives() -> Vec<std::path::PathBuf> {
    sorted_subdirs(Path::new("/Volumes"))
        .into_iter()
        .filter(|d| fs::canonicalize(d).map_or(true, |c| c != Path::new("/")))
        .collect()
}

/// Non-hidden entries of `dir`, sorted (unreadable or missing → empty).
fn sorted_subdirs(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<_> = rd
        .filter_map(|e| e.ok())
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

/// Parse `~/.config/user-dirs.dirs` (`XDG_PICTURES_DIR="$HOME/Pictures"`).
fn xdg_user_dirs(home: &Path) -> Vec<(String, std::path::PathBuf)> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let Ok(text) = fs::read_to_string(config.join("user-dirs.dirs")) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| {
            let (k, v) = l.trim().split_once('=')?;
            let key = k.strip_prefix("XDG_")?.strip_suffix("_DIR")?;
            let v = v.trim().trim_matches('"');
            let path = match v.strip_prefix("$HOME") {
                Some(rest) => home.join(rest.trim_start_matches('/')),
                None => std::path::PathBuf::from(v),
            };
            Some((key.to_string(), path))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgb, RgbImage};

    #[test]
    fn places_include_existing_home_and_root() {
        let places = user_places();
        assert!(places.iter().any(|p| p.kind == "root" && p.path == "/"));
        if let Some(home) = std::env::var_os("HOME") {
            assert!(
                places
                    .iter()
                    .any(|p| p.kind == "home" && Path::new(&p.path) == Path::new(&home))
            );
        }
        assert!(places.iter().all(|p| Path::new(&p.path).is_dir()));
    }

    #[test]
    fn natural_order() {
        let mut v = vec![
            "IMG_10.jpg",
            "img_2.jpg",
            "IMG_1.jpg",
            "b",
            "A",
            "IMG_002.jpg",
        ];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            [
                "A",
                "b",
                "IMG_1.jpg",
                "IMG_002.jpg",
                "img_2.jpg",
                "IMG_10.jpg"
            ]
        );
    }

    #[test]
    fn lists_folders_then_images_and_skips_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        fs::create_dir(p.join("trip 2")).unwrap();
        fs::create_dir(p.join("trip 10")).unwrap();
        fs::create_dir(p.join(".hidden")).unwrap();
        for f in ["b.JPG", "a.png", "notes.txt", ".secret.jpg", "c.webp"] {
            fs::write(p.join(f), b"x").unwrap();
        }
        fs::write(p.join("a.png"), b"\x89PNG\r\n\x1a\n....").unwrap();
        fs::write(p.join("b.JPG"), b"\0\0\0\x18ftypmp42\0\0\0\0isommp42").unwrap();
        let l = list_dir(p, false).unwrap();
        let names: Vec<_> = l.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["trip 2", "trip 10", "a.png", "b.JPG", "c.webp"]);
        assert!(l.entries[0].is_dir && !l.entries[2].is_dir);
        let kinds: Vec<_> = l.entries.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, ["folder", "folder", "photo", "video", "unknown"]);
        assert_eq!(l.entries[4].size_bytes, 1);
        assert!(l.entries[2].modified_ms > 0);
        // A video named .jpg gets a clear error instead of a decoder one.
        let err = thumbnail(&p.join("b.JPG"), 64).unwrap_err().to_string();
        assert!(err.contains("an MP4 video"), "{err}");
        assert!(image_info(&p.join("b.JPG")).is_err());
        assert_eq!(l.parent.as_deref(), p.parent().map(|x| x.to_str().unwrap()));

        let all = list_dir(p, true).unwrap();
        assert!(all.entries.iter().any(|e| e.name == ".hidden"));
        assert!(all.entries.iter().any(|e| e.name == ".secret.jpg"));
        assert!(list_dir(&p.join("missing"), false).is_err());
    }

    fn write_jpeg(path: &Path, w: u32, h: u32) {
        RgbImage::from_fn(w, h, |x, _| {
            if x < w / 2 {
                Rgb([250, 0, 0])
            } else {
                Rgb([0, 0, 250])
            }
        })
        .save_with_format(path, ImageFormat::Jpeg)
        .unwrap();
    }

    #[test]
    fn jpeg_thumbnail_is_bounded_and_keeps_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.jpg");
        write_jpeg(&path, 4000, 2000);
        let t = thumbnail(&path, 256).unwrap();
        assert_eq!(t.dimensions(), (256, 128));
        assert!(t.get_pixel(20, 64)[0] > 200);
        assert!(t.get_pixel(236, 64)[2] > 200);
        assert!(
            scaled_jpeg(&path, 256).unwrap().width() <= 1000,
            "DCT scaling not used"
        );
    }

    #[test]
    fn png_thumbnail_and_small_images_are_not_upscaled() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("small.png");
        RgbImage::from_pixel(100, 50, Rgb([1, 2, 3]))
            .save(&path)
            .unwrap();
        assert_eq!(thumbnail(&path, 256).unwrap().dimensions(), (100, 50));
        assert!(matches!(
            thumbnail(&path, 0),
            Err(ImagingError::InvalidSize(0))
        ));
    }

    /// Left half red, right half blue, as HEIC.
    fn write_heic(path: &Path, w: u32, h: u32) {
        let rgb: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                if i % w < w / 2 {
                    [255, 0, 0]
                } else {
                    [0, 0, 255]
                }
            })
            .collect();
        let options = heifer::EncodeOptions {
            quality: 90,
            ..Default::default()
        };
        fs::write(path, heifer::encode_rgb8(w, h, &rgb, &options).unwrap()).unwrap();
    }

    #[test]
    fn heic_info_and_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("IMG_0001.HEIC");
        write_heic(&path, 320, 160);
        let info = image_info(&path).unwrap();
        assert_eq!((info.width, info.height), (320, 160));
        let t = thumbnail(&path, 64).unwrap();
        assert_eq!(t.dimensions(), (64, 32));
        assert!(t.get_pixel(8, 16)[0] > 200, "{:?}", t.get_pixel(8, 16));
        assert!(t.get_pixel(56, 16)[2] > 200, "{:?}", t.get_pixel(56, 16));
        let entries = list_dir(dir.path(), false).unwrap().entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].kind, "photo");
    }

    #[test]
    fn exif_orientation_is_applied_to_info_and_thumbnail() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/exif_orientation_6.jpg");
        let info = image_info(&path).unwrap();
        assert_eq!((info.width, info.height), (200, 300));
        assert!(info.size_bytes > 0);
        let t = thumbnail(&path, 150).unwrap();
        assert_eq!(t.dimensions(), (100, 150));
        // red marker ends up top-right after rotation
        assert!(t.get_pixel(95, 4)[0] > 180, "{:?}", t.get_pixel(95, 4));
    }
}
