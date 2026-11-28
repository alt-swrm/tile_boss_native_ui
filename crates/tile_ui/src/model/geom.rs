//! Screen mapping and interactive placement maths (pure, unit-tested).

use tile_core::compose::Placement;
use tile_core::geometry::RectMm;
use tile_core::layout::{ResolvedSlot, ResolvedSpread};

/// A 2D point / vector.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

impl Pt {
    pub const fn new(x: f64, y: f64) -> Pt {
        Pt { x, y }
    }
}

/// Axis-aligned rectangle (left, top, right, bottom).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub l: f64,
    pub t: f64,
    pub r: f64,
    pub b: f64,
}

impl Rect {
    pub fn ltwh(l: f64, t: f64, w: f64, h: f64) -> Rect {
        Rect {
            l,
            t,
            r: l + w,
            b: t + h,
        }
    }

    pub fn from_mm(r: &RectMm) -> Rect {
        Rect::ltwh(r.x, r.y, r.width, r.height)
    }

    pub fn w(&self) -> f64 {
        self.r - self.l
    }

    pub fn h(&self) -> f64 {
        self.b - self.t
    }

    pub fn shift(&self, dx: f64, dy: f64) -> Rect {
        Rect {
            l: self.l + dx,
            t: self.t + dy,
            r: self.r + dx,
            b: self.b + dy,
        }
    }

    pub fn contains(&self, p: Pt) -> bool {
        p.x >= self.l && p.x <= self.r && p.y >= self.t && p.y <= self.b
    }
}

/// Maps spread millimetres to canvas pixels: the spread (including hidden
/// print edges and some album margin) is scaled to fit and centred.
#[derive(Debug, Clone)]
pub struct SpreadViewport {
    /// Album area drawn, in mm.
    pub bounds_mm: Rect,
    /// Pixels per mm.
    pub scale: f64,
    pub dx: f64,
    pub dy: f64,
}

pub const ALBUM_MARGIN_MM: f64 = 12.0;

impl SpreadViewport {
    pub fn fit(width: f64, height: f64, spread: &ResolvedSpread, margin_mm: f64) -> Self {
        let b = Self::bounds(spread, margin_mm);
        let scale = (width / b.w()).min(height / b.h()).max(1e-6);
        let dx = (width - b.w() * scale) / 2.0 - b.l * scale;
        let dy = (height - b.h() * scale) / 2.0 - b.t * scale;
        SpreadViewport {
            bounds_mm: b,
            scale,
            dx,
            dy,
        }
    }

    /// Album area: prints plus `margin_mm` around them.
    pub fn bounds(spread: &ResolvedSpread, margin_mm: f64) -> Rect {
        let (mut min_x, mut min_y, mut max_x, mut max_y) =
            (0.0f64, 0.0f64, spread.width_mm, spread.height_mm);
        for s in &spread.slots {
            min_x = min_x.min(s.print.x);
            min_y = min_y.min(s.print.y);
            max_x = max_x.max(s.print.right());
            max_y = max_y.max(s.print.bottom());
        }
        Rect {
            l: min_x - margin_mm,
            t: min_y - margin_mm,
            r: max_x + margin_mm,
            b: max_y + margin_mm,
        }
    }

    /// `next` drawn at this viewport's scale, where `next`'s coordinates are
    /// this spread's shifted by `shift_mm`: what didn't move stays still on
    /// screen while a drag reshapes (and re-normalises) the spread.
    pub fn follow(&self, next: &ResolvedSpread, shift_mm: Pt, margin_mm: f64) -> Self {
        SpreadViewport {
            bounds_mm: Self::bounds(next, margin_mm),
            scale: self.scale,
            dx: self.dx - shift_mm.x * self.scale,
            dy: self.dy - shift_mm.y * self.scale,
        }
    }

    pub fn to_px(&self, x: f64, y: f64) -> Pt {
        Pt::new(self.dx + x * self.scale, self.dy + y * self.scale)
    }

    pub fn rect_px(&self, r: &RectMm) -> Rect {
        Rect::ltwh(
            self.dx + r.x * self.scale,
            self.dy + r.y * self.scale,
            r.width * self.scale,
            r.height * self.scale,
        )
    }

    pub fn album_px(&self) -> Rect {
        let b = self.bounds_mm;
        Rect {
            l: self.dx + b.l * self.scale,
            t: self.dy + b.t * self.scale,
            r: self.dx + b.r * self.scale,
            b: self.dy + b.b * self.scale,
        }
    }

    pub fn to_mm(&self, px: Pt) -> Pt {
        Pt::new((px.x - self.dx) / self.scale, (px.y - self.dy) / self.scale)
    }

    /// The pocket whose visible window contains `px`.
    pub fn slot_at<'a>(&self, spread: &'a ResolvedSpread, px: Pt) -> Option<&'a ResolvedSlot> {
        let p = self.to_mm(px);
        spread
            .slots
            .iter()
            .find(|s| Rect::from_mm(&s.window).contains(p))
    }
}

/// Placement edits for pan / zoom / rotate gestures.
pub mod placement {
    use super::*;

    pub fn translate(p: &Placement, dx_mm: f64, dy_mm: f64) -> Placement {
        Placement {
            center_x_mm: p.center_x_mm + dx_mm,
            center_y_mm: p.center_y_mm + dy_mm,
            ..*p
        }
    }

    /// Scale by `scale` and rotate by `rotation_rad` (clockwise on screen) so
    /// that the image point that was under `from` ends up under `to`
    /// (image-space mm). Covers pan, pinch-zoom and two-finger rotate at once.
    pub fn transform(p: &Placement, from: Pt, to: Pt, scale: f64, rotation_rad: f64) -> Placement {
        let (s, c) = rotation_rad.sin_cos();
        let ax = (p.center_x_mm - from.x) * scale;
        let ay = (p.center_y_mm - from.y) * scale;
        Placement {
            center_x_mm: to.x + ax * c - ay * s,
            center_y_mm: to.y + ax * s + ay * c,
            mm_per_px: p.mm_per_px * scale,
            rotation_deg: wrap_deg(p.rotation_deg + rotation_rad.to_degrees()),
        }
    }

    /// Zoom around an image-space point.
    pub fn zoom(p: &Placement, focus: Pt, factor: f64) -> Placement {
        transform(p, focus, focus, factor, 0.0)
    }

    /// Set an absolute rotation, turning around an image-space point.
    pub fn rotate_to(p: &Placement, focus: Pt, deg: f64) -> Placement {
        transform(p, focus, focus, 1.0, (deg - p.rotation_deg).to_radians())
    }

    pub fn wrap_deg(d: f64) -> f64 {
        let x = (d + 180.0).rem_euclid(360.0);
        x - 180.0
    }
}

/// A guide line to draw while snapped, from `a` to `b` (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Guide {
    pub a: Pt,
    pub b: Pt,
}

/// Snap `moving` (a window rect already moved by the drag) to `others`: its
/// edges align with theirs, or sit `gap_x` / `gap_y` away (the page's column
/// / row gap). Each axis snaps to the nearest candidate within `threshold`.
/// Returns the correction to add and the guides to show.
pub fn snap(
    moving: Rect,
    others: &[Rect],
    gap_x: f64,
    gap_y: f64,
    threshold: f64,
) -> (Pt, Vec<Guide>) {
    let mut best_x: Option<f64> = None;
    let mut best_y: Option<f64> = None;
    let mut with_x: Option<Rect> = None;
    let mut with_y: Option<Rect> = None;
    for o in others {
        for left in [o.l, o.r - moving.w(), o.r + gap_x, o.l - gap_x - moving.w()] {
            let d = left - moving.l;
            if d.abs() <= threshold && best_x.is_none_or(|b| d.abs() < b.abs()) {
                best_x = Some(d);
                with_x = Some(*o);
            }
        }
        for top in [o.t, o.b - moving.h(), o.b + gap_y, o.t - gap_y - moving.h()] {
            let d = top - moving.t;
            if d.abs() <= threshold && best_y.is_none_or(|b| d.abs() < b.abs()) {
                best_y = Some(d);
                with_y = Some(*o);
            }
        }
    }
    let corr = Pt::new(best_x.unwrap_or(0.0), best_y.unwrap_or(0.0));
    let s = moving.shift(corr.x, corr.y);
    let mut guides = Vec::new();
    if let Some(w) = with_x {
        let x = nearest_edge(&[s.l, s.r], &[w.l, w.r]);
        guides.push(Guide {
            a: Pt::new(x, s.t.min(w.t)),
            b: Pt::new(x, s.b.max(w.b)),
        });
    }
    if let Some(w) = with_y {
        let y = nearest_edge(&[s.t, s.b], &[w.t, w.b]);
        guides.push(Guide {
            a: Pt::new(s.l.min(w.l), y),
            b: Pt::new(s.r.max(w.r), y),
        });
    }
    (corr, guides)
}

/// The edge of `mine` closest to any edge of `theirs`.
fn nearest_edge(mine: &[f64], theirs: &[f64]) -> f64 {
    let mut best = mine[0];
    let mut dist = f64::INFINITY;
    for &m in mine {
        for &t in theirs {
            if (m - t).abs() < dist {
                dist = (m - t).abs();
                best = m;
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::placement::*;
    use super::*;
    use std::f64::consts::PI;

    const P: Placement = Placement {
        center_x_mm: 100.0,
        center_y_mm: 50.0,
        mm_per_px: 0.1,
        rotation_deg: 10.0,
    };
    const W: f64 = 4000.0;
    const H: f64 = 3000.0;

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} != {b}");
    }

    #[test]
    fn transform_keeps_the_grabbed_point_under_the_pointer() {
        let (from, to) = (Pt::new(120.0, 60.0), Pt::new(140.0, 30.0));
        let (u, v) = P.mm_to_source(W, H, from.x, from.y);
        let q = transform(&P, from, to, 1.7, 0.4);
        let (x, y) = q.source_to_mm(W, H, u, v);
        near(x, to.x);
        near(y, to.y);
        near(q.mm_per_px, 0.17);
        near(q.rotation_deg, 10.0 + 0.4f64.to_degrees());
    }

    #[test]
    fn zoom_keeps_the_focus_fixed() {
        let focus = Pt::new(80.0, 40.0);
        let (u, v) = P.mm_to_source(W, H, focus.x, focus.y);
        let q = zoom(&P, focus, 2.0);
        let (x, y) = q.source_to_mm(W, H, u, v);
        near(x, focus.x);
        near(y, focus.y);
        near(q.center_x_mm - focus.x, 2.0 * (P.center_x_mm - focus.x));
    }

    #[test]
    fn translate_and_rotate_to() {
        let t = translate(&P, 5.0, -3.0);
        near(t.center_x_mm, 105.0);
        near(t.center_y_mm, 47.0);
        let r = rotate_to(&P, Pt::new(100.0, 50.0), -170.0);
        near(r.rotation_deg, -170.0);
        near(r.center_x_mm, 100.0);
    }

    #[test]
    fn rotation_wraps() {
        let q = transform(&P, Pt::default(), Pt::default(), 1.0, PI * 1.5);
        assert!((-180.0..=180.0).contains(&q.rotation_deg));
        near(q.rotation_deg, -80.0);
    }

    fn snap1(r: Rect) -> (Pt, Vec<Guide>) {
        snap(r, &[Rect::ltwh(0.0, 0.0, 100.0, 150.0)], 8.0, 5.0, 3.0)
    }

    #[test]
    fn snaps_beside_at_the_column_gap_and_aligns_tops() {
        let (c, g) = snap1(Rect::ltwh(106.0, 1.5, 150.0, 100.0));
        assert_eq!(c, Pt::new(2.0, -1.5));
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].a.x, 108.0);
        assert_eq!(g[1].a.y, 0.0);
    }

    #[test]
    fn snaps_below_at_the_row_gap_and_aligns_right_edges() {
        let (c, _) = snap1(Rect::ltwh(1.5, 153.0, 98.0, 50.0));
        assert_eq!(c, Pt::new(0.5, 2.0));
    }

    #[test]
    fn nothing_within_the_threshold() {
        let (c, g) = snap1(Rect::ltwh(130.0, 40.0, 50.0, 50.0));
        assert_eq!(c, Pt::default());
        assert!(g.is_empty());
    }

    #[test]
    fn the_nearest_candidate_wins() {
        let (c, _) = snap(
            Rect::ltwh(101.0, 300.0, 50.0, 50.0),
            &[
                Rect::ltwh(0.0, 0.0, 100.0, 150.0),
                Rect::ltwh(100.5, 400.0, 10.0, 10.0),
            ],
            2.0,
            5.0,
            3.0,
        );
        near(c.x, -0.5);
    }

    #[test]
    fn viewport_fits_and_round_trips() {
        let t = tile_core::layout::album_presets().remove(0);
        let s = tile_core::layout::resolve(&t).unwrap();
        let v = SpreadViewport::fit(1000.0, 600.0, &s, ALBUM_MARGIN_MM);
        let a = v.album_px();
        assert!(a.l >= -1e-9 && a.r <= 1000.0 + 1e-9 && a.t >= -1e-9 && a.b <= 600.0 + 1e-9);
        let p = v.to_mm(v.to_px(12.0, 34.0));
        near(p.x, 12.0);
        near(p.y, 34.0);
        let w = &s.slots[0].window;
        let c = v.to_px(w.x + w.width / 2.0, w.y + w.height / 2.0);
        assert_eq!(v.slot_at(&s, c).unwrap().id, s.slots[0].id);
    }
}
