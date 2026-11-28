use serde::{Deserialize, Serialize};

use super::model::*;
use crate::geometry::{Insets, RectMm};

const EPS: f64 = 1e-6;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum TemplateError {
    #[error("{page} page has no columns")]
    NoColumns { page: &'static str },
    #[error("{page} page has no pockets")]
    NoPockets { page: &'static str },
    #[error("two pockets are called {slot}")]
    DuplicatePocket { slot: String },
    #[error("right page is not custom: convert the left page")]
    NotEditable,
    #[error("{page} page, column {column} has no pockets")]
    EmptyColumn { page: &'static str, column: usize },
    #[error("right page is set to custom but no layout is given")]
    MissingCustomRight,
    #[error("{what} must be a finite non-negative number, got {value}")]
    InvalidMeasure { what: String, value: f64 },
    #[error("print size {label} must have positive sides")]
    InvalidPrint { label: String },
    #[error("pocket {slot}: insets leave no visible area")]
    InsetTooLarge { slot: String },
    #[error("nudge refers to unknown pocket {slot}")]
    UnknownNudge { slot: String },
    #[error("visible windows of {a} and {b} overlap")]
    WindowOverlap { a: String, b: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageSide {
    Left,
    Right,
}

/// A pocket placed on the spread, in spread mm coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedSlot {
    /// `L-c1-r2`: page, 1-based column (left to right as seen), 1-based row.
    /// Freeform pockets: `L-<name>` (see `FreePocket::name`).
    pub id: String,
    pub page: PageSide,
    /// 1-based column and row; 0 for freeform pockets.
    pub column: u32,
    pub row: u32,
    /// Visible area.
    pub window: RectMm,
    /// Full physical print (window grown by the insets).
    pub print: RectMm,
    pub print_label: String,
    pub orientation: PrintOrientation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedSpread {
    pub slots: Vec<ResolvedSlot>,
    /// Bounding box of all visible windows; origin is its top-left corner.
    pub width_mm: f64,
    pub height_mm: f64,
    /// Region between the two pages' windows (None for single-page).
    pub spine: Option<RectMm>,
    /// Non-fatal issues, e.g. prints that would physically overlap.
    pub warnings: Vec<String>,
}

impl ResolvedSpread {
    pub fn slot(&self, id: &str) -> Option<&ResolvedSlot> {
        self.slots.iter().find(|s| s.id == id)
    }
}

struct SizedSlot {
    window_w: f64,
    window_h: f64,
    inset: Insets,
    spec: SlotSpec,
}

struct SizedColumn {
    slots: Vec<SizedSlot>,
    width: f64,
    height: f64,
}

/// A freeform pocket with its window relative to the page's window box.
struct SizedFree {
    id: String,
    window: RectMm,
    inset: Insets,
    spec: SlotSpec,
}

enum SizedPage {
    Columns(Vec<SizedColumn>),
    /// Pockets, and the size of the box around their windows.
    Free(Vec<SizedFree>, f64, f64),
}

impl SizedPage {
    fn height(&self) -> f64 {
        match self {
            SizedPage::Columns(cols) => cols.iter().map(|c| c.height).fold(0.0, f64::max),
            SizedPage::Free(_, _, h) => *h,
        }
    }
}

/// Turn a template into absolute pocket positions.
pub fn resolve(t: &AlbumTemplate) -> Result<ResolvedSpread, TemplateError> {
    check_measure("spine gap", t.spine_gap_mm)?;
    if t.right_mode == RightPageMode::Custom && t.right_custom.is_none() {
        return Err(TemplateError::MissingCustomRight);
    }

    let mut pages: Vec<(PageSide, PageLayout)> = vec![(PageSide::Left, t.left.clone())];
    if let Some(right) = t.right_page() {
        pages.push((PageSide::Right, right));
    }

    let sized: Vec<(PageSide, &PageLayout, SizedPage)> = pages
        .iter()
        .map(|(side, p)| size_page(*side, p).map(|sp| (*side, p, sp)))
        .collect::<Result<_, _>>()?;

    let spread_h = sized
        .iter()
        .map(|(_, _, sp)| sp.height())
        .fold(0.0, f64::max);
    let align = |h: f64| match t.v_align {
        VAlign::Top => 0.0,
        VAlign::Center => (spread_h - h) / 2.0,
        VAlign::Bottom => spread_h - h,
    };

    let mut slots = Vec::new();
    let mut page_x = 0.0;
    let mut page_extents = Vec::new();
    for (side, page, sp) in &sized {
        let page_w = match sp {
            SizedPage::Columns(cols) => {
                let mut x = page_x;
                for (ci, col) in cols.iter().enumerate() {
                    let mut y = align(col.height);
                    for (ri, s) in col.slots.iter().enumerate() {
                        let window = RectMm::new(
                            x + (col.width - s.window_w) / 2.0,
                            y,
                            s.window_w,
                            s.window_h,
                        );
                        slots.push(ResolvedSlot {
                            id: slot_id(*side, ci, ri),
                            page: *side,
                            column: ci as u32 + 1,
                            row: ri as u32 + 1,
                            window,
                            print: window.expand(&s.inset),
                            print_label: s.spec.print.label.clone(),
                            orientation: s.spec.orientation,
                        });
                        y += s.window_h + page.row_gap_mm;
                    }
                    x += col.width + page.column_gap_mm;
                }
                x - page_x - page.column_gap_mm
            }
            SizedPage::Free(pockets, w, h) => {
                let y0 = align(*h);
                for p in pockets {
                    let window = p.window.translate(page_x, y0);
                    slots.push(ResolvedSlot {
                        id: p.id.clone(),
                        page: *side,
                        column: 0,
                        row: 0,
                        window,
                        print: window.expand(&p.inset),
                        print_label: p.spec.print.label.clone(),
                        orientation: p.spec.orientation,
                    });
                }
                *w
            }
        };
        page_extents.push((page_x, page_x + page_w));
        page_x += page_w + t.spine_gap_mm;
    }

    for (i, a) in slots.iter().enumerate() {
        if slots[..i].iter().any(|b| b.id == a.id) {
            return Err(TemplateError::DuplicatePocket { slot: a.id.clone() });
        }
    }

    for n in &t.nudges {
        let slot = slots
            .iter_mut()
            .find(|s| s.id == n.slot_id)
            .ok_or_else(|| TemplateError::UnknownNudge {
                slot: n.slot_id.clone(),
            })?;
        slot.window = slot.window.translate(n.dx_mm, n.dy_mm);
        slot.print = slot.print.translate(n.dx_mm, n.dy_mm);
    }

    // Normalise so the windows' bounding box starts at (0, 0).
    let bounds = slots
        .iter()
        .map(|s| s.window)
        .reduce(|a, b| a.union(&b))
        .expect("validated: at least one slot");
    for s in &mut slots {
        s.window = s.window.translate(-bounds.x, -bounds.y);
        s.print = s.print.translate(-bounds.x, -bounds.y);
    }

    let spine = (page_extents.len() == 2).then(|| {
        let left_edge = page_extents[0].1 - bounds.x;
        RectMm::new(left_edge, 0.0, t.spine_gap_mm, bounds.height)
    });

    let mut warnings = Vec::new();
    for (i, a) in slots.iter().enumerate() {
        for b in &slots[i + 1..] {
            if a.window.overlaps(&b.window, EPS) {
                return Err(TemplateError::WindowOverlap {
                    a: a.id.clone(),
                    b: b.id.clone(),
                });
            }
            if a.print.overlaps(&b.print, EPS) {
                warnings.push(format!(
                    "Prints {} and {} overlap: hidden pocket edges are larger than the gap between them",
                    a.id, b.id
                ));
            }
        }
    }

    Ok(ResolvedSpread {
        slots,
        width_mm: bounds.width,
        height_mm: bounds.height,
        spine,
        warnings,
    })
}

/// Make `side`'s page freeform, with every pocket exactly where it is now
/// and the same ids (nudges stay separate). On a mirrored right page the
/// converted pockets keep their mirrored ids too. The right page can only
/// be converted when it is custom; an already freeform page is unchanged.
pub fn to_freeform(t: &AlbumTemplate, side: PageSide) -> Result<AlbumTemplate, TemplateError> {
    let page = match side {
        PageSide::Left => &t.left,
        PageSide::Right if t.right_mode == RightPageMode::Custom => t
            .right_custom
            .as_ref()
            .ok_or(TemplateError::MissingCustomRight)?,
        PageSide::Right => return Err(TemplateError::NotEditable),
    };
    if page.freeform.is_some() {
        return Ok(t.clone());
    }
    let plain = resolve(&AlbumTemplate {
        nudges: vec![],
        ..t.clone()
    })?;
    let on_page: Vec<&ResolvedSlot> = plain.slots.iter().filter(|s| s.page == side).collect();
    let min_x = on_page
        .iter()
        .map(|s| s.window.x)
        .fold(f64::INFINITY, f64::min);
    let min_y = on_page
        .iter()
        .map(|s| s.window.y)
        .fold(f64::INFINITY, f64::min);
    let k = page.columns.len();
    let mut pockets = Vec::new();
    for (ci, col) in page.columns.iter().enumerate() {
        for (ri, spec) in col.slots.iter().enumerate() {
            let w = plain
                .slot(&slot_id(side, ci, ri))
                .expect("resolved from this page")
                .window;
            let name = format!("c{}-r{}", ci + 1, ri + 1);
            let mirror = format!("c{}-r{}", k - ci, ri + 1);
            pockets.push(FreePocket {
                mirror_name: (mirror != name).then_some(mirror),
                name,
                x_mm: w.x - min_x,
                y_mm: w.y - min_y,
                spec: spec.clone(),
            });
        }
    }
    let converted = PageLayout {
        freeform: Some(pockets),
        ..page.clone()
    };
    let mut out = t.clone();
    match side {
        PageSide::Left => out.left = converted,
        PageSide::Right => out.right_custom = Some(converted),
    }
    Ok(out)
}

fn slot_id(side: PageSide, column: usize, row: usize) -> String {
    let p = match side {
        PageSide::Left => 'L',
        PageSide::Right => 'R',
    };
    format!("{p}-c{}-r{}", column + 1, row + 1)
}

fn page_name(side: PageSide) -> &'static str {
    match side {
        PageSide::Left => "left",
        PageSide::Right => "right",
    }
}

fn check_measure(what: &str, v: f64) -> Result<(), TemplateError> {
    if v.is_finite() && v >= 0.0 {
        Ok(())
    } else {
        Err(TemplateError::InvalidMeasure {
            what: what.to_string(),
            value: v,
        })
    }
}

fn size_page(side: PageSide, p: &PageLayout) -> Result<SizedPage, TemplateError> {
    let page = page_name(side);
    check_measure(&format!("{page} page column gap"), p.column_gap_mm)?;
    check_measure(&format!("{page} page row gap"), p.row_gap_mm)?;
    if !p.pocket_inset.is_valid() {
        return Err(TemplateError::InvalidMeasure {
            what: format!("{page} page pocket inset"),
            value: f64::NAN,
        });
    }
    if let Some(pockets) = &p.freeform {
        return size_free_page(side, p, pockets);
    }
    if p.columns.is_empty() {
        return Err(TemplateError::NoColumns { page });
    }

    p.columns
        .iter()
        .enumerate()
        .map(|(ci, col)| {
            if col.slots.is_empty() {
                return Err(TemplateError::EmptyColumn {
                    page,
                    column: ci + 1,
                });
            }
            let slots = col
                .slots
                .iter()
                .enumerate()
                .map(|(ri, spec)| size_slot(&slot_id(side, ci, ri), spec, &p.pocket_inset))
                .collect::<Result<Vec<_>, _>>()?;
            let width = slots.iter().map(|s| s.window_w).fold(0.0, f64::max);
            let height = slots.iter().map(|s| s.window_h).sum::<f64>()
                + p.row_gap_mm * (slots.len() - 1) as f64;
            Ok(SizedColumn {
                slots,
                width,
                height,
            })
        })
        .collect::<Result<_, _>>()
        .map(SizedPage::Columns)
}

fn size_free_page(
    side: PageSide,
    p: &PageLayout,
    pockets: &[FreePocket],
) -> Result<SizedPage, TemplateError> {
    if pockets.is_empty() {
        return Err(TemplateError::NoPockets {
            page: page_name(side),
        });
    }
    let prefix = &slot_id(side, 0, 0)[..2];
    let mut sized = Vec::new();
    for fp in pockets {
        let id = format!("{prefix}{}", fp.name);
        for (what, v) in [("x", fp.x_mm), ("y", fp.y_mm)] {
            if !v.is_finite() {
                return Err(TemplateError::InvalidMeasure {
                    what: format!("pocket {id} {what}"),
                    value: v,
                });
            }
        }
        let s = size_slot(&id, &fp.spec, &p.pocket_inset)?;
        sized.push(SizedFree {
            window: RectMm::new(fp.x_mm, fp.y_mm, s.window_w, s.window_h),
            id,
            inset: s.inset,
            spec: s.spec,
        });
    }
    let bounds = sized
        .iter()
        .map(|s| s.window)
        .reduce(|a, b| a.union(&b))
        .expect("checked: not empty");
    for s in &mut sized {
        s.window = s.window.translate(-bounds.x, -bounds.y);
    }
    Ok(SizedPage::Free(sized, bounds.width, bounds.height))
}

fn size_slot(id: &str, spec: &SlotSpec, page_inset: &Insets) -> Result<SizedSlot, TemplateError> {
    let pr = &spec.print;
    if !(pr.short_mm.is_finite() && pr.long_mm.is_finite() && pr.short_mm > 0.0 && pr.long_mm > 0.0)
    {
        return Err(TemplateError::InvalidPrint {
            label: pr.label.clone(),
        });
    }
    let inset = spec.inset(page_inset);
    if !inset.is_valid() {
        return Err(TemplateError::InvalidMeasure {
            what: format!("pocket {id} inset"),
            value: f64::NAN,
        });
    }
    let (window_w, window_h) = spec.window_size(page_inset);
    if window_w <= EPS || window_h <= EPS {
        return Err(TemplateError::InsetTooLarge {
            slot: id.to_string(),
        });
    }
    Ok(SizedSlot {
        window_w,
        window_h,
        inset,
        spec: spec.clone(),
    })
}

#[cfg(test)]
mod tests;
