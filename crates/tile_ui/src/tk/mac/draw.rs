//! CoreGraphics drawing: canvases (flipped `TkView` with a draw callback),
//! a cairo-like `Cr` over `CGContext`, bitmap surfaces and text.
//!
//! Coordinates are y-down everywhere (flipped views, flipped bitmap
//! contexts), like cairo. Images are drawn with a local flip because
//! `CGContextDrawImage` assumes y-up.

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSBezierPath, NSColor, NSFont, NSFontAttributeName, NSFontWeightRegular,
    NSForegroundColorAttributeName, NSGraphicsContext, NSStringDrawing,
};
use objc2_core_foundation::{CFRetained, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGBitmapContextGetBytesPerRow,
    CGBitmapContextGetData, CGColorSpace, CGContext, CGImage, CGInterpolationQuality,
};
use objc2_foundation::{NSAttributedStringKey, NSDictionary, NSPoint, NSRect, NSSize, NSString};

use super::classes::TkView;
use super::reg::{self, Kind};
use super::{W, layout, wp};
use crate::tk::draw::Rgba;

/// A drawing area calling `f(cr, width, height)` to paint.
pub fn drawing(f: impl Fn(&Cr, f64, f64) + 'static) -> W {
    let w = super::tkview(Kind::Leaf);
    reg::with(w, |e| e.draw = Some(Rc::new(f)));
    w
}

/// Minimum size of a drawing area.
pub fn content_size(a: W, w: i32, h: i32) {
    reg::with(a, |e| e.p.req = (w as f64, h as f64));
    layout::queue();
}

fn ns_color(c: Rgba) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(c.0, c.1, c.2, c.3)
}

/// `drawRect:` of a TkView: decorations for style classes, then the
/// canvas callback.
pub fn draw_view(v: &TkView) {
    let w = wp(v);
    let b = v.bounds();
    let has = |c: &str| reg::has_class(w, c);
    let rounded = |r: f64, inset: f64| {
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            NSRect::new(
                NSPoint::new(b.origin.x + inset, b.origin.y + inset),
                NSSize::new(b.size.width - 2.0 * inset, b.size.height - 2.0 * inset),
            ),
            r,
            r,
        )
    };
    if let Kind::Separator { .. } = reg::kind(w) {
        NSColor::separatorColor().setFill();
        NSBezierPath::fillRect(b);
    }
    if has("boxed-list") {
        let p = rounded(8.0, 0.5);
        NSColor::controlBackgroundColor().setFill();
        p.fill();
        NSColor::separatorColor().setStroke();
        p.stroke();
        // Row separators.
        NSColor::separatorColor().setFill();
        let kids = layout::children(w, false);
        for c in kids.iter().skip(1) {
            let y = super::view(*c).frame().origin.y;
            NSBezierPath::fillRect(NSRect::new(
                NSPoint::new(b.origin.x + 12.0, y - 0.5),
                NSSize::new(b.size.width - 12.0, 1.0),
            ));
        }
    }
    if has("frame") {
        NSColor::separatorColor().setStroke();
        rounded(6.0, 0.5).stroke();
    }
    if has("osd") {
        let p = rounded(10.0, 0.5);
        NSColor::windowBackgroundColor().setFill();
        p.fill();
        NSColor::separatorColor().setStroke();
        p.stroke();
    }
    if has("pill") || has("badge-ok") || has("badge-warn") || has("badge-error") {
        let c = if has("badge-error") {
            NSColor::systemRedColor()
        } else if has("badge-warn") {
            NSColor::systemOrangeColor()
        } else if has("badge-ok") {
            NSColor::systemGreenColor()
        } else {
            NSColor::quaternaryLabelColor()
        };
        c.colorWithAlphaComponent(0.2).setFill();
        rounded(b.size.height / 2.0, 0.0).fill();
    }
    if reg::get(w, |e| e.selected).unwrap_or(false) {
        NSColor::selectedContentBackgroundColor().setFill();
        rounded(6.0, 2.0).fill();
    }
    if has("selected") {
        let p = rounded(10.0, 1.0);
        p.setLineWidth(2.0);
        NSColor::controlAccentColor().setStroke();
        p.stroke();
    }
    let Some(f) = reg::get(w, |e| e.draw.clone()).flatten() else {
        return;
    };
    let Some(g) = NSGraphicsContext::currentContext() else {
        return;
    };
    let ctx = g.CGContext();
    let cr = Cr::new(&ctx);
    f(&cr, b.size.width, b.size.height);
}

#[derive(Clone)]
struct St {
    color: Rgba,
    image: Option<(CFRetained<CGImage>, f64, f64, f64, f64)>,
    good: bool,
    even_odd: bool,
    sub_path: bool,
}

/// A borrowed CoreGraphics context with cairo-style calls.
pub struct Cr {
    ctx: *const CGContext,
    st: RefCell<St>,
    stack: RefCell<Vec<St>>,
}

impl Cr {
    /// `ctx` must outlive the `Cr`.
    fn new(ctx: &CGContext) -> Cr {
        Cr {
            ctx: ctx as *const CGContext,
            st: RefCell::new(St {
                color: Rgba(0.0, 0.0, 0.0, 1.0),
                image: None,
                good: false,
                even_odd: false,
                sub_path: false,
            }),
            stack: RefCell::new(Vec::new()),
        }
    }

    fn c(&self) -> Option<&CGContext> {
        // SAFETY: see `new`; a Cr only lives during one draw call.
        Some(unsafe { &*self.ctx })
    }

    pub fn save(&self) {
        CGContext::save_g_state(self.c());
        self.stack.borrow_mut().push(self.st.borrow().clone());
    }
    pub fn restore(&self) {
        CGContext::restore_g_state(self.c());
        if let Some(s) = self.stack.borrow_mut().pop() {
            *self.st.borrow_mut() = s;
        }
    }
    pub fn translate(&self, x: f64, y: f64) {
        CGContext::translate_ctm(self.c(), x, y)
    }
    pub fn scale(&self, x: f64, y: f64) {
        CGContext::scale_ctm(self.c(), x, y)
    }
    pub fn rotate(&self, rad: f64) {
        CGContext::rotate_ctm(self.c(), rad)
    }
    pub fn color(&self, k: Rgba) {
        CGContext::set_rgb_fill_color(self.c(), k.0, k.1, k.2, k.3);
        CGContext::set_rgb_stroke_color(self.c(), k.0, k.1, k.2, k.3);
        let mut st = self.st.borrow_mut();
        st.color = k;
        st.image = None;
    }
    pub fn rect(&self, x: f64, y: f64, w: f64, h: f64) {
        CGContext::add_rect(self.c(), CGRect::new(CGPoint::new(x, y), CGSize::new(w, h)));
    }
    /// Arc around (xc, yc), angles in radians (clockwise on screen).
    pub fn arc(&self, xc: f64, yc: f64, r: f64, a1: f64, a2: f64) {
        let start = (xc + r * a1.cos(), yc + r * a1.sin());
        if std::mem::take(&mut self.st.borrow_mut().sub_path) || CGContext::is_path_empty(self.c())
        {
            CGContext::move_to_point(self.c(), start.0, start.1);
        }
        let mut a2 = a2;
        while a2 < a1 {
            a2 += 2.0 * std::f64::consts::PI;
        }
        // In y-down space "counter-clockwise" (0) is cairo's direction.
        CGContext::add_arc(self.c(), xc, yc, r, a1, a2, 0);
    }
    pub fn new_sub_path(&self) {
        self.st.borrow_mut().sub_path = true;
    }
    pub fn move_to(&self, x: f64, y: f64) {
        self.st.borrow_mut().sub_path = false;
        CGContext::move_to_point(self.c(), x, y)
    }
    pub fn line_to(&self, x: f64, y: f64) {
        CGContext::add_line_to_point(self.c(), x, y)
    }
    pub fn close_path(&self) {
        CGContext::close_path(self.c())
    }
    pub fn new_path(&self) {
        CGContext::begin_path(self.c())
    }
    pub fn fill(&self) {
        if self.st.borrow().even_odd {
            CGContext::eo_fill_path(self.c())
        } else {
            CGContext::fill_path(self.c())
        }
    }
    pub fn fill_preserve(&self) {
        let p = CGContext::path(self.c());
        self.fill();
        CGContext::add_path(self.c(), p.as_deref());
    }
    pub fn stroke(&self) {
        CGContext::stroke_path(self.c())
    }
    pub fn stroke_preserve(&self) {
        let p = CGContext::path(self.c());
        self.stroke();
        CGContext::add_path(self.c(), p.as_deref());
    }
    pub fn paint(&self) {
        self.paint_alpha(1.0)
    }
    pub fn paint_alpha(&self, a: f64) {
        CGContext::save_g_state(self.c());
        CGContext::set_alpha(self.c(), a);
        let st = self.st.borrow().clone();
        match st.image {
            Some((img, x, y, w, h)) => {
                CGContext::set_interpolation_quality(
                    self.c(),
                    if st.good {
                        CGInterpolationQuality::High
                    } else {
                        CGInterpolationQuality::Medium
                    },
                );
                CGContext::translate_ctm(self.c(), x, y + h);
                CGContext::scale_ctm(self.c(), 1.0, -1.0);
                CGContext::draw_image(
                    self.c(),
                    CGRect::new(CGPoint::ZERO, CGSize::new(w, h)),
                    Some(&img),
                );
            }
            None => {
                let r = CGContext::clip_bounding_box(self.c());
                CGContext::fill_rect(self.c(), r);
            }
        }
        CGContext::restore_g_state(self.c());
    }
    pub fn clip(&self) {
        if self.st.borrow().even_odd {
            CGContext::eo_clip(self.c())
        } else {
            CGContext::clip(self.c())
        }
    }
    /// Not available before macOS 14 (CGContextResetClip); pages pair clips
    /// with save/restore instead.
    pub fn reset_clip(&self) {}
    pub fn line_width(&self, w: f64) {
        CGContext::set_line_width(self.c(), w)
    }
    pub fn dash(&self, on: f64, off: f64) {
        let d: [CGFloat; 2] = [on, off];
        unsafe { CGContext::set_line_dash(self.c(), 0.0, d.as_ptr(), 2) }
    }
    pub fn no_dash(&self) {
        unsafe { CGContext::set_line_dash(self.c(), 0.0, std::ptr::null(), 0) }
    }
    /// Even-odd fill (for "everything but these rects" masks).
    pub fn even_odd(&self) {
        self.st.borrow_mut().even_odd = true;
    }
    pub fn winding(&self) {
        self.st.borrow_mut().even_odd = false;
    }

    /// Use `s` as source with its top-left at (x, y) in user space; `good`
    /// picks better (slower) interpolation for downscaling.
    pub fn surface(&self, s: &Surface, x: f64, y: f64, good: bool) {
        let mut st = self.st.borrow_mut();
        st.image = s
            .image()
            .map(|img| (img, x, y, s.width() as f64, s.height() as f64));
        st.good = good;
    }

    pub fn text(&self, x: f64, y: f64, text: &str, font: &str) -> (f64, f64) {
        let attrs = self.attrs(font);
        let s = NSString::from_str(text);
        unsafe {
            s.drawAtPoint_withAttributes(CGPoint::new(x, y), Some(&attrs));
        }
        self.measure(&s, &attrs)
    }

    /// Size of `text` in `font` without drawing.
    pub fn text_size(&self, text: &str, font: &str) -> (f64, f64) {
        let attrs = self.attrs(font);
        self.measure(&NSString::from_str(text), &attrs)
    }

    fn measure(
        &self,
        s: &NSString,
        attrs: &NSDictionary<NSAttributedStringKey, AnyObject>,
    ) -> (f64, f64) {
        let size = unsafe { s.sizeWithAttributes(Some(attrs)) };
        (size.width.ceil(), size.height.ceil())
    }

    fn attrs(&self, font: &str) -> Retained<NSDictionary<NSAttributedStringKey, AnyObject>> {
        let f = pango_font(font);
        let c = ns_color(self.st.borrow().color);
        let keys: [&NSAttributedStringKey; 2] =
            unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
        let vals: [Retained<AnyObject>; 2] = [f.into(), c.into()];
        NSDictionary::from_retained_objects(&keys, &vals)
    }
}

/// "Sans Bold 9" → system font (points at 96 dpi like GTK: 9 pt = 12 px).
fn pango_font(desc: &str) -> Retained<NSFont> {
    let mut size = 10.0;
    let (mut bold, mut mono) = (false, false);
    for t in desc.split_whitespace() {
        if let Ok(v) = t.trim_end_matches("px").parse::<f64>() {
            size = if t.ends_with("px") {
                v
            } else {
                v * 96.0 / 72.0
            };
        } else {
            match t.to_lowercase().as_str() {
                "bold" | "heavy" | "semi-bold" | "semibold" => bold = true,
                "mono" | "monospace" => mono = true,
                _ => {}
            }
        }
    }
    if mono {
        NSFont::monospacedSystemFontOfSize_weight(size, unsafe { NSFontWeightRegular })
    } else if bold {
        NSFont::boldSystemFontOfSize(size)
    } else {
        NSFont::systemFontOfSize(size)
    }
}

/// RGBA8, alpha premultiplied, R first in memory.
const BITMAP_INFO: u32 = 1 | (4 << 12);

fn bitmap(w: i32, h: i32) -> CFRetained<CGContext> {
    let space = CGColorSpace::with_name(Some(unsafe { objc2_core_graphics::kCGColorSpaceSRGB }));
    unsafe {
        CGBitmapContextCreate(
            std::ptr::null_mut(),
            w.max(1) as usize,
            h.max(1) as usize,
            8,
            0,
            space.as_deref(),
            BITMAP_INFO,
        )
    }
    .expect("CGBitmapContextCreate")
}

/// An owned bitmap (CGBitmapContext, premultiplied RGBA).
pub struct Surface {
    ctx: CFRetained<CGContext>,
    w: i32,
    h: i32,
    img: OnceCell<Option<CFRetained<CGImage>>>,
}

impl Surface {
    fn wrap(ctx: CFRetained<CGContext>, w: i32, h: i32) -> Surface {
        Surface {
            ctx,
            w: w.max(1),
            h: h.max(1),
            img: OnceCell::new(),
        }
    }

    /// The pixels as an immutable image (made once; surfaces are not drawn
    /// into after `render`).
    fn image(&self) -> Option<CFRetained<CGImage>> {
        self.img
            .get_or_init(|| CGBitmapContextCreateImage(Some(&self.ctx)))
            .clone()
    }

    fn data(&self) -> (*mut u8, usize) {
        (
            CGBitmapContextGetData(Some(&self.ctx)) as *mut u8,
            CGBitmapContextGetBytesPerRow(Some(&self.ctx)),
        )
    }

    /// From straight RGBA8 pixels.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Surface {
        let s = Surface::wrap(
            bitmap(width as i32, height as i32),
            width as i32,
            height as i32,
        );
        let (data, stride) = s.data();
        if !data.is_null() {
            for y in 0..height as usize {
                // SAFETY: the bitmap has `height` rows of `stride` bytes.
                let row = unsafe {
                    std::slice::from_raw_parts_mut(data.add(y * stride), width as usize * 4)
                };
                let src = &rgba[y * width as usize * 4..(y + 1) * width as usize * 4];
                for (d, p) in row
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(src.as_chunks::<4>().0)
                {
                    let a = p[3] as u32;
                    let pm = |v: u8| ((v as u32 * a + 127) / 255) as u8;
                    d[0] = pm(p[0]);
                    d[1] = pm(p[1]);
                    d[2] = pm(p[2]);
                    d[3] = p[3];
                }
            }
        }
        s
    }

    pub fn width(&self) -> i32 {
        self.w
    }

    pub fn height(&self) -> i32 {
        self.h
    }

    /// A downscaled copy (longest side ≤ `max_side`), with a good filter.
    pub fn scaled(&self, max_side: i32) -> Surface {
        let (w, h) = (self.w, self.h);
        let k = (max_side as f64 / w.max(h) as f64).min(1.0);
        let (nw, nh) = (
            ((w as f64 * k).round() as i32).max(1),
            ((h as f64 * k).round() as i32).max(1),
        );
        let ctx = bitmap(nw, nh);
        CGContext::set_interpolation_quality(Some(&ctx), CGInterpolationQuality::High);
        CGContext::draw_image(
            Some(&ctx),
            CGRect::new(CGPoint::ZERO, CGSize::new(nw as f64, nh as f64)),
            self.image().as_deref(),
        );
        Surface::wrap(ctx, nw, nh)
    }

    /// Draw `f` into a new `width` × `height` image (offscreen).
    pub fn render(width: i32, height: i32, f: impl FnOnce(&Cr)) -> Surface {
        let ctx = bitmap(width, height);
        CGContext::translate_ctm(Some(&ctx), 0.0, height as f64);
        CGContext::scale_ctm(Some(&ctx), 1.0, -1.0);
        let prev = NSGraphicsContext::currentContext();
        let g = NSGraphicsContext::graphicsContextWithCGContext_flipped(&ctx, true);
        NSGraphicsContext::setCurrentContext(Some(&g));
        f(&Cr::new(&ctx));
        NSGraphicsContext::setCurrentContext(prev.as_deref());
        Surface::wrap(ctx, width, height)
    }

    pub fn write_png(&self, path: &str) -> bool {
        let (data, stride) = self.data();
        if data.is_null() {
            return false;
        }
        let (w, h) = (self.w as usize, self.h as usize);
        let mut out = vec![0u8; w * h * 4];
        for y in 0..h {
            // SAFETY: as in `from_rgba`.
            let row = unsafe { std::slice::from_raw_parts(data.add(y * stride), w * 4) };
            unpremultiply(row, &mut out[y * w * 4..(y + 1) * w * 4]);
        }
        image::save_buffer(path, &out, w as u32, h as u32, image::ColorType::Rgba8).is_ok()
    }
}

/// Premultiplied RGBA → straight RGBA.
pub(crate) fn unpremultiply(src: &[u8], dst: &mut [u8]) {
    for (d, p) in dst
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(src.as_chunks::<4>().0)
    {
        let a = p[3] as u32;
        let un = |v: u8| {
            (v as u32 * 255 + a / 2)
                .checked_div(a)
                .map_or(0, |x| x.min(255) as u8)
        };
        d[0] = un(p[0]);
        d[1] = un(p[1]);
        d[2] = un(p[2]);
        d[3] = p[3];
    }
}
