//! AppKit side of the shared GTK-style layout (`tk/layout.rs`): native
//! control sizes, frames, scroll views, split views, window relayout.
//!
//! Every tk container is a flipped `TkView` whose kind (in the registry)
//! says how to place its children.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, Message};
use objc2_app_kit::{
    NSApplication, NSControl, NSImageView, NSProgressIndicator, NSScrollView, NSSlider,
    NSSplitView, NSTextField, NSView,
};
use objc2_foundation::NSObjectProtocol;
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::super::layout::{self as shared, Host, Rect};
use super::super::{POLICY_NEVER, W};
use super::classes::TkView;
use super::reg::{self, Kind};
use super::{is_kind, view};

thread_local! {
    static PLACING: Cell<u32> = const { Cell::new(0) };
    static QUEUED: Cell<bool> = const { Cell::new(false) };
}

/// The AppKit layout host.
struct Mac;

impl Host for Mac {
    fn kind(&self, w: W) -> Kind {
        reg::kind(w)
    }

    fn props(&self, w: W) -> shared::Props {
        reg::props(w)
    }

    fn children(&self, w: W, all: bool) -> Vec<W> {
        children(w, all)
    }

    fn scroll_policy(&self, w: W) -> (i32, i32) {
        scroll_policy(w)
    }

    fn leaf_width(&self, w: W) -> (f64, f64) {
        leaf_width(w)
    }

    fn leaf_height(&self, w: W, width: f64) -> (f64, f64) {
        leaf_height(w, width)
    }

    /// NSTextField draws its text at the top of a taller frame.
    fn centre_vertically(&self, w: W) -> bool {
        view(w)
            .downcast_ref::<NSTextField>()
            .is_some_and(|t| !t.isEditable())
    }

    fn size(&self, w: W) -> (f64, f64) {
        let b = view(w).bounds().size;
        (b.width, b.height)
    }

    fn set_frame(&self, w: W, r: Rect) {
        set_frame(
            w,
            NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.w, r.h)),
        );
    }

    fn layout_native(&self, w: W) {
        match reg::kind(w) {
            Kind::Scroll => layout_scroll(w),
            // The split view's delegate sized the panes (`paned_resize`).
            _ => {
                for c in children(w, false) {
                    let f = view(c).frame();
                    place(c, f.origin.x, f.origin.y, f.size.width, f.size.height);
                }
            }
        }
    }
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

/// Average character width of a text field's font.
fn char_width(t: &NSTextField) -> f64 {
    t.font().map_or(13.0, |f| f.pointSize()) * 0.55
}

/// Minimum and natural height for `width` (without margins).
pub fn height(w: W, width: f64) -> (f64, f64) {
    shared::height(&Mac, w, width)
}

/// Put `w` into the slot (x, y, width, height) of its parent: margins,
/// alignment, then its own children.
pub fn place(w: W, x: f64, y: f64, sw: f64, sh: f64) {
    shared::place(&Mac, w, Rect { x, y, w: sw, h: sh })
}

/// Lay out the children of `w` in its current bounds.
pub fn layout_children(w: W) {
    shared::layout_children(&Mac, w)
}

/// Natural size of `w` (with margins) at its natural width, capped.
pub fn natural_size(w: W, max_w: f64) -> NSSize {
    let (nw, nh) = shared::natural_size(&Mac, w, max_w);
    NSSize::new(nw, nh)
}

/// Set a frame without our frame-change hook laying it out again.
fn set_frame(w: W, r: NSRect) {
    PLACING.with(|c| c.set(c.get() + 1));
    view(w).setFrame(r);
    PLACING.with(|c| c.set(c.get() - 1));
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

/// Scrolled window: the NSScrollView fills the view, the document view
/// gets the size the shared layout asks for.
fn layout_scroll(w: W) {
    let sv = reg::part(w, 0);
    let doc = reg::part(w, 1);
    if sv.is_null() || doc.is_null() {
        return;
    }
    set_frame(sv, view(w).bounds());
    let scroll = view(sv)
        .downcast_ref::<NSScrollView>()
        .expect("scroll view");
    let vis = scroll.contentSize();
    let (dw, dh) = shared::scroll_content(&Mac, w, (vis.width, vis.height));
    set_frame(doc, NSRect::new(NSPoint::ZERO, NSSize::new(dw, dh)));
    for c in children(w, false) {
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
    let (aw, bw) = (
        W(Retained::as_ptr(&a) as *mut _),
        W(Retained::as_ptr(&b) as *mut _),
    );
    let size = split.bounds().size;
    let d = split.dividerThickness();
    let along = |s: NSSize| if vertical { s.height } else { s.width };
    let total = along(size);
    let applied = reg::get(w, |e| e.applied).unwrap_or(false);
    let initial = (!applied).then(|| {
        reg::with(w, |e| e.applied = total > 0.0);
        if pos >= 0.0 {
            pos
        } else if vertical {
            shared::outer_height(&Mac, aw, size.width).1
        } else {
            shared::outer_width(&Mac, aw).1
        }
    });
    let first = shared::paned_first(
        initial,
        resize_start,
        along(a.frame().size),
        total,
        along(old),
        d,
    );
    let second = (total - d - first).max(0.0);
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
    set_frame(w, NSRect::new(NSPoint::new(x, y), NSSize::new(fw, fh)));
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
