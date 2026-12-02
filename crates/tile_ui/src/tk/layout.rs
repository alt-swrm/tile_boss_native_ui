//! GTK-style box layout on plain frames, for backends whose toolkit has
//! no such layout (AppKit, Win32). GTK lays itself out; it doesn't use this.
//!
//! Every container has a [`Kind`] that says how to place its children.
//! Sizes follow GTK: each widget has a minimum and natural width, and a
//! minimum and natural height for a given width; boxes hand out space like
//! `GtkBox` (minimum first, then natural, then the rest to children that
//! expand), children are aligned in their slot by `halign` / `valign`, and
//! expand propagates up from children.
//!
//! The backend supplies the widget tree, native control sizes and frame
//! setting through [`Host`]; everything here is toolkit-free and tested.

// Used by the mac backend; `tk/win` (still a stub) will be the second user.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::{Align, POLICY_NEVER, W};

/// How a container lays out its children.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Kind {
    /// A native control without tk children.
    #[default]
    Leaf,
    Box {
        vertical: bool,
        spacing: f64,
    },
    /// Children stacked on top of each other, all filling the view.
    Bin,
    /// Like a vertical box, drawn as a rounded card with row separators.
    List,
    /// Scrolled window (laid out by the backend, see [`scroll_content`]).
    Scroll,
    /// One visible child at a time.
    Stack,
    /// First child fills, the others float at their natural size.
    Overlay,
    Flow {
        homogeneous: bool,
        col: f64,
        row: f64,
        min_line: u32,
        max_line: u32,
    },
    Clamp(f64),
    /// Two panes and a divider (sized by the backend, see [`paned_first`]).
    Paned {
        vertical: bool,
        pos: f64,
        resize_start: bool,
    },
    /// A native button showing a tk child.
    Button,
    Separator {
        vertical: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Props {
    pub hexpand: Option<bool>,
    pub vexpand: Option<bool>,
    pub halign: Align,
    pub valign: Align,
    /// top, right, bottom, left
    pub margin: [f64; 4],
    /// Inner padding of containers: top, right, bottom, left.
    pub pad: [f64; 4],
    pub req: (f64, f64),
    pub sensitive: bool,
}

impl Default for Props {
    fn default() -> Props {
        Props {
            hexpand: None,
            vexpand: None,
            halign: Align::Fill,
            valign: Align::Fill,
            margin: [0.0; 4],
            pad: [0.0; 4],
            req: (-1.0, -1.0),
            sensitive: true,
        }
    }
}

/// Label options (width in characters, wrapping...).
#[derive(Clone, Copy, Debug, Default)]
pub struct LabelProps {
    pub wrap: bool,
    pub ellipsize: bool,
    pub width_chars: i32,
    pub max_width_chars: i32,
}

/// A frame in the parent's coordinates (y down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// What the layout needs from a backend.
pub trait Host {
    fn kind(&self, w: W) -> Kind;
    fn props(&self, w: W) -> Props;
    /// Children that take part in layout (visible ones unless `all`).
    fn children(&self, w: W, all: bool) -> Vec<W>;
    /// (horizontal, vertical) scroll policy of a [`Kind::Scroll`].
    fn scroll_policy(&self, w: W) -> (i32, i32);
    /// Minimum and natural width of a native control.
    fn leaf_width(&self, w: W) -> (f64, f64);
    /// Minimum and natural height of a native control at `width`.
    fn leaf_height(&self, w: W, width: f64) -> (f64, f64);
    /// Keep the widget at its natural height, centred, when its slot is
    /// taller even with `valign` Fill (labels: GTK's yalign 0.5).
    fn centre_vertically(&self, w: W) -> bool;
    /// Current size of `w`.
    fn size(&self, w: W) -> (f64, f64);
    /// Move and resize `w` (no layout inside).
    fn set_frame(&self, w: W, r: Rect);
    /// Lay out the inside of a [`Kind::Scroll`] or [`Kind::Paned`].
    fn layout_native(&self, w: W);
}

/// Minimum and natural width (without margins).
pub fn width(h: &impl Host, w: W) -> (f64, f64) {
    let p = h.props(w);
    let (mut min, mut nat) = width_inner(h, w);
    if p.req.0 >= 0.0 {
        min = min.max(p.req.0);
        nat = nat.max(p.req.0);
    }
    (min, nat.max(min))
}

/// Minimum and natural height for `width` (without margins).
pub fn height(h: &impl Host, w: W, width: f64) -> (f64, f64) {
    let p = h.props(w);
    let (mut min, mut nat) = height_inner(h, w, width);
    if p.req.1 >= 0.0 {
        min = min.max(p.req.1);
        nat = nat.max(p.req.1);
    }
    (min, nat.max(min))
}

/// Width with margins.
pub fn outer_width(h: &impl Host, w: W) -> (f64, f64) {
    let m = h.props(w).margin;
    let (a, b) = width(h, w);
    (a + m[1] + m[3], b + m[1] + m[3])
}

/// Height with margins for an outer width.
pub fn outer_height(h: &impl Host, w: W, outer_w: f64) -> (f64, f64) {
    let m = h.props(w).margin;
    let (a, b) = height(h, w, (outer_w - m[1] - m[3]).max(0.0));
    (a + m[0] + m[2], b + m[0] + m[2])
}

fn sum_pair(it: impl Iterator<Item = (f64, f64)>, start: f64) -> (f64, f64) {
    it.fold((start, start), |a, b| (a.0 + b.0, a.1 + b.1))
}

fn max_pair(it: impl Iterator<Item = (f64, f64)>) -> (f64, f64) {
    it.fold((0.0, 0.0), |a, b| (a.0.max(b.0), a.1.max(b.1)))
}

fn width_inner(h: &impl Host, w: W) -> (f64, f64) {
    let pd = h.props(w).pad;
    let ph = pd[1] + pd[3];
    let kids = || h.children(w, false);
    let ow = |c: &W| outer_width(h, *c);
    let kind = h.kind(w);
    let (min, nat) = match kind {
        Kind::Leaf => return h.leaf_width(w),
        Kind::Separator { .. } => (1.0, 1.0),
        Kind::Box {
            vertical: false,
            spacing,
        } => {
            let k = kids();
            sum_pair(k.iter().map(ow), spacing * k.len().saturating_sub(1) as f64)
        }
        Kind::Box { vertical: true, .. } | Kind::List | Kind::Bin | Kind::Button => {
            max_pair(kids().iter().map(ow))
        }
        Kind::Overlay => max_pair(kids().iter().take(1).map(ow)),
        Kind::Stack => max_pair(h.children(w, true).iter().map(ow)),
        Kind::Scroll => {
            let (hp, _) = h.scroll_policy(w);
            match kids().first() {
                Some(c) if hp == POLICY_NEVER => {
                    let m = ow(c).0;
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
            let sizes: Vec<_> = k.iter().map(ow).collect();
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
            let (a, b) = max_pair(kids().iter().map(ow));
            (a.min(max), b.min(max))
        }
        Kind::Paned { vertical: true, .. } => max_pair(kids().iter().map(ow)),
        Kind::Paned {
            vertical: false, ..
        } => sum_pair(kids().iter().map(ow), 1.0),
    };
    (min + ph, nat + ph)
}

fn height_inner(h: &impl Host, w: W, width: f64) -> (f64, f64) {
    let pd = h.props(w).pad;
    let pv = pd[0] + pd[2];
    let inner = (width - pd[1] - pd[3]).max(0.0);
    let kids = || h.children(w, false);
    let oh = |c: &W| outer_height(h, *c, inner);
    let (min, nat) = match h.kind(w) {
        Kind::Leaf => return h.leaf_height(w, width),
        Kind::Separator { .. } => (1.0, 1.0),
        Kind::Box {
            vertical: true,
            spacing,
        } => {
            let k = kids();
            sum_pair(k.iter().map(oh), spacing * k.len().saturating_sub(1) as f64)
        }
        Kind::List => sum_pair(kids().iter().map(oh), 0.0),
        Kind::Box {
            vertical: false,
            spacing,
        } => {
            let k = kids();
            let sizes = allocate(h, &k, inner, spacing, true, 0.0);
            max_pair(k.iter().zip(sizes).map(|(c, s)| outer_height(h, *c, s)))
        }
        Kind::Bin | Kind::Button => max_pair(kids().iter().map(oh)),
        Kind::Overlay => max_pair(kids().iter().take(1).map(oh)),
        Kind::Stack => max_pair(h.children(w, true).iter().map(oh)),
        Kind::Scroll => {
            let (_, vp) = h.scroll_policy(w);
            match kids().first() {
                Some(c) if vp == POLICY_NEVER => {
                    let m = oh(c).0;
                    (m, m)
                }
                _ => (0.0, 0.0),
            }
        }
        Kind::Flow { row, .. } => {
            let lines = flow_lines(h, w, inner);
            let hh =
                lines.iter().map(|l| l.1).sum::<f64>() + row * lines.len().saturating_sub(1) as f64;
            (hh, hh)
        }
        Kind::Clamp(max) => max_pair(kids().iter().map(|c| outer_height(h, *c, inner.min(max)))),
        Kind::Paned { vertical: true, .. } => sum_pair(kids().iter().map(oh), 1.0),
        Kind::Paned {
            vertical: false, ..
        } => max_pair(kids().iter().map(|c| outer_height(h, *c, inner / 2.0))),
    };
    (min + pv, nat + pv)
}

/// Computed expand flag: set explicitly, or any visible child expands.
pub fn expands(h: &impl Host, w: W, horizontal: bool) -> bool {
    let p = h.props(w);
    let explicit = if horizontal { p.hexpand } else { p.vexpand };
    if let Some(e) = explicit {
        return e;
    }
    h.children(w, false)
        .iter()
        .any(|c| expands(h, *c, horizontal))
}

/// Split `size` among `kids` along the main axis like GtkBox; `cross` is
/// the width vertical boxes measure heights at.
fn allocate(
    h: &impl Host,
    kids: &[W],
    size: f64,
    spacing: f64,
    horizontal: bool,
    cross: f64,
) -> Vec<f64> {
    if kids.is_empty() {
        return Vec::new();
    }
    let reqs: Vec<(f64, f64)> = kids
        .iter()
        .map(|c| {
            if horizontal {
                outer_width(h, *c)
            } else {
                outer_height(h, *c, cross)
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
        .filter(|i| expands(h, kids[*i], horizontal))
        .collect();
    if !exp.is_empty() && extra > 0.0 {
        let each = extra / exp.len() as f64;
        for i in exp {
            out[i] += each;
        }
    }
    out
}

fn align_off(a: Align, free: f64) -> f64 {
    match a {
        Align::Fill | Align::Start => 0.0,
        Align::End => free,
        Align::Center => free / 2.0,
    }
}

/// Put `w` into the slot `s` of its parent: margins, alignment, then its
/// own children.
pub fn place(h: &impl Host, w: W, s: Rect) {
    let p = h.props(w);
    let m = p.margin;
    let (mut x, mut y) = (s.x + m[3], s.y + m[0]);
    let (aw, ah) = ((s.w - m[1] - m[3]).max(0.0), (s.h - m[0] - m[2]).max(0.0));
    let mut fw = aw;
    if p.halign != Align::Fill {
        fw = width(h, w).1.min(aw);
        x += align_off(p.halign, aw - fw);
    }
    let mut fh = ah;
    if p.valign != Align::Fill || h.centre_vertically(w) {
        fh = height(h, w, fw).1.min(ah);
        let va = if p.valign == Align::Fill {
            Align::Center
        } else {
            p.valign
        };
        y += align_off(va, ah - fh);
    }
    h.set_frame(
        w,
        Rect {
            x: x.round(),
            y: y.round(),
            w: fw.round(),
            h: fh.round(),
        },
    );
    layout_children(h, w);
}

/// Lay out the children of `w` in its current bounds.
pub fn layout_children(h: &impl Host, w: W) {
    let (bw, bh) = h.size(w);
    let pd = h.props(w).pad;
    let (x0, y0) = (pd[3], pd[0]);
    let (cw, ch) = ((bw - pd[1] - pd[3]).max(0.0), (bh - pd[0] - pd[2]).max(0.0));
    let fill = |c: W, x: f64, y: f64, w: f64, hh: f64| place(h, c, Rect { x, y, w, h: hh });
    match h.kind(w) {
        Kind::Leaf | Kind::Separator { .. } => {}
        Kind::Box { vertical, spacing } => {
            let k = h.children(w, false);
            let sizes = if vertical {
                allocate(h, &k, ch, spacing, false, cw)
            } else {
                allocate(h, &k, cw, spacing, true, 0.0)
            };
            let mut pos = if vertical { y0 } else { x0 };
            for (c, s) in k.iter().zip(sizes) {
                if vertical {
                    fill(*c, x0, pos, cw, s);
                } else {
                    fill(*c, pos, y0, s, ch);
                }
                pos += s + spacing;
            }
        }
        Kind::List => {
            let k = h.children(w, false);
            let sizes = allocate(h, &k, ch, 0.0, false, cw);
            let mut pos = y0;
            for (c, s) in k.iter().zip(sizes) {
                fill(*c, x0, pos, cw, s);
                pos += s;
            }
        }
        Kind::Bin | Kind::Button | Kind::Stack | Kind::Overlay => {
            for c in h.children(w, false) {
                fill(c, x0, y0, cw, ch);
            }
        }
        Kind::Clamp(max) => {
            let mw = cw.min(max);
            for c in h.children(w, false) {
                fill(c, x0 + (cw - mw) / 2.0, y0, mw, ch);
            }
        }
        Kind::Scroll | Kind::Paned { .. } => h.layout_native(w),
        Kind::Flow { col, row, .. } => {
            let mut y = y0;
            for (items, lh) in flow_lines(h, w, cw) {
                let mut x = x0;
                for (c, iw) in items {
                    fill(c, x, y, iw, lh);
                    x += iw + col;
                }
                y += lh + row;
            }
        }
    }
}

/// Lines of a flow box at width `width`: (children with widths, line height).
#[allow(clippy::type_complexity)]
fn flow_lines(h: &impl Host, f: W, width: f64) -> Vec<(Vec<(W, f64)>, f64)> {
    let Kind::Flow {
        homogeneous,
        col,
        min_line,
        max_line,
        ..
    } = h.kind(f)
    else {
        return Vec::new();
    };
    let kids = h.children(f, false);
    if kids.is_empty() {
        return Vec::new();
    }
    let line_height =
        |line: &[(W, f64)]| max_pair(line.iter().map(|(c, w)| outer_height(h, *c, *w))).1;
    let sizes: Vec<(f64, f64)> = kids.iter().map(|c| outer_width(h, *c)).collect();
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
            let line: Vec<(W, f64)> = chunk.iter().map(|c| (*c, iw)).collect();
            let lh = line_height(&line);
            lines.push((line, lh));
        }
    } else {
        let mut line: Vec<(W, f64)> = Vec::new();
        let mut used = 0.0;
        for (c, s) in kids.iter().zip(&sizes) {
            let iw = s.1.min(width);
            if !line.is_empty()
                && (used + col + iw > width || line.len() >= max_line.max(1) as usize)
            {
                let lh = line_height(&line);
                lines.push((std::mem::take(&mut line), lh));
                used = 0.0;
            }
            used += if line.is_empty() { iw } else { col + iw };
            line.push((*c, iw));
        }
        if !line.is_empty() {
            let lh = line_height(&line);
            lines.push((line, lh));
        }
    }
    lines
}

/// Size of a scrolled window's content for a visible area of `visible`:
/// as wide as the area (wider with horizontal scrolling, if the child
/// wants), as tall as the child wants (at least the area).
pub fn scroll_content(h: &impl Host, w: W, visible: (f64, f64)) -> (f64, f64) {
    let (hp, vp) = h.scroll_policy(w);
    let (mut dw, mut dh) = visible;
    if let Some(c) = h.children(w, false).first() {
        if hp != POLICY_NEVER {
            dw = dw.max(outer_width(h, *c).1);
        }
        let need = outer_height(h, *c, dw).1;
        if vp != POLICY_NEVER {
            dh = dh.max(need);
        }
    }
    (dw, dh)
}

/// Size of the first pane of a paned `total` long (divider `divider`),
/// like GtkPaned: `initial` (position, or the first child's natural size)
/// the first time, then the current size `cur`; with `resize_start` the
/// first pane takes the change of the total (from `old_total`).
pub fn paned_first(
    initial: Option<f64>,
    resize_start: bool,
    cur: f64,
    total: f64,
    old_total: f64,
    divider: f64,
) -> f64 {
    let first = match initial {
        Some(p) => p,
        None if resize_start => cur + (total - old_total),
        None => cur,
    };
    first.clamp(0.0, (total - divider).max(0.0))
}

/// Natural size of `w` (with margins) at its natural width, capped.
pub fn natural_size(h: &impl Host, w: W, max_w: f64) -> (f64, f64) {
    let ow = outer_width(h, w).1.min(max_w);
    (ow, outer_height(h, w, ow).1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A test tree: leaves have fixed sizes, or wrap like text (an area of
    /// `text` px², at most `nat` wide, `line` px per line).
    #[derive(Default, Clone)]
    struct Node {
        kind: Kind,
        p: Props,
        kids: Vec<usize>,
        hidden: bool,
        min: (f64, f64),
        nat: (f64, f64),
        text: Option<f64>,
        frame: Option<Rect>,
    }

    #[derive(Default)]
    struct Tree(RefCell<Vec<Node>>);

    fn id(w: W) -> usize {
        w.0 as usize - 1
    }

    impl Tree {
        fn add(&self, n: Node) -> W {
            let mut v = self.0.borrow_mut();
            v.push(n);
            W(v.len() as *mut _)
        }
        fn leaf(&self, min: (f64, f64), nat: (f64, f64)) -> W {
            self.add(Node {
                min,
                nat,
                ..Default::default()
            })
        }
        fn container(&self, kind: Kind, kids: &[W]) -> W {
            self.add(Node {
                kind,
                kids: kids.iter().map(|k| id(*k)).collect(),
                ..Default::default()
            })
        }
        fn props(&self, w: W, f: impl FnOnce(&mut Props)) {
            f(&mut self.0.borrow_mut()[id(w)].p)
        }
        fn frame(&self, w: W) -> Rect {
            self.0.borrow()[id(w)].frame.expect("placed")
        }
        /// Place `w` as a root of size (w, h).
        fn run(&self, root: W, w: f64, h: f64) {
            place(
                self,
                root,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w,
                    h,
                },
            );
        }
    }

    impl Host for Tree {
        fn kind(&self, w: W) -> Kind {
            self.0.borrow()[id(w)].kind
        }
        fn props(&self, w: W) -> Props {
            self.0.borrow()[id(w)].p
        }
        fn children(&self, w: W, all: bool) -> Vec<W> {
            let v = self.0.borrow();
            v[id(w)]
                .kids
                .iter()
                .filter(|k| all || !v[**k].hidden)
                .map(|k| W((k + 1) as *mut _))
                .collect()
        }
        fn scroll_policy(&self, _: W) -> (i32, i32) {
            (POLICY_NEVER, super::super::POLICY_AUTOMATIC)
        }
        fn leaf_width(&self, w: W) -> (f64, f64) {
            let n = &self.0.borrow()[id(w)];
            (n.min.0, n.nat.0)
        }
        fn leaf_height(&self, w: W, width: f64) -> (f64, f64) {
            let n = &self.0.borrow()[id(w)];
            match n.text {
                Some(area) => {
                    let lines = (area / n.nat.1 / width.max(1.0)).ceil().max(1.0);
                    (lines * n.nat.1, lines * n.nat.1)
                }
                None => (n.min.1, n.nat.1),
            }
        }
        fn centre_vertically(&self, w: W) -> bool {
            self.0.borrow()[id(w)].text.is_some()
        }
        fn size(&self, w: W) -> (f64, f64) {
            let r = self.frame(w);
            (r.w, r.h)
        }
        fn set_frame(&self, w: W, r: Rect) {
            self.0.borrow_mut()[id(w)].frame = Some(r);
        }
        fn layout_native(&self, w: W) {
            let (vw, vh) = self.size(w);
            let (dw, dh) = scroll_content(self, w, (vw, vh));
            for c in self.children(w, false) {
                place(
                    self,
                    c,
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        w: dw,
                        h: dh,
                    },
                );
            }
        }
    }

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn hbox_gives_minimum_then_natural_then_expand() {
        let t = Tree::default();
        let a = t.leaf((10.0, 10.0), (50.0, 10.0));
        let b = t.leaf((20.0, 10.0), (30.0, 10.0));
        let c = t.leaf((10.0, 10.0), (10.0, 10.0));
        let row = t.container(
            Kind::Box {
                vertical: false,
                spacing: 5.0,
            },
            &[a, b, c],
        );
        assert_eq!(width(&t, row), (50.0, 100.0));
        // Short of natural: the smaller gap (b: 10) is filled first, the
        // rest is shared.
        t.run(row, 70.0, 10.0);
        assert_eq!(t.frame(a), r(0.0, 0.0, 20.0, 10.0));
        assert_eq!(t.frame(b), r(25.0, 0.0, 30.0, 10.0));
        assert_eq!(t.frame(c), r(60.0, 0.0, 10.0, 10.0));
        // Beyond natural: extra space goes to the child that expands.
        t.props(b, |p| p.hexpand = Some(true));
        t.run(row, 150.0, 10.0);
        assert_eq!(t.frame(a).w, 50.0);
        assert_eq!(t.frame(b).w, 80.0);
        assert_eq!(t.frame(c), r(140.0, 0.0, 10.0, 10.0));
    }

    #[test]
    fn expand_propagates_from_children() {
        let t = Tree::default();
        let a = t.leaf((10.0, 10.0), (10.0, 10.0));
        let inner = t.container(
            Kind::Box {
                vertical: true,
                spacing: 0.0,
            },
            &[a],
        );
        let b = t.leaf((10.0, 10.0), (10.0, 10.0));
        let row = t.container(
            Kind::Box {
                vertical: false,
                spacing: 0.0,
            },
            &[inner, b],
        );
        assert!(!expands(&t, row, true));
        t.props(a, |p| p.hexpand = Some(true));
        assert!(expands(&t, inner, true) && expands(&t, row, true));
        t.run(row, 100.0, 10.0);
        assert_eq!(t.frame(inner).w, 90.0);
        // An explicit false on the container stops it.
        t.props(inner, |p| p.hexpand = Some(false));
        assert!(!expands(&t, row, true));
    }

    #[test]
    fn hidden_children_take_no_space() {
        let t = Tree::default();
        let a = t.leaf((10.0, 10.0), (10.0, 10.0));
        let b = t.leaf((10.0, 10.0), (10.0, 10.0));
        let col = t.container(
            Kind::Box {
                vertical: true,
                spacing: 6.0,
            },
            &[a, b],
        );
        assert_eq!(height(&t, col, 10.0), (26.0, 26.0));
        t.0.borrow_mut()[id(a)].hidden = true;
        assert_eq!(height(&t, col, 10.0), (10.0, 10.0));
    }

    #[test]
    fn margins_alignment_and_padding() {
        let t = Tree::default();
        let a = t.leaf((10.0, 10.0), (40.0, 20.0));
        t.props(a, |p| {
            p.margin = [1.0, 2.0, 3.0, 4.0];
            p.halign = Align::End;
            p.valign = Align::Center;
        });
        let bin = t.container(Kind::Bin, &[a]);
        t.props(bin, |p| p.pad = [10.0; 4]);
        assert_eq!(width(&t, bin), (36.0, 66.0));
        assert_eq!(height(&t, bin, 66.0), (34.0, 44.0));
        t.run(bin, 120.0, 100.0);
        // Slot 100×80 at (10,10); minus margins 94×76 at (14,11).
        assert_eq!(t.frame(a), r(68.0, 39.0, 40.0, 20.0));
    }

    #[test]
    fn size_request_raises_minimum_and_natural() {
        let t = Tree::default();
        let a = t.leaf((10.0, 10.0), (20.0, 10.0));
        t.props(a, |p| p.req = (30.0, -1.0));
        assert_eq!(width(&t, a), (30.0, 30.0));
        assert_eq!(height(&t, a, 30.0), (10.0, 10.0));
    }

    #[test]
    fn wrapped_text_is_measured_at_its_width() {
        let t = Tree::default();
        let label = t.add(Node {
            min: (50.0, 20.0),
            nat: (300.0, 20.0),
            text: Some(300.0 * 20.0),
            ..Default::default()
        });
        let col = t.container(
            Kind::Box {
                vertical: true,
                spacing: 0.0,
            },
            &[label],
        );
        assert_eq!(height(&t, col, 300.0), (20.0, 20.0));
        assert_eq!(height(&t, col, 100.0), (60.0, 60.0));
        // A box gives it its natural height...
        t.run(col, 150.0, 100.0);
        assert_eq!(t.frame(label), r(0.0, 0.0, 150.0, 40.0));
        // ...and in a taller slot it stays centred at that height.
        let bin = t.container(Kind::Bin, &[label]);
        t.run(bin, 150.0, 100.0);
        assert_eq!(t.frame(label), r(0.0, 30.0, 150.0, 40.0));
    }

    #[test]
    fn homogeneous_flow_fits_columns() {
        let t = Tree::default();
        let kids: Vec<W> = (0..5).map(|_| t.leaf((20.0, 10.0), (40.0, 10.0))).collect();
        let flow = t.container(
            Kind::Flow {
                homogeneous: true,
                col: 10.0,
                row: 4.0,
                min_line: 1,
                max_line: 10,
            },
            &kids,
        );
        // 110 px: (110 + 10) / (40 + 10) = 2 columns of 50.
        assert_eq!(height(&t, flow, 110.0), (38.0, 38.0));
        t.run(flow, 110.0, 38.0);
        assert_eq!(t.frame(kids[1]), r(60.0, 0.0, 50.0, 10.0));
        assert_eq!(t.frame(kids[4]), r(0.0, 28.0, 50.0, 10.0));
        // Wide enough for more columns than children: still as many as fit.
        t.run(flow, 500.0, 10.0);
        assert_eq!(t.frame(kids[0]).w, (500.0 - 90.0) / 10.0);
    }

    #[test]
    fn wrapping_flow_breaks_lines() {
        let t = Tree::default();
        let a = t.leaf((10.0, 10.0), (60.0, 10.0));
        let b = t.leaf((10.0, 12.0), (50.0, 12.0));
        let c = t.leaf((10.0, 10.0), (30.0, 10.0));
        let flow = t.container(
            Kind::Flow {
                homogeneous: false,
                col: 5.0,
                row: 2.0,
                min_line: 1,
                max_line: 10,
            },
            &[a, b, c],
        );
        // 100 px: a | b c (50 + 5 + 30), second line as tall as b.
        assert_eq!(height(&t, flow, 100.0), (24.0, 24.0));
        t.run(flow, 100.0, 24.0);
        assert_eq!(t.frame(b), r(0.0, 12.0, 50.0, 12.0));
        // Items fill their line's height.
        assert_eq!(t.frame(c), r(55.0, 12.0, 30.0, 12.0));
    }

    #[test]
    fn clamp_caps_and_centres() {
        let t = Tree::default();
        let a = t.leaf((10.0, 10.0), (500.0, 10.0));
        let clamp = t.container(Kind::Clamp(200.0), &[a]);
        assert_eq!(width(&t, clamp), (10.0, 200.0));
        t.run(clamp, 400.0, 10.0);
        assert_eq!(t.frame(a), r(100.0, 0.0, 200.0, 10.0));
    }

    #[test]
    fn scroll_content_follows_policy() {
        let t = Tree::default();
        let a = t.leaf((10.0, 300.0), (80.0, 300.0));
        let s = t.container(Kind::Scroll, &[a]);
        // Vertical scrolling: wants no height of its own, content is taller.
        assert_eq!(height(&t, s, 100.0), (0.0, 0.0));
        assert_eq!(width(&t, s), (10.0, 10.0));
        assert_eq!(scroll_content(&t, s, (100.0, 120.0)), (100.0, 300.0));
        assert_eq!(scroll_content(&t, s, (100.0, 400.0)), (100.0, 400.0));
    }

    #[test]
    fn paned_first_pane() {
        // First time: the initial position, kept inside the paned.
        assert_eq!(paned_first(Some(120.0), false, 0.0, 400.0, 0.0, 1.0), 120.0);
        assert_eq!(paned_first(Some(500.0), false, 0.0, 400.0, 0.0, 1.0), 399.0);
        // Afterwards the start pane keeps its size, or takes the change.
        assert_eq!(paned_first(None, false, 120.0, 500.0, 400.0, 1.0), 120.0);
        assert_eq!(paned_first(None, true, 120.0, 500.0, 400.0, 1.0), 220.0);
        assert_eq!(paned_first(None, true, 120.0, 200.0, 400.0, 1.0), 0.0);
    }

    #[test]
    fn natural_size_caps_width_and_rewraps() {
        let t = Tree::default();
        let label = t.add(Node {
            min: (50.0, 20.0),
            nat: (600.0, 20.0),
            text: Some(600.0 * 20.0),
            ..Default::default()
        });
        assert_eq!(natural_size(&t, label, 1000.0), (600.0, 20.0));
        assert_eq!(natural_size(&t, label, 300.0), (300.0, 40.0));
    }
}
