//! HEIC/HEIF decoding with `heifer` (pure Rust, HEVC included), so it works
//! the same on every platform without a native library.
//!
//! The rotation, mirror and crop stored in the file (`irot`/`imir`/`clap`)
//! are applied while decoding. EXIF orientation is ignored for HEIF, as the
//! specification requires (and libheif does).

use std::path::Path;

use heifer::heifer_isobmff::HeifFile;
use heifer::heifer_isobmff::boxes::Property;
use image::{DynamicImage, RgbImage, RgbaImage};

use super::{ImagingError, Result};

/// Upright pixels in sRGB (iPhone photos are Display P3 and would look
/// washed out otherwise).
pub fn load(path: &Path) -> Result<DynamicImage> {
    decode_bytes(&std::fs::read(path)?)
}

fn decode_bytes(bytes: &[u8]) -> Result<DynamicImage> {
    let options = heifer::Options::new();
    let image = match heifer::decode_srgb_rgba8(bytes, &options) {
        Ok(image) => image,
        // A colour space heifer cannot convert (e.g. PQ/HLG HDR, CMYK ICC):
        // show the coded values rather than nothing.
        Err(heifer::Error::Unsupported(_)) => heifer::decode_rgba8(bytes, &options)?,
        Err(e) => return Err(e.into()),
    };
    to_dynamic(image)
}

fn to_dynamic(image: heifer::Image<u8>) -> Result<DynamicImage> {
    let (w, h) = (image.width, image.height);
    let img = if image.has_alpha {
        RgbaImage::from_raw(w, h, image.data).map(DynamicImage::ImageRgba8)
    } else {
        // Opaque photos: drop alpha in place (a quarter less memory).
        RgbImage::from_raw(w, h, image.into_rgb8()).map(DynamicImage::ImageRgb8)
    };
    img.ok_or(ImagingError::Heif(heifer::Error::Invalid(
        "decoded image has the wrong size",
    )))
}

/// Size as displayed (crop and rotation applied), read from the container
/// without decoding.
pub fn dimensions(path: &Path) -> Result<(u32, u32)> {
    dimensions_of(&std::fs::read(path)?)
}

fn dimensions_of(bytes: &[u8]) -> Result<(u32, u32)> {
    let file = HeifFile::parse(bytes).map_err(heifer::Error::from)?;
    let id = file.primary_id;
    let (mut w, mut h) = file
        .image_size(id)
        .map_err(heifer::Error::from)?
        .ok_or(heifer::Error::Invalid("image has no size (ispe)"))?;
    // Transforms apply in association order, like heifer does.
    for p in file.item_properties(id).map_err(heifer::Error::from)? {
        match *p {
            Property::CleanAperture { width, height, .. } if width.1 > 0 && height.1 > 0 => {
                let frac = |(n, d): (u32, u32)| (n as f64 / d as f64).round() as u32;
                w = frac(width).clamp(1, w);
                h = frac(height).clamp(1, h);
            }
            Property::Rotation(q) if q % 2 == 1 => std::mem::swap(&mut w, &mut h),
            _ => {}
        }
    }
    Ok((w, h))
}

/// Upright image for a thumbnail of at most `max_side`: the embedded preview
/// (`thmb`, e.g. 320×240 on iPhones) when it is big enough, else a full decode.
pub fn thumbnail(path: &Path, max_side: u32) -> Result<DynamicImage> {
    let bytes = std::fs::read(path)?;
    if let Some(thumb) = embedded_thumbnail(&bytes, max_side) {
        return Ok(thumb);
    }
    decode_bytes(&bytes)
}

fn embedded_thumbnail(bytes: &[u8], max_side: u32) -> Option<DynamicImage> {
    let thumb = heifer::decode_thumbnail(bytes).ok()??;
    if thumb.width.max(thumb.height) < max_side {
        return None;
    }
    // Only trust it when it is oriented like the photo (thumbnails carry
    // their own transforms, which some writers get wrong).
    let (w, h) = dimensions_of(bytes).ok()?;
    if (thumb.width >= thumb.height) != (w >= h) {
        return None;
    }
    // Not colour-converted (heifer has no sRGB thumbnail call): P3 is a
    // little less saturated as sRGB, which is fine at thumbnail size.
    let rgba = thumb.to_rgba8();
    let img = RgbaImage::from_raw(thumb.width, thumb.height, rgba)?;
    Some(if thumb.has_alpha {
        DynamicImage::ImageRgba8(img)
    } else {
        DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(img).to_rgb8())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_garbage_with_a_heif_error() {
        let err = decode_bytes(b"\0\0\0\x18ftypheic\0\0\0\0mif1heic").unwrap_err();
        assert!(matches!(err, ImagingError::Heif(_)), "{err:?}");
        assert!(dimensions_of(b"not heif at all").is_err());
    }
}
