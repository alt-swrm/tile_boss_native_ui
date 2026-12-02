//! Canvases (Direct2D, W3): stub.

use super::super::W;
use crate::tk::draw::Rgba;

/// A drawing area calling `f(cr, width, height)` to paint.
pub fn drawing(f: impl Fn(&Cr, f64, f64) + 'static) -> W {
    todo!()
}

/// Minimum size of a drawing area.
pub fn content_size(a: W, w: i32, h: i32) {
    todo!()
}

/// A Direct2D render target with cairo-style calls.
pub struct Cr {
    _todo: (),
}

impl Cr {
    pub fn save(&self) {
        todo!()
    }

    pub fn restore(&self) {
        todo!()
    }

    pub fn translate(&self, x: f64, y: f64) {
        todo!()
    }

    pub fn scale(&self, x: f64, y: f64) {
        todo!()
    }

    pub fn rotate(&self, rad: f64) {
        todo!()
    }

    pub fn color(&self, k: Rgba) {
        todo!()
    }

    pub fn rect(&self, x: f64, y: f64, w: f64, h: f64) {
        todo!()
    }

    /// Arc around (xc, yc), angles in radians (clockwise on screen).
    pub fn arc(&self, xc: f64, yc: f64, r: f64, a1: f64, a2: f64) {
        todo!()
    }

    pub fn new_sub_path(&self) {
        todo!()
    }

    pub fn move_to(&self, x: f64, y: f64) {
        todo!()
    }

    pub fn line_to(&self, x: f64, y: f64) {
        todo!()
    }

    pub fn close_path(&self) {
        todo!()
    }

    pub fn new_path(&self) {
        todo!()
    }

    pub fn fill(&self) {
        todo!()
    }

    pub fn fill_preserve(&self) {
        todo!()
    }

    pub fn stroke(&self) {
        todo!()
    }

    pub fn stroke_preserve(&self) {
        todo!()
    }

    pub fn paint(&self) {
        todo!()
    }

    pub fn paint_alpha(&self, a: f64) {
        todo!()
    }

    pub fn clip(&self) {
        todo!()
    }

    /// Pages pair clips with save/restore (no reset on macOS 13).
    pub fn reset_clip(&self) {
        todo!()
    }

    pub fn line_width(&self, w: f64) {
        todo!()
    }

    pub fn dash(&self, on: f64, off: f64) {
        todo!()
    }

    pub fn no_dash(&self) {
        todo!()
    }

    /// Even-odd fill (for "everything but these rects" masks).
    pub fn even_odd(&self) {
        todo!()
    }

    pub fn winding(&self) {
        todo!()
    }

    /// Use `s` as source with its top-left at (x, y) in user space; `good`
    /// picks better (slower) interpolation for downscaling.
    pub fn surface(&self, s: &Surface, x: f64, y: f64, good: bool) {
        todo!()
    }

    pub fn text(&self, x: f64, y: f64, text: &str, font: &str) -> (f64, f64) {
        todo!()
    }

    /// Size of `text` in `font` without drawing.
    pub fn text_size(&self, text: &str, font: &str) -> (f64, f64) {
        todo!()
    }
}

/// An owned bitmap (premultiplied BGRA, as Direct2D wants).
pub struct Surface {
    _todo: (),
}

impl Surface {
    /// From straight RGBA8 pixels.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Surface {
        todo!()
    }

    pub fn width(&self) -> i32 {
        todo!()
    }

    pub fn height(&self) -> i32 {
        todo!()
    }

    /// A downscaled copy (longest side ≤ `max_side`), with a good filter.
    pub fn scaled(&self, max_side: i32) -> Surface {
        todo!()
    }

    /// Draw `f` into a new `width` × `height` image (offscreen).
    pub fn render(width: i32, height: i32, f: impl FnOnce(&Cr)) -> Surface {
        todo!()
    }

    pub fn write_png(&self, path: &str) -> bool {
        todo!()
    }
}
