//! Per-widget data for the Win32 backend, keyed by the window handle:
//! layout properties, kind, children in order, callbacks, destroy hooks.
//!
//! Children are kept here in the order they were added (the layout order);
//! Win32's z-order is not used for that. [`destroy_tree`] runs the destroy
//! hooks of a subtree, destroys its windows and forgets their entries.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyWindow, GetParent, IsWindow};

use super::super::W;
pub use super::super::layout::{Kind, LabelProps, Props};
use super::draw::Cr;
use super::hwnd;
use super::input::Handlers;
pub use crate::model::markup::Run;

pub type Cb = Rc<dyn Fn()>;
pub type DrawCb = Rc<dyn Fn(&Cr, f64, f64)>;

/// What a window is, for drawing, measuring and messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Role {
    /// A tk container (`TkBox`) or a top-level window.
    #[default]
    Container,
    /// Our own label (`TkLabel`).
    Label,
    /// A glyph from the icon font (`TkLabel` showing one character).
    Icon,
    Button,
    /// Push-like check button (toggle, segment).
    Toggle,
    Check,
    /// An edit field (entry, spin text).
    Edit,
    Combo,
    Trackbar,
    UpDown,
    Progress,
    /// Multi-line read-only text.
    Text,
    /// Drawing area.
    Canvas,
    /// A widget not written yet: a labelled placeholder.
    Placeholder,
    /// Toggle switch (`TkSwitch`, drawn by us).
    Switch,
}

#[derive(Default)]
pub struct Entry {
    pub kind: Kind,
    pub role: Role,
    pub p: Props,
    pub label: LabelProps,
    /// Where `add` puts children (group → list, row → suffix box...).
    pub add_to: Option<usize>,
    /// Children in layout order.
    pub kids: Vec<usize>,
    /// Inner windows, meaning depends on the widget.
    pub parts: Vec<usize>,
    /// Top-level windows: the window this one belongs to (kept out of
    /// `parts`, which `subtree` walks).
    pub owner: usize,
    pub classes: Vec<String>,
    pub name: String,
    /// Label text (labels, icons: the glyph).
    pub text: String,
    pub xalign: f32,
    pub ellipsize_middle: bool,
    /// Icon size in logical px (icons).
    pub icon_px: f64,
    /// Click / value-change callback.
    pub action: Option<Cb>,
    /// Text field edited.
    pub changed: Option<Cb>,
    pub destroy: Vec<Cb>,
    pub draw: Option<DrawCb>,
    pub ev: Handlers,
    pub focusable: bool,
    pub selected: bool,
    /// List rows: the list's selection callback, for selectable lists.
    pub on_select: Option<Rc<dyn Fn(usize)>>,
    /// Spin buttons: value, min, max, step, digits; scroll: policies, offsets.
    pub num: [f64; 5],
    /// Action rows: the control a click on the row toggles.
    pub activates: usize,
    /// Paned: initial position applied; windows: shown once.
    pub applied: bool,
    /// Last size (logical px) the widget was given, for size-change checks.
    pub last_size: (f64, f64),
    /// Labels from markup: runs of one style (empty: plain text).
    pub runs: Vec<Run>,
    /// Labels with a Copy menu.
    pub selectable: bool,
    /// Icons and buttons with an icon: the GNOME icon name.
    pub icon_name: String,
}

thread_local! {
    static REG: RefCell<HashMap<usize, Entry>> = RefCell::new(HashMap::new());
}

/// Register a new window.
pub fn own(w: W, kind: Kind, role: Role) -> W {
    REG.with(|r| {
        r.borrow_mut().insert(
            w.0 as usize,
            Entry {
                kind,
                role,
                xalign: 0.5,
                ..Default::default()
            },
        )
    });
    w
}

/// Run `f` on the entry of `w` (made on first use for foreign windows).
pub fn with<R>(w: W, f: impl FnOnce(&mut Entry) -> R) -> R {
    REG.with(|r| f(r.borrow_mut().entry(w.0 as usize).or_default()))
}

/// Like [`with`], but only for registered windows.
pub fn get<R>(w: W, f: impl FnOnce(&Entry) -> R) -> Option<R> {
    REG.with(|r| r.borrow().get(&(w.0 as usize)).map(f))
}

pub fn exists(w: W) -> bool {
    REG.with(|r| r.borrow().contains_key(&(w.0 as usize)))
}

pub fn kind(w: W) -> Kind {
    get(w, |e| e.kind).unwrap_or_default()
}

pub fn role(w: W) -> Role {
    get(w, |e| e.role).unwrap_or_default()
}

pub fn props(w: W) -> Props {
    get(w, |e| e.p).unwrap_or_default()
}

pub fn part(w: W, i: usize) -> W {
    W(get(w, |e| e.parts.get(i).copied().unwrap_or(0)).unwrap_or(0) as *mut _)
}

pub fn kids(w: W) -> Vec<W> {
    get(w, |e| e.kids.iter().map(|k| W(*k as *mut _)).collect()).unwrap_or_default()
}

pub fn has_class(w: W, c: &str) -> bool {
    get(w, |e| e.classes.iter().any(|x| x == c)).unwrap_or(false)
}

/// Call the action callback of `w` (unless refreshing quietly).
pub fn fire(w: W) {
    if super::syncing() {
        return;
    }
    if let Some(f) = get(w, |e| e.action.clone()).flatten() {
        f()
    }
}

pub fn fire_changed(w: W) {
    if super::syncing() {
        return;
    }
    if let Some(f) = get(w, |e| e.changed.clone()).flatten() {
        f()
    }
}

/// `w` and everything below it in the tk tree (root first).
pub fn subtree(root: W) -> Vec<W> {
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() {
        let mut more = kids(out[i]);
        // Inner windows (scroll document, row boxes) belong to the widget.
        more.extend(
            get(out[i], |e| e.parts.clone())
                .unwrap_or_default()
                .into_iter()
                .map(|p| W(p as *mut _))
                .filter(|p| !p.is_null() && !out.contains(p)),
        );
        for k in more {
            if !out.contains(&k) {
                out.push(k);
            }
        }
        i += 1;
    }
    out
}

/// Take `child` out of its parent's child list.
pub fn unlink(child: W) {
    // SAFETY: GetParent on any handle is safe; null for top-levels.
    let parent = W(unsafe { GetParent(hwnd(child)) } as *mut _);
    if !parent.is_null() {
        with(parent, |e| e.kids.retain(|k| *k != child.0 as usize));
    }
}

/// Run destroy hooks of `root` and everything below it, take it out of its
/// parent, destroy the windows and forget the entries.
pub fn destroy_tree(root: W) {
    let all = subtree(root);
    let hooks: Vec<Cb> = REG.with(|r| {
        let r = r.borrow();
        all.iter()
            .filter_map(|w| r.get(&(w.0 as usize)))
            .flat_map(|e| e.destroy.iter().cloned())
            .collect()
    });
    for h in hooks {
        h();
    }
    unlink(root);
    // SAFETY: tk windows belong to this thread; destroying a window also
    // destroys its child windows.
    unsafe {
        if IsWindow(hwnd(root)) != 0 {
            DestroyWindow(hwnd(root));
        }
    }
    forget(all.iter().map(|w| w.0 as usize));
}

/// Drop the entries of these windows.
pub fn forget(ptrs: impl Iterator<Item = usize>) {
    REG.with(|r| {
        let mut r = r.borrow_mut();
        for p in ptrs {
            r.remove(&p);
        }
    });
}
