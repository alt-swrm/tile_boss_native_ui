//! Drawing types shared by the backends: colours, theme palette and the
//! `Cr` helpers built from each backend's primitives.

use std::f64::consts::PI;

pub use super::backend::draw::{Cr, Surface, content_size, drawing};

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

impl Cr {
    pub fn rounded(&self, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        self.new_sub_path();
        self.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
        self.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
        self.arc(x + r, y + h - r, r, PI / 2.0, PI);
        self.arc(x + r, y + r, r, PI, 1.5 * PI);
        self.close_path();
    }

    pub fn circle(&self, x: f64, y: f64, r: f64) {
        self.new_sub_path();
        self.arc(x, y, r, 0.0, 2.0 * PI);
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
    /// Canvas colours for the current light/dark mode; the accent follows
    /// the system's where the backend knows it (macOS).
    pub fn current() -> Palette {
        let mut p = Palette::base(super::is_dark());
        if let Some(a) = super::accent() {
            p.accent = a;
        }
        p
    }

    fn base(dark: bool) -> Palette {
        if dark {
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
