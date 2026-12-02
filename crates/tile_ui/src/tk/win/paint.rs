//! Double-buffered painting for our own windows: a 32-bit bitmap the
//! window's background, decorations and content are drawn into, then
//! copied to the screen in one go (no flicker). Shapes are anti-aliased in
//! software (signed distance per pixel): GDI's `RoundRect` has jagged
//! edges, and the shapes here are small (cards, pills, switches).
//! Text is drawn with GDI on [`Buf::dc`] after the shapes.

use windows_sys::Win32::Foundation::COLORREF;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, HBITMAP, HDC, HGDIOBJ, SRCCOPY, SelectObject,
};

/// An offscreen 32-bit top-down bitmap with a memory DC.
pub struct Buf {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub w: i32,
    pub h: i32,
}

impl Buf {
    /// A `w` × `h` px buffer (at least 1 × 1).
    pub fn new(w: i32, h: i32) -> Buf {
        let (w, h) = (w.max(1), h.max(1));
        // SAFETY: a DIB section selected into a fresh memory DC; both are
        // released in Drop.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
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
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            let old = SelectObject(dc, bmp as HGDIOBJ);
            Buf {
                dc,
                bmp,
                old,
                bits: bits.cast(),
                w,
                h,
            }
        }
    }

    /// The memory DC, for GDI text and lines.
    pub fn dc(&self) -> HDC {
        self.dc
    }

    /// The pixels (0x00RRGGBB, or premultiplied ARGB for image lists),
    /// after pending GDI drawing has landed.
    pub fn pixels(&mut self) -> &mut [u32] {
        self.px()
    }

    fn px(&mut self) -> &mut [u32] {
        if self.bits.is_null() {
            return &mut [];
        }
        // SAFETY: GDI may batch; flush before touching the bits. The DIB
        // holds w * h pixels and lives as long as self.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
        }
    }

    /// The bitmap alone (DC released), for image lists; the caller
    /// deletes it.
    pub fn into_bitmap(self) -> HBITMAP {
        let me = std::mem::ManuallyDrop::new(self);
        // SAFETY: deselect the bitmap and free the DC; the bitmap goes to
        // the caller (Drop doesn't run).
        unsafe {
            SelectObject(me.dc, me.old);
            DeleteDC(me.dc);
        }
        me.bmp
    }

    /// Copy the buffer to `dst` at (0, 0).
    pub fn blit(&self, dst: HDC) {
        // SAFETY: both DCs are valid for the call.
        unsafe { BitBlt(dst, 0, 0, self.w, self.h, self.dc, 0, 0, SRCCOPY) };
    }

    /// Fill a rect (physical px), no anti-aliasing needed.
    pub fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: COLORREF) {
        let (w, h) = (self.w, self.h);
        let v = to_px(c);
        let px = self.px();
        for y in y0.max(0)..y1.min(h) {
            let row = &mut px[(y * w) as usize..((y + 1) * w) as usize];
            for p in &mut row[x0.clamp(0, w) as usize..x1.clamp(0, w) as usize] {
                *p = v;
            }
        }
    }

    /// A rounded rect at (x, y) size (w, h), corner radius `r` (all
    /// physical px): filled with `fill` and/or outlined with
    /// (`colour`, `width`) inside its edge.
    pub fn rrect(
        &mut self,
        (x, y, w, h): (f64, f64, f64, f64),
        r: f64,
        fill: Option<COLORREF>,
        stroke: Option<(COLORREF, f64)>,
    ) {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        let (cx, cy, hx, hy) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
        let sd = move |px: f64, py: f64| -> f64 {
            let qx = (px - cx).abs() - (hx - r);
            let qy = (py - cy).abs() - (hy - r);
            let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            out + qx.max(qy).min(0.0) - r
        };
        self.shape((x, y, x + w, y + h), sd, fill, stroke);
    }

    /// A filled circle.
    pub fn circle(&mut self, cx: f64, cy: f64, r: f64, c: COLORREF) {
        let sd = move |px: f64, py: f64| ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r;
        self.shape((cx - r, cy - r, cx + r, cy + r), sd, Some(c), None);
    }

    /// Paint a shape given by its signed distance (negative inside).
    fn shape(
        &mut self,
        (x0, y0, x1, y1): (f64, f64, f64, f64),
        sd: impl Fn(f64, f64) -> f64,
        fill: Option<COLORREF>,
        stroke: Option<(COLORREF, f64)>,
    ) {
        let (w, h) = (self.w, self.h);
        let (fx0, fy0) = (
            (x0.floor() as i32 - 1).max(0),
            (y0.floor() as i32 - 1).max(0),
        );
        let (fx1, fy1) = ((x1.ceil() as i32 + 1).min(w), (y1.ceil() as i32 + 1).min(h));
        if fx0 >= fx1 || fy0 >= fy1 {
            return;
        }
        let px = self.px();
        for y in fy0..fy1 {
            for x in fx0..fx1 {
                let d = sd(x as f64 + 0.5, y as f64 + 0.5);
                let p = &mut px[(y * w + x) as usize];
                if let Some(c) = fill {
                    let a = (0.5 - d).clamp(0.0, 1.0);
                    if a > 0.0 {
                        *p = blend(*p, c, a);
                    }
                }
                if let Some((c, sw)) = stroke {
                    // The band between the edge and `sw` inside it.
                    let a = (0.5 - ((d + sw / 2.0).abs() - sw / 2.0)).clamp(0.0, 1.0);
                    if a > 0.0 {
                        *p = blend(*p, c, a);
                    }
                }
            }
        }
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        // SAFETY: the objects made in `new`.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp as HGDIOBJ);
            DeleteDC(self.dc);
        }
    }
}

/// COLORREF (0x00BBGGRR) → DIB pixel (0x00RRGGBB).
fn to_px(c: COLORREF) -> u32 {
    (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16) & 0xFF
}

fn blend(dst: u32, c: COLORREF, a: f64) -> u32 {
    if a >= 1.0 {
        return to_px(c);
    }
    let s = to_px(c);
    let mix = |sh: u32| {
        let (d, s) = ((dst >> sh) & 0xFF, (s >> sh) & 0xFF);
        ((d as f64 * (1.0 - a) + s as f64 * a).round() as u32) << sh
    };
    mix(16) | mix(8) | mix(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_order_and_blend() {
        assert_eq!(to_px(0x00332211), 0x00112233);
        assert_eq!(blend(0, 0x00FFFFFF, 0.5), 0x00808080);
        assert_eq!(blend(0x00102030, 0x00FFFFFF, 0.0), 0x00102030);
    }
}
