//! Drawing: canvases and offscreen surfaces on tiny-skia (CPU, like cairo
//! on Linux), text with GDI.
//!
//! [`Cr`] keeps cairo's model: a current path built in user space but
//! stored in device space (the transform in effect when a point is added
//! applies, as in cairo), clip masks intersected and restored with
//! save / restore, an image source painted with [`Cr::paint`]. Images
//! carry a mip chain so heavily downscaled photos don't alias (cairo's
//! GOOD filter box-filters). A canvas window renders only the part that
//! needs painting, at device pixels, over what its ancestors draw.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::rc::Rc;

use tiny_skia::{
    FillRule, FilterQuality, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke,
    StrokeDash, Transform,
};
use windows_sys::Win32::Foundation::{HWND, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CreateFontIndirectW, DIB_RGB_COLORS, DT_LEFT,
    DT_NOPREFIX, DT_SINGLELINE, DT_TOP, EndPaint, GetDC, GetTextExtentPoint32W, HFONT, HGDIOBJ,
    LOGFONTW, PAINTSTRUCT, ReleaseDC, SelectObject, SetDIBitsToDevice,
};

use super::super::W;
use super::paint::Buf;
use super::reg::{self, Kind, Role};
use super::{ui_scale, wide};
use crate::tk::draw::Rgba;

/// A drawing area calling `f(cr, width, height)` to paint.
pub fn drawing(f: impl Fn(&Cr, f64, f64) + 'static) -> W {
    let a = super::make(super::classes::CANVAS, "", 0, 0, Kind::Leaf, Role::Canvas);
    reg::with(a, |e| e.draw = Some(Rc::new(f)));
    a
}

/// Minimum size of a drawing area.
pub fn content_size(a: W, w: i32, h: i32) {
    a.size(w, h);
}

/// WM_PAINT of a canvas: the invalid part, rendered and copied.
pub(super) fn paint_canvas(h: HWND) {
    let x = W(h as *mut _);
    // SAFETY: standard WM_PAINT handling on our window.
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    let dc = unsafe { BeginPaint(h, &mut ps) };
    let r = ps.rcPaint;
    let (pw, ph) = (r.right - r.left, r.bottom - r.top);
    if pw > 0 && ph > 0 {
        let t0 = std::time::Instant::now();
        let px = render_part(x, r);
        let t1 = t0.elapsed();
        blit(dc, &px, r.left, r.top);
        eprintln!(
            "PAINTTIME {pw}x{ph} render {:?} total {:?}",
            t1,
            t0.elapsed()
        );
    }
    // SAFETY: pairs BeginPaint.
    unsafe { EndPaint(h, &ps) };
}

/// Canvas `x`'s pixels in the device rect `r` of its client area.
fn render_part(x: W, r: RECT) -> Pixmap {
    let (pw, ph) = ((r.right - r.left) as u32, (r.bottom - r.top) as u32);
    let mut pm = Pixmap::new(pw, ph).unwrap_or_else(|| Pixmap::new(1, 1).expect("1x1"));
    // What's behind the canvas (page colour, cards).
    let mut bg = super::classes::background_part(x, r);
    for (d, s) in pm
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(bg.pixels().iter())
    {
        d.copy_from_slice(&[(s >> 16) as u8, (s >> 8) as u8, *s as u8, 255]);
    }
    let Some(f) = reg::get(x, |e| e.draw.clone()).flatten() else {
        return pm;
    };
    let k = ui_scale();
    let (lw, lh) = super::layout::size(x);
    let base =
        Transform::from_translate(-r.left as f32, -r.top as f32).pre_scale(k as f32, k as f32);
    let cr = Cr::new(&mut pm, base);
    f(&cr, lw, lh);
    drop(cr);
    pm
}

/// Copy an opaque pixmap to `dc` at (x, y).
fn blit(dc: windows_sys::Win32::Graphics::Gdi::HDC, pm: &Pixmap, x: i32, y: i32) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let mut bgra = pm.data().to_vec();
    for p in bgra.as_chunks_mut::<4>().0.iter_mut() {
        p.swap(0, 2);
    }
    // SAFETY: a top-down 32-bit DIB description of `bgra`, alive for the call.
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        SetDIBitsToDevice(
            dc,
            x,
            y,
            w as u32,
            h as u32,
            0,
            0,
            0,
            h as u32,
            bgra.as_ptr().cast(),
            &bi,
            DIB_RGB_COLORS,
        );
    }
}

// --- Cr ----------------------------------------------------------------------------------

#[derive(Clone)]
struct St {
    ctm: Transform,
    color: Rgba,
    line_width: f64,
    dash: Option<(f64, f64)>,
    even_odd: bool,
    clip: Option<Rc<Mask>>,
    /// Device-space bounds of the clip (limits what images rasterize).
    clip_box: Option<Rect>,
    /// Image source: surface, top-left in user space, good filtering.
    image: Option<(Surface, f64, f64, bool)>,
}

/// A render target with cairo-style calls.
pub struct Cr {
    pm: *mut Pixmap,
    st: RefCell<St>,
    stack: RefCell<Vec<St>>,
    path: RefCell<PathBuilder>,
    /// Current point (device space).
    cur: Cell<Option<(f32, f32)>>,
    /// The next arc starts a new sub-path instead of joining with a line.
    sub_path: Cell<bool>,
}

impl Cr {
    /// `pm` must outlive the `Cr` (one paint call).
    fn new(pm: &mut Pixmap, base: Transform) -> Cr {
        Cr {
            pm: pm as *mut Pixmap,
            st: RefCell::new(St {
                ctm: base,
                color: Rgba(0.0, 0.0, 0.0, 1.0),
                line_width: 2.0,
                dash: None,
                even_odd: false,
                clip: None,
                clip_box: None,
                image: None,
            }),
            stack: RefCell::new(Vec::new()),
            path: RefCell::new(PathBuilder::new()),
            cur: Cell::new(None),
            sub_path: Cell::new(false),
        }
    }

    #[allow(clippy::mut_from_ref)]
    fn pm(&self) -> &mut Pixmap {
        // SAFETY: see `new`; the Cr is used on one thread during one paint
        // and no other reference to the pixmap is alive meanwhile.
        unsafe { &mut *self.pm }
    }

    fn dev(&self, x: f64, y: f64) -> (f32, f32) {
        let mut p = [tiny_skia::Point::from_xy(x as f32, y as f32)];
        self.st.borrow().ctm.map_points(&mut p);
        (p[0].x, p[0].y)
    }

    /// How much the current transform scales lengths.
    fn ctm_scale(&self) -> f64 {
        let t = self.st.borrow().ctm;
        ((t.sx * t.sy - t.kx * t.ky).abs() as f64).sqrt()
    }

    pub fn save(&self) {
        self.stack.borrow_mut().push(self.st.borrow().clone());
    }
    pub fn restore(&self) {
        if let Some(s) = self.stack.borrow_mut().pop() {
            *self.st.borrow_mut() = s;
        }
    }
    pub fn translate(&self, x: f64, y: f64) {
        let mut st = self.st.borrow_mut();
        st.ctm = st.ctm.pre_translate(x as f32, y as f32);
    }
    pub fn scale(&self, x: f64, y: f64) {
        let mut st = self.st.borrow_mut();
        st.ctm = st.ctm.pre_scale(x as f32, y as f32);
    }
    pub fn rotate(&self, rad: f64) {
        let mut st = self.st.borrow_mut();
        st.ctm = st
            .ctm
            .pre_concat(Transform::from_rotate(rad.to_degrees() as f32));
    }
    pub fn color(&self, k: Rgba) {
        let mut st = self.st.borrow_mut();
        st.color = k;
        st.image = None;
    }
    pub fn rect(&self, x: f64, y: f64, w: f64, h: f64) {
        self.move_to(x, y);
        self.line_to(x + w, y);
        self.line_to(x + w, y + h);
        self.line_to(x, y + h);
        self.close_path();
    }
    /// Arc around (xc, yc), angles in radians (clockwise on screen).
    pub fn arc(&self, xc: f64, yc: f64, r: f64, a1: f64, a2: f64) {
        let mut a2 = a2;
        while a2 < a1 {
            a2 += 2.0 * PI;
        }
        let at = |a: f64| (xc + r * a.cos(), yc + r * a.sin());
        let (sx, sy) = at(a1);
        if self.sub_path.replace(false) || self.cur.get().is_none() {
            self.move_to(sx, sy);
        } else {
            self.line_to(sx, sy);
        }
        // Cubic Béziers of at most a quarter turn each.
        let n = ((a2 - a1) / (PI / 2.0)).ceil().max(1.0) as usize;
        let step = (a2 - a1) / n as f64;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        for i in 0..n {
            let (t0, t1) = (a1 + step * i as f64, a1 + step * (i + 1) as f64);
            let (x0, y0) = at(t0);
            let (x1, y1) = at(t1);
            let c1 = self.dev(x0 - k * r * t0.sin(), y0 + k * r * t0.cos());
            let c2 = self.dev(x1 + k * r * t1.sin(), y1 - k * r * t1.cos());
            let e = self.dev(x1, y1);
            self.path
                .borrow_mut()
                .cubic_to(c1.0, c1.1, c2.0, c2.1, e.0, e.1);
            self.cur.set(Some(e));
        }
    }
    pub fn new_sub_path(&self) {
        self.sub_path.set(true);
    }
    pub fn move_to(&self, x: f64, y: f64) {
        let p = self.dev(x, y);
        self.path.borrow_mut().move_to(p.0, p.1);
        self.cur.set(Some(p));
        self.sub_path.set(false);
    }
    pub fn line_to(&self, x: f64, y: f64) {
        if self.cur.get().is_none() {
            return self.move_to(x, y);
        }
        let p = self.dev(x, y);
        self.path.borrow_mut().line_to(p.0, p.1);
        self.cur.set(Some(p));
    }
    pub fn close_path(&self) {
        self.path.borrow_mut().close();
    }
    pub fn new_path(&self) {
        *self.path.borrow_mut() = PathBuilder::new();
        self.cur.set(None);
    }

    /// The current path; kept when `keep`, else cleared.
    fn take_path(&self, keep: bool) -> Option<tiny_skia::Path> {
        let pb = std::mem::take(&mut *self.path.borrow_mut());
        let path = pb.finish();
        if keep {
            if let Some(p) = &path {
                self.path.borrow_mut().push_path(p);
            }
        } else {
            self.cur.set(None);
        }
        path
    }

    fn paint_of(&self) -> Paint<'static> {
        let c = self.st.borrow().color;
        let mut p = Paint::default();
        p.set_color(color(c));
        p.anti_alias = true;
        p
    }

    fn rule(&self) -> FillRule {
        if self.st.borrow().even_odd {
            FillRule::EvenOdd
        } else {
            FillRule::Winding
        }
    }

    fn fill_impl(&self, keep: bool) {
        let Some(path) = self.take_path(keep) else {
            return;
        };
        let clip = self.st.borrow().clip.clone();
        let paint = self.paint_of();
        self.pm().fill_path(
            &path,
            &paint,
            self.rule(),
            Transform::identity(),
            clip.as_deref(),
        );
    }
    pub fn fill(&self) {
        self.fill_impl(false)
    }
    pub fn fill_preserve(&self) {
        self.fill_impl(true)
    }

    fn stroke_impl(&self, keep: bool) {
        let Some(path) = self.take_path(keep) else {
            return;
        };
        let s = self.ctm_scale();
        let (lw, dash, clip) = {
            let st = self.st.borrow();
            (st.line_width, st.dash, st.clip.clone())
        };
        let stroke = Stroke {
            width: (lw * s).max(0.01) as f32,
            dash: dash.and_then(|(on, off)| {
                StrokeDash::new(vec![(on * s) as f32, (off * s) as f32], 0.0)
            }),
            ..Stroke::default()
        };
        let paint = self.paint_of();
        self.pm().stroke_path(
            &path,
            &paint,
            &stroke,
            Transform::identity(),
            clip.as_deref(),
        );
    }
    pub fn stroke(&self) {
        self.stroke_impl(false)
    }
    pub fn stroke_preserve(&self) {
        self.stroke_impl(true)
    }
    pub fn paint(&self) {
        self.paint_alpha(1.0)
    }
    pub fn paint_alpha(&self, a: f64) {
        let st = self.st.borrow().clone();
        match &st.image {
            Some((s, x, y, good)) => {
                let t = st.ctm.pre_translate(*x as f32, *y as f32);
                s.draw(self.pm(), t, *good, a, st.clip.as_deref(), st.clip_box);
            }
            None => {
                let pm = self.pm();
                let mut paint = self.paint_of();
                paint.set_color(color(st.color.alpha(st.color.3 * a)));
                if let Some(r) = Rect::from_xywh(0.0, 0.0, pm.width() as f32, pm.height() as f32) {
                    pm.fill_rect(r, &paint, Transform::identity(), st.clip.as_deref());
                }
            }
        }
    }
    pub fn clip(&self) {
        let Some(path) = self.take_path(false) else {
            return;
        };
        let rule = self.rule();
        let (w, h) = (self.pm().width(), self.pm().height());
        let (old, old_box) = {
            let st = self.st.borrow();
            (st.clip.clone(), st.clip_box)
        };
        let b = path.bounds();
        let clip_box = match old_box {
            Some(o) => intersect(o, b),
            None => Some(b),
        };
        let mask = match old {
            Some(m) => {
                let mut m = (*m).clone();
                m.intersect_path(&path, rule, true, Transform::identity());
                Some(m)
            }
            None => Mask::new(w, h).map(|mut m| {
                m.fill_path(&path, rule, true, Transform::identity());
                m
            }),
        };
        let mut st = self.st.borrow_mut();
        st.clip = mask.map(Rc::new);
        // An empty clip: nothing shows (a zero-size box).
        st.clip_box =
            Some(clip_box.unwrap_or_else(|| Rect::from_xywh(0.0, 0.0, 0.0, 0.0).unwrap_or(b)));
    }
    pub fn reset_clip(&self) {
        let mut st = self.st.borrow_mut();
        st.clip = None;
        st.clip_box = None;
    }
    pub fn line_width(&self, w: f64) {
        self.st.borrow_mut().line_width = w;
    }
    pub fn dash(&self, on: f64, off: f64) {
        self.st.borrow_mut().dash = Some((on, off));
    }
    pub fn no_dash(&self) {
        self.st.borrow_mut().dash = None;
    }
    pub fn even_odd(&self) {
        self.st.borrow_mut().even_odd = true;
    }
    pub fn winding(&self) {
        self.st.borrow_mut().even_odd = false;
    }
    /// Use `s` as source with its top-left at (x, y); `good` = smooth scaling.
    pub fn surface(&self, s: &Surface, x: f64, y: f64, good: bool) {
        self.st.borrow_mut().image = Some((s.clone(), x, y, good));
    }

    /// Draw `text` with its top-left corner at (x, y); returns its size.
    pub fn text(&self, x: f64, y: f64, text: &str, font: &str) -> (f64, f64) {
        let s = self.ctm_scale();
        let (px, bold, mono) = parse_font(font);
        let f = gdi_font((px * s).round().max(1.0) as i32, bold, mono);
        let (w, h) = extent(text, f);
        if w > 0 && h > 0 {
            let (tx, ty) = self.dev(x, y);
            let st = self.st.borrow().clone();
            if let Some(mask) = text_pixmap(text, f, w, h, st.color) {
                self.pm().draw_pixmap(
                    tx.round() as i32,
                    ty.round() as i32,
                    mask.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    st.clip.as_deref(),
                );
            }
        }
        (w as f64 / s, h as f64 / s)
    }

    pub fn text_size(&self, text: &str, font: &str) -> (f64, f64) {
        let s = self.ctm_scale();
        let (px, bold, mono) = parse_font(font);
        let f = gdi_font((px * s).round().max(1.0) as i32, bold, mono);
        let (w, h) = extent(text, f);
        (w as f64 / s, h as f64 / s)
    }
}

/// Overlap of two rects (None when they don't meet).
fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    Rect::from_ltrb(
        a.left().max(b.left()),
        a.top().max(b.top()),
        a.right().min(b.right()),
        a.bottom().min(b.bottom()),
    )
}

fn color(c: Rgba) -> tiny_skia::Color {
    let u = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    tiny_skia::Color::from_rgba8(u(c.0), u(c.1), u(c.2), u(c.3))
}

// --- Text ------------------------------------------------------------------------------------

/// "Sans Bold 9" → (logical px, bold, mono); points at 96 dpi like GTK.
fn parse_font(desc: &str) -> (f64, bool, bool) {
    let mut size = 10.0 * 96.0 / 72.0;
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
    (size, bold, mono)
}

thread_local! {
    static FONTS: RefCell<HashMap<(i32, bool, bool), usize>> = RefCell::new(HashMap::new());
}

/// A grey-scale anti-aliased UI font of `px` device pixels (cached; text
/// is composited, so no ClearType colour fringes).
fn gdi_font(px: i32, bold: bool, mono: bool) -> HFONT {
    if let Some(f) = FONTS.with(|f| f.borrow().get(&(px, bold, mono)).copied()) {
        return f as HFONT;
    }
    let face = if mono {
        wide("Consolas")
    } else {
        super::classes::ui_face()
    };
    // SAFETY: LOGFONTW is plain data; the font lives in the cache.
    let f = unsafe {
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -px;
        lf.lfWeight = if bold { 600 } else { 400 };
        lf.lfQuality = 4; // ANTIALIASED_QUALITY
        for (d, s) in lf.lfFaceName.iter_mut().zip(face.iter().take(31)) {
            *d = *s;
        }
        CreateFontIndirectW(&lf)
    };
    FONTS.with(|c| c.borrow_mut().insert((px, bold, mono), f as usize));
    f
}

/// Size of `text` in device px.
fn extent(text: &str, f: HFONT) -> (i32, i32) {
    if text.is_empty() {
        return (0, 0);
    }
    let t: Vec<u16> = text.encode_utf16().collect();
    let mut s = SIZE { cx: 0, cy: 0 };
    // SAFETY: screen DC, font selected and restored.
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let old = SelectObject(dc, f as HGDIOBJ);
        GetTextExtentPoint32W(dc, t.as_ptr(), t.len() as i32, &mut s);
        SelectObject(dc, old);
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    (s.cx, s.cy)
}

/// `text` in colour `c` (premultiplied, coverage from GDI grey-scale AA).
fn text_pixmap(text: &str, f: HFONT, w: i32, h: i32, c: Rgba) -> Option<Pixmap> {
    let mut buf = Buf::new(w, h);
    buf.fill(0, 0, w, h, 0);
    let mut r = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    super::classes::draw_text_on(
        buf.dc(),
        text,
        f,
        0x00FF_FFFF,
        &mut r,
        DT_LEFT | DT_TOP | DT_SINGLELINE | DT_NOPREFIX,
    );
    let mut pm = Pixmap::new(w as u32, h as u32)?;
    let u = |v: f64| v.clamp(0.0, 1.0);
    let (cr, cg, cb, ca) = (u(c.0), u(c.1), u(c.2), u(c.3));
    for (d, s) in pm
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(buf.pixels().iter())
    {
        let cov = ((s >> 16) & 0xFF).max((s >> 8) & 0xFF).max(s & 0xFF) as f64 / 255.0;
        let a = cov * ca;
        d.copy_from_slice(&[
            (cr * a * 255.0).round() as u8,
            (cg * a * 255.0).round() as u8,
            (cb * a * 255.0).round() as u8,
            (a * 255.0).round() as u8,
        ]);
    }
    Some(pm)
}

// --- Surface ----------------------------------------------------------------------------------

/// An owned bitmap (premultiplied RGBA) with lazily made half-size copies.
#[derive(Clone)]
pub struct Surface {
    pm: Rc<Pixmap>,
    mips: Rc<RefCell<Vec<Rc<Pixmap>>>>,
    /// Level n with a 1 px transparent border (for drawing), made lazily.
    framed: Rc<RefCell<HashMap<usize, Rc<Pixmap>>>>,
}

impl Surface {
    fn of(pm: Pixmap) -> Surface {
        Surface {
            pm: Rc::new(pm),
            mips: Rc::new(RefCell::new(Vec::new())),
            framed: Rc::new(RefCell::new(HashMap::new())),
        }
    }

    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Surface {
        let (w, h) = (width.max(1), height.max(1));
        let mut pm = Pixmap::new(w, h).expect("surface size");
        for (d, s) in pm
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rgba.as_chunks::<4>().0.iter())
        {
            let a = s[3] as u32;
            d.copy_from_slice(&[
                ((s[0] as u32 * a + 127) / 255) as u8,
                ((s[1] as u32 * a + 127) / 255) as u8,
                ((s[2] as u32 * a + 127) / 255) as u8,
                s[3],
            ]);
        }
        Surface::of(pm)
    }

    pub fn width(&self) -> i32 {
        self.pm.width() as i32
    }

    pub fn height(&self) -> i32 {
        self.pm.height() as i32
    }

    /// Straight (not premultiplied) RGBA bytes.
    fn rgba(&self) -> Vec<u8> {
        let mut out = self.pm.data().to_vec();
        for p in out.as_chunks_mut::<4>().0.iter_mut() {
            let a = p[3] as u32;
            if a > 0 && a < 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        out
    }

    /// A copy whose longer side is at most `max_side` px.
    pub fn scaled(&self, max_side: i32) -> Surface {
        let (sw, sh) = (self.pm.width(), self.pm.height());
        let long = sw.max(sh).max(1) as f64;
        let k = (max_side.max(1) as f64 / long).min(1.0);
        let (w, h) = (
            ((sw as f64 * k).round() as u32).max(1),
            ((sh as f64 * k).round() as u32).max(1),
        );
        let Some(img) = image::RgbaImage::from_raw(sw, sh, self.rgba()) else {
            return Surface::from_rgba(w, h, &[]);
        };
        let out = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
        Surface::from_rgba(w, h, out.as_raw())
    }

    /// Draw offscreen at 1 px per unit.
    pub fn render(width: i32, height: i32, f: impl FnOnce(&Cr)) -> Surface {
        let mut pm = Pixmap::new(width.max(1) as u32, height.max(1) as u32).expect("surface size");
        {
            let cr = Cr::new(&mut pm, Transform::identity());
            f(&cr);
        }
        Surface::of(pm)
    }

    pub fn write_png(&self, path: &str) -> bool {
        image::save_buffer(
            path,
            &self.rgba(),
            self.pm.width(),
            self.pm.height(),
            image::ColorType::Rgba8,
        )
        .is_ok()
    }

    /// Mip level `n` (0 = full size; each level halves both sides).
    fn level(&self, n: usize) -> Rc<Pixmap> {
        if n == 0 {
            return self.pm.clone();
        }
        let mut mips = self.mips.borrow_mut();
        while mips.len() < n {
            let src = mips.last().cloned().unwrap_or_else(|| self.pm.clone());
            if src.width() < 2 || src.height() < 2 {
                break;
            }
            mips.push(Rc::new(half(&src)));
        }
        mips.get(n - 1).cloned().unwrap_or_else(|| self.pm.clone())
    }

    /// Level `n` inside a 1 px transparent frame: drawn with Pad spread,
    /// the outside stays transparent, so any rect can be filled with it.
    fn framed(&self, n: usize) -> Rc<Pixmap> {
        if let Some(p) = self.framed.borrow().get(&n) {
            return p.clone();
        }
        let img = self.level(n);
        let (w, h) = (img.width(), img.height());
        let mut out = Pixmap::new(w + 2, h + 2).expect("frame size");
        out.draw_pixmap(
            1,
            1,
            img.as_ref().as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        let out = Rc::new(out);
        self.framed.borrow_mut().insert(n, out.clone());
        out
    }

    /// Paint with transform `t` (image px → device px).
    fn draw(
        &self,
        pm: &mut Pixmap,
        t: Transform,
        good: bool,
        alpha: f64,
        clip: Option<&Mask>,
        clip_box: Option<Rect>,
    ) {
        // Downscaled by more than 2: draw a smaller copy, scaled up again.
        let k = ((t.sx * t.sy - t.kx * t.ky).abs() as f64).sqrt();
        let mut n = 0;
        while k * (1u32 << (n + 1)) as f64 <= 1.0 && n < 12 {
            n += 1;
        }
        let img = self.framed(n);
        let f = self.pm.width() as f32 / (img.width() - 2) as f32;
        let g = self.pm.height() as f32 / (img.height() - 2) as f32;
        let quality = {
            // The mip level already did the downscaling; bilinear on it is
            // close to trilinear and several times faster than bicubic.
            // Upscaling past 2× (zoomed-in photos) gets bicubic when asked.
            if good && k / (1u32 << n) as f64 > 2.0 {
                FilterQuality::Bicubic
            } else {
                FilterQuality::Bilinear
            }
        };
        // Rasterize only where the image, the clip and the target meet (a
        // photo is often much larger than the pocket that shows it).
        let Some(full) = Rect::from_xywh(0.0, 0.0, self.pm.width() as f32, self.pm.height() as f32)
            .and_then(|r| r.transform(t))
        else {
            return;
        };
        let Some(target) = Rect::from_xywh(0.0, 0.0, pm.width() as f32, pm.height() as f32) else {
            return;
        };
        let mut area = intersect(full, target);
        if let (Some(a), Some(c)) = (area, clip_box) {
            area = intersect(a, c);
        }
        let Some(area) = area else {
            return;
        };
        let pattern = tiny_skia::Pattern::new(
            img.as_ref().as_ref(),
            tiny_skia::SpreadMode::Pad,
            quality,
            alpha.clamp(0.0, 1.0) as f32,
            t.pre_scale(f, g).pre_translate(-1.0, -1.0),
        );
        let paint = Paint {
            shader: pattern,
            anti_alias: true,
            ..Paint::default()
        };
        pm.fill_rect(area, &paint, Transform::identity(), clip);
    }
}

/// Half-size copy (2 × 2 box filter on premultiplied pixels).
fn half(src: &Pixmap) -> Pixmap {
    let (w, h) = ((src.width() / 2).max(1), (src.height() / 2).max(1));
    let mut out = Pixmap::new(w, h).expect("mip size");
    let s = src.data();
    let sw = src.width() as usize;
    let d = out.data_mut();
    for y in 0..h as usize {
        for x in 0..w as usize {
            for c in 0..4 {
                let at = |xx: usize, yy: usize| s[(yy * sw + xx) * 4 + c] as u32;
                let v = at(2 * x, 2 * y)
                    + at(2 * x + 1, 2 * y)
                    + at(2 * x, 2 * y + 1)
                    + at(2 * x + 1, 2 * y + 1);
                d[(y * w as usize + x) * 4 + c] = ((v + 2) / 4) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_parse_like_pango() {
        assert_eq!(parse_font("Sans Bold 9"), (12.0, true, false));
        assert_eq!(parse_font("Monospace 14px"), (14.0, false, true));
    }

    #[test]
    fn rect_fill_and_clip() {
        let s = Surface::render(10, 10, |cr| {
            cr.save();
            cr.rect(0.0, 0.0, 5.0, 10.0);
            cr.clip();
            cr.color(Rgba(1.0, 0.0, 0.0, 1.0));
            cr.paint();
            cr.restore();
        });
        let px = s.rgba();
        assert_eq!(&px[0..4], &[255, 0, 0, 255]);
        assert_eq!(px[(9 * 4) + 3], 0, "right half stays clear");
    }

    #[test]
    fn images_scale_and_mips() {
        let src = Surface::from_rgba(8, 8, &[0, 0, 255, 255].repeat(64));
        assert_eq!(src.level(2).width(), 2);
        let out = Surface::render(4, 4, |cr| cr.image_in(&src, 0.0, 0.0, 4.0, 4.0, false));
        assert_eq!(&out.rgba()[0..4], &[0, 0, 255, 255]);
    }
}
