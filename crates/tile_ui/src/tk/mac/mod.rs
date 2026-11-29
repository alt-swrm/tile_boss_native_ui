//! AppKit backend of the widget layer (macOS).
//!
//! Containers are flipped `TkView`s laid out by `layout.rs` with GTK box
//! semantics; leaves are native controls (NSButton, NSTextField, NSSlider,
//! NSPopUpButton...). Per-widget data lives in `reg.rs`, keyed by address.
//! Adwaita-only looks (preferences groups, rows, toasts) are drawn with
//! plain views here; their real Mac look comes later (PLAN.md, M2).

// The AppKit bindings mark some calls unsafe and others not; one style here.
#![allow(unused_unsafe)]

pub mod draw;
pub mod files;
pub mod input;
pub mod shell;
pub mod sys;

mod classes;
mod layout;
mod reg;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, ClassType, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAlert, NSAlertStyle, NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSBackingStoreType, NSButton, NSButtonType, NSColor, NSControl,
    NSControlStateValueOff, NSControlStateValueOn, NSFont, NSFontAttributeName,
    NSFontWeightRegular, NSForegroundColorAttributeName, NSImage, NSImageScaling,
    NSImageSymbolConfiguration, NSImageView, NSLineBreakMode, NSMenu, NSMenuItem, NSPopUpButton,
    NSPopover, NSPopoverBehavior, NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView,
    NSSegmentSwitchTracking, NSSegmentedControl, NSSlider, NSSplitView, NSSplitViewDividerStyle,
    NSStepper, NSSwitch, NSTextAlignment, NSTextField, NSTextView, NSView,
    NSViewBoundsDidChangeNotification, NSViewController, NSWindow, NSWindowOrderingMode,
    NSWindowStyleMask,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSAttributedStringKey, NSDictionary, NSMutableAttributedString,
    NSNotificationCenter, NSObject, NSObjectProtocol, NSPoint, NSRect, NSRectEdge, NSSize,
    NSString,
};

use super::{Align, Appearance, Menu, MenuEntry, Scheme, Segmented, W};
use super::{POLICY_AUTOMATIC, POLICY_NEVER, VERTICAL};
use classes::TkView;
use reg::Kind;

// --- Basics ---------------------------------------------------------------------

thread_local! {
    static SYNCING: Cell<u32> = const { Cell::new(0) };
    static WINDOWS: RefCell<Vec<W>> = const { RefCell::new(Vec::new()) };
    static MODALS: RefCell<Vec<W>> = const { RefCell::new(Vec::new()) };
    static POPOVERS: RefCell<Vec<(W, Retained<NSPopover>, W)>> = const { RefCell::new(Vec::new()) };
}

/// Run `f` without firing value callbacks (refreshing widgets from state).
pub fn quietly<R>(f: impl FnOnce() -> R) -> R {
    SYNCING.with(|s| s.set(s.get() + 1));
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            SYNCING.with(|s| s.set(s.get() - 1));
        }
    }
    let _g = Guard;
    f()
}

pub(crate) fn syncing() -> bool {
    SYNCING.with(|s| s.get() > 0)
}

fn mtm() -> MainThreadMarker {
    MainThreadMarker::new().expect("tk: not on the main thread")
}

/// The NSView behind a handle (tk widgets are views, windows aside).
pub(crate) fn view(w: W) -> &'static NSView {
    assert!(!w.is_null(), "tk: null widget");
    // SAFETY: tk handles are views kept alive by the registry / their parent.
    unsafe { &*(w.0 as *const NSView) }
}

fn obj(w: W) -> &'static NSObject {
    // SAFETY: as in `view`; tk objects are NSObjects.
    unsafe { &*(w.0 as *const NSObject) }
}

fn is_a<T: ClassType>(w: W) -> bool {
    !w.is_null() && obj(w).isKindOfClass(T::class())
}

pub(crate) fn is_kind<T: ClassType>(v: &NSView) -> bool {
    v.isKindOfClass(T::class())
}

fn cast<T: ClassType>(w: W) -> Option<&'static T> {
    // SAFETY: class checked.
    is_a::<T>(w).then(|| unsafe { &*(w.0 as *const T) })
}

fn window_of(w: W) -> Option<Retained<NSWindow>> {
    if w.is_null() {
        return None;
    }
    if let Some(win) = cast::<NSWindow>(w) {
        return Some(win.retain());
    }
    view(w).window()
}

fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

fn tkview(kind: Kind) -> W {
    reg::own(TkView::new(mtm()), kind)
}

fn target() -> Retained<AnyObject> {
    let t = classes::target();
    Retained::into_super(Retained::into_super(t))
}

fn wp<T: ?Sized>(r: &T) -> W {
    W(r as *const T as *const () as *mut _)
}

fn changed() {
    layout::queue();
}

// --- Common widget setters ----------------------------------------------------

impl W {
    pub fn hexpand(self, v: bool) -> W {
        reg::with(self, |e| e.p.hexpand = Some(v));
        changed();
        self
    }

    pub fn vexpand(self, v: bool) -> W {
        reg::with(self, |e| e.p.vexpand = Some(v));
        changed();
        self
    }

    pub fn expand(self) -> W {
        self.hexpand(true).vexpand(true)
    }

    pub fn halign(self, a: Align) -> W {
        reg::with(self, |e| e.p.halign = a);
        changed();
        self
    }

    pub fn valign(self, a: Align) -> W {
        reg::with(self, |e| e.p.valign = a);
        changed();
        self
    }

    /// Margins: top, end, bottom, start.
    pub fn margins(self, t: i32, r: i32, b: i32, l: i32) -> W {
        reg::with(self, |e| {
            e.p.margin = [t as f64, r as f64, b as f64, l as f64]
        });
        changed();
        self
    }

    pub fn margin(self, m: i32) -> W {
        self.margins(m, m, m, m)
    }

    pub fn size(self, w: i32, h: i32) -> W {
        reg::with(self, |e| e.p.req = (w as f64, h as f64));
        changed();
        self
    }

    pub fn class(self, c: &str) -> W {
        add_class(self, c);
        self
    }

    pub fn tooltip(self, t: &str) -> W {
        if !is_a::<NSWindow>(self) {
            view(self).setToolTip(Some(&ns(t)));
        }
        self
    }

    pub fn visible(self, v: bool) -> W {
        if let Some(win) = cast::<NSWindow>(self) {
            if v {
                win.orderFront(None);
            } else {
                win.orderOut(None);
            }
            return self;
        }
        if view(self).isHidden() == v {
            view(self).setHidden(!v);
            changed();
        }
        self
    }

    pub fn sensitive(self, v: bool) -> W {
        reg::with(self, |e| e.p.sensitive = v);
        apply_sensitive(self);
        self
    }

    pub fn name(self, n: &str) -> W {
        reg::with(self, |e| e.name = n.to_string());
        self
    }

    pub fn redraw(self) {
        if !is_a::<NSWindow>(self) {
            view(self).setNeedsDisplay(true);
        }
    }

    pub fn width(self) -> i32 {
        if let Some(win) = cast::<NSWindow>(self) {
            return win.contentLayoutRect().size.width as i32;
        }
        view(self).frame().size.width as i32
    }

    pub fn height(self) -> i32 {
        if let Some(win) = cast::<NSWindow>(self) {
            return win.contentLayoutRect().size.height as i32;
        }
        view(self).frame().size.height as i32
    }

    pub fn focus(self) {
        let target = focus_target(self);
        if let Some(win) = window_of(target) {
            win.makeFirstResponder(Some(view(target)));
        }
    }

    pub fn is_visible(self) -> bool {
        if let Some(win) = cast::<NSWindow>(self) {
            return win.isVisible();
        }
        !view(self).isHidden()
    }

    /// Append `child` (box, list, flow box, group, row suffix, bin...).
    #[allow(clippy::should_implement_trait)]
    pub fn add(self, child: W) -> W {
        add(self, child);
        self
    }

    /// Append several children.
    pub fn with(self, children: &[W]) -> W {
        for c in children {
            add(self, *c);
        }
        self
    }
}

/// The text field inside a spin button (for focus checks).
fn focus_target(w: W) -> W {
    let f = reg::part(w, 0);
    if !f.is_null() && is_a::<NSTextField>(f) {
        f
    } else {
        w
    }
}

/// Enable / disable controls below `w` (GTK sensitivity is inherited).
fn apply_sensitive(w: W) {
    fn walk(v: &NSView, on: bool) {
        let w = wp(v);
        let mine = reg::get(w, |e| e.p.sensitive).unwrap_or(true);
        let on = on && mine;
        if let Some(c) = v.downcast_ref::<NSControl>() {
            c.setEnabled(on);
        }
        if let Some(t) = v.downcast_ref::<NSTextField>()
            && !t.isEditable()
        {
            let c = if on {
                label_color(w)
            } else {
                NSColor::disabledControlTextColor()
            };
            t.setTextColor(Some(&c));
        }
        for c in v.subviews().iter() {
            walk(&c, on);
        }
    }
    if is_a::<NSWindow>(w) {
        return;
    }
    let v = view(w);
    let mut on = true;
    let mut p = unsafe { v.superview() };
    while let Some(s) = p {
        on &= reg::get(wp(&*s), |e| e.p.sensitive).unwrap_or(true);
        p = unsafe { s.superview() };
    }
    walk(v, on);
}

pub fn add_class(w: W, c: &str) {
    reg::with(w, |e| {
        if !e.classes.iter().any(|x| x == c) {
            e.classes.push(c.to_string())
        }
    });
    restyle(w);
}

pub fn remove_class(w: W, c: &str) {
    reg::with(w, |e| e.classes.retain(|x| x != c));
    restyle(w);
}

pub fn set_class(w: W, c: &str, on: bool) {
    if on {
        add_class(w, c)
    } else {
        remove_class(w, c)
    }
}

/// Font size and weight for a label's style classes.
fn label_font(w: W) -> Retained<NSFont> {
    let has = |c: &str| reg::has_class(w, c);
    let size = if has("title-1") {
        26.0
    } else if has("title-2") {
        20.0
    } else if has("title-3") {
        17.0
    } else if has("caption") || has("subtitle") || has("pill") {
        11.0
    } else {
        13.0
    };
    let bold = has("heading") || has("title") || has("title-1") || has("title-2") || has("title-3");
    if has("numeric") {
        return NSFont::monospacedDigitSystemFontOfSize_weight(size, unsafe {
            NSFontWeightRegular
        });
    }
    if has("monospace") {
        return NSFont::monospacedSystemFontOfSize_weight(size, unsafe { NSFontWeightRegular });
    }
    if bold {
        NSFont::boldSystemFontOfSize(size)
    } else {
        NSFont::systemFontOfSize(size)
    }
}

fn label_color(w: W) -> Retained<NSColor> {
    let has = |c: &str| reg::has_class(w, c);
    if has("error") || has("badge-error") {
        NSColor::systemRedColor()
    } else if has("warning") {
        NSColor::systemOrangeColor()
    } else if has("badge-ok") {
        NSColor::systemGreenColor()
    } else if has("dim-label") {
        NSColor::secondaryLabelColor()
    } else {
        NSColor::labelColor()
    }
}

/// Apply the look of the style classes a widget has.
fn restyle(w: W) {
    if is_a::<NSWindow>(w) {
        return;
    }
    let v = view(w);
    if let Some(t) = v.downcast_ref::<NSTextField>() {
        t.setFont(Some(&label_font(w)));
        if !t.isEditable() {
            t.setTextColor(Some(&label_color(w)));
        }
        changed();
    } else if let Some(b) = v.downcast_ref::<NSButton>() {
        if reg::has_class(w, "suggested-action") {
            b.setBezelColor(Some(&NSColor::controlAccentColor()));
        } else if reg::has_class(w, "destructive-action") {
            b.setHasDestructiveAction(true);
            b.setBezelColor(Some(&NSColor::systemRedColor()));
        }
        if reg::has_class(w, "flat") {
            b.setBordered(false);
        }
    } else if let Some(i) = v.downcast_ref::<NSImageView>()
        && reg::has_class(w, "dim-label")
    {
        i.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    }
    v.setNeedsDisplay(true);
}

// --- Containers ---------------------------------------------------------------

pub fn vbox(spacing: i32) -> W {
    tkview(Kind::Box {
        vertical: true,
        spacing: spacing as f64,
    })
}

pub fn hbox(spacing: i32) -> W {
    tkview(Kind::Box {
        vertical: false,
        spacing: spacing as f64,
    })
}

/// Buttons joined into one control.
pub fn linked() -> W {
    hbox(0).class("linked")
}

/// Append `child` to `parent` according to the parent's kind.
pub fn add(parent: W, child: W) {
    if let Some(win) = cast::<NSWindow>(parent) {
        win.setContentView(Some(view(child)));
        changed();
        return;
    }
    let target = reg::get(parent, |e| e.add_to)
        .flatten()
        .map_or(parent, |p| W(p as *mut _));
    match reg::kind(target) {
        Kind::Button => set_button_child(target, child),
        Kind::Scroll => {
            let doc = reg::part(target, 1);
            for c in layout::children(target, true) {
                reg::destroy_tree(c);
            }
            view(doc).addSubview(view(child));
        }
        _ => view(target).addSubview(view(child)),
    }
    apply_sensitive(child);
    changed();
}

/// Remove every child of a box / list / flow box / group.
pub fn clear(container: W) {
    let target = reg::get(container, |e| e.add_to)
        .flatten()
        .map_or(container, |p| W(p as *mut _));
    for c in layout::children(target, true) {
        reg::destroy_tree(c);
    }
    changed();
}

/// Remove one child from a box.
pub fn remove(_parent: W, child: W) {
    reg::destroy_tree(child);
    changed();
}

pub fn scrolled(child: W) -> W {
    let outer = tkview(Kind::Scroll);
    let sv = NSScrollView::new(mtm());
    sv.setHasVerticalScroller(true);
    sv.setHasHorizontalScroller(false);
    sv.setAutohidesScrollers(true);
    sv.setDrawsBackground(false);
    let doc = TkView::new(mtm());
    sv.setDocumentView(Some(&doc));
    view(outer).addSubview(&sv);
    let docw = wp(&*doc);
    let svw = wp(&*sv);
    reg::with(outer, |e| {
        e.parts = vec![svw.0 as usize, docw.0 as usize];
        e.num[0] = POLICY_NEVER as f64;
        e.num[1] = POLICY_AUTOMATIC as f64;
    });
    reg::with(docw, |e| e.kind = Kind::Bin);
    // The scroll view and document view live as long as `outer` holds them.
    drop(doc);
    drop(sv);
    add(outer, child);
    outer
}

pub fn scroll_policy(s: W, h: i32, v: i32) {
    reg::with(s, |e| {
        e.num[0] = h as f64;
        e.num[1] = v as f64;
    });
    if let Some(sv) = cast::<NSScrollView>(reg::part(s, 0)) {
        sv.setHasHorizontalScroller(h != POLICY_NEVER);
        sv.setHasVerticalScroller(v != POLICY_NEVER);
    }
    changed();
}

/// Paned with both children; `pos` = start child size in px (<0: default).
pub fn paned(orientation: i32, start: W, end: W, pos: i32, resize_start: bool) -> W {
    let s = NSSplitView::new(mtm());
    let vertical = orientation == VERTICAL;
    s.setVertical(!vertical);
    s.setDividerStyle(NSSplitViewDividerStyle::Thin);
    s.setDelegate(Some(ProtocolObject::from_ref(&*classes::target())));
    let w = reg::own(
        s,
        Kind::Paned {
            vertical,
            pos: pos as f64,
            resize_start,
        },
    );
    view(w).addSubview(view(start));
    view(w).addSubview(view(end));
    w
}

pub fn frame(child: W) -> W {
    let f = tkview(Kind::Bin).class("frame");
    reg::with(f, |e| e.p.pad = [1.0; 4]);
    add(f, child);
    f
}

pub fn revealer(child: W, _slide_up: bool) -> W {
    let r = tkview(Kind::Bin);
    add(r, child);
    view(r).setHidden(true);
    r
}

pub fn reveal(r: W, v: bool) {
    r.visible(v);
}

pub fn overlay(child: W) -> W {
    let o = tkview(Kind::Overlay);
    add(o, child);
    o
}

pub fn separator(orientation: i32) -> W {
    tkview(Kind::Separator {
        vertical: orientation == VERTICAL,
    })
}

/// A box with a fixed child size: empty space.
pub fn spacer() -> W {
    hbox(0).hexpand(true)
}

/// Limits the width of its child.
pub fn clamp(child: W, max: i32) -> W {
    let c = tkview(Kind::Clamp(max as f64));
    add(c, child);
    c
}

// --- Lists ---------------------------------------------------------------------

/// A boxed list (rounded card).
pub fn list() -> W {
    tkview(Kind::List).class("boxed-list")
}

/// A selectable list (sidebar style).
pub fn nav_list(on_select: impl Fn(usize) + 'static) -> W {
    let l = tkview(Kind::List).class("navigation-sidebar");
    reg::with(l, |e| e.on_select = Some(Rc::new(on_select)));
    l
}

pub fn list_select(l: W, i: Option<usize>) {
    for (j, r) in layout::children(l, true).into_iter().enumerate() {
        reg::with(r, |e| e.selected = Some(j) == i);
        r.redraw();
    }
}

/// A plain list row holding `child`.
pub fn list_row(child: W) -> W {
    let r = tkview(Kind::Bin).class("row");
    add(r, child);
    r
}

pub fn row_activatable(_row: W, _v: bool) {}

/// A titled group of rows (heading + boxed list).
pub fn group(title: &str, description: &str) -> W {
    let b = vbox(6);
    if !title.is_empty() {
        add(
            b,
            label(title)
                .class("heading")
                .xalign(0.0)
                .margins(0, 0, 0, 2),
        );
    }
    if !description.is_empty() {
        add(b, label(description).class("dim-label").xalign(0.0).wrap());
    }
    let l = list();
    add(b, l);
    reg::with(b, |e| e.add_to = Some(l.0 as usize));
    b
}

/// Remove every row of a group.
pub fn group_clear(g: W, _rows: &[W]) {
    clear(g);
}

/// A row with title, optional subtitle and suffix widgets (via `add`).
pub fn action_row(title: &str, subtitle: &str) -> W {
    let row = hbox(12).class("row");
    reg::with(row, |e| e.p.pad = [8.0, 12.0, 8.0, 12.0]);
    let texts = vbox(2).hexpand(true).valign(Align::Center);
    let tl = label(title).xalign(0.0).wrap();
    add(texts, tl);
    let sl = label(subtitle)
        .xalign(0.0)
        .class("dim-label")
        .class("caption")
        .wrap();
    if subtitle.is_empty() {
        sl.visible(false);
    }
    add(texts, sl);
    add(row, texts);
    let suffix = hbox(6).valign(Align::Center);
    add(row, suffix);
    reg::with(row, |e| {
        e.add_to = Some(suffix.0 as usize);
        e.parts = vec![tl.0 as usize, sl.0 as usize, texts.0 as usize];
    });
    row
}

pub fn row_set_subtitle(row: W, s: &str) {
    let l = reg::part(row, 1);
    if !l.is_null() {
        set_text(l, s);
        l.visible(!s.is_empty());
    }
}

pub fn row_set_title(row: W, s: &str) {
    let l = reg::part(row, 0);
    if !l.is_null() {
        set_text(l, s);
    }
}

/// Put a widget before the title of an action row.
pub fn row_prefix(row: W, w: W) {
    let first = view(row).subviews().firstObject();
    view(row).addSubview_positioned_relativeTo(
        view(w),
        NSWindowOrderingMode::Below,
        first.as_deref(),
    );
    changed();
}

/// Action row whose whole area activates `w` (a switch or check).
pub fn row_activates(row: W, w: W) {
    reg::with(row, |e| e.activates = w.0 as usize);
}

/// A click on an action row: toggle its switch / check box.
pub(crate) fn activate_row(row: W) -> bool {
    let w = W(reg::get(row, |e| e.activates).unwrap_or(0) as *mut _);
    if w.is_null() || !reg::props(w).sensitive {
        return false;
    }
    let on = if let Some(s) = cast::<NSSwitch>(w) {
        s.state() != NSControlStateValueOn
    } else if let Some(b) = cast::<NSButton>(w) {
        b.state() != NSControlStateValueOn
    } else {
        return false;
    };
    let v = if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    };
    if let Some(s) = cast::<NSSwitch>(w) {
        s.setState(v);
    } else if let Some(b) = cast::<NSButton>(w) {
        b.setState(v);
    }
    reg::fire(w);
    true
}

/// An action row with a switch.
pub fn switch_row(title: &str, subtitle: &str, active: bool, f: impl Fn(bool) + 'static) -> (W, W) {
    let row = action_row(title, subtitle);
    let s = switch(active, f).valign(Align::Center);
    add(row, s);
    row_activates(row, s);
    (row, s)
}

/// An action row with a spin button and an optional unit label.
pub fn spin_row(
    title: &str,
    subtitle: &str,
    range: (f64, f64, f64),
    digits: u32,
    value: f64,
    unit: &str,
    f: impl Fn(f64) + 'static,
) -> (W, W) {
    let row = action_row(title, subtitle);
    let s = spin(range.0, range.1, range.2, digits, value, f).valign(Align::Center);
    add(row, s);
    if !unit.is_empty() {
        add(row, label(unit).class("dim-label"));
    }
    (row, s)
}

/// An action row with a drop-down.
pub fn combo_row(
    title: &str,
    subtitle: &str,
    items: &[&str],
    selected: usize,
    f: impl Fn(usize) + 'static,
) -> (W, W) {
    let row = action_row(title, subtitle);
    let d = dropdown(items, selected, f).valign(Align::Center);
    add(row, d);
    (row, d)
}

/// A collapsible row — a plain action row for now.
// TODO(M2): disclosure row with nested rows.
pub fn expander_row(title: &str, subtitle: &str, _expanded: bool) -> W {
    action_row(title, subtitle)
}

/// Add a nested row to an expander row.
pub fn expander_add(_exp: W, _row: W) {}

/// A widget in the header of an expander row.
pub fn expander_suffix(exp: W, w: W) {
    add(exp, w);
}

pub fn flow() -> W {
    tkview(Kind::Flow {
        homogeneous: true,
        col: 8.0,
        row: 8.0,
        min_line: 1,
        max_line: 64,
    })
}

// --- Simple widgets -------------------------------------------------------------

pub fn label(text: &str) -> W {
    let t = NSTextField::labelWithString(&ns(text), mtm());
    t.setAlignment(NSTextAlignment::Center);
    t.setLineBreakMode(NSLineBreakMode::ByClipping);
    let w = reg::own(t, Kind::Leaf);
    restyle(w);
    w
}

pub fn markup(m: &str) -> W {
    let l = label("");
    set_markup(l, m);
    l
}

pub fn set_text(l: W, text: &str) {
    if let Some(t) = cast::<NSTextField>(l)
        && t.stringValue().to_string() != text
    {
        t.setStringValue(&ns(text));
        changed();
    }
}

pub fn set_markup(l: W, m: &str) {
    if let Some(t) = cast::<NSTextField>(l) {
        let font = label_font(l);
        let s = attributed(m, &font, &label_color(l));
        let align = t.alignment();
        t.setAttributedStringValue(&s);
        t.setAlignment(align);
        changed();
    }
}

/// Pango markup subset (b, i, small, big, tt, span foreground / weight /
/// size) as an attributed string.
fn attributed(m: &str, base: &NSFont, color: &NSColor) -> Retained<NSAttributedString> {
    #[derive(Clone)]
    struct St {
        bold: bool,
        mono: bool,
        scale: f64,
        color: Option<Retained<NSColor>>,
    }
    let out = NSMutableAttributedString::new();
    let mut stack = vec![St {
        bold: false,
        mono: false,
        scale: 1.0,
        color: None,
    }];
    let mut text = String::new();
    let flush = |text: &mut String, st: &St| {
        if text.is_empty() {
            return;
        }
        let size = base.pointSize() * st.scale;
        let font = if st.mono {
            NSFont::monospacedSystemFontOfSize_weight(size, unsafe { NSFontWeightRegular })
        } else if st.bold {
            NSFont::boldSystemFontOfSize(size)
        } else {
            NSFont::systemFontOfSize(size)
        };
        let c = st.color.clone().unwrap_or_else(|| color.retain());
        let keys: [&NSAttributedStringKey; 2] =
            unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
        let vals: [Retained<AnyObject>; 2] = [font.into(), c.into()];
        let dict = NSDictionary::from_retained_objects(&keys, &vals);
        let part = unsafe {
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &ns(text),
                Some(&dict),
            )
        };
        out.appendAttributedString(&part);
        text.clear();
    };
    let mut chars = m.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' => {
                let mut tag = String::new();
                for t in chars.by_ref() {
                    if t == '>' {
                        break;
                    }
                    tag.push(t);
                }
                flush(&mut text, stack.last().expect("style"));
                if tag.starts_with('/') {
                    if stack.len() > 1 {
                        stack.pop();
                    }
                    continue;
                }
                let mut st = stack.last().expect("style").clone();
                let name = tag.split_whitespace().next().unwrap_or("");
                match name {
                    "b" => st.bold = true,
                    "tt" => st.mono = true,
                    "small" => st.scale *= 0.85,
                    "big" => st.scale *= 1.2,
                    "span" => {
                        for (k, v) in attrs(&tag) {
                            match k.as_str() {
                                "foreground" | "color" | "fgcolor" => st.color = parse_color(&v),
                                "weight" if v == "bold" || v == "heavy" => st.bold = true,
                                "font_family" | "face" if v.contains("mono") => st.mono = true,
                                "size" => {
                                    st.scale *= match v.as_str() {
                                        "small" | "smaller" => 0.85,
                                        "x-small" => 0.75,
                                        "large" | "larger" => 1.2,
                                        "x-large" => 1.45,
                                        "xx-large" => 1.75,
                                        _ => 1.0,
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                stack.push(st);
            }
            '&' => {
                let mut ent = String::new();
                while let Some(&t) = chars.peek() {
                    chars.next();
                    if t == ';' {
                        break;
                    }
                    ent.push(t);
                }
                text.push(match ent.as_str() {
                    "amp" => '&',
                    "lt" => '<',
                    "gt" => '>',
                    "quot" => '"',
                    "apos" => '\'',
                    e => e
                        .strip_prefix('#')
                        .and_then(|n| n.parse::<u32>().ok())
                        .and_then(char::from_u32)
                        .unwrap_or('?'),
                });
            }
            c => text.push(c),
        }
    }
    flush(&mut text, stack.last().expect("style"));
    Retained::into_super(out)
}

/// `key="value"` pairs of a markup tag.
fn attrs(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = tag.split_once(' ').map_or("", |x| x.1);
    while let Some((k, r)) = rest.split_once('=') {
        let r = r.trim_start();
        let q = r.chars().next().unwrap_or('"');
        let r = &r[q.len_utf8()..];
        let (v, r) = r.split_once(q).unwrap_or((r, ""));
        out.push((k.trim().to_string(), v.to_string()));
        rest = r;
    }
    out
}

fn parse_color(v: &str) -> Option<Retained<NSColor>> {
    let hex = v.strip_prefix('#')?;
    let n = u32::from_str_radix(hex.get(..6)?, 16).ok()?;
    let c = super::draw::Rgba::hex(n);
    Some(NSColor::colorWithSRGBRed_green_blue_alpha(
        c.0, c.1, c.2, 1.0,
    ))
}

impl W {
    pub fn xalign(self, x: f32) -> W {
        if let Some(t) = cast::<NSTextField>(self) {
            t.setAlignment(if x < 0.25 {
                NSTextAlignment::Left
            } else if x > 0.75 {
                NSTextAlignment::Right
            } else {
                NSTextAlignment::Center
            });
        }
        self
    }

    pub fn wrap(self) -> W {
        if let Some(t) = cast::<NSTextField>(self) {
            t.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
            t.setUsesSingleLineMode(false);
            t.setMaximumNumberOfLines(0);
            if let Some(c) = t.cell() {
                c.setWraps(true);
            }
            reg::with(self, |e| e.label.wrap = true);
            changed();
        }
        self
    }

    /// Ellipsize at the end.
    pub fn ellipsize(self) -> W {
        self.truncate(NSLineBreakMode::ByTruncatingTail)
    }

    pub fn ellipsize_middle(self) -> W {
        self.truncate(NSLineBreakMode::ByTruncatingMiddle)
    }

    fn truncate(self, mode: NSLineBreakMode) -> W {
        if let Some(t) = cast::<NSTextField>(self) {
            t.setLineBreakMode(mode);
            t.setMaximumNumberOfLines(1);
            reg::with(self, |e| e.label.ellipsize = true);
            changed();
        }
        self
    }

    pub fn selectable(self) -> W {
        if let Some(t) = cast::<NSTextField>(self) {
            t.setSelectable(true);
        }
        self
    }

    pub fn width_chars(self, n: i32) -> W {
        reg::with(self, |e| e.label.width_chars = n);
        changed();
        self
    }

    pub fn max_width_chars(self, n: i32) -> W {
        reg::with(self, |e| e.label.max_width_chars = n);
        changed();
        self
    }
}

/// GNOME symbolic icon name → SF Symbol.
fn sf_symbol(name: &str) -> &'static str {
    match name.trim_end_matches("-symbolic") {
        "tb-portrait" => "rectangle.portrait",
        "tb-landscape" => "rectangle",
        "dialog-warning" => "exclamationmark.triangle",
        "document-open" => "doc",
        "document-print" => "printer",
        "document-save" => "square.and.arrow.down",
        "document-send" => "square.and.arrow.up",
        "drive-harddisk" | "drive-harddisk-system" => "internaldrive",
        "edit-clear-all" => "xmark.circle",
        "edit-copy" => "doc.on.doc",
        "edit-redo" => "arrow.uturn.forward",
        "edit-undo" => "arrow.uturn.backward",
        "folder-download" => "arrow.down.circle",
        "folder-open" | "folder" => "folder",
        "folder-pictures" => "photo.on.rectangle",
        "go-down" => "chevron.down",
        "go-next" => "chevron.right",
        "go-previous" => "chevron.left",
        "go-up" => "chevron.up",
        "image-missing" => "photo",
        "image-x-generic" => "photo",
        "list-add" => "plus",
        "object-rotate-left" => "rotate.left",
        "object-rotate-right" => "rotate.right",
        "open-menu" => "line.3.horizontal",
        "user-desktop" => "menubar.dock.rectangle",
        "user-home" => "house",
        "user-trash" => "trash",
        "video-x-generic" => "film",
        "view-grid" => "square.grid.2x2",
        "view-more" => "ellipsis.circle",
        "view-paged" => "book",
        "view-refresh" => "arrow.clockwise",
        "view-reveal" => "eye",
        "window-close" => "xmark",
        "zoom-fit-best" => "arrow.up.left.and.arrow.down.right",
        "zoom-original" => "1.magnifyingglass",
        _ => "questionmark.square",
    }
}

fn symbol(name: &str, px: f64) -> Option<Retained<NSImage>> {
    let img =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(sf_symbol(name)), None)?;
    let cfg = NSImageSymbolConfiguration::configurationWithPointSize_weight(px * 0.8, unsafe {
        NSFontWeightRegular
    });
    Some(img.imageWithSymbolConfiguration(&cfg).unwrap_or(img))
}

pub fn icon(name: &str, px: i32) -> W {
    let v = match symbol(name, px as f64) {
        Some(img) => NSImageView::imageViewWithImage(&img, mtm()),
        None => NSImageView::new(mtm()),
    };
    v.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    let w = reg::own(v, Kind::Leaf);
    reg::with(w, |e| e.p.req = (px as f64, px as f64));
    w
}

fn own_button(b: Retained<NSButton>, f: impl Fn() + 'static) -> W {
    let w = reg::own(b, Kind::Leaf);
    reg::with(w, |e| e.action = Some(Rc::new(f)));
    w
}

pub fn button(text: &str, f: impl Fn() + 'static) -> W {
    let t = target();
    let b = unsafe {
        NSButton::buttonWithTitle_target_action(&ns(text), Some(&t), Some(sel!(fire:)), mtm())
    };
    own_button(b, f)
}

/// A suggested-action (accent) button.
pub fn primary_button(text: &str, f: impl Fn() + 'static) -> W {
    button(text, f).class("suggested-action")
}

/// A button with an icon and a label.
pub fn icon_text_button(icon_name: &str, text: &str, f: impl Fn() + 'static) -> W {
    let b = button(text, f);
    if let (Some(img), Some(nb)) = (symbol(icon_name, 16.0), cast::<NSButton>(b)) {
        nb.setImage(Some(&img));
        nb.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageLeading);
    }
    b
}

/// A flat icon button with a tooltip.
pub fn icon_button(icon_name: &str, tip: &str, f: impl Fn() + 'static) -> W {
    let t = target();
    let img = symbol(icon_name, 16.0).unwrap_or_default();
    let b = unsafe {
        NSButton::buttonWithImage_target_action(&img, Some(&t), Some(sel!(fire:)), mtm())
    };
    b.setBezelStyle(objc2_app_kit::NSBezelStyle::Toolbar);
    own_button(b, f).tooltip(tip)
}

pub fn flat(b: W) {
    add_class(b, "flat");
}

pub fn set_button_label(b: W, text: &str) {
    if let Some(nb) = cast::<NSButton>(b) {
        nb.setTitle(&ns(text));
        changed();
    }
}

fn state_of(b: W) -> bool {
    cast::<NSButton>(b).is_some_and(|b| b.state() == NSControlStateValueOn)
}

fn set_state(b: W, v: bool) {
    if let Some(nb) = cast::<NSButton>(b) {
        nb.setState(if v {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
    }
}

pub fn toggle(text: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    let t = target();
    let b = unsafe {
        NSButton::buttonWithTitle_target_action(&ns(text), Some(&t), Some(sel!(fire:)), mtm())
    };
    b.setButtonType(NSButtonType::PushOnPushOff);
    let w = reg::own(b, Kind::Leaf);
    set_state(w, active);
    reg::with(w, |e| e.action = Some(Rc::new(move || f(state_of(w)))));
    w
}

pub fn set_toggle(b: W, v: bool) {
    set_state(b, v)
}

pub fn toggle_active(b: W) -> bool {
    state_of(b)
}

pub fn check(text: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    let t = target();
    let b = unsafe {
        NSButton::checkboxWithTitle_target_action(&ns(text), Some(&t), Some(sel!(fire:)), mtm())
    };
    let w = reg::own(b, Kind::Leaf);
    set_state(w, active);
    reg::with(w, |e| e.action = Some(Rc::new(move || f(state_of(w)))));
    w
}

pub fn set_check(b: W, v: bool) {
    set_state(b, v)
}

pub fn check_active(b: W) -> bool {
    state_of(b)
}

pub fn switch(active: bool, f: impl Fn(bool) + 'static) -> W {
    let s = NSSwitch::new(mtm());
    let t = target();
    unsafe {
        s.setTarget(Some(&t));
        s.setAction(Some(sel!(fire:)));
    }
    s.setState(if active {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    let w = reg::own(s, Kind::Leaf);
    reg::with(w, |e| {
        e.action = Some(Rc::new(move || {
            f(cast::<NSSwitch>(w).is_some_and(|s| s.state() == NSControlStateValueOn))
        }))
    });
    w
}

pub fn set_switch(s: W, v: bool) {
    if let Some(sw) = cast::<NSSwitch>(s) {
        sw.setState(if v {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
    }
}

fn format_num(v: f64, digits: u32) -> String {
    format!("{v:.*}", digits as usize)
}

/// A number field with a stepper: (field, stepper) in an hbox.
pub fn spin(
    min: f64,
    max: f64,
    step: f64,
    digits: u32,
    value: f64,
    f: impl Fn(f64) + 'static,
) -> W {
    let b = hbox(2);
    let t = target();
    let field = NSTextField::textFieldWithString(&ns(&format_num(value, digits)), mtm());
    field.setAlignment(NSTextAlignment::Right);
    unsafe {
        field.setTarget(Some(&t));
        field.setAction(Some(sel!(fire:)));
    }
    let fw = reg::own(field, Kind::Leaf).width_chars(6);
    let st = NSStepper::new(mtm());
    st.setMinValue(min);
    st.setMaxValue(max);
    st.setIncrement(step);
    st.setDoubleValue(value);
    st.setValueWraps(false);
    st.setAutorepeat(true);
    unsafe {
        st.setTarget(Some(&t));
        st.setAction(Some(sel!(fire:)));
    }
    let sw = reg::own(st, Kind::Leaf);
    add(b, fw);
    add(b, sw);
    let f: Rc<dyn Fn(f64)> = Rc::new(f);
    reg::with(b, |e| {
        e.parts = vec![fw.0 as usize, sw.0 as usize];
        e.num = [value, min, max, step, digits as f64];
    });
    let f1 = f.clone();
    reg::with(fw, |e| {
        e.action = Some(Rc::new(move || {
            let text = cast::<NSTextField>(fw)
                .map(|t| t.stringValue().to_string())
                .unwrap_or_default();
            if let Ok(v) = text.trim().replace(',', ".").parse::<f64>() {
                if spin_store(b, v) {
                    f1(spin_value(b));
                }
            } else {
                spin_store(b, spin_value(b));
            }
        }))
    });
    reg::with(sw, |e| {
        e.action = Some(Rc::new(move || {
            let v = cast::<NSStepper>(sw).map_or(0.0, |s| s.doubleValue());
            if spin_store(b, v) {
                f(spin_value(b));
            }
        }))
    });
    b
}

/// Clamp and show a spin value; true when it changed.
fn spin_store(s: W, v: f64) -> bool {
    let [old, min, max, _, digits] = reg::get(s, |e| e.num).unwrap_or_default();
    let v = v.clamp(min, max.max(min));
    let k = 10f64.powi(digits as i32);
    let v = (v * k).round() / k;
    reg::with(s, |e| e.num[0] = v);
    if let Some(t) = cast::<NSTextField>(reg::part(s, 0)) {
        t.setStringValue(&ns(&format_num(v, digits as u32)));
    }
    if let Some(st) = cast::<NSStepper>(reg::part(s, 1)) {
        st.setDoubleValue(v);
    }
    (v - old).abs() > 1e-9
}

pub fn set_spin(s: W, v: f64) {
    if (spin_value(s) - v).abs() > 1e-9 {
        spin_store(s, v);
    }
}

pub fn spin_range(s: W, min: f64, max: f64) {
    reg::with(s, |e| {
        e.num[1] = min;
        e.num[2] = max;
    });
    if let Some(st) = cast::<NSStepper>(reg::part(s, 1)) {
        st.setMinValue(min);
        st.setMaxValue(max);
    }
    spin_store(s, spin_value(s));
}

pub fn scale(min: f64, max: f64, _step: f64, value: f64, f: impl Fn(f64) + 'static) -> W {
    let t = target();
    let s = unsafe {
        NSSlider::sliderWithValue_minValue_maxValue_target_action(
            value,
            min,
            max,
            Some(&t),
            Some(sel!(fire:)),
            mtm(),
        )
    };
    s.setContinuous(true);
    let w = reg::own(s, Kind::Leaf);
    reg::with(w, |e| {
        e.action = Some(Rc::new(move || {
            f(cast::<NSSlider>(w).map_or(0.0, |s| s.doubleValue()))
        }))
    });
    w
}

pub fn set_scale(s: W, v: f64) {
    if let Some(sl) = cast::<NSSlider>(s) {
        sl.setDoubleValue(v);
    }
}

/// A mark on a scale: NSSlider only has evenly spaced tick marks, so use
/// the fewest that put one on every mark.
pub fn scale_mark(s: W, v: f64) {
    let Some(sl) = cast::<NSSlider>(s) else {
        return;
    };
    let marks = reg::with(s, |e| {
        e.marks.push(v);
        e.marks.clone()
    });
    let (min, max) = (sl.minValue(), sl.maxValue());
    if max <= min {
        return;
    }
    let n = (1..=40).find(|n| {
        marks.iter().all(|m| {
            let k = (m - min) / (max - min) * *n as f64;
            (k - k.round()).abs() < 1e-6
        })
    });
    if let Some(n) = n {
        sl.setNumberOfTickMarks(n + 1);
        sl.setAllowsTickMarkValuesOnly(false);
    }
}

pub fn entry(text: &str, placeholder: &str, f: impl Fn(String) + 'static) -> W {
    let e = NSTextField::textFieldWithString(&ns(text), mtm());
    if !placeholder.is_empty() {
        e.setPlaceholderString(Some(&ns(placeholder)));
    }
    unsafe { e.setDelegate(Some(ProtocolObject::from_ref(&*classes::target()))) };
    let t = target();
    unsafe {
        e.setTarget(Some(&t));
        e.setAction(Some(sel!(fire:)));
    }
    let w = reg::own(e, Kind::Leaf);
    reg::with(w, |en| en.changed = Some(Rc::new(move || f(entry_text(w)))));
    w
}

pub fn entry_text(e: W) -> String {
    cast::<NSTextField>(e)
        .map(|t| t.stringValue().to_string())
        .unwrap_or_default()
}

pub fn set_entry(e: W, text: &str) {
    if entry_text(e) != text
        && let Some(t) = cast::<NSTextField>(e)
    {
        t.setStringValue(&ns(text));
    }
}

/// Call `f` when Enter is pressed in an entry.
pub fn on_activate(e: W, f: impl Fn() + 'static) {
    reg::with(e, |en| en.action = Some(Rc::new(f)));
}

pub fn dropdown(items: &[&str], selected: usize, f: impl Fn(usize) + 'static) -> W {
    let p = unsafe {
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm()), NSRect::ZERO, false)
    };
    if let Some(menu) = p.menu() {
        for it in items {
            let mi = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm()),
                    &ns(it),
                    None,
                    &ns(""),
                )
            };
            menu.addItem(&mi);
        }
    }
    p.selectItemAtIndex(selected as isize);
    let t = target();
    unsafe {
        p.setTarget(Some(&t));
        p.setAction(Some(sel!(fire:)));
    }
    let w = reg::own(p, Kind::Leaf);
    reg::with(w, |e| {
        e.action = Some(Rc::new(move || {
            let i = cast::<NSPopUpButton>(w).map_or(-1, |p| p.indexOfSelectedItem());
            if i >= 0 {
                f(i as usize)
            }
        }))
    });
    w
}

pub fn set_dropdown(d: W, i: usize) {
    if let Some(p) = cast::<NSPopUpButton>(d)
        && p.indexOfSelectedItem() != i as isize
    {
        p.selectItemAtIndex(i as isize);
    }
}

/// A progress bar with an optional caption below.
pub fn progress() -> W {
    let b = vbox(2);
    let p = NSProgressIndicator::new(mtm());
    p.setStyle(NSProgressIndicatorStyle::Bar);
    p.setIndeterminate(false);
    p.setMinValue(0.0);
    p.setMaxValue(1.0);
    let pw = reg::own(p, Kind::Leaf);
    let l = label("").class("caption").visible(false);
    add(b, pw);
    add(b, l);
    reg::with(b, |e| e.parts = vec![pw.0 as usize, l.0 as usize]);
    b
}

pub fn set_progress(p: W, fraction: f64, text: Option<&str>) {
    if let Some(ind) = cast::<NSProgressIndicator>(reg::part(p, 0)) {
        if ind.isIndeterminate() {
            unsafe { ind.stopAnimation(None) };
            ind.setIndeterminate(false);
        }
        ind.setDoubleValue(fraction.clamp(0.0, 1.0));
    }
    let l = reg::part(p, 1);
    if !l.is_null() {
        set_text(l, text.unwrap_or(""));
        l.visible(text.is_some());
    }
}

pub fn spinner() -> W {
    let s = NSProgressIndicator::new(mtm());
    s.setStyle(NSProgressIndicatorStyle::Spinning);
    s.setControlSize(objc2_app_kit::NSControlSize::Small);
    s.setIndeterminate(true);
    unsafe { s.startAnimation(None) };
    let w = reg::own(s, Kind::Leaf);
    reg::with(w, |e| e.p.req = (16.0, 16.0));
    w
}

/// Read-only monospace text (error details).
pub fn text_view(text: &str) -> W {
    let sv = NSTextView::scrollableTextView(mtm());
    if let Some(doc) = sv.documentView()
        && let Some(tv) = doc.downcast_ref::<NSTextView>()
    {
        tv.setEditable(false);
        tv.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
            11.0,
            unsafe { NSFontWeightRegular },
        )));
        tv.setString(&ns(text));
    }
    reg::own(sv, Kind::Leaf)
}

// --- Menus & popovers --------------------------------------------------------------

/// An NSMenu for `menu` (items fire `shell::action`s).
pub(crate) fn ns_menu(menu: &Menu, title: &str) -> Retained<NSMenu> {
    let m = NSMenu::initWithTitle(NSMenu::alloc(mtm()), &ns(title));
    m.setAutoenablesItems(false);
    let mut first = true;
    for e in &menu.0 {
        match e {
            MenuEntry::Item(label, action) => {
                m.addItem(&shell::menu_item(label, action));
            }
            MenuEntry::Section(label, sub) => {
                if !first {
                    m.addItem(&NSMenuItem::separatorItem(mtm()));
                }
                if let Some(l) = label {
                    let h = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            NSMenuItem::alloc(mtm()),
                            &ns(l),
                            None,
                            &ns(""),
                        )
                    };
                    h.setEnabled(false);
                    m.addItem(&h);
                }
                let sm = ns_menu(sub, "");
                for it in sm.itemArray().iter() {
                    sm.removeItem(&it);
                    m.addItem(&it);
                }
            }
            MenuEntry::Submenu(label, sub) => {
                let it = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm()),
                        &ns(label),
                        None,
                        &ns(""),
                    )
                };
                it.setSubmenu(Some(&ns_menu(sub, label)));
                m.addItem(&it);
            }
        }
        first = false;
    }
    m
}

pub fn menu_button(icon_name: &str, tip: &str, menu: Menu) -> W {
    let b = icon_button(icon_name, tip, || {});
    let m = ns_menu(&menu, "");
    reg::with(b, |e| {
        e.action = Some(Rc::new(move || {
            let v = view(b);
            let h = v.bounds().size.height;
            m.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(0.0, h + 4.0), Some(v));
        }))
    });
    b
}

/// A button that shows `content` in a popover.
pub fn popover_button(icon_name: &str, text: &str, content: W) -> W {
    let b = if text.is_empty() {
        icon_button(icon_name, "", || {})
    } else {
        button(text, || {})
    };
    let bin = tkview(Kind::Bin);
    add(bin, content.margin(6));
    let pop = NSPopover::new(mtm());
    pop.setBehavior(NSPopoverBehavior::Transient);
    let vc = NSViewController::new(mtm());
    vc.setView(view(bin));
    pop.setContentViewController(Some(&vc));
    POPOVERS.with(|p| p.borrow_mut().push((b, pop.clone(), bin)));
    reg::with(b, |e| {
        e.action = Some(Rc::new(move || {
            if pop.isShown() {
                unsafe { pop.performClose(None) };
                return;
            }
            let size = layout::natural_size(bin, 480.0);
            pop.setContentSize(size);
            view(bin).setFrame(NSRect::new(NSPoint::ZERO, size));
            layout::layout_children(bin);
            let v = view(b);
            pop.showRelativeToRect_ofView_preferredEdge(v.bounds(), v, NSRectEdge::MaxY);
        }))
    });
    b
}

// --- Status page & toast -------------------------------------------------------------

/// Empty-state placeholder: big icon, title, description.
pub fn status_page(icon_name: &str, title: &str, description: &str) -> W {
    let b = vbox(12)
        .valign(Align::Center)
        .halign(Align::Center)
        .expand();
    add(
        b,
        icon(icon_name, 64).class("dim-label").halign(Align::Center),
    );
    add(b, label(title).class("title-1"));
    if !description.is_empty() {
        add(
            b,
            label(description)
                .class("dim-label")
                .wrap()
                .max_width_chars(60),
        );
    }
    b
}

/// Wraps `child`; [`toast`] shows short messages over it.
pub fn toast_overlay(child: W) -> W {
    let o = overlay(child);
    let l = label("").wrap().max_width_chars(60).margins(8, 14, 8, 14);
    let card = hbox(0)
        .class("osd")
        .halign(Align::Center)
        .valign(Align::Start)
        .margins(12, 0, 0, 0);
    add(card, l);
    add(o, card);
    card.visible(false);
    reg::with(o, |e| e.parts = vec![card.0 as usize, l.0 as usize]);
    o
}

thread_local! {
    static TOAST_TIMER: Cell<u32> = const { Cell::new(0) };
}

pub fn toast(overlay: W, text: &str) {
    let card = reg::part(overlay, 0);
    let l = reg::part(overlay, 1);
    if card.is_null() {
        return;
    }
    set_text(l, text);
    card.visible(true);
    TOAST_TIMER.with(|t| {
        if t.get() != 0 {
            sys::cancel(t.get());
        }
        t.set(sys::timeout_once(4000, move || {
            TOAST_TIMER.with(|t| t.set(0));
            card.visible(false);
        }));
    });
}

// --- CSS ---------------------------------------------------------------------------

/// GTK CSS: nothing to do on AppKit (classes are mapped in `restyle`).
pub fn load_css(_css: &str) {}

// --- Color scheme --------------------------------------------------------------------

pub fn set_scheme(s: Scheme) {
    let app = NSApplication::sharedApplication(mtm());
    let name = match s {
        Scheme::System => None,
        Scheme::Light => Some(unsafe { NSAppearanceNameAqua }),
        Scheme::Dark => Some(unsafe { NSAppearanceNameDarkAqua }),
    };
    let a = name.and_then(NSAppearance::appearanceNamed);
    app.setAppearance(a.as_deref());
    redraw_all();
}

/// The system accent colour (System Settings → Appearance), resolved for
/// the app's current appearance, for canvases.
pub fn accent() -> Option<crate::tk::draw::Rgba> {
    let app = NSApplication::sharedApplication(mtm());
    let out = std::cell::Cell::new(None);
    let block = block2::RcBlock::new(|| {
        out.set(
            NSColor::controlAccentColor()
                .colorUsingColorSpace(&objc2_app_kit::NSColorSpace::sRGBColorSpace())
                .map(|c| {
                    crate::tk::draw::Rgba(
                        c.redComponent(),
                        c.greenComponent(),
                        c.blueComponent(),
                        c.alphaComponent(),
                    )
                }),
        )
    });
    app.effectiveAppearance()
        .performAsCurrentDrawingAppearance(&block);
    out.get()
}

/// Redraw every view (appearance or system colours changed).
pub(crate) fn redraw_all() {
    let app = NSApplication::sharedApplication(mtm());
    for w in app.windows().iter() {
        if let Some(c) = w.contentView() {
            for v in reg::subtree(&c) {
                v.setNeedsDisplay(true);
            }
        }
    }
}

/// Whether the UI is currently dark (for canvas colours).
pub fn is_dark() -> bool {
    let app = NSApplication::sharedApplication(mtm());
    let names = unsafe { NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]) };
    app.effectiveAppearance()
        .bestMatchFromAppearancesWithNames(&names)
        .is_some_and(|n| &*n == unsafe { NSAppearanceNameDarkAqua })
}

// --- Windows -------------------------------------------------------------------------

/// The toplevel window containing `w`.
pub fn toplevel(w: W) -> W {
    window_of(w).map_or(W::NULL, |win| wp(&*win))
}

/// A header row (buttons at the start and end) for modal windows; the
/// title is in the window's own title bar.
pub fn header_bar(title: Option<W>) -> W {
    let h = hbox(6).class("header");
    reg::with(h, |e| e.p.pad = [6.0, 8.0, 6.0, 8.0]);
    let start = hbox(6);
    let end = hbox(6);
    add(h, start);
    add(h, spacer());
    if let Some(t) = title {
        add(h, t);
        add(h, spacer());
    }
    add(h, end);
    reg::with(h, |e| e.parts = vec![start.0 as usize, end.0 as usize]);
    h
}

pub fn header_start(h: W, w: W) {
    add(reg::part(h, 0), w);
}

pub fn header_end(h: W, w: W) {
    let end = reg::part(h, 1);
    let first = view(end).subviews().firstObject();
    view(end).addSubview_positioned_relativeTo(
        view(w),
        NSWindowOrderingMode::Below,
        first.as_deref(),
    );
    apply_sensitive(w);
    changed();
}

/// A window title with subtitle.
pub fn window_title(title: &str, subtitle: &str) -> W {
    let b = vbox(0).valign(Align::Center);
    add(b, label(title).class("title"));
    if !subtitle.is_empty() {
        add(b, label(subtitle).class("subtitle").class("dim-label"));
    }
    b
}

/// A new titled window with a tk root view; registered and owned.
pub(crate) fn new_window(title: &str, width: f64, height: f64, root: W) -> W {
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    let win = unsafe {
        let w: Retained<classes::TkWindow> = objc2::msg_send![
            classes::TkWindow::alloc(mtm()),
            initWithContentRect: NSRect::new(NSPoint::ZERO, NSSize::new(width, height.max(1.0))),
            styleMask: style,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ];
        w
    };
    let win: Retained<NSWindow> = Retained::into_super(win);
    unsafe { win.setReleasedWhenClosed(false) };
    win.setTitle(&ns(title));
    win.setDelegate(Some(ProtocolObject::from_ref(&*classes::target())));
    win.setContentView(Some(view(root)));
    let w = reg::own(win, Kind::Leaf);
    WINDOWS.with(|l| l.borrow_mut().push(w));
    w
}

/// A modal window (for the photo browser, preferences, dialogs) with a
/// header row; returns (window, header, content box).
pub fn modal_window(parent: W, title: &str, width: i32, height: i32) -> (W, W, W) {
    // The header's widgets become the window's toolbar in `present`.
    let header = header_bar(None);
    let content = vbox(0).expand();
    // macOS 13 renamed Preferences to Settings (menu: "Settings…").
    let title = if title == "Preferences" {
        "Settings"
    } else {
        title
    };
    let win = new_window(title, width as f64, height as f64, content);
    reg::with(win, |e| {
        e.num[0] = width as f64;
        e.num[1] = height as f64;
        e.parts = vec![parent.0 as usize, header.0 as usize];
    });
    MODALS.with(|m| m.borrow_mut().push(win));
    (win, header, content)
}

/// The most recently opened modal window that is still open.
pub fn top_modal() -> Option<W> {
    MODALS.with(|m| m.borrow().last().copied())
}

/// A toggle button showing an icon.
pub fn icon_toggle(icon_name: &str, tip: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    let t = target();
    let img = symbol(icon_name, 16.0).unwrap_or_default();
    let b = unsafe {
        NSButton::buttonWithImage_target_action(&img, Some(&t), Some(sel!(fire:)), mtm())
    };
    b.setButtonType(NSButtonType::PushOnPushOff);
    let w = reg::own(b, Kind::Leaf);
    set_state(w, active);
    reg::with(w, |e| e.action = Some(Rc::new(move || f(state_of(w)))));
    w.tooltip(tip)
}

pub fn present(win: W) {
    let Some(nw) = cast::<NSWindow>(win) else {
        return;
    };
    if !nw.isVisible() {
        header_toolbar(win, nw);
        let [w, h, ..] = reg::get(win, |e| e.num).unwrap_or_default();
        if let Some(root) = nw.contentView() {
            let rw = wp(&*root);
            if h < 0.0 || w < 0.0 {
                let width = if w > 0.0 {
                    w
                } else {
                    layout::natural_size(rw, 1200.0).width
                };
                let (_, nh) = layout::height(rw, width);
                nw.setContentSize(NSSize::new(width, nh.max(80.0)));
            }
        }
        let parent = reg::part(win, 0);
        match window_of(parent) {
            Some(p) if !std::ptr::eq(&*p, nw) => {
                let pf = p.frame();
                let f = nw.frame();
                nw.setFrameOrigin(NSPoint::new(
                    pf.origin.x + (pf.size.width - f.size.width) / 2.0,
                    pf.origin.y + (pf.size.height - f.size.height) * 0.6,
                ));
            }
            _ => nw.center(),
        }
        layout::relayout_all();
    }
    nw.makeKeyAndOrderFront(None);
    layout::queue();
}

fn toolbar_id(win: W) -> String {
    format!("window-{:x}", win.0 as usize)
}

/// Move the widgets of a modal window's header row into its toolbar
/// (start items left, end items right), once.
fn header_toolbar(win: W, nw: &NSWindow) {
    let header = reg::part(win, 1);
    if header.is_null() || reg::get(win, |e| e.applied).unwrap_or(true) {
        return;
    }
    reg::with(win, |e| e.applied = true);
    let start = layout::children(reg::part(header, 0), true);
    let end = layout::children(reg::part(header, 1), true);
    if start.is_empty() && end.is_empty() {
        return;
    }
    let mut widgets: Vec<Option<W>> = Vec::new();
    for c in start.iter().chain(&end) {
        // The registry keeps them alive until the toolbar item holds them.
        view(*c).removeFromSuperview();
    }
    // parts[2..]: toolbar widgets, destroyed with the window.
    reg::with(win, |e| {
        e.parts
            .extend(start.iter().chain(&end).map(|c| c.0 as usize))
    });
    widgets.extend(start.into_iter().map(Some));
    widgets.push(None);
    widgets.extend(end.into_iter().map(Some));
    shell::toolbar(
        nw,
        &toolbar_id(win),
        &widgets,
        None,
        objc2_app_kit::NSWindowToolbarStyle::UnifiedCompact,
    );
}

pub fn close(win: W) {
    if let Some(nw) = cast::<NSWindow>(win) {
        nw.close();
    }
}

pub fn set_title(win: W, title: &str) {
    if let Some(nw) = cast::<NSWindow>(win) {
        nw.setTitle(&ns(title));
    }
}

/// Call `f` when the window is closed/destroyed.
pub fn on_destroy(win: W, f: impl Fn() + 'static) {
    reg::with(win, |e| e.destroy.push(Rc::new(f)));
}

/// The delegate saw `windowWillClose:`.
pub(crate) fn window_closed(win: W) {
    let hooks = reg::get(win, |e| e.destroy.clone()).unwrap_or_default();
    MODALS.with(|m| m.borrow_mut().retain(|w| *w != win));
    WINDOWS.with(|m| m.borrow_mut().retain(|w| *w != win));
    shell::drop_toolbar(&toolbar_id(win));
    for h in hooks {
        h();
    }
    let Some(nw) = cast::<NSWindow>(win) else {
        return;
    };
    let root = nw.contentView().map(|c| wp(&*c));
    let bar: Vec<W> = reg::get(win, |e| {
        e.parts.iter().skip(2).map(|p| W(*p as *mut _)).collect()
    })
    .unwrap_or_default();
    sys::idle_local(move || {
        for w in root.into_iter().chain(bar) {
            reg::destroy_tree(w);
        }
        reg::forget(std::iter::once(win.0 as usize));
    });
}

/// Escape closes the window.
pub fn close_on_escape(win: W) {
    input::on_key(win, move |key, _mods| {
        if key == crate::tk::input::KEY_ESCAPE {
            close(win);
            true
        } else {
            false
        }
    });
}

// --- Alert dialogs ---------------------------------------------------------------------

/// A message with buttons; `f` gets the id of the button chosen (the first
/// id is the cancel response: Escape).
pub fn alert(
    parent: W,
    heading: &str,
    body: &str,
    responses: &[(&str, &str, Appearance)],
    extra: Option<W>,
    f: impl Fn(&str) + 'static,
) {
    let a = NSAlert::new(mtm());
    a.setMessageText(&ns(heading));
    a.setInformativeText(&ns(body));
    a.setAlertStyle(NSAlertStyle::Informational);
    // Mac order: the first button added is the rightmost (Return).
    let ids: Vec<String> = responses.iter().rev().map(|r| r.0.to_string()).collect();
    for (i, (_, label, app)) in responses.iter().rev().enumerate() {
        let b = a.addButtonWithTitle(&ns(label));
        if *app == Appearance::Destructive {
            b.setHasDestructiveAction(true);
        }
        if i == responses.len() - 1 && responses.len() > 1 {
            b.setKeyEquivalent(&ns("\u{1b}"));
        }
    }
    if let Some(x) = extra {
        let size = layout::natural_size(x, 400.0);
        view(x).setFrame(NSRect::new(NSPoint::ZERO, size));
        layout::layout_children(x);
        a.setAccessoryView(Some(view(x)));
    }
    let cancel = responses
        .first()
        .map_or("close".to_string(), |r| r.0.to_string());
    let answer = move |resp: isize| {
        let i = resp - 1000;
        let id = if i >= 0 && (i as usize) < ids.len() {
            ids[i as usize].clone()
        } else {
            cancel.clone()
        };
        f(&id);
    };
    match window_of(parent) {
        Some(win) => {
            let block = block2::RcBlock::new(move |resp: isize| answer(resp));
            a.beginSheetModalForWindow_completionHandler(&win, Some(&block));
        }
        None => answer(a.runModal()),
    }
}

/// A message with one OK button.
pub fn message(parent: W, heading: &str, body: &str) {
    alert(
        parent,
        heading,
        body,
        &[("ok", "OK", Appearance::Default)],
        None,
        |_| {},
    );
}

/// Close the popover of a button made by [`popover_button`].
pub fn popdown(menu_button: W) {
    POPOVERS.with(|p| {
        for (b, pop, _) in p.borrow().iter() {
            if *b == menu_button {
                unsafe { pop.performClose(None) };
            }
        }
    });
}

/// A box that wraps its children onto more lines (chips).
pub fn wrap_box() -> W {
    tkview(Kind::Flow {
        homogeneous: false,
        col: 4.0,
        row: 4.0,
        min_line: 1,
        max_line: 1000,
    })
}

/// A flat button for popover menus.
pub fn menu_item(text: &str, f: impl Fn() + 'static) -> W {
    let b = button(text, f);
    flat(b);
    if let Some(nb) = cast::<NSButton>(b) {
        nb.setAlignment(NSTextAlignment::Left);
    }
    b
}

// --- Small helpers pages need ----------------------------------------------------

/// Whether `w` has keyboard focus (don't overwrite what the user types).
pub fn has_focus(w: W) -> bool {
    let t = focus_target(w);
    let Some(win) = window_of(t) else {
        return false;
    };
    let Some(fr) = win.firstResponder() else {
        return false;
    };
    if std::ptr::eq(Retained::as_ptr(&fr) as *const (), t.0 as *const ()) {
        return true;
    }
    // A text field being edited has the window's field editor as responder.
    fr.downcast_ref::<NSTextView>()
        .and_then(|tv| tv.delegate())
        .is_some_and(|d| std::ptr::eq(Retained::as_ptr(&d) as *const (), t.0 as *const ()))
}

pub fn spin_value(s: W) -> f64 {
    reg::get(s, |e| e.num[0]).unwrap_or(0.0)
}

/// Replace a button's content with `child` (shown on the button, clicks
/// go to the button).
pub fn set_button_child(b: W, child: W) {
    let Some(nb) = cast::<NSButton>(b) else {
        return;
    };
    nb.setTitle(&ns(""));
    nb.setImage(None);
    for c in layout::children(b, true) {
        reg::destroy_tree(c);
    }
    let holder = if is_a::<TkView>(child) {
        child
    } else {
        let h = tkview(Kind::Bin);
        view(h).addSubview(view(child));
        h
    };
    reg::with(holder, |e| e.passthrough = true);
    reg::with(b, |e| {
        e.kind = Kind::Button;
        e.p.pad = [4.0, 8.0, 4.0, 8.0];
    });
    view(b).addSubview(view(holder));
    changed();
}

/// Undo [`flat`] (linked buttons look wrong when one is flat).
pub fn unflat(b: W) {
    remove_class(b, "flat");
    if let Some(nb) = cast::<NSButton>(b) {
        nb.setBordered(true);
    }
}

/// Animate a progress bar whose total isn't known.
pub fn progress_pulse(p: W) {
    if let Some(ind) = cast::<NSProgressIndicator>(reg::part(p, 0))
        && !ind.isIndeterminate()
    {
        ind.setIndeterminate(true);
        unsafe { ind.startAnimation(None) };
    }
}

/// At least `n` children per line in a flow box.
pub fn flow_min_per_line(f: W, n: u32) {
    reg::with(f, |e| {
        if let Kind::Flow { min_line, .. } = &mut e.kind {
            *min_line = n;
        }
    });
    changed();
}

/// Scroll a scrolled window back to the top.
pub fn scroll_to_top(s: W) {
    let doc = reg::part(s, 1);
    if !doc.is_null() {
        view(doc).scrollPoint(NSPoint::ZERO);
    }
}

/// Call `f` when a scrolled window scrolls vertically.
pub fn on_scrolled(s: W, f: impl Fn() + 'static) {
    let Some(sv) = cast::<NSScrollView>(reg::part(s, 0)) else {
        return;
    };
    let clip = sv.contentView();
    clip.setPostsBoundsChangedNotifications(true);
    let block =
        block2::RcBlock::new(move |_n: std::ptr::NonNull<objc2_foundation::NSNotification>| f());
    let token = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSViewBoundsDidChangeNotification),
            Some(&clip),
            None,
            &block,
        )
    };
    // Observers live as long as the app (scrolled windows are not rebuilt).
    std::mem::forget(token);
}

/// Is `child` (somewhere inside `content`, the scrolled window's child)
/// within `margin` px of the visible part of scrolled window `s`?
pub fn in_view(s: W, _content: W, child: W, margin: f64) -> bool {
    let (Some(sv), doc) = (cast::<NSScrollView>(reg::part(s, 0)), reg::part(s, 1)) else {
        return true;
    };
    if doc.is_null() || view(child).window().is_none() {
        return true;
    }
    let vis = sv.documentVisibleRect();
    let r = view(child).convertRect_toView(view(child).bounds(), Some(view(doc)));
    r.origin.y + r.size.height >= vis.origin.y - margin
        && r.origin.y <= vis.origin.y + vis.size.height + margin
}

/// Call `f` when `w` is destroyed.
pub fn on_widget_destroy(w: W, f: impl Fn() + 'static) {
    reg::with(w, |e| e.destroy.push(Rc::new(f)));
}

// --- Segmented control ------------------------------------------------------------

/// A native segmented control, one segment selected.
pub(crate) fn segmented(
    items: &[(Option<&str>, &str)],
    selected: usize,
    f: impl Fn(usize) + 'static,
) -> Segmented {
    let labels: Vec<Retained<NSString>> = items.iter().map(|(_, s)| ns(s)).collect();
    let t = target();
    let seg = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&labels),
            NSSegmentSwitchTracking::SelectOne,
            Some(&t),
            Some(sel!(fire:)),
            mtm(),
        )
    };
    for (i, (icon_name, _)) in items.iter().enumerate() {
        if let Some(img) = icon_name.and_then(|n| symbol(n, 14.0)) {
            seg.setImage_forSegment(Some(&img), i as isize);
        }
    }
    seg.setSelectedSegment(selected as isize);
    let w = reg::own(seg, Kind::Leaf);
    reg::with(w, |e| {
        e.action = Some(Rc::new(move || {
            let i = cast::<NSSegmentedControl>(w).map_or(-1, |s| s.selectedSegment());
            if i >= 0 {
                f(i as usize)
            }
        }))
    });
    Segmented {
        widget: w,
        buttons: Vec::new(),
    }
}

pub(crate) fn segmented_set(s: &Segmented, i: usize) {
    if let Some(seg) = cast::<NSSegmentedControl>(s.widget) {
        seg.setSelectedSegment(i as isize);
    }
}
