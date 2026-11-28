//! Put exported tiles back together as they will look in the album.

use std::path::Path;

use image::{Rgba, RgbaImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::{ExportError, Result};
use crate::imaging;
use crate::layout::{self, AlbumTemplate};

/// Album material shown around the pockets in the assembled image.
pub const ASSEMBLY_MARGIN_MM: f64 = 12.0;

const ALBUM: Rgba<u8> = Rgba([58, 59, 63, 255]);
const SPINE: Rgba<u8> = Rgba([38, 39, 42, 255]);
const EMPTY: Rgba<u8> = Rgba([78, 80, 86, 255]);

/// An exported file and the pocket it goes into.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssemblyTile {
    pub slot_id: String,
    pub path: String,
}

/// Render the spread at `px_per_mm`: album background, spine, and for each
/// pocket the *visible* part of its file (the print cropped by the pocket's
/// hidden edges). Pockets without a file are drawn as empty.
///
/// Spread mm `(x, y)` lands at pixel `((x + margin) · px_per_mm, (y + margin) · px_per_mm)`
/// with margin [`ASSEMBLY_MARGIN_MM`].
pub fn assemble_spread(
    template: &AlbumTemplate,
    tiles: &[AssemblyTile],
    px_per_mm: f64,
) -> Result<RgbaImage> {
    let spread = layout::resolve(template)?;
    let m = ASSEMBLY_MARGIN_MM;
    let to_px = |mm: f64| (mm * px_per_mm).round().max(0.0) as u32;
    let mut canvas = RgbaImage::from_pixel(
        to_px(spread.width_mm + 2.0 * m).max(1),
        to_px(spread.height_mm + 2.0 * m).max(1),
        ALBUM,
    );

    if let Some(sp) = spread.spine {
        let (x0, x1) = (to_px(sp.x + m), to_px(sp.right() + m).min(canvas.width()));
        for y in 0..canvas.height() {
            for x in x0..x1 {
                canvas.put_pixel(x, y, SPINE);
            }
        }
    }

    let pieces = tiles
        .par_iter()
        .map(|t| {
            let slot = spread
                .slot(&t.slot_id)
                .ok_or_else(|| ExportError::UnknownSlot {
                    spread: 0,
                    slot: t.slot_id.clone(),
                })?;
            let img = imaging::load(Path::new(&t.path)).map_err(|source| ExportError::Image {
                path: t.path.clone(),
                source,
            })?;
            let (w, p) = (slot.window, slot.print);
            let fx = img.width() as f64 / p.width;
            let fy = img.height() as f64 / p.height;
            let left = ((w.x - p.x) * fx).clamp(0.0, img.width() as f64 - 1.0);
            let top = ((w.y - p.y) * fy).clamp(0.0, img.height() as f64 - 1.0);
            let width = (w.width * fx).min(img.width() as f64 - left);
            let height = (w.height * fy).min(img.height() as f64 - top);
            let out = imaging::resize_region_rgb8(
                &img,
                (left, top, width, height),
                to_px(w.width).max(1),
                to_px(w.height).max(1),
            )
            .map_err(|source| ExportError::Image {
                path: t.path.clone(),
                source,
            })?;
            Ok((t.slot_id.clone(), to_px(w.x + m), to_px(w.y + m), out))
        })
        .collect::<Result<Vec<_>>>()?;

    for slot in &spread.slots {
        if pieces.iter().any(|(id, ..)| *id == slot.id) {
            continue;
        }
        let w = slot.window;
        fill(
            &mut canvas,
            to_px(w.x + m),
            to_px(w.y + m),
            to_px(w.width),
            to_px(w.height),
            EMPTY,
        );
    }
    for (_, x, y, img) in pieces {
        for (ix, iy, px) in img.enumerate_pixels() {
            let (cx, cy) = (x + ix, y + iy);
            if cx < canvas.width() && cy < canvas.height() {
                canvas.put_pixel(cx, cy, Rgba([px[0], px[1], px[2], 255]));
            }
        }
    }
    Ok(canvas)
}

fn fill(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, c: Rgba<u8>) {
    for yy in y..(y + h).min(img.height()) {
        for xx in x..(x + w).min(img.width()) {
            img.put_pixel(xx, yy, c);
        }
    }
}
