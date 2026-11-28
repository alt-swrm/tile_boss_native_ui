//! GTK-style box layout on plain frames (no Auto Layout).
//!
//! Every tk container is a flipped `TkView` whose kind (in the registry)
//! says how to place its children. Sizes follow GTK: each widget has a
//! minimum and natural width, and a minimum and natural height for a given
//! width; boxes hand out space like `GtkBox` (minimum first, then natural,
//! then the rest to children that expand), children are aligned in their
//! slot by `halign` / `valign`, and expand propagates up from children.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, Message};
use objc2_app_kit::{
    NSApplication, NSControl, NSImageView, NSProgressIndicator, NSScrollView, NSSlider,
    NSSplitView, NSTextField, NSView,
};
use objc2_foundation::NSObjectProtocol;
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::super::{Align, POLICY_NEVER, W};
use super::classes::TkView;
use super::reg::{self, Kind};
use super::{is_kind, view};

thread_local! {
    static PLACING: Cell<u32> = const { Cell::new(0) };
    static QUEUED: Cell<bool> = const { Cell::new(false) };
}

/// Children that take part in layout (visible ones unless `all`).
pub fn children(w: W, all: bool) -> Vec<W> {
    let v = match reg::kind(w) {
        Kind::Leaf | Kind::Separator { .. } => return Vec::new(),
        Kind::Scroll => reg::part(w, 1),
        _ => w,
    };
    if v.is_null() {
        return Vec::new();
    }
    view(v)
        .subviews()
        .iter()
        .filter(|c| all || !c.isHidden())
        .map(|c| W(Retained::as_ptr(&c) as *mut _))
        .collect()
}

fn pad(w: W) -> [f64; 4] {
    reg::props(w).pad
}

/// Average character width of a text field's font.
fn char_width(t: &NSTextField) -> f64 {
    t.font().map_or(13.0, |f| f.pointSize()) * 0.55
}

/// Minimum and natural width (without margins).
pub fn width(w: W) -> (f64, f64) {
    let p = reg::props(w);
    let (mut min, mut nat) = width_inner(w);
    if p.req.0 >= 0.0 {
        min = min.max(p.req.0);
        nat = nat.max(p.req.0);
    }
    (min, nat.max(min))
}

/// Minimum and natural height for `width` (without margins).
pub fn height(w: W, width: f64) -> (f64, f64) {
    let p = reg::props(w);
    let (mut min, mut nat) = height_inner(w, width);
    if p.req.1 >= 0.0 {
        min = min.max(p.req.1);
        nat = nat.max(p.req.1);
    }
    (min, nat.max(min))
}

fn outer_width(w: W) -> (f64, f64) {
    let m = reg::props(w).margin;
    let (a, b) = width(w);
    (a + m[1] + m[3], b + m[1] + m[3])
}

/// Height with margins for an outer width.
fn outer_height(w: W, outer_w: f64) -> (f64, f64) {
    let m = reg::props(w).margin;
    let (a, b) = height(w, (outer_w - m[1] - m[3]).max(0.0));
    (a + m[0] + m[2], b + m[0] + m[2])
}

fn width_inner(w: W) -> (f64, f64) {
    let pd = pad(w);
    let ph = pd[1] + pd[3];
    let kids = || children(w, false);
    let (min, nat) = match reg::kind(w) {
        Kind::Leaf => return leaf_width(w),
        Kind::Separator { .. } => (1.0, 1.0),
        Kind::Box {
            vertical: false,
            spacing,
        } => {
            let k = kids();
            let sp = spacing * k.len().saturating_sub(1) as f64;
            k.iter()
                .map(|c| outer_width(*c))
                .fold((sp, sp), |a, b| (a.0 + b.0, a.1 + b.1))
        }
        Kind::Box { vertical: true, .. }
        | Kind::List
        | Kind::Bin
        | Kind::Overlay
        | Kind::Button => {
            let k = if reg::kind(w) == Kind::Overlay {
                kids().into_iter().take(1).collect()
            } else {
                kids()
            };
            max_pair(k.iter().map(|c| outer_width(*c)))
        }
        Kind::Stack => max_pair(children(w, true).iter().map(|c| outer_width(*c))),
        Kind::Scroll => {
            let (h, _) = scroll_policy(w);
            match kids().first() {
                Some(c) if h == POLICY_NEVER => {
                    let m = outer_width(*c).0;
                    (m, m)
                }
                _ => (0.0, 0.0),
            }
        }
        Kind::Flow {
            homogeneous,
            col,
            min_line,
            max_line,
            ..
        } => {
            let k = kids();
            let sizes: Vec<_> = k.iter().map(|c| outer_width(*c)).collect();
            let widest = sizes.iter().fold(0.0f64, |a, s| a.max(s.0));
            let n = (min_line.max(1) as usize).min(k.len().max(1));
            let min = widest * n as f64 + col * (n - 1) as f64;
            let line = k.len().min(max_line.max(1) as usize);
            let nat = if homogeneous {
                sizes.iter().fold(0.0f64, |a, s| a.max(s.1)) * line as f64
            } else {
                sizes.iter().take(line).map(|s| s.1).sum()
            } + col * line.saturating_sub(1) as f64;
            (min, nat.max(min))
        }
        Kind::Clamp(max) => {
            let (a, b) = max_pair(kids().iter().map(|c| outer_width(*c)));
            (a.min(max), b.min(max))
        }
        Kind::Paned { vertical, .. } => {
            let k = kids();
            if vertical {
                max_pair(k.iter().map(|c| outer_width(*c)))
            } else {
                k.iter()
                    .map(|c| outer_width(*c))
                    .fold((1.0, 1.0), |a, b| (a.0 + b.0, a.1 + b.1))
            }
        }
    };
    (min + ph, nat + ph)
}

fn height_inner(w: W, width: f64) -> (f64, f64) {
    let pd = pad(w);
    let pv = pd[0] + pd[2];
    let inner = (width - pd[1] - pd[3]).max(0.0);
    let kids = || children(w, false);
    let (min, nat) = match reg::kind(w) {
        Kind::Leaf => return leaf_height(w, width),
        Kind::Separator { .. } => (1.0, 1.0),
        Kind::Box {
            vertical: true,
            spacing,
        } => {
            let k = kids();
            let sp = spacing * k.len().saturating_sub(1) as f64;
            k.iter()
                .map(|c| outer_height(*c, inner))
                .fold((sp, sp), |a, b| (a.0 + b.0, a.1 + b.1))
        }
        Kind::List => kids()
            .iter()
            .map(|c| outer_height(*c, inner))
            .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1)),
        Kind::Box {
            vertical: false,
            spacing,
        } => {
            let k = kids();
            let sizes = allocate(&k, inner, spacing, true);
            max_pair(k.iter().zip(sizes).map(|(c, s)| outer_height(*c, s)))
        }
        Kind::Bin | Kind::Button => max_pair(kids().iter().map(|c| outer_height(*c, inner))),
        Kind::Overlay => max_pair(kids().iter().take(1).map(|c| outer_height(*c, inner))),
        Kind::Stack => max_pair(children(w, true).iter().map(|c| outer_height(*c, inner))),
        Kind::Scroll => {
            let (_, v) = scroll_policy(w);
            match kids().first() {
                Some(c) if v == POLICY_NEVER => {
                    let m = outer_height(*c, inner).0;
                    (m, m)
                }
                _ => (0.0, 0.0),
            }
        }
        Kind::Flow { .. } => {
            let h = flow_lines(w, inner).iter().map(|l| l.1).sum::<f64>()
                + flow_row_spacing(w) * flow_lines(w, inner).len().saturating_sub(1) as f64;
            (h, h)
        }
        Kind::Clamp(max) => max_pair(kids().iter().map(|c| outer_height(*c, inner.min(max)))),
        Kind::Paned { vertical, .. } => {
            let k = kids();
            if vertical {
                k.iter()
                    .map(|c| outer_height(*c, inner))
                    .fold((1.0, 1.0), |a, b| (a.0 + b.0, a.1 + b.1))
            } else {
                max_pair(k.iter().map(|c| outer_height(*c, inner / 2.0)))
            }
        }
    };
    (min + pv, nat + pv)
}

fn max_pair(it: impl Iterator<Item = (f64, f64)>) -> (f64, f64) {
    it.fold((0.0, 0.0), |a, b| (a.0.max(b.0), a.1.max(b.1)))
}

pub fn scroll_policy(w: W) -> (i32, i32) {
    reg::get(w, |e| (e.num[0] as i32, e.num[1] as i32)).unwrap_or((POLICY_NEVER, 1))
}

fn leaf_width(w: W) -> (f64, f64) {
    let v = view(w);
    if let Some(t) = v.downcast_ref::<NSTextField>() {
        let lp = reg::get(w, |e| e.label).unwrap_or_default();
        let cw = char_width(t);
        if t.isEditable() {
            let n = if lp.width_chars > 0 {
                lp.width_chars as f64 * cw + 12.0
            } else {
                160.0
            };
            return (n.min(60.0), n);
        }
        let text = t
            .cell()
            .map_or(0.0, |c| c.cellSizeForBounds(big(1e6)).width)
            .ceil();
        let mut nat = text;
        if lp.max_width_chars > 0 {
            nat = nat.min(lp.max_width_chars as f64 * cw);
        } else if lp.wrap {
            nat = nat.min(60.0 * cw);
        }
        let min = if lp.wrap || lp.ellipsize {
            if lp.width_chars > 0 {
                (lp.width_chars as f64 * cw).min(text)
            } else if lp.wrap {
                nat.min(12.0 * cw)
            } else {
                nat.min(3.0 * cw)
            }
        } else {
            nat
        };
        return (min, nat.max(min));
    }
    let s = control_size(v);
    if s.width > 0.0 {
        return (s.width, s.width);
    }
    let n = if v.isKindOfClass(NSSlider::class()) || v.isKindOfClass(NSProgressIndicator::class()) {
        120.0
    } else if v.isKindOfClass(NSScrollView::class()) {
        240.0
    } else if v.isKindOfClass(NSImageView::class()) {
        16.0
    } else {
        v.fittingSize().width.max(0.0)
    };
    (n.min(40.0), n)
}

fn leaf_height(w: W, width: f64) -> (f64, f64) {
    let v = view(w);
    if let Some(t) = v.downcast_ref::<NSTextField>()
        && !t.isEditable()
    {
        let wrap = reg::get(w, |e| e.label.wrap).unwrap_or(false);
        let bw = if wrap { width.max(1.0) } else { 1e6 };
        let h = t
            .cell()
            .map_or(16.0, |c| {
                c.cellSizeForBounds(NSRect::new(NSPoint::ZERO, NSSize::new(bw, 1e6)))
                    .height
            })
            .ceil();
        return (h, h);
    }
    let s = control_size(v);
    if s.height > 0.0 {
        return (s.height, s.height);
    }
    let n = if v.isKindOfClass(NSScrollView::class()) {
        120.0
    } else if v.isKindOfClass(NSImageView::class()) {
        16.0
    } else {
        v.fittingSize().height.max(0.0)
    };
    (n.min(20.0), n)
}

/// Intrinsic size; for text buttons, pop-ups and segmented controls at
/// least what their cell needs (macOS 15 reports less, titles truncate).
fn control_size(v: &NSView) -> NSSize {
    let s = v.intrinsicContentSize();
    if v.isKindOfClass(NSSlider::class()) {
        return s;
    }
    match v.downcast_ref::<NSControl>().and_then(|c| c.cell()) {
        Some(cell) => {
            let c = cell.cellSize();
            let w = if s.width > 0.0 {
                s.width.max(c.width.ceil())
            } else {
                s.width
            };
            let h = if s.height > 0.0 {
                s.height.max(c.height.ceil())
            } else {
                s.height
            };
            NSSize::new(w, h)
        }
        None => s,
    }
}

fn big(w: f64) -> NSRect {
    NSRect::new(NSPoint::ZERO, NSSize::new(w, 1e6))
}

/// Computed expand flag: set explicitly, or any visible child expands.
pub fn expands(w: W, horizontal: bool) -> bool {
    let p = reg::props(w);
    let explicit = if horizontal { p.hexpand } else { p.vexpand };
    if let Some(e) = explicit {
        return e;
    }
    children(w, false).iter().any(|c| expands(*c, horizontal))
}

/// Split `size` among `kids` along the main axis like GtkBox.
fn allocate(kids: &[W], size: f64, spacing: f64, horizontal: bool) -> Vec<f64> {
    allocate_with(kids, size, spacing, horizontal, 0.0)
}

fn allocate_with(kids: &[W], size: f64, spacing: f64, horizontal: bool, cross: f64) -> Vec<f64> {
    if kids.is_empty() {
        return Vec::new();
    }
    let reqs: Vec<(f64, f64)> = kids
        .iter()
        .map(|c| {
            if horizontal {
                outer_width(*c)
            } else {
                outer_height(*c, cross)
            }
        })
        .collect();
    let avail = (size - spacing * (kids.len() - 1) as f64).max(0.0);
    let min_sum: f64 = reqs.iter().map(|r| r.0).sum();
    let mut out: Vec<f64> = reqs.iter().map(|r| r.0).collect();
    let mut extra = (avail - min_sum).max(0.0);
    // Towards natural sizes, smallest gap first (gtk_distribute_natural_allocation).
    let mut order: Vec<usize> = (0..kids.len()).collect();
    order.sort_by(|a, b| {
        let ga = reqs[*a].1 - reqs[*a].0;
        let gb = reqs[*b].1 - reqs[*b].0;
        ga.partial_cmp(&gb).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut left = order.len();
    for i in order {
        let gap = reqs[i].1 - reqs[i].0;
        let give = gap.min(extra / left as f64).max(0.0);
        out[i] += give;
        extra -= give;
        left -= 1;
    }
    // The rest goes to children that expand.
    let exp: Vec<usize> = (0..kids.len())
        .filter(|i| expands(kids[*i], horizontal))
        .collect();
    if !exp.is_empty() && extra > 0.0 {
        let each = extra / exp.len() as f64;
        for i in exp {
            out[i] += each;
        }
    }
    out
}

/// Put `w` into the slot (x, y, width, height) of its parent: margins,
/// alignment, then its own children.
pub fn place(w: W, x: f64, y: f64, sw: f64, sh: f64) {
    let p = reg::props(w);
    let m = p.margin;
    let (mut x, mut y) = (x + m[3], y + m[0]);
    let (aw, ah) = ((sw - m[1] - m[3]).max(0.0), (sh - m[0] - m[2]).max(0.0));
    let mut fw = aw;
    if p.halign != Align::Fill {
        fw = width(w).1.min(aw);
        x += align_off(p.halign, aw - fw);
    }
    let mut fh = ah;
    // Labels keep their text vertically centred (GTK's yalign 0.5);
    // NSTextField would draw it at the top of a taller frame.
    let static_label = view(w)
        .downcast_ref::<NSTextField>()
        .is_some_and(|t| !t.isEditable());
    if p.valign != Align::Fill || static_label {
        fh = height(w, fw).1.min(ah);
        let va = if p.valign == Align::Fill {
            Align::Center
        } else {
            p.valign
        };
        y += align_off(va, ah - fh);
    }
    let r = NSRect::new(
        NSPoint::new(x.round(), y.round()),
        NSSize::new(fw.round(), fh.round()),
    );
    PLACING.with(|c| c.set(c.get() + 1));
    view(w).setFrame(r);
    PLACING.with(|c| c.set(c.get() - 1));
    layout_children(w);
}

fn align_off(a: Align, free: f64) -> f64 {
    match a {
        Align::Fill | Align::Start => 0.0,
        Align::End => free,
        Align::Center => free / 2.0,
    }
}

/// Lay out the children of `w` in its current bounds.
pub fn layout_children(w: W) {
    let v = view(w);
    let b = v.bounds().size;
    let pd = pad(w);
    let (x0, y0) = (pd[3], pd[0]);
    let (cw, ch) = (
        (b.width - pd[1] - pd[3]).max(0.0),
        (b.height - pd[0] - pd[2]).max(0.0),
    );
    match reg::kind(w) {
        Kind::Leaf | Kind::Separator { .. } => {}
        Kind::Box { vertical, spacing } => {
            let k = children(w, false);
            let sizes = if vertical {
                allocate_with(&k, ch, spacing, false, cw)
            } else {
                allocate(&k, cw, spacing, true)
            };
            let mut pos = if vertical { y0 } else { x0 };
            for (c, s) in k.iter().zip(sizes) {
                if vertical {
                    place(*c, x0, pos, cw, s);
                } else {
                    place(*c, pos, y0, s, ch);
                }
                pos += s + spacing;
            }
        }
        Kind::List => {
            let k = children(w, false);
            let sizes = allocate_with(&k, ch, 0.0, false, cw);
            let mut pos = y0;
            for (c, s) in k.iter().zip(sizes) {
                place(*c, x0, pos, cw, s);
                pos += s;
            }
        }
        Kind::Bin | Kind::Button | Kind::Stack => {
            for c in children(w, false) {
                place(c, x0, y0, cw, ch);
            }
        }
        Kind::Overlay => {
            for c in children(w, false) {
                place(c, x0, y0, cw, ch);
            }
        }
        Kind::Clamp(max) => {
            let mw = cw.min(max);
            for c in children(w, false) {
                place(c, x0 + (cw - mw) / 2.0, y0, mw, ch);
            }
        }
        Kind::Scroll => layout_scroll(w),
        Kind::Flow { col, row, .. } => {
            let mut y = y0;
            for (items, lh) in flow_lines(w, cw) {
                let mut x = x0;
                for (c, iw) in items {
                    place(c, x, y, iw, lh);
                    x += iw + col;
                }
                y += lh + row;
            }
        }
        Kind::Paned { .. } => {
            for c in children(w, false) {
                let f = view(c).frame();
                place(c, f.origin.x, f.origin.y, f.size.width, f.size.height);
            }
        }
    }
}

fn flow_row_spacing(w: W) -> f64 {
    match reg::kind(w) {
        Kind::Flow { row, .. } => row,
        _ => 0.0,
    }
}

/// Lines of a flow box at width `w`: (children with widths, line height).
#[allow(clippy::type_complexity)]
fn flow_lines(f: W, width: f64) -> Vec<(Vec<(W, f64)>, f64)> {
    let Kind::Flow {
        homogeneous,
        col,
        min_line,
        max_line,
        ..
    } = reg::kind(f)
    else {
        return Vec::new();
    };
    let kids = children(f, false);
    if kids.is_empty() {
        return Vec::new();
    }
    let sizes: Vec<(f64, f64)> = kids.iter().map(|c| outer_width(*c)).collect();
    let mut lines = Vec::new();
    if homogeneous {
        let cell = sizes.iter().fold(0.0f64, |a, s| a.max(s.1)).max(1.0);
        let fit = ((width + col) / (cell + col)).floor() as usize;
        // As GtkFlowBox: as many columns as fit, even with fewer children.
        let n = fit
            .max(min_line.max(1) as usize)
            .min(max_line.max(1) as usize);
        let iw = ((width - col * (n - 1) as f64) / n as f64).max(0.0);
        for chunk in kids.chunks(n) {
            let lh = max_pair(chunk.iter().map(|c| outer_height(*c, iw))).1;
            lines.push((chunk.iter().map(|c| (*c, iw)).collect(), lh));
        }
    } else {
        let mut line: Vec<(W, f64)> = Vec::new();
        let mut used = 0.0;
        for (c, s) in kids.iter().zip(&sizes) {
            let iw = s.1.min(width);
            if !line.is_empty()
                && (used + col + iw > width || line.len() >= max_line.max(1) as usize)
            {
                let lh = max_pair(line.iter().map(|(c, w)| outer_height(*c, *w))).1;
                lines.push((std::mem::take(&mut line), lh));
                used = 0.0;
            }
            used += if line.is_empty() { iw } else { col + iw };
            line.push((*c, iw));
        }
        if !line.is_empty() {
            let lh = max_pair(line.iter().map(|(c, w)| outer_height(*c, *w))).1;
            lines.push((line, lh));
        }
    }
    lines
}

/// Scrolled window: the document view is as wide as the visible area
/// (unless horizontal scrolling is on) and as tall as its child wants.
fn layout_scroll(w: W) {
    let sv = reg::part(w, 0);
    let doc = reg::part(w, 1);
    if sv.is_null() || doc.is_null() {
        return;
    }
    let b = view(w).bounds();
    PLACING.with(|c| c.set(c.get() + 1));
    view(sv).setFrame(b);
    PLACING.with(|c| c.set(c.get() - 1));
    let scroll = view(sv)
        .downcast_ref::<NSScrollView>()
        .expect("scroll view");
    let vis = scroll.contentSize();
    let (hp, vp) = scroll_policy(w);
    let kids = children(w, false);
    let (mut dw, mut dh) = (vis.width, vis.height);
    if let Some(c) = kids.first() {
        if hp != POLICY_NEVER {
            dw = dw.max(outer_width(*c).1);
        }
        let need = outer_height(*c, dw).1;
        if vp != POLICY_NEVER {
            dh = dh.max(need);
        }
    }
    PLACING.with(|c| c.set(c.get() + 1));
    view(doc).setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(dw, dh)));
    PLACING.with(|c| c.set(c.get() - 1));
    for c in kids {
        place(c, 0.0, 0.0, dw, dh);
    }
}

/// NSSplitView delegate: size the two panes like GtkPaned.
pub fn paned_resize(split: &NSSplitView, old: NSSize) {
    let w = W(split as *const NSSplitView as *mut _);
    let Kind::Paned {
        vertical,
        pos,
        resize_start,
    } = reg::kind(w)
    else {
        split.adjustSubviews();
        return;
    };
    let subs = split.subviews();
    if subs.count() != 2 {
        split.adjustSubviews();
        return;
    }
    let (a, b) = (subs.objectAtIndex(0), subs.objectAtIndex(1));
    let size = split.bounds().size;
    let d = split.dividerThickness();
    let total = if vertical { size.height } else { size.width };
    let cur = |v: &NSView| {
        if vertical {
            v.frame().size.height
        } else {
            v.frame().size.width
        }
    };
    let applied = reg::get(w, |e| e.applied).unwrap_or(false);
    let mut first = if !applied {
        reg::with(w, |e| e.applied = total > 0.0);
        if pos >= 0.0 {
            pos
        } else {
            let aw = W(Retained::as_ptr(&a) as *mut _);
            if vertical {
                outer_height(aw, size.width).1
            } else {
                outer_width(aw).1
            }
        }
    } else if resize_start {
        let old_total = if vertical { old.height } else { old.width };
        cur(&a) + (total - old_total)
    } else {
        cur(&a)
    };
    first = first.clamp(0.0, (total - d).max(0.0));
    let second = (total - d - first).max(0.0);
    let (aw, bw) = (
        W(Retained::as_ptr(&a) as *mut _),
        W(Retained::as_ptr(&b) as *mut _),
    );
    if vertical {
        place_raw(aw, 0.0, 0.0, size.width, first);
        place_raw(bw, 0.0, first + d, size.width, second);
    } else {
        place_raw(aw, 0.0, 0.0, first, size.height);
        place_raw(bw, first + d, 0.0, second, size.height);
    }
}

/// Set a frame exactly (no margins / alignment) and lay out inside.
fn place_raw(w: W, x: f64, y: f64, fw: f64, fh: f64) {
    PLACING.with(|c| c.set(c.get() + 1));
    view(w).setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(fw, fh)));
    PLACING.with(|c| c.set(c.get() - 1));
    layout_children(w);
}

/// AppKit resized a view (window resize, split view drag).
pub fn frame_changed(v: &TkView) {
    if PLACING.with(|c| c.get()) > 0 {
        return;
    }
    layout_children(W(v as *const TkView as *mut _));
}

/// Something changed size: lay out all windows again soon.
pub fn queue() {
    if QUEUED.with(|q| q.replace(true)) {
        return;
    }
    super::sys::idle_local(|| {
        QUEUED.with(|q| q.set(false));
        relayout_all();
    });
}

pub fn relayout_all() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    for win in NSApplication::sharedApplication(mtm).windows().iter() {
        let Some(content) = win.contentView() else {
            continue;
        };
        let roots: Vec<Retained<NSView>> = if is_kind::<TkView>(&content) {
            vec![content.retain()]
        } else {
            content
                .subviews()
                .iter()
                .filter(|s| is_kind::<TkView>(s))
                .collect()
        };
        for r in roots {
            layout_children(W(Retained::as_ptr(&r) as *mut _));
        }
    }
}

/// Natural size of `w` (with margins) at its natural width, capped.
pub fn natural_size(w: W, max_w: f64) -> NSSize {
    let ow = outer_width(w).1.min(max_w);
    NSSize::new(ow, outer_height(w, ow).1)
}
