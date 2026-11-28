//! Cairo drawing: drawing areas (GTK 3 `draw` signal / GTK 4 draw func),
//! a thin `Cr` wrapper, image surfaces and text.

use std::f64::consts::PI;

use gdl::{P, cairo as c, cs, gtk, gtk3, gtk4, is_gtk4, pango, pangocairo};

use super::{W, shown};

/// A drawing area calling `f(cr, width, height)` to paint.
pub fn drawing(f: impl Fn(&Cr, f64, f64) + 'static) -> W {
    let a = unsafe { gtk::gtk_drawing_area_new() };
    shown(a);
    if is_gtk4() {
        gdl::set_draw_func(a, move |cr, w, h| f(&Cr(cr), w as f64, h as f64));
    } else {
        gdl::on_ptr_bool(a, "draw", move |cr| {
            let (w, h) = unsafe {
                (
                    gtk::gtk_widget_get_allocated_width(a),
                    gtk::gtk_widget_get_allocated_height(a),
                )
            };
            f(&Cr(cr), w as f64, h as f64);
            true
        });
    }
    W(a)
}

/// Minimum size of a drawing area.
pub fn content_size(a: W, w: i32, h: i32) {
    unsafe {
        if is_gtk4() {
            gtk4::gtk_drawing_area_set_content_width(a.0, w);
            gtk4::gtk_drawing_area_set_content_height(a.0, h);
        } else {
            gtk::gtk_widget_set_size_request(a.0, w, h);
        }
    }
}

/// RGBA colour, components 0..1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba(pub f64, pub f64, pub f64, pub f64);

impl Rgba {
    pub const fn hex(v: u32) -> Rgba {
        Rgba(
            ((v >> 16) & 0xff) as f64 / 255.0,
            ((v >> 8) & 0xff) as f64 / 255.0,
            (v & 0xff) as f64 / 255.0,
            1.0,
        )
    }

    pub const fn alpha(self, a: f64) -> Rgba {
        Rgba(self.0, self.1, self.2, a)
    }
}

/// A borrowed cairo context.
pub struct Cr(pub P);

impl Cr {
    pub fn save(&self) {
        unsafe { c::cairo_save(self.0) }
    }
    pub fn restore(&self) {
        unsafe { c::cairo_restore(self.0) }
    }
    pub fn translate(&self, x: f64, y: f64) {
        unsafe { c::cairo_translate(self.0, x, y) }
    }
    pub fn scale(&self, x: f64, y: f64) {
        unsafe { c::cairo_scale(self.0, x, y) }
    }
    pub fn rotate(&self, rad: f64) {
        unsafe { c::cairo_rotate(self.0, rad) }
    }
    pub fn color(&self, k: Rgba) {
        unsafe { c::cairo_set_source_rgba(self.0, k.0, k.1, k.2, k.3) }
    }
    pub fn rect(&self, x: f64, y: f64, w: f64, h: f64) {
        unsafe { c::cairo_rectangle(self.0, x, y, w, h) }
    }
    pub fn rounded(&self, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        unsafe {
            c::cairo_new_sub_path(self.0);
            c::cairo_arc(self.0, x + w - r, y + r, r, -PI / 2.0, 0.0);
            c::cairo_arc(self.0, x + w - r, y + h - r, r, 0.0, PI / 2.0);
            c::cairo_arc(self.0, x + r, y + h - r, r, PI / 2.0, PI);
            c::cairo_arc(self.0, x + r, y + r, r, PI, 1.5 * PI);
            c::cairo_close_path(self.0);
        }
    }
    pub fn circle(&self, x: f64, y: f64, r: f64) {
        unsafe {
            c::cairo_new_sub_path(self.0);
            c::cairo_arc(self.0, x, y, r, 0.0, 2.0 * PI);
        }
    }
    pub fn move_to(&self, x: f64, y: f64) {
        unsafe { c::cairo_move_to(self.0, x, y) }
    }
    pub fn line_to(&self, x: f64, y: f64) {
        unsafe { c::cairo_line_to(self.0, x, y) }
    }
    pub fn close_path(&self) {
        unsafe { c::cairo_close_path(self.0) }
    }
    pub fn new_path(&self) {
        unsafe { c::cairo_new_path(self.0) }
    }
    pub fn fill(&self) {
        unsafe { c::cairo_fill(self.0) }
    }
    pub fn fill_preserve(&self) {
        unsafe { c::cairo_fill_preserve(self.0) }
    }
    pub fn stroke(&self) {
        unsafe { c::cairo_stroke(self.0) }
    }
    pub fn stroke_preserve(&self) {
        unsafe { c::cairo_stroke_preserve(self.0) }
    }
    pub fn paint(&self) {
        unsafe { c::cairo_paint(self.0) }
    }
    pub fn paint_alpha(&self, a: f64) {
        unsafe { c::cairo_paint_with_alpha(self.0, a) }
    }
    pub fn clip(&self) {
        unsafe { c::cairo_clip(self.0) }
    }
    pub fn reset_clip(&self) {
        unsafe { c::cairo_reset_clip(self.0) }
    }
    pub fn line_width(&self, w: f64) {
        unsafe { c::cairo_set_line_width(self.0, w) }
    }
    pub fn dash(&self, on: f64, off: f64) {
        let d = [on, off];
        unsafe { c::cairo_set_dash(self.0, d.as_ptr(), 2, 0.0) }
    }
    pub fn no_dash(&self) {
        unsafe { c::cairo_set_dash(self.0, std::ptr::null(), 0, 0.0) }
    }
    /// Even-odd fill (for "everything but these rects" masks).
    pub fn even_odd(&self) {
        unsafe { c::cairo_set_fill_rule(self.0, 1) }
    }
    pub fn winding(&self) {
        unsafe { c::cairo_set_fill_rule(self.0, 0) }
    }

    /// Paint `s` with its top-left at (x, y) in user space; `good` picks a
    /// better (slower) filter for downscaling.
    pub fn surface(&self, s: &Surface, x: f64, y: f64, good: bool) {
        unsafe {
            c::cairo_set_source_surface(self.0, s.0, x, y);
            // CAIRO_FILTER_GOOD = 1, BILINEAR = 4
            c::cairo_pattern_set_filter(c::cairo_get_source(self.0), if good { 1 } else { 4 });
            // EXTEND_PAD = 3 avoids dark seams at the image edges.
            c::cairo_pattern_set_extend(c::cairo_get_source(self.0), 3);
        }
    }

    /// Draw `s` scaled into rect (x, y, w, h) — `cover` crops to fill.
    pub fn image_in(&self, s: &Surface, x: f64, y: f64, w: f64, h: f64, cover: bool) {
        let (sw, sh) = (s.width() as f64, s.height() as f64);
        if sw <= 0.0 || sh <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        let k = if cover {
            (w / sw).max(h / sh)
        } else {
            (w / sw).min(h / sh)
        };
        let (dw, dh) = (sw * k, sh * k);
        self.save();
        self.rect(x, y, w, h);
        self.clip();
        self.translate(x + (w - dw) / 2.0, y + (h - dh) / 2.0);
        self.scale(k, k);
        self.surface(s, 0.0, 0.0, k < 0.5);
        self.paint();
        self.restore();
    }

    /// Draw text with its top-left at (x, y); returns its pixel size.
    pub fn text(&self, x: f64, y: f64, text: &str, font: &str) -> (f64, f64) {
        let (l, w, h) = self.layout(text, font);
        unsafe {
            c::cairo_move_to(self.0, x, y);
            pangocairo::pango_cairo_show_layout(self.0, l);
            gdl::gobject::g_object_unref(l);
        }
        (w, h)
    }

    /// Size of `text` in `font` without drawing.
    pub fn text_size(&self, text: &str, font: &str) -> (f64, f64) {
        let (l, w, h) = self.layout(text, font);
        unsafe { gdl::gobject::g_object_unref(l) };
        (w, h)
    }

    fn layout(&self, text: &str, font: &str) -> (P, f64, f64) {
        unsafe {
            let l = pangocairo::pango_cairo_create_layout(self.0);
            let f = cs(font);
            let d = pango::pango_font_description_from_string(f.as_ptr());
            pango::pango_layout_set_font_description(l, d);
            pango::pango_font_description_free(d);
            let t = cs(text);
            pango::pango_layout_set_text(l, t.as_ptr(), -1);
            let (mut w, mut h) = (0, 0);
            pango::pango_layout_get_pixel_size(l, &mut w, &mut h);
            (l, w as f64, h as f64)
        }
    }

    /// A label in a rounded pill centred at (cx, cy).
    pub fn pill(&self, cx: f64, cy: f64, text: &str, font: &str, bg: Rgba, fg: Rgba) {
        let (w, h) = self.text_size(text, font);
        let (pw, ph) = (w + 12.0, h + 4.0);
        self.color(bg);
        self.rounded(cx - pw / 2.0, cy - ph / 2.0, pw, ph, ph / 2.0);
        self.fill();
        self.color(fg);
        self.text(cx - w / 2.0, cy - h / 2.0, text, font);
    }
}

/// An owned cairo image surface (ARGB32, premultiplied).
pub struct Surface(pub P);

impl Surface {
    /// From straight RGBA8 pixels.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Surface {
        unsafe {
            let s = c::cairo_image_surface_create(0, width as i32, height as i32);
            c::cairo_surface_flush(s);
            let data = c::cairo_image_surface_get_data(s);
            let stride = c::cairo_image_surface_get_stride(s) as usize;
            if !data.is_null() {
                for y in 0..height as usize {
                    let row =
                        std::slice::from_raw_parts_mut(data.add(y * stride), width as usize * 4);
                    let src = &rgba[y * width as usize * 4..(y + 1) * width as usize * 4];
                    for (d, p) in row
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(src.as_chunks::<4>().0)
                    {
                        let a = p[3] as u32;
                        let pm = |v: u8| ((v as u32 * a + 127) / 255) as u8;
                        // Little-endian ARGB32 = B, G, R, A in memory.
                        d[0] = pm(p[2]);
                        d[1] = pm(p[1]);
                        d[2] = pm(p[0]);
                        d[3] = p[3];
                    }
                }
            }
            c::cairo_surface_mark_dirty(s);
            Surface(s)
        }
    }

    pub fn width(&self) -> i32 {
        unsafe { c::cairo_image_surface_get_width(self.0) }
    }

    pub fn height(&self) -> i32 {
        unsafe { c::cairo_image_surface_get_height(self.0) }
    }

    /// A downscaled copy (longest side ≤ `max_side`), with a good filter.
    pub fn scaled(&self, max_side: i32) -> Surface {
        let (w, h) = (self.width(), self.height());
        let k = (max_side as f64 / w.max(h) as f64).min(1.0);
        let (nw, nh) = (
            ((w as f64 * k).round() as i32).max(1),
            ((h as f64 * k).round() as i32).max(1),
        );
        unsafe {
            let s = c::cairo_image_surface_create(0, nw, nh);
            let cr = c::cairo_create(s);
            c::cairo_scale(cr, nw as f64 / w as f64, nh as f64 / h as f64);
            c::cairo_set_source_surface(cr, self.0, 0.0, 0.0);
            c::cairo_pattern_set_filter(c::cairo_get_source(cr), 1);
            c::cairo_paint(cr);
            c::cairo_destroy(cr);
            Surface(s)
        }
    }

    pub fn write_png(&self, path: &str) -> bool {
        let p = cs(path);
        unsafe { c::cairo_surface_write_to_png(self.0, p.as_ptr()) == 0 }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe { c::cairo_surface_destroy(self.0) }
    }
}

/// Theme-dependent colours for canvases.
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Rgba,
    pub fg: Rgba,
    pub dim: Rgba,
    pub accent: Rgba,
    pub card: Rgba,
    pub album: Rgba,
    pub warn: Rgba,
    pub error: Rgba,
    pub success: Rgba,
}

impl Palette {
    pub fn current() -> Palette {
        if super::is_dark() {
            Palette {
                dark: true,
                bg: Rgba::hex(0x222226),
                fg: Rgba::hex(0xffffff),
                dim: Rgba(1.0, 1.0, 1.0, 0.55),
                accent: Rgba::hex(0x78aeed),
                card: Rgba::hex(0x36363a),
                album: Rgba::hex(0x4a4238),
                warn: Rgba::hex(0xf8e45c),
                error: Rgba::hex(0xff7b63),
                success: Rgba::hex(0x8ff0a4),
            }
        } else {
            Palette {
                dark: false,
                bg: Rgba::hex(0xfafafb),
                fg: Rgba::hex(0x1e1e22),
                dim: Rgba(0.0, 0.0, 0.0, 0.55),
                accent: Rgba::hex(0x3584e4),
                card: Rgba::hex(0xffffff),
                album: Rgba::hex(0xe8dccb),
                warn: Rgba::hex(0xc88800),
                error: Rgba::hex(0xc01c28),
                success: Rgba::hex(0x26a269),
            }
        }
    }
}

/// GTK 3 only: paint the widget's themed background.
pub fn gtk3_background(w: W, cr: &Cr, width: f64, height: f64) {
    if !is_gtk4() {
        unsafe {
            gtk3::gtk_render_background(
                gtk::gtk_widget_get_style_context(w.0),
                cr.0,
                0.0,
                0.0,
                width,
                height,
            )
        }
    }
}
