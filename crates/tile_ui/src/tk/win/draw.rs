//! Drawing: canvases get Direct2D in W3; until then a drawing area paints
//! its background only. [`Surface`] (bitmaps for thumbnails and exports)
//! is a plain RGBA buffer and already works.

use super::super::W;
use super::reg::{self, Kind, Role};
use crate::tk::draw::Rgba;

/// A drawing area calling `f(cr, width, height)` to paint.
pub fn drawing(f: impl Fn(&Cr, f64, f64) + 'static) -> W {
    let a = super::make(super::classes::CANVAS, "", 0, 0, Kind::Leaf, Role::Canvas);
    reg::with(a, |e| e.draw = Some(std::rc::Rc::new(f)));
    a
}

/// Minimum size of a drawing area.
pub fn content_size(a: W, w: i32, h: i32) {
    a.size(w, h);
}

/// A render target with cairo-style calls (Direct2D, W3). Not made yet,
/// so none of these run.
pub struct Cr {
    _todo: (),
}

#[allow(unused_variables)]
impl Cr {
    pub fn save(&self) {}
    pub fn restore(&self) {}
    pub fn translate(&self, x: f64, y: f64) {}
    pub fn scale(&self, x: f64, y: f64) {}
    pub fn rotate(&self, rad: f64) {}
    pub fn color(&self, k: Rgba) {}
    pub fn rect(&self, x: f64, y: f64, w: f64, h: f64) {}
    /// Arc around (xc, yc), angles in radians (clockwise on screen).
    pub fn arc(&self, xc: f64, yc: f64, r: f64, a1: f64, a2: f64) {}
    pub fn new_sub_path(&self) {}
    pub fn move_to(&self, x: f64, y: f64) {}
    pub fn line_to(&self, x: f64, y: f64) {}
    pub fn close_path(&self) {}
    pub fn new_path(&self) {}
    pub fn fill(&self) {}
    pub fn fill_preserve(&self) {}
    pub fn stroke(&self) {}
    pub fn stroke_preserve(&self) {}
    pub fn paint(&self) {}
    pub fn paint_alpha(&self, a: f64) {}
    pub fn clip(&self) {}
    /// Pages pair clips with save/restore (no reset on macOS 13).
    pub fn reset_clip(&self) {}
    pub fn line_width(&self, w: f64) {}
    pub fn dash(&self, on: f64, off: f64) {}
    pub fn no_dash(&self) {}
    pub fn even_odd(&self) {}
    pub fn winding(&self) {}
    /// Draw `s` with its top-left corner at (x, y); `good` = smooth scaling.
    pub fn surface(&self, s: &Surface, x: f64, y: f64, good: bool) {}
    /// Draw `text` with its top-left corner at (x, y); returns its size.
    pub fn text(&self, x: f64, y: f64, text: &str, font: &str) -> (f64, f64) {
        (0.0, 0.0)
    }
    pub fn text_size(&self, text: &str, font: &str) -> (f64, f64) {
        (0.0, 0.0)
    }
}

/// An owned bitmap (straight RGBA).
pub struct Surface {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Surface {
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Surface {
        let n = width as usize * height as usize * 4;
        let mut px = rgba[..n.min(rgba.len())].to_vec();
        px.resize(n, 0);
        Surface {
            width,
            height,
            rgba: px,
        }
    }

    pub fn width(&self) -> i32 {
        self.width as i32
    }

    pub fn height(&self) -> i32 {
        self.height as i32
    }

    /// A copy whose longer side is at most `max_side` px.
    pub fn scaled(&self, max_side: i32) -> Surface {
        let long = self.width.max(self.height).max(1) as f64;
        let k = (max_side.max(1) as f64 / long).min(1.0);
        let (w, h) = (
            ((self.width as f64 * k).round() as u32).max(1),
            ((self.height as f64 * k).round() as u32).max(1),
        );
        let Some(img) = image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone())
        else {
            return Surface::from_rgba(w, h, &[]);
        };
        let out = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
        Surface {
            width: w,
            height: h,
            rgba: out.into_raw(),
        }
    }

    /// Draw offscreen (W3: Direct2D on a WIC bitmap); white for now.
    pub fn render(width: i32, height: i32, f: impl FnOnce(&Cr)) -> Surface {
        let _ = f;
        let (w, h) = (width.max(1) as u32, height.max(1) as u32);
        Surface::from_rgba(w, h, &vec![255u8; w as usize * h as usize * 4])
    }

    pub fn write_png(&self, path: &str) -> bool {
        image::save_buffer(
            path,
            &self.rgba,
            self.width,
            self.height,
            image::ColorType::Rgba8,
        )
        .is_ok()
    }
}
