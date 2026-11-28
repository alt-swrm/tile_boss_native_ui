use image::{DynamicImage, RgbImage};
use rayon::prelude::*;

use crate::compose::Placement;
use crate::geometry::RectMm;
use crate::imaging::{self, Result};

/// Pixel size of a print rect at `dpi`.
pub fn output_size(print: RectMm, dpi: f64) -> (u32, u32) {
    let ppm = dpi / 25.4;
    (
        ((print.width * ppm).round() as u32).max(1),
        ((print.height * ppm).round() as u32).max(1),
    )
}

/// Render the image-space rect `print` of a placed photo at `dpi`.
///
/// Two stages keep quality high for any scale and rotation:
/// 1. Lanczos3 resample of just the needed source region to roughly output
///    resolution (handles strong down- or upscaling without aliasing).
/// 2. Bicubic inverse mapping of every output pixel into that intermediate
///    (handles rotation and sub-pixel offsets; near 1:1, so barely softens).
///
/// Parts of the print outside the photo repeat its edge pixels.
pub fn render_tile(src: &DynamicImage, p: &Placement, print: RectMm, dpi: f64) -> Result<RgbImage> {
    let (out_w, out_h) = output_size(print, dpi);
    let ppm = dpi / 25.4;
    let (iw, ih) = (src.width() as f64, src.height() as f64);

    // Source-space bounding box of the print, padded for the bicubic kernel.
    let corners = [
        (print.x, print.y),
        (print.right(), print.y),
        (print.x, print.bottom()),
        (print.right(), print.bottom()),
    ]
    .map(|(x, y)| p.mm_to_source(iw, ih, x, y));
    let pad = 4.0 / (ppm * p.mm_per_px).min(1.0);
    let u0 = corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min) - pad;
    let u1 = corners
        .iter()
        .map(|c| c.0)
        .fold(f64::NEG_INFINITY, f64::max)
        + pad;
    let v0 = corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min) - pad;
    let v1 = corners
        .iter()
        .map(|c| c.1)
        .fold(f64::NEG_INFINITY, f64::max)
        + pad;
    let (cu0, cu1) = clamp_span(u0, u1, iw);
    let (cv0, cv1) = clamp_span(v0, v1, ih);
    let (cw, ch) = (cu1 - cu0, cv1 - cv0);

    // Output pixels per source pixel.
    let scale = ppm * p.mm_per_px;
    let inter_w = ((cw * scale).ceil() as u32).max(1);
    let inter_h = ((ch * scale).ceil() as u32).max(1);
    let inter = imaging::resize_region_rgb8(src, (cu0, cv0, cw, ch), inter_w, inter_h)?;
    let sx = inter_w as f64 / cw;
    let sy = inter_h as f64 / ch;

    let mut out = RgbImage::new(out_w, out_h);
    out.par_chunks_mut(out_w as usize * 3)
        .enumerate()
        .for_each(|(y, row)| {
            let my = print.y + (y as f64 + 0.5) / ppm;
            for x in 0..out_w as usize {
                let mx = print.x + (x as f64 + 0.5) / ppm;
                let (u, v) = p.mm_to_source(iw, ih, mx, my);
                let px =
                    imaging::sample_bicubic(&inter, (u - cu0) * sx - 0.5, (v - cv0) * sy - 0.5);
                row[x * 3..x * 3 + 3].copy_from_slice(&px);
            }
        });
    Ok(out)
}

/// Clamp `[a, b]` into `[0, max]`, keeping at least one source pixel so a
/// print lying fully outside the photo still samples its nearest edge.
fn clamp_span(a: f64, b: f64, max: f64) -> (f64, f64) {
    let lo = a.clamp(0.0, max - 1.0);
    let hi = b.clamp(lo + 1.0, max);
    (lo, hi)
}
