//! Decoding, orientation and high-quality downscaling.

pub mod heif;
mod sniff;

pub use sniff::{FileKind, sniff, sniff_bytes};

use std::path::Path;

use fast_image_resize::{self as fr, FilterType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};

#[derive(Debug, thiserror::Error)]
pub enum ImagingError {
    #[error("cannot read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("cannot decode image: {0}")]
    Decode(#[from] image::ImageError),
    #[error("cannot decode HEIC photo: {0}")]
    Heif(#[from] heifer::Error),
    #[error("resize failed: {0}")]
    Resize(String),
    #[error("invalid preview size: {0}")]
    InvalidSize(u32),
    #[error("not a photo: this file is {}, even though its name says otherwise", .0.describe())]
    NotAPhoto(FileKind),
}

/// Fail early with a clear message when the content is a known non-photo
/// (e.g. a video saved as `.jpg`) instead of a cryptic decoder error.
/// Returns what the file really is, for picking the decoder.
pub fn ensure_photo(path: &Path) -> Result<FileKind> {
    match sniff(path)? {
        k if k.is_known_unsupported() => Err(ImagingError::NotAPhoto(k)),
        k => Ok(k),
    }
}

pub type Result<T> = std::result::Result<T, ImagingError>;

/// Decode `path` and rotate/flip it according to its EXIF orientation so the
/// returned pixels are upright.
pub fn load(path: &Path) -> Result<DynamicImage> {
    if ensure_photo(path)? == FileKind::Heif {
        return heif::load(path);
    }
    let mut decoder = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// Size as displayed (EXIF orientation applied), read from the header
/// without decoding the pixels.
pub fn dimensions(path: &Path) -> Result<(u32, u32)> {
    if ensure_photo(path)? == FileKind::Heif {
        return heif::dimensions(path);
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
    Ok(if swap { (h, w) } else { (w, h) })
}

/// Make big buffers (decoded photos, previews) always come from their own
/// mappings, so freeing them gives the memory straight back to the system.
///
/// glibc otherwise raises its mmap threshold after each big free (up to
/// 32 MB), so later previews land in the heap, fragment it and are never
/// returned: RSS kept growing with every photo opened and closed. Call once
/// at startup, before other threads exist. No-op elsewhere.
pub fn tune_heap() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        const M_MMAP_THRESHOLD: std::ffi::c_int = -3;
        unsafe extern "C" {
            fn mallopt(param: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
        }
        // SAFETY: plain allocator tuning; a fixed threshold also turns off
        // glibc's dynamic adjustment.
        unsafe {
            mallopt(M_MMAP_THRESHOLD, 1 << 20);
        }
    }
}

/// Hand memory freed after big decodes back to the system. glibc otherwise
/// keeps it in per-thread arenas, so the process stays hundreds of MB larger
/// after opening or exporting photos. No-op elsewhere.
pub fn trim_heap() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        // SAFETY: malloc_trim only releases free memory; always safe to call.
        unsafe {
            malloc_trim(0);
        }
    }
}

/// Size that fits within `max_side` on the longest edge, keeping aspect ratio.
/// Never upscales.
pub fn fit_within(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= max_side {
        return (width, height);
    }
    let scale = max_side as f64 / longest as f64;
    let w = ((width as f64 * scale).round() as u32).max(1);
    let h = ((height as f64 * scale).round() as u32).max(1);
    (w, h)
}

/// Downscale with Lanczos3 (SIMD) and return RGBA8 for display.
///
/// Resizing happens in the source pixel format so a 50 MP photo is never
/// expanded to RGBA at full size.
pub fn preview(image: &DynamicImage, max_side: u32) -> Result<RgbaImage> {
    if max_side == 0 {
        return Err(ImagingError::InvalidSize(max_side));
    }
    let (w, h) = fit_within(image.width(), image.height(), max_side);
    if (w, h) == (image.width(), image.height()) {
        return Ok(image.to_rgba8());
    }
    let resized = resize(image, w, h)?;
    Ok(resized.into_rgba8())
}

/// High-quality resize to an exact size.
pub fn resize(image: &DynamicImage, width: u32, height: u32) -> Result<DynamicImage> {
    // fast_image_resize handles 8/16-bit L/LA/RGB/RGBA; float formats are
    // rare in photos, so convert those to RGBA8 first.
    let converted;
    let src = match image {
        DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_) => {
            converted = DynamicImage::ImageRgba8(image.to_rgba8());
            &converted
        }
        _ => image,
    };
    let mut dst = DynamicImage::new(width, height, src.color());
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    Resizer::new()
        .resize(src, &mut dst, &options)
        .map_err(|e: fr::ResizeError| ImagingError::Resize(e.to_string()))?;
    Ok(dst)
}

/// Resize the sub-pixel region `(left, top, width, height)` of `image` to
/// exactly `out_w`×`out_h` with Lanczos3, returning RGB8.
pub fn resize_region_rgb8(
    image: &DynamicImage,
    region: (f64, f64, f64, f64),
    out_w: u32,
    out_h: u32,
) -> Result<image::RgbImage> {
    let converted;
    let src = match image {
        DynamicImage::ImageRgb8(_) | DynamicImage::ImageRgb16(_) | DynamicImage::ImageLuma8(_) => {
            image
        }
        _ => {
            // Alpha and float formats: resize in RGB8 (photos rarely have them).
            converted = DynamicImage::ImageRgb8(image.to_rgb8());
            &converted
        }
    };
    let mut dst = DynamicImage::new(out_w, out_h, src.color());
    let (left, top, width, height) = region;
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3))
        .crop(left, top, width, height);
    Resizer::new()
        .resize(src, &mut dst, &options)
        .map_err(|e: fr::ResizeError| ImagingError::Resize(e.to_string()))?;
    Ok(dst.into_rgb8())
}

/// Catmull-Rom bicubic sample of an RGB8 image at pixel coordinates where
/// `(0.0, 0.0)` is the centre of the top-left pixel. Edges are clamped.
pub fn sample_bicubic(img: &image::RgbImage, x: f64, y: f64) -> [u8; 3] {
    fn weights(t: f64) -> [f64; 4] {
        let t2 = t * t;
        let t3 = t2 * t;
        [
            0.5 * (-t3 + 2.0 * t2 - t),
            0.5 * (3.0 * t3 - 5.0 * t2 + 2.0),
            0.5 * (-3.0 * t3 + 4.0 * t2 + t),
            0.5 * (t3 - t2),
        ]
    }
    let (w, h) = (img.width() as i64, img.height() as i64);
    let x = x.clamp(0.0, (w - 1) as f64);
    let y = y.clamp(0.0, (h - 1) as f64);
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    let (wx, wy) = (weights(x - x0 as f64), weights(y - y0 as f64));
    let raw = img.as_raw();
    let mut acc = [0.0f64; 3];
    for (j, wyj) in wy.iter().enumerate() {
        let yy = (y0 - 1 + j as i64).clamp(0, h - 1);
        let row = (yy * w) as usize * 3;
        for (i, wxi) in wx.iter().enumerate() {
            let xx = (x0 - 1 + i as i64).clamp(0, w - 1) as usize;
            let p = &raw[row + xx * 3..row + xx * 3 + 3];
            let k = wxi * wyj;
            acc[0] += p[0] as f64 * k;
            acc[1] += p[1] as f64 * k;
            acc[2] += p[2] as f64 * k;
        }
    }
    acc.map(|v| v.round().clamp(0.0, 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgb, RgbImage};

    #[test]
    fn fit_within_keeps_aspect_and_never_upscales() {
        assert_eq!(fit_within(6000, 4000, 2048), (2048, 1365));
        assert_eq!(fit_within(4000, 6000, 2048), (1365, 2048));
        assert_eq!(fit_within(800, 600, 2048), (800, 600));
        assert_eq!(fit_within(10000, 1, 100), (100, 1));
    }

    fn write_test_jpeg(dir: &Path, w: u32, h: u32) -> std::path::PathBuf {
        let img = RgbImage::from_fn(w, h, |x, y| Rgb([(x % 256) as u8, (y % 256) as u8, 128]));
        let path = dir.join("test.jpg");
        img.save_with_format(&path, ImageFormat::Jpeg).unwrap();
        path
    }

    #[test]
    fn load_and_preview_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_test_jpeg(dir.path(), 3000, 2000);
        let img = load(&path).unwrap();
        assert_eq!((img.width(), img.height()), (3000, 2000));

        let p = preview(&img, 1024).unwrap();
        assert_eq!(p.dimensions(), (1024, 683));
        assert_eq!(p.as_raw().len(), 1024 * 683 * 4);
    }

    #[test]
    fn bicubic_hits_pixels_exactly_and_clamps() {
        let img = RgbImage::from_fn(4, 4, |x, y| Rgb([(x * 60) as u8, (y * 60) as u8, 7]));
        assert_eq!(sample_bicubic(&img, 2.0, 1.0), [120, 60, 7]);
        assert_eq!(sample_bicubic(&img, -5.0, 99.0), [0, 180, 7]);
        // halfway on a linear ramp
        assert_eq!(sample_bicubic(&img, 1.5, 0.0), [90, 0, 7]);
    }

    #[test]
    fn resize_region_crops_subpixel() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_fn(100, 10, |x, _| {
            if x < 50 {
                Rgb([255, 0, 0])
            } else {
                Rgb([0, 0, 255])
            }
        }));
        let out = resize_region_rgb8(&img, (40.0, 0.0, 20.0, 10.0), 20, 10).unwrap();
        assert_eq!(out.dimensions(), (20, 10));
        assert!(out.get_pixel(2, 5)[0] > 200);
        assert!(out.get_pixel(17, 5)[2] > 200);
    }

    #[test]
    fn preview_rejects_zero_size() {
        let img = DynamicImage::new_rgb8(10, 10);
        assert!(matches!(
            preview(&img, 0),
            Err(ImagingError::InvalidSize(0))
        ));
    }

    #[test]
    fn load_explains_videos_named_jpg() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("IMG_1.jpg");
        std::fs::write(&path, b"\0\0\0\x18ftypmp42\0\0\0\0isommp42moov").unwrap();
        let err = load(&path).unwrap_err();
        assert!(matches!(err, ImagingError::NotAPhoto(FileKind::Mp4Video)));
        assert!(err.to_string().contains("an MP4 video"), "{err}");
    }

    #[test]
    fn load_decodes_heic_by_content_not_name() {
        let dir = tempfile::tempdir().unwrap();
        // Backup apps rename HEICs to .jpg; the content decides.
        let path = dir.path().join("IMG_2.jpg");
        let rgb = vec![40u8; 64 * 48 * 3];
        let options = heifer::EncodeOptions::default();
        std::fs::write(&path, heifer::encode_rgb8(64, 48, &rgb, &options).unwrap()).unwrap();
        let img = load(&path).unwrap();
        assert_eq!((img.width(), img.height()), (64, 48));
        let px = img.to_rgb8().get_pixel(10, 10).0;
        assert!(px.iter().all(|&v| v.abs_diff(40) <= 3), "{px:?}");
    }

    #[test]
    fn load_reports_missing_file() {
        assert!(matches!(
            load(Path::new("/nonexistent/x.jpg")),
            Err(ImagingError::Io(_))
        ));
    }
}
