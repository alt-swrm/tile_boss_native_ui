//! Win32 backend (Windows 10 1809+): every tk widget is a window. Containers
//! are `TkBox` windows laid out by the shared GTK-style layout
//! (`tk/layout.rs`); controls are the system's common controls (Common
//! Controls 6); labels and icon glyphs are drawn by us (`TkLabel`).
//!
//! Widgets are made before they have a parent: they wait under a hidden
//! parking window and move with `SetParent` when added. Sizes are logical
//! px; windows are placed at logical × DPI scale.

pub mod draw;
pub mod files;
pub mod input;
pub mod shell;
pub mod sys;

mod classes;
mod layout;
mod paint;
mod reg;
mod theme;
mod widgets;

pub use widgets::*;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    HBRUSH, HDC, SetBkColor, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    CDDS_PREPAINT, CDRF_SKIPDEFAULT, NM_CUSTOMDRAW, NMCUSTOMDRAW, NMHDR, NMUPDOWN, UDN_DELTAPOS,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, IsWindowEnabled, ReleaseCapture, SetCapture, SetFocus,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{Align, Appearance, Scheme, Segmented, W};
use reg::{Kind, Role};

// --- Basics ---------------------------------------------------------------------------

thread_local! {
    static SYNCING: Cell<u32> = const { Cell::new(0) };
    /// Top-level windows, oldest first.
    static WINDOWS: RefCell<Vec<W>> = const { RefCell::new(Vec::new()) };
    static MODALS: RefCell<Vec<W>> = const { RefCell::new(Vec::new()) };
    static SCALE: Cell<f64> = const { Cell::new(1.0) };
    /// Paned divider being dragged: (paned, start mouse pos, start size).
    static DRAG: Cell<Option<(W, f64, f64)>> = const { Cell::new(None) };
}

static PARKING: AtomicIsize = AtomicIsize::new(0);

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

pub(crate) fn hwnd(w: W) -> HWND {
    w.0 as HWND
}

fn wh(h: HWND) -> W {
    W(h as *mut _)
}

/// NUL-terminated UTF-16.
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub(crate) fn hinst() -> HINSTANCE {
    // SAFETY: the module of the running exe.
    unsafe { GetModuleHandleW(std::ptr::null()) }
}

/// DPI scale (dpi / 96) of the UI.
pub(crate) fn ui_scale() -> f64 {
    SCALE.with(|s| s.get())
}

fn set_ui_scale(dpi: u32) {
    SCALE.with(|s| s.set(dpi.max(96) as f64 / 96.0));
}

/// All open top-level windows.
pub(crate) fn windows() -> Vec<W> {
    WINDOWS.with(|w| w.borrow().clone())
}

/// The hidden window new widgets wait under until they are added.
fn parking() -> HWND {
    let p = PARKING.load(Ordering::SeqCst);
    if p != 0 {
        return p as HWND;
    }
    let class = wide(classes::BOX);
    // SAFETY: a hidden popup of our registered class.
    let h = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst(),
            std::ptr::null(),
        )
    };
    PARKING.store(h as isize, Ordering::SeqCst);
    h
}

/// A new child window of `class`, parked; registered with `kind` / `role`.
pub(crate) fn make(class: &str, text: &str, style: u32, ex: u32, kind: Kind, role: Role) -> W {
    let (c, t) = (wide(class), wide(text));
    // SAFETY: registered or system class; parked under our hidden window.
    let h = unsafe {
        CreateWindowExW(
            ex,
            c.as_ptr(),
            t.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | style,
            0,
            0,
            0,
            0,
            parking(),
            std::ptr::null_mut(),
            hinst(),
            std::ptr::null(),
        )
    };
    assert!(!h.is_null(), "tk: cannot create a {class} window");
    let w = reg::own(wh(h), kind, role);
    if !matches!(
        role,
        Role::Container | Role::Label | Role::Icon | Role::Canvas
    ) {
        set_font(w, classes::label_font(w));
    }
    if theme::is_dark() {
        theme::control(w);
    }
    w
}

/// A tk container.
fn tkbox(kind: Kind) -> W {
    make(
        classes::BOX,
        "",
        WS_CLIPCHILDREN,
        WS_EX_CONTROLPARENT,
        kind,
        Role::Container,
    )
}

fn set_font(w: W, f: windows_sys::Win32::Graphics::Gdi::HFONT) {
    // SAFETY: WM_SETFONT with a font that lives as long as the process
    // (fonts are cached per scale).
    unsafe { SendMessageW(hwnd(w), WM_SETFONT, f as usize, 1) };
}

fn send(w: W, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: message to one of our windows / controls.
    unsafe { SendMessageW(hwnd(w), msg, wp, lp) }
}

fn changed() {
    layout::queue();
}

fn is_window(w: W) -> bool {
    WINDOWS.with(|l| l.borrow().contains(&w))
}

// --- Common widget setters ---------------------------------------------------------------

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
        widgets::set_tooltip(self, t);
        self
    }

    pub fn visible(self, v: bool) -> W {
        if is_window(self) {
            // SAFETY: our top-level window.
            unsafe { ShowWindow(hwnd(self), if v { SW_SHOW } else { SW_HIDE }) };
            return self;
        }
        if self.is_visible() != v {
            // SAFETY: our child window.
            unsafe { ShowWindow(hwnd(self), if v { SW_SHOWNA } else { SW_HIDE }) };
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
        classes::invalidate(self);
    }

    pub fn width(self) -> i32 {
        layout::size(self).0 as i32
    }

    pub fn height(self) -> i32 {
        layout::size(self).1 as i32
    }

    pub fn focus(self) {
        let target = focus_target(self);
        // SAFETY: our window.
        unsafe { SetFocus(hwnd(target)) };
    }

    pub fn is_visible(self) -> bool {
        // SAFETY: style bits of our window.
        (unsafe { GetWindowLongPtrW(hwnd(self), GWL_STYLE) } as u32) & WS_VISIBLE != 0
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

/// The edit field inside a spin button (for focus).
fn focus_target(w: W) -> W {
    let f = reg::part(w, 0);
    if !f.is_null() && reg::role(f) == Role::Edit {
        f
    } else {
        w
    }
}

/// Sensitive itself and all its ancestors (GTK sensitivity is inherited).
pub(crate) fn effective_sensitive(mut w: W) -> bool {
    while !w.is_null() && reg::exists(w) {
        if !reg::props(w).sensitive {
            return false;
        }
        // SAFETY: parent of our window.
        w = wh(unsafe { GetParent(hwnd(w)) });
    }
    true
}

/// Enable / disable the controls below `w`.
fn apply_sensitive(w: W) {
    if is_window(w) {
        return;
    }
    for x in reg::subtree(w) {
        let on = effective_sensitive(x);
        match reg::role(x) {
            Role::Container | Role::Label | Role::Icon | Role::Placeholder => x.redraw(),
            // SAFETY: our window; drawn greyed by us.
            Role::Switch => unsafe {
                EnableWindow(hwnd(x), on as i32);
                x.redraw();
            },
            // SAFETY: our control.
            _ => unsafe {
                if (IsWindowEnabled(hwnd(x)) != 0) != on {
                    EnableWindow(hwnd(x), on as i32);
                }
            },
        }
    }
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

/// Apply the look of the style classes a widget has.
fn restyle(w: W) {
    match reg::role(w) {
        Role::Label | Role::Icon | Role::Placeholder | Role::Switch => changed(),
        Role::Container => {}
        Role::Button => {
            set_font(w, classes::label_font(w));
            widgets::set_button_image(w);
        }
        _ => set_font(w, classes::label_font(w)),
    }
    w.redraw();
}

// --- Containers --------------------------------------------------------------------------

pub fn vbox(spacing: i32) -> W {
    tkbox(Kind::Box {
        vertical: true,
        spacing: spacing as f64,
    })
}

pub fn hbox(spacing: i32) -> W {
    tkbox(Kind::Box {
        vertical: false,
        spacing: spacing as f64,
    })
}

/// Buttons joined into one control.
pub fn linked() -> W {
    hbox(0).class("linked")
}

/// Move `child` into `parent` (a window), at the end of the tab order.
fn adopt(parent: W, child: W, on_top: bool) {
    reg::unlink(child);
    // SAFETY: both windows are ours; a child window changes parent.
    unsafe {
        SetParent(hwnd(child), hwnd(parent));
        SetWindowPos(
            hwnd(child),
            if on_top { HWND_TOP } else { HWND_BOTTOM },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    reg::with(parent, |e| {
        if !e.kids.contains(&(child.0 as usize)) {
            e.kids.push(child.0 as usize)
        }
    });
}

/// Append `child` to `parent` according to the parent's kind.
pub fn add(parent: W, child: W) {
    if is_window(parent) {
        // The window's root: replaces the previous one.
        for old in reg::kids(parent) {
            reg::destroy_tree(old);
        }
        adopt(parent, child, false);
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
            for c in reg::kids(doc) {
                reg::destroy_tree(c);
            }
            adopt(doc, child, false);
        }
        Kind::Overlay => {
            let first = reg::kids(target).is_empty();
            adopt(target, child, !first);
        }
        _ => adopt(target, child, false),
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
    let outer = make(
        classes::BOX,
        "",
        WS_CLIPCHILDREN | WS_VSCROLL,
        WS_EX_CONTROLPARENT,
        Kind::Scroll,
        Role::Container,
    );
    let doc = tkbox(Kind::Bin);
    adopt(outer, doc, false);
    // The document is a part, not a layout child.
    reg::with(outer, |e| {
        e.kids.clear();
        e.parts = vec![0, doc.0 as usize];
        e.num[0] = super::POLICY_NEVER as f64;
        e.num[1] = super::POLICY_AUTOMATIC as f64;
    });
    add(outer, child);
    outer
}

pub fn scroll_policy(s: W, h: i32, v: i32) {
    reg::with(s, |e| {
        e.num[0] = h as f64;
        e.num[1] = v as f64;
    });
    // SAFETY: our window; hide the bars a policy turns off.
    unsafe {
        if h == super::POLICY_NEVER {
            windows_sys::Win32::UI::Controls::ShowScrollBar(hwnd(s), SB_HORZ, 0);
        }
        if v == super::POLICY_NEVER {
            windows_sys::Win32::UI::Controls::ShowScrollBar(hwnd(s), SB_VERT, 0);
        }
    }
    changed();
}

/// Scroll a scrolled window to (x, y) logical px.
fn scroll_to(s: W, x: f64, y: f64) {
    reg::with(s, |e| {
        e.num[2] = x;
        e.num[3] = y;
    });
    layout::layout_children(s);
    if let Some(f) = reg::get(s, |e| e.changed.clone()).flatten() {
        f()
    }
}

/// Mouse wheel over `w` (or a child): scroll the nearest scrolled window.
pub(crate) fn scroll_wheel(w: W, wp: WPARAM) -> bool {
    if reg::kind(w) != Kind::Scroll {
        return false;
    }
    let delta = ((wp >> 16) & 0xFFFF) as u16 as i16 as f64 / 120.0;
    let (x, y) = reg::get(w, |e| (e.num[2], e.num[3])).unwrap_or_default();
    // Three lines a notch, like Explorer.
    scroll_to(w, x, y - delta * 48.0);
    true
}

/// The bar of scrolled window `w` was used: arrows, page (click on the
/// track), thumb drag, Home / End.
fn scroll_bar(w: W, vertical: bool, wp: WPARAM) -> bool {
    if reg::kind(w) != Kind::Scroll {
        return false;
    }
    let bar = if vertical { SB_VERT } else { SB_HORZ };
    let mut si = SCROLLINFO {
        cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
        fMask: SIF_ALL,
        nMin: 0,
        nMax: 0,
        nPage: 0,
        nPos: 0,
        nTrackPos: 0,
    };
    // SAFETY: our window's scroll bar, plain query.
    if unsafe { GetScrollInfo(hwnd(w), bar, &mut si) } == 0 {
        return false;
    }
    let k = ui_scale();
    let line = (48.0 * k) as i32;
    let page = si.nPage as i32;
    let pos = match (wp & 0xFFFF) as i32 {
        SB_LINEUP => si.nPos - line,
        SB_LINEDOWN => si.nPos + line,
        SB_PAGEUP => si.nPos - page,
        SB_PAGEDOWN => si.nPos + page,
        SB_THUMBTRACK | SB_THUMBPOSITION => si.nTrackPos,
        SB_TOP => si.nMin,
        SB_BOTTOM => si.nMax,
        _ => return true, // SB_ENDSCROLL
    };
    let (x, y) = reg::get(w, |e| (e.num[2], e.num[3])).unwrap_or_default();
    // layout clamps to the range.
    let p = pos as f64 / k;
    if vertical {
        scroll_to(w, x, p);
    } else {
        scroll_to(w, p, y);
    }
    true
}

/// Paned with both children; `pos` = start child size in px (<0: default).
pub fn paned(orientation: i32, start: W, end: W, pos: i32, resize_start: bool) -> W {
    let p = tkbox(Kind::Paned {
        vertical: orientation == super::VERTICAL,
        pos: pos as f64,
        resize_start,
    });
    add(p, start);
    add(p, end);
    p
}

pub fn frame(child: W) -> W {
    let f = tkbox(Kind::Bin).class("frame");
    reg::with(f, |e| e.p.pad = [1.0; 4]);
    add(f, child);
    f
}

pub fn revealer(child: W, _slide_up: bool) -> W {
    let r = tkbox(Kind::Bin);
    add(r, child);
    r.visible(false);
    r
}

pub fn reveal(r: W, v: bool) {
    r.visible(v);
}

pub fn overlay(child: W) -> W {
    let o = tkbox(Kind::Overlay);
    add(o, child);
    o
}

pub fn separator(orientation: i32) -> W {
    tkbox(Kind::Separator {
        vertical: orientation == super::VERTICAL,
    })
}

/// A box with a fixed child size: empty space.
pub fn spacer() -> W {
    hbox(0).hexpand(true)
}

/// Limits the width of its child.
pub fn clamp(child: W, max: i32) -> W {
    let c = tkbox(Kind::Clamp(max as f64));
    add(c, child);
    c
}

// --- Lists ---------------------------------------------------------------------------------

/// A boxed list (rounded card).
pub fn list() -> W {
    let l = tkbox(Kind::List).class("boxed-list");
    reg::with(l, |e| e.p.pad = [1.0; 4]);
    l
}

/// A selectable list (sidebar style).
pub fn nav_list(on_select: impl Fn(usize) + 'static) -> W {
    let l = tkbox(Kind::List).class("navigation-sidebar");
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
    let r = tkbox(Kind::Bin).class("row");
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
    adopt(row, w, false);
    reg::with(row, |e| {
        e.kids.retain(|k| *k != w.0 as usize);
        e.kids.insert(0, w.0 as usize);
    });
    changed();
}

/// Action row whose whole area activates `w` (a switch or check).
pub fn row_activates(row: W, w: W) {
    reg::with(row, |e| e.activates = w.0 as usize);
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

/// A collapsible row: a plain action row (no page uses nesting).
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
    tkbox(Kind::Flow {
        homogeneous: true,
        col: 8.0,
        row: 8.0,
        min_line: 1,
        max_line: 64,
    })
}

/// A box that wraps its children onto more lines (chips).
pub fn wrap_box() -> W {
    tkbox(Kind::Flow {
        homogeneous: false,
        col: 4.0,
        row: 4.0,
        min_line: 1,
        max_line: 1000,
    })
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
    scroll_to(s, 0.0, 0.0);
}

/// Call `f` when a scrolled window scrolls vertically.
pub fn on_scrolled(s: W, f: impl Fn() + 'static) {
    reg::with(s, |e| e.changed = Some(Rc::new(f)));
}

/// Is `child` (somewhere inside `content`, the scrolled window's child)
/// within `margin` px of the visible part of scrolled window `s`?
pub fn in_view(s: W, _content: W, child: W, margin: f64) -> bool {
    let (sr, cr) = (classes::window_rect(s), classes::window_rect(child));
    let k = ui_scale();
    let m = (margin * k) as i32;
    cr.bottom >= sr.top - m && cr.top <= sr.bottom + m
}

/// Call `f` when `w` is destroyed.
pub fn on_widget_destroy(w: W, f: impl Fn() + 'static) {
    reg::with(w, |e| e.destroy.push(Rc::new(f)));
}

// --- Messages from controls ------------------------------------------------------------------

/// A notification from a native control inside `parent`; `Some` = handled.
pub(crate) fn control_message(_parent: W, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_COMMAND => {
            let ctl = wh(lp as HWND);
            let code = ((wp >> 16) & 0xFFFF) as u32;
            widgets::command(ctl, code);
            Some(0)
        }
        WM_HSCROLL | WM_VSCROLL if lp != 0 => {
            widgets::scrolled_control(wh(lp as HWND));
            Some(0)
        }
        // A scrolled window's own bar (lParam 0).
        WM_HSCROLL | WM_VSCROLL => scroll_bar(_parent, msg == WM_VSCROLL, wp).then_some(0),
        WM_NOTIFY => {
            // SAFETY: lp points to the control's NMHDR (and NMUPDOWN for UDN_*).
            let hdr = unsafe { &*(lp as *const NMHDR) };
            if hdr.code == UDN_DELTAPOS {
                let ud = unsafe { &*(lp as *const NMUPDOWN) };
                widgets::spin_step(wh(hdr.hwndFrom), ud.iDelta);
                return Some(1);
            }
            // Dark check boxes: Windows draws their text black, so we draw
            // the label (the box itself comes from the dark theme).
            if hdr.code == NM_CUSTOMDRAW
                && theme::is_dark()
                && reg::role(wh(hdr.hwndFrom)) == Role::Check
            {
                let cd = unsafe { &*(lp as *const NMCUSTOMDRAW) };
                if cd.dwDrawStage == CDDS_PREPAINT {
                    widgets::draw_check(cd);
                    return Some(CDRF_SKIPDEFAULT as LRESULT);
                }
            }
            None
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let ctl = wh(lp as HWND);
            // SAFETY: wp is the control's DC.
            let parent = wh(unsafe { GetParent(hwnd(ctl)) });
            let c = classes::bg_color(parent);
            unsafe {
                SetBkMode(wp as HDC, TRANSPARENT as i32);
                SetBkColor(wp as HDC, c);
                SetTextColor(wp as HDC, classes::colors().text);
            }
            Some(classes::brush(c) as HBRUSH as LRESULT)
        }
        // Edit fields and drop-down lists: dark fields in dark mode (the
        // system colours otherwise).
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX if theme::is_dark() => {
            let c = classes::colors();
            // SAFETY: wp is the control's DC.
            unsafe {
                SetBkColor(wp as HDC, c.field);
                SetTextColor(wp as HDC, c.text);
            }
            Some(classes::brush(c.field) as HBRUSH as LRESULT)
        }
        _ => None,
    }
}

/// Mouse messages on containers: row clicks, list selection, paned dividers.
pub(crate) fn box_mouse(w: W, msg: u32, _wp: WPARAM, lp: LPARAM) -> bool {
    let k = ui_scale();
    let (x, y) = (
        (lp & 0xFFFF) as u16 as i16 as f64 / k,
        ((lp >> 16) & 0xFFFF) as u16 as i16 as f64 / k,
    );
    if let Kind::Paned { vertical, .. } = reg::kind(w) {
        let along = if vertical { y } else { x };
        let first = reg::get(w, |e| e.num[2]).unwrap_or(0.0);
        let on_divider = along >= first && along <= first + layout::DIVIDER;
        match msg {
            WM_SETCURSOR => {
                // The cursor position is not in lp for WM_SETCURSOR.
                let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
                // SAFETY: plain query.
                unsafe { GetCursorPos(&mut p) };
                let (cx, cy) = classes::to_client(w, p.x, p.y);
                let a = if vertical { cy } else { cx } as f64 / k;
                if a >= first && a <= first + layout::DIVIDER {
                    let id = if vertical { IDC_SIZENS } else { IDC_SIZEWE };
                    // SAFETY: stock cursor.
                    unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), id)) };
                    return true;
                }
                return false;
            }
            WM_LBUTTONDOWN if on_divider => {
                DRAG.with(|d| d.set(Some((w, along, first))));
                // SAFETY: our window takes the mouse until release.
                unsafe { SetCapture(hwnd(w)) };
                return true;
            }
            WM_MOUSEMOVE => {
                if let Some((pw, start, size)) = DRAG.with(|d| d.get())
                    && pw == w
                {
                    reg::with(w, |e| e.num[2] = (size + along - start).max(0.0));
                    layout::layout_children(w);
                    return true;
                }
            }
            WM_LBUTTONUP if DRAG.with(|d| d.take()).is_some() => {
                // SAFETY: we hold the capture.
                unsafe { ReleaseCapture() };
                return true;
            }
            _ => {}
        }
        return false;
    }
    if msg != WM_LBUTTONUP {
        return false;
    }
    // A click on a row of a selectable list, or on an action row: the
    // click lands on the innermost box under the pointer (labels and icons
    // let it through), so look from there up to the row.
    let mut a = w;
    while reg::exists(a) {
        // SAFETY: the window's real parent (null / the desktop for a
        // top-level window, which ends the walk; GetParent would give its
        // owner).
        let parent = wh(unsafe { GetAncestor(hwnd(a), GA_PARENT) });
        if let Some(sel) = reg::get(parent, |e| e.on_select.clone()).flatten() {
            let rows = layout::children(parent, false);
            if let Some(i) = rows.iter().position(|r| *r == a) {
                list_select(parent, Some(i));
                if !syncing() {
                    sel(i);
                }
                return true;
            }
        }
        if widgets::activate_row(a) {
            return true;
        }
        a = parent;
    }
    false
}

// --- Theme ----------------------------------------------------------------------------------

/// GTK CSS: nothing to do on Win32 (classes map to drawing in the backend).
pub fn load_css(_css: &str) {}

/// Light only for now (dark mode comes with W4).
pub fn set_scheme(s: Scheme) {
    theme::set_scheme(s);
}

/// The system accent colour (the selection highlight, as switches use),
/// for canvases.
pub fn accent() -> Option<crate::tk::draw::Rgba> {
    let c = classes::accent_color();
    Some(crate::tk::draw::Rgba(
        (c & 0xFF) as f64 / 255.0,
        ((c >> 8) & 0xFF) as f64 / 255.0,
        ((c >> 16) & 0xFF) as f64 / 255.0,
        1.0,
    ))
}

/// Whether the UI is currently dark (for canvas colours).
pub fn is_dark() -> bool {
    theme::is_dark()
}

// --- Windows ----------------------------------------------------------------------------------

/// The toplevel window containing `w`.
pub fn toplevel(w: W) -> W {
    if w.is_null() {
        return w;
    }
    // SAFETY: plain query on our window.
    wh(unsafe { GetAncestor(hwnd(w), GA_ROOT) })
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
    add(end, w);
    // GTK packs end widgets right to left.
    reg::with(end, |e| {
        e.kids.retain(|k| *k != w.0 as usize);
        e.kids.insert(0, w.0 as usize);
    });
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

/// A new top-level window of logical size (width, height) owned by
/// `owner` (if any), with `root` filling it.
pub(crate) fn new_window(title: &str, width: f64, height: f64, root: W, owner: W) -> W {
    let (class, t) = (wide(classes::TOP), wide(title));
    let k = ui_scale();
    let mut r = RECT {
        left: 0,
        top: 0,
        right: (width * k) as i32,
        bottom: (height.max(1.0) * k) as i32,
    };
    let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
    // SAFETY: window rect for a client size; then a top-level window of our class.
    let h = unsafe {
        AdjustWindowRectEx(&mut r, style, 0, WS_EX_CONTROLPARENT);
        CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class.as_ptr(),
            t.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            r.right - r.left,
            r.bottom - r.top,
            hwnd(owner),
            std::ptr::null_mut(),
            hinst(),
            std::ptr::null(),
        )
    };
    assert!(!h.is_null(), "tk: cannot create a window");
    let w = reg::own(wh(h), Kind::Bin, Role::Container);
    shell::set_icon(w);
    if theme::is_dark() {
        theme::window(w);
    }
    WINDOWS.with(|l| l.borrow_mut().push(w));
    reg::with(w, |e| {
        e.num[0] = width;
        e.num[1] = height;
        e.owner = owner.0 as usize;
    });
    add(w, root);
    w
}

/// The window's client area changed: the root fills it.
pub(crate) fn window_resized(win: W) {
    let Some(root) = reg::kids(win).first().copied() else {
        return;
    };
    let (cw, ch) = layout::size(win);
    layout::place(root, 0.0, 0.0, cw, ch);
}

/// Smallest window size (physical px, frame included) its content allows.
pub(crate) fn min_window_size(win: W) -> (i32, i32) {
    let k = ui_scale();
    let (mut mw, mut mh) = reg::kids(win)
        .first()
        .map(|r| layout::min_size(*r))
        .unwrap_or((200.0, 100.0));
    if shell::is_main(win) {
        mw = mw.max(720.0);
        mh = mh.max(480.0);
    }
    let mut r = RECT {
        left: 0,
        top: 0,
        right: (mw * k) as i32,
        bottom: (mh * k) as i32,
    };
    // SAFETY: our window's styles; a rect to grow by the frame.
    unsafe {
        let style = GetWindowLongPtrW(hwnd(win), GWL_STYLE) as u32;
        let ex = GetWindowLongPtrW(hwnd(win), GWL_EXSTYLE) as u32;
        let menu = !GetMenu(hwnd(win)).is_null();
        AdjustWindowRectEx(&mut r, style, menu as i32, ex);
    }
    (r.right - r.left, r.bottom - r.top)
}

pub(crate) fn window_activated(win: W, active: bool) {
    if !active {
        widgets::popup_deactivated(win);
    }
}

/// A modal window (for the photo browser, preferences, dialogs) with a
/// header row; returns (window, header, content box).
pub fn modal_window(parent: W, title: &str, width: i32, height: i32) -> (W, W, W) {
    let header = header_bar(None);
    let content = vbox(0).expand();
    let root = vbox(0);
    add(root, header);
    add(root, separator(super::HORIZONTAL));
    add(root, content);
    // Windows apps call it Settings too.
    let title = if title == "Preferences" {
        "Settings"
    } else {
        title
    };
    let win = new_window(title, width as f64, height as f64, root, toplevel(parent));
    MODALS.with(|m| m.borrow_mut().push(win));
    reg::with(win, |e| e.parts.push(header.0 as usize));
    (win, header, content)
}

/// The most recently opened modal window that is still open.
pub fn top_modal() -> Option<W> {
    MODALS.with(|m| m.borrow().last().copied())
}

pub fn present(win: W) {
    if !is_window(win) {
        return;
    }
    let first = !reg::get(win, |e| e.applied).unwrap_or(true);
    if first {
        reg::with(win, |e| e.applied = true);
        // A modal window whose header row got no buttons: no empty strip.
        let header = reg::part(win, 1);
        if !header.is_null() && reg::exists(header) {
            let empty = [0, 1]
                .iter()
                .all(|i| reg::kids(reg::part(header, *i)).is_empty());
            if empty {
                header.visible(false);
                if let Some(sep) = reg::kids(reg::kids(win)[0]).get(1) {
                    sep.visible(false);
                }
            }
        }
        let [w, h, ..] = reg::get(win, |e| e.num).unwrap_or_default();
        let k = ui_scale();
        let root = reg::kids(win).first().copied();
        // Natural size where the caller left it open (negative).
        let (mut cw, mut ch) = (w, h);
        if let Some(r) = root
            && (w < 0.0 || h < 0.0)
        {
            if cw < 0.0 {
                cw = layout::natural_size(r, 1200.0).0;
            }
            if ch < 0.0 {
                ch = layout::height(r, cw).1.max(80.0);
            }
        }
        let owner = W(reg::get(win, |e| e.owner).unwrap_or(0) as *mut _);
        let mut r = RECT {
            left: 0,
            top: 0,
            right: (cw * k) as i32,
            bottom: (ch * k) as i32,
        };
        // SAFETY: our window's styles.
        unsafe {
            let style = GetWindowLongPtrW(hwnd(win), GWL_STYLE) as u32;
            let menu = !GetMenu(hwnd(win)).is_null();
            AdjustWindowRectEx(&mut r, style, menu as i32, WS_EX_CONTROLPARENT);
        }
        let (fw, fh) = (r.right - r.left, r.bottom - r.top);
        let area = if owner.is_null() {
            work_area(win)
        } else {
            classes::window_rect(owner)
        };
        let x = area.left + (area.right - area.left - fw) / 2;
        let y = area.top + ((area.bottom - area.top - fh) as f64 * 0.4) as i32;
        // SAFETY: our window.
        unsafe {
            SetWindowPos(
                hwnd(win),
                std::ptr::null_mut(),
                x.max(area.left),
                y.max(area.top),
                fw,
                fh,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        if !owner.is_null() && MODALS.with(|m| m.borrow().contains(&win)) {
            // SAFETY: the owner stays disabled while the modal window is open.
            unsafe { EnableWindow(hwnd(owner), 0) };
        }
        window_resized(win);
    }
    // SAFETY: our window.
    unsafe {
        ShowWindow(hwnd(win), SW_SHOW);
        SetForegroundWindow(hwnd(win));
    }
    changed();
}

/// The work area of the monitor `win` is on (physical px).
fn work_area(win: W) -> RECT {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    // SAFETY: MONITORINFO with its size set.
    unsafe {
        let m = MonitorFromWindow(hwnd(win), MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut mi);
        mi.rcWork
    }
}

pub fn close(win: W) {
    let win = if is_window(win) { win } else { toplevel(win) };
    if !is_window(win) {
        return;
    }
    let owner = W(reg::get(win, |e| e.owner).unwrap_or(0) as *mut _);
    if !owner.is_null() {
        // SAFETY: give the owner its input back before this window goes,
        // so Windows activates it instead of another app.
        unsafe { EnableWindow(hwnd(owner), 1) };
    }
    // SAFETY: our window; WM_DESTROY does the rest.
    unsafe { DestroyWindow(hwnd(win)) };
}

pub fn set_title(win: W, title: &str) {
    let t = wide(title);
    // SAFETY: our window, NUL-terminated title.
    unsafe { SetWindowTextW(hwnd(win), t.as_ptr()) };
}

/// Call `f` when the window is closed/destroyed.
pub fn on_destroy(win: W, f: impl Fn() + 'static) {
    reg::with(win, |e| e.destroy.push(Rc::new(f)));
}

/// WM_DESTROY of a top-level window: hooks, then forget its widgets.
pub(crate) fn window_destroyed(win: W) {
    if !reg::exists(win) {
        return;
    }
    MODALS.with(|m| m.borrow_mut().retain(|w| *w != win));
    WINDOWS.with(|m| m.borrow_mut().retain(|w| *w != win));
    let all = reg::subtree(win);
    let hooks: Vec<reg::Cb> = all
        .iter()
        .flat_map(|w| reg::get(*w, |e| e.destroy.clone()).unwrap_or_default())
        .collect();
    for h in hooks {
        h();
    }
    reg::forget(all.iter().map(|w| w.0 as usize));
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

/// The window moved to a monitor with another DPI.
pub(crate) fn dpi_changed(win: W, dpi: u32, suggested: RECT) {
    set_ui_scale(dpi);
    classes::reset_fonts();
    for w in windows() {
        for x in reg::subtree(w) {
            restyle(x);
        }
    }
    // SAFETY: Windows' suggested rect for the new DPI.
    unsafe {
        SetWindowPos(
            hwnd(win),
            std::ptr::null_mut(),
            suggested.left,
            suggested.top,
            suggested.right - suggested.left,
            suggested.bottom - suggested.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
    layout::relayout_all();
}

/// Whether `w` (or a window inside it) has keyboard focus.
pub fn has_focus(w: W) -> bool {
    // SAFETY: plain queries.
    let f = unsafe { GetFocus() };
    !f.is_null() && (f == hwnd(w) || unsafe { IsChild(hwnd(w), f) } != 0)
}

// --- Alerts -------------------------------------------------------------------------------------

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
    if let Some(extra) = extra {
        alert_window(parent, heading, body, responses, extra, f);
        return;
    }
    let id = widgets::task_dialog(toplevel(parent), heading, body, responses);
    f(&id);
}

/// An alert with extra widgets (a task dialog can't hold them): a small
/// dialog window, heading, body, the widgets, buttons (affirmative first,
/// as Windows orders them). Escape and the close button answer with the
/// first response; `f` runs before the window goes, so it can read the
/// extra widgets.
fn alert_window(
    parent: W,
    heading: &str,
    body: &str,
    responses: &[(&str, &str, Appearance)],
    extra: W,
    f: impl Fn(&str) + 'static,
) {
    let f: Rc<dyn Fn(&str)> = Rc::new(f);
    let done = Rc::new(Cell::new(false));
    let root = vbox(12).margin(20);
    add(root, label(heading).class("title-3").xalign(0.0).wrap());
    if !body.is_empty() {
        add(root, label(body).xalign(0.0).wrap());
    }
    add(root, extra);
    let buttons = hbox(8).halign(Align::End).margins(8, 0, 0, 0);
    add(root, buttons);
    let win = new_window("Tile Boss", -1.0, -1.0, root, toplevel(parent));
    // A dialog frame: no resizing, minimizing or maximizing.
    // SAFETY: our window's style bits.
    unsafe {
        let style = GetWindowLongPtrW(hwnd(win), GWL_STYLE) as u32;
        let style = style & !(WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX);
        SetWindowLongPtrW(hwnd(win), GWL_STYLE, style as isize);
    }
    MODALS.with(|m| m.borrow_mut().push(win));
    for (id, text, look) in responses.iter().rev() {
        let (id, f, done) = (id.to_string(), f.clone(), done.clone());
        let answer = move || {
            if !done.replace(true) {
                f(&id);
                close(win);
            }
        };
        let b = if *look == Appearance::Suggested {
            primary_button(text, answer)
        } else {
            button(text, answer)
        };
        add(buttons, b.size(88, -1));
    }
    let cancel = responses.first().map_or("close", |r| r.0).to_string();
    on_destroy(win, move || {
        if !done.replace(true) {
            f(&cancel);
        }
    });
    close_on_escape(win);
    present(win);
}

/// Enter outside a button (IDOK from the dialog manager): click the
/// window's suggested button, if it has one that can be clicked.
pub(crate) fn default_button(win: W) {
    let b = reg::subtree(win).into_iter().find(|x| {
        reg::role(*x) == Role::Button
            && reg::has_class(*x, "suggested-action")
            && x.is_visible()
            && effective_sensitive(*x)
    });
    if let Some(b) = b {
        reg::fire(b);
    }
}

/// A message with one OK button.
pub fn message(parent: W, heading: &str, body: &str) {
    alert(
        parent,
        heading,
        body,
        &[("ok", "OK", Appearance::Suggested)],
        None,
        |_| {},
    );
}

pub(crate) fn segmented(
    items: &[(Option<&str>, &str)],
    selected: usize,
    f: impl Fn(usize) + 'static,
) -> Segmented {
    widgets::segmented(items, selected, f)
}

pub(crate) fn segmented_set(s: &Segmented, i: usize) {
    widgets::segmented_set(s, i)
}

/// Startup: DPI, window classes, message window.
pub(crate) fn init() {
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
    // SAFETY: plain query (the manifest makes the process DPI aware).
    set_ui_scale(unsafe { GetDpiForSystem() });
    classes::register();
    sys::init();
}
