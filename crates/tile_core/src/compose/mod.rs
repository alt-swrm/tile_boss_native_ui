//! Placing photos on a spread and mapping every pocket to a region of the
//! photo.
//!
//! Each [`ImageGroup`] covers some pockets with one photo. The photo lives in
//! an *image space* measured in mm:
//! - [`GapMode::Window`]: image space is the spread itself, so the picture
//!   continues "behind" gaps and the spine (pixels under gaps are dropped).
//! - [`GapMode::Split`]: gaps between the group's windows are squeezed out,
//!   so no pixels are lost but lines no longer meet across gaps.

use serde::{Deserialize, Serialize};

use crate::geometry::{Insets, RectMm};
use crate::layout::{ResolvedSlot, ResolvedSpread};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GapMode {
    Window,
    Split,
}

/// Where a photo sits in image space.
///
/// Source pixel `(u, v)` maps to
/// `center + R(rotation) · ((u, v) − (w, h)/2) · mm_per_px`,
/// with positive rotation turning clockwise on screen (y grows down).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub center_x_mm: f64,
    pub center_y_mm: f64,
    pub mm_per_px: f64,
    pub rotation_deg: f64,
}

impl Placement {
    /// Source pixel → image-space mm.
    pub fn source_to_mm(&self, img_w: f64, img_h: f64, u: f64, v: f64) -> (f64, f64) {
        let (s, c) = self.rotation_deg.to_radians().sin_cos();
        let a = (u - img_w / 2.0) * self.mm_per_px;
        let b = (v - img_h / 2.0) * self.mm_per_px;
        (
            self.center_x_mm + a * c - b * s,
            self.center_y_mm + a * s + b * c,
        )
    }

    /// Image-space mm → source pixel (inverse of [`Self::source_to_mm`]).
    pub fn mm_to_source(&self, img_w: f64, img_h: f64, x: f64, y: f64) -> (f64, f64) {
        let (s, c) = self.rotation_deg.to_radians().sin_cos();
        let a = x - self.center_x_mm;
        let b = y - self.center_y_mm;
        (
            (a * c + b * s) / self.mm_per_px + img_w / 2.0,
            (-a * s + b * c) / self.mm_per_px + img_h / 2.0,
        )
    }

    /// Source resolution at print size.
    pub fn effective_dpi(&self) -> f64 {
        25.4 / self.mm_per_px
    }

    pub fn is_valid(&self) -> bool {
        self.mm_per_px.is_finite()
            && self.mm_per_px > 0.0
            && self.center_x_mm.is_finite()
            && self.center_y_mm.is_finite()
            && self.rotation_deg.is_finite()
    }
}

/// One pocket's relation between the spread and image space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TileMapping {
    pub slot_id: String,
    pub print_label: String,
    /// Visible window on the spread (where it is drawn).
    pub window_spread: RectMm,
    /// Same window in image space (which part of the photo shows).
    pub window_image: RectMm,
    /// Whole print in image space (what gets rendered to the file).
    pub print_image: RectMm,
}

/// Map the given pockets into image space for `mode`.
/// Unknown ids are skipped; callers validate ids first.
pub fn tile_mappings(
    spread: &ResolvedSpread,
    slot_ids: &[String],
    mode: GapMode,
) -> Vec<TileMapping> {
    let slots: Vec<&ResolvedSlot> = slot_ids.iter().filter_map(|id| spread.slot(id)).collect();
    let squeeze = match mode {
        GapMode::Window => None,
        GapMode::Split => Some((
            gaps(slots.iter().map(|s| (s.window.x, s.window.right()))),
            gaps(slots.iter().map(|s| (s.window.y, s.window.bottom()))),
        )),
    };
    slots
        .iter()
        .map(|s| {
            let window_image = match &squeeze {
                None => s.window,
                Some((gx, gy)) => RectMm::new(
                    s.window.x - removed_before(gx, s.window.x),
                    s.window.y - removed_before(gy, s.window.y),
                    s.window.width,
                    s.window.height,
                ),
            };
            let insets = Insets {
                left: s.window.x - s.print.x,
                top: s.window.y - s.print.y,
                right: s.print.right() - s.window.right(),
                bottom: s.print.bottom() - s.window.bottom(),
            };
            TileMapping {
                slot_id: s.id.clone(),
                print_label: s.print_label.clone(),
                window_spread: s.window,
                window_image,
                print_image: window_image.expand(&insets),
            }
        })
        .collect()
}

/// Uncovered intervals between the projections of `spans` on one axis.
fn gaps(spans: impl Iterator<Item = (f64, f64)>) -> Vec<(f64, f64)> {
    let mut spans: Vec<(f64, f64)> = spans.collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    let mut reach = f64::NEG_INFINITY;
    for (start, end) in spans {
        if reach.is_finite() && start > reach {
            out.push((reach, start));
        }
        reach = reach.max(end);
    }
    out
}

fn removed_before(gaps: &[(f64, f64)], pos: f64) -> f64 {
    gaps.iter()
        .filter(|(_, end)| *end <= pos + 1e-9)
        .map(|(start, end)| end - start)
        .sum()
}

/// Split-mode position of window-space `pos` on one axis: gaps before it are
/// removed, a point inside a gap lands on the seam. Continuous, so nearby
/// points stay nearby.
fn squeeze(gaps: &[(f64, f64)], pos: f64) -> f64 {
    pos - gaps
        .iter()
        .map(|(start, end)| (pos - start).clamp(0.0, end - start))
        .sum::<f64>()
}

/// The same photo position in `to` mode as `placement` in `from` mode: zoom
/// and rotation are kept, and the photo point at the centre of the group's
/// windows stays at the centre. Converting back is exact (one fixed shift
/// per group), so switching modes back and forth loses nothing.
pub fn convert_placement(
    spread: &ResolvedSpread,
    slot_ids: &[String],
    placement: Placement,
    from: GapMode,
    to: GapMode,
) -> Placement {
    if from == to {
        return placement;
    }
    let slots: Vec<&ResolvedSlot> = slot_ids.iter().filter_map(|id| spread.slot(id)).collect();
    let Some(bounds) = slots.iter().map(|s| s.window).reduce(|a, b| a.union(&b)) else {
        return placement;
    };
    let gx = gaps(slots.iter().map(|s| (s.window.x, s.window.right())));
    let gy = gaps(slots.iter().map(|s| (s.window.y, s.window.bottom())));
    let (cx, cy) = (
        bounds.x + bounds.width / 2.0,
        bounds.y + bounds.height / 2.0,
    );
    // Window → split shift of the centre.
    let (dx, dy) = (squeeze(&gx, cx) - cx, squeeze(&gy, cy) - cy);
    let sign = if to == GapMode::Split { 1.0 } else { -1.0 };
    Placement {
        center_x_mm: placement.center_x_mm + sign * dx,
        center_y_mm: placement.center_y_mm + sign * dy,
        ..placement
    }
}

/// Bounding box of all prints in image space.
pub fn prints_bounds(mappings: &[TileMapping]) -> Option<RectMm> {
    mappings
        .iter()
        .map(|m| m.print_image)
        .reduce(|a, b| a.union(&b))
}

/// Upright placement that just covers every print of the group, centred.
pub fn auto_placement(mappings: &[TileMapping], img_w: u32, img_h: u32) -> Option<Placement> {
    let b = prints_bounds(mappings)?;
    if img_w == 0 || img_h == 0 {
        return None;
    }
    Some(Placement {
        center_x_mm: b.x + b.width / 2.0,
        center_y_mm: b.y + b.height / 2.0,
        mm_per_px: (b.width / img_w as f64).max(b.height / img_h as f64),
        rotation_deg: 0.0,
    })
}

/// Ids of pockets whose *visible* window is not fully covered by the photo.
pub fn uncovered_windows(
    mappings: &[TileMapping],
    p: &Placement,
    img_w: u32,
    img_h: u32,
) -> Vec<String> {
    let (w, h) = (img_w as f64, img_h as f64);
    let eps = 1e-6;
    mappings
        .iter()
        .filter(|m| {
            let r = m.window_image;
            // The image and the window are both convex: covered iff every
            // corner of the window lies inside the image.
            [
                (r.x, r.y),
                (r.right(), r.y),
                (r.x, r.bottom()),
                (r.right(), r.bottom()),
            ]
            .iter()
            .any(|&(x, y)| {
                let (u, v) = p.mm_to_source(w, h, x, y);
                u < -eps || v < -eps || u > w + eps || v > h + eps
            })
        })
        .map(|m| m.slot_id.clone())
        .collect()
}

/// One photo across some pockets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageGroup {
    pub image_path: String,
    pub slot_ids: Vec<String>,
    /// `None` = [`auto_placement`].
    pub placement: Option<Placement>,
    pub mode: GapMode,
}

/// A spread to export: a template plus the photos placed on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Composition {
    pub template: crate::layout::AlbumTemplate,
    pub groups: Vec<ImageGroup>,
}

/// Photos placed on one spread of the album.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SpreadPlan {
    pub groups: Vec<ImageGroup>,
}

/// A whole album: one template, many spreads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub template: crate::layout::AlbumTemplate,
    pub spreads: Vec<SpreadPlan>,
}

impl Project {
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(json: &str) -> serde_json::Result<Self> {
        serde_json::from_str(json)
    }
}

/// Live state of one photo group, for the editor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupInspection {
    /// The given placement, or the auto fit when none was given.
    pub placement: Placement,
    pub effective_dpi: f64,
    /// Pockets whose visible window the photo does not fully cover.
    pub uncovered: Vec<String>,
    pub mappings: Vec<TileMapping>,
}

/// Mappings, effective placement, DPI and coverage of a group in one call.
pub fn inspect_group(
    spread: &ResolvedSpread,
    slot_ids: &[String],
    mode: GapMode,
    placement: Option<Placement>,
    img_w: u32,
    img_h: u32,
) -> Option<GroupInspection> {
    let mappings = tile_mappings(spread, slot_ids, mode);
    let placement = match placement {
        Some(p) if p.is_valid() => p,
        _ => auto_placement(&mappings, img_w, img_h)?,
    };
    Some(GroupInspection {
        placement,
        effective_dpi: placement.effective_dpi(),
        uncovered: uncovered_windows(&mappings, &placement, img_w, img_h),
        mappings,
    })
}

#[cfg(test)]
mod tests;
