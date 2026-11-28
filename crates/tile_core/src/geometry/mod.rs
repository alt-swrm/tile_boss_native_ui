//! Basic 2D geometry in millimetres (y grows downwards).

use serde::{Deserialize, Serialize};

/// Axis-aligned rectangle in mm.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RectMm {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl RectMm {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    pub fn translate(&self, dx: f64, dy: f64) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }

    /// Grow outwards by `insets` on each side.
    pub fn expand(&self, i: &Insets) -> Self {
        Self::new(
            self.x - i.left,
            self.y - i.top,
            self.width + i.left + i.right,
            self.height + i.top + i.bottom,
        )
    }

    /// True if the interiors overlap by more than `eps` on both axes
    /// (touching edges do not count).
    pub fn overlaps(&self, other: &RectMm, eps: f64) -> bool {
        let ox = self.right().min(other.right()) - self.x.max(other.x);
        let oy = self.bottom().min(other.bottom()) - self.y.max(other.y);
        ox > eps && oy > eps
    }

    /// Smallest rectangle containing both.
    pub fn union(&self, other: &RectMm) -> RectMm {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        RectMm::new(
            x,
            y,
            self.right().max(other.right()) - x,
            self.bottom().max(other.bottom()) - y,
        )
    }
}

/// Per-side distances in mm.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Insets {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Insets {
    pub fn all(v: f64) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    /// Swap left and right (for mirrored pages).
    pub fn mirrored(&self) -> Self {
        Self {
            left: self.right,
            right: self.left,
            ..*self
        }
    }

    pub fn is_valid(&self) -> bool {
        [self.top, self.right, self.bottom, self.left]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_ignores_touching_edges() {
        let a = RectMm::new(0.0, 0.0, 10.0, 10.0);
        assert!(!a.overlaps(&RectMm::new(10.0, 0.0, 5.0, 5.0), 1e-6));
        assert!(a.overlaps(&RectMm::new(9.0, 9.0, 5.0, 5.0), 1e-6));
    }

    #[test]
    fn expand_and_union() {
        let r = RectMm::new(10.0, 10.0, 20.0, 30.0).expand(&Insets {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0,
        });
        assert_eq!(r, RectMm::new(6.0, 9.0, 26.0, 34.0));
        let u = RectMm::new(0.0, 0.0, 1.0, 1.0).union(&RectMm::new(5.0, -2.0, 1.0, 1.0));
        assert_eq!(u, RectMm::new(0.0, -2.0, 6.0, 3.0));
    }
}
