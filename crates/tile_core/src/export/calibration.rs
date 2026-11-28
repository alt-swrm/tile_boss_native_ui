use image::RgbImage;
use rayon::prelude::*;

use crate::layout::{ResolvedSlot, ResolvedSpread};

use super::render::output_size;

const WHITE: [f64; 3] = [255.0, 255.0, 255.0];
const HIDDEN: [f64; 3] = [190.0, 190.0, 190.0];
const GRID_FINE: [f64; 3] = [165.0, 165.0, 165.0];
const GRID_BOLD: [f64; 3] = [60.0, 60.0, 60.0];
const DIAGONAL: [f64; 3] = [220.0, 30.0, 30.0];
const CIRCLE: [f64; 3] = [30.0, 90.0, 220.0];
const EDGE: [f64; 3] = [0.0, 0.0, 0.0];

/// A test print for one pocket, drawn in spread coordinates so lines continue
/// across pockets exactly as a photo would (Window mode):
/// - 10 mm grid (bold every 50 mm) from the spread's top-left window corner
/// - red diagonals and a blue circle across the whole spread
/// - grey band where the pocket should hide the print, black line at the
///   expected pocket edge: grey visible → hidden edge set too small; black
///   line hidden → too large.
pub fn render_calibration_tile(spread: &ResolvedSpread, slot: &ResolvedSlot, dpi: f64) -> RgbImage {
    let (out_w, out_h) = output_size(slot.print, dpi);
    let ppm = dpi / 25.4;
    let px = 1.0 / ppm; // one output pixel in mm
    let (sw, sh) = (spread.width_mm, spread.height_mm);
    let (cx, cy) = (sw / 2.0, sh / 2.0);
    let radius = sw.min(sh) * 0.45;
    let diag_len = (sw * sw + sh * sh).sqrt();
    let win = slot.window;
    let print = slot.print;

    let mut out = RgbImage::new(out_w, out_h);
    out.par_chunks_mut(out_w as usize * 3)
        .enumerate()
        .for_each(|(y, row)| {
            let my = print.y + (y as f64 + 0.5) * px;
            for x in 0..out_w as usize {
                let mx = print.x + (x as f64 + 0.5) * px;
                let inside = mx >= win.x && mx <= win.right() && my >= win.y && my <= win.bottom();
                let mut c = if inside { WHITE } else { HIDDEN };

                let grid = |step: f64| {
                    let dx = (mx - (mx / step).round() * step).abs();
                    let dy = (my - (my / step).round() * step).abs();
                    dx.min(dy)
                };
                c = blend(c, GRID_FINE, coverage(grid(10.0), 0.2, px));
                c = blend(c, GRID_BOLD, coverage(grid(50.0), 0.35, px));

                // Distance to the two spread diagonals.
                let d1 = (sh * mx - sw * my).abs() / diag_len;
                let d2 = (sh * mx + sw * my - sw * sh).abs() / diag_len;
                c = blend(c, DIAGONAL, coverage(d1.min(d2), 0.4, px));

                let dc = (((mx - cx).powi(2) + (my - cy).powi(2)).sqrt() - radius).abs();
                c = blend(c, CIRCLE, coverage(dc, 0.4, px));

                let de = [
                    (mx - win.x).abs(),
                    (mx - win.right()).abs(),
                    (my - win.y).abs(),
                    (my - win.bottom()).abs(),
                ]
                .into_iter()
                .fold(f64::INFINITY, f64::min);
                c = blend(c, EDGE, coverage(de, 0.15, px));

                row[x * 3..x * 3 + 3].copy_from_slice(&c.map(|v| v.round() as u8));
            }
        });
    out
}

/// Antialiased coverage of a line of half-width `half` mm at distance `d` mm.
fn coverage(d: f64, half: f64, px: f64) -> f64 {
    ((half + px / 2.0 - d) / px).clamp(0.0, 1.0)
}

fn blend(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}
