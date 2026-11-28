//! Per-widget data for the AppKit backend, keyed by the view's address:
//! layout properties, kind, callbacks, destroy hooks.
//!
//! Every widget made by tk is registered with one retain held by the
//! registry; [`destroy_tree`] (from `clear` / `remove` / window close) runs
//! the destroy hooks of a removed subtree and gives the retains back.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{Message, msg_send};
use objc2_app_kit::NSView;

use super::super::{Align, W};
use super::draw::Cr;
use super::input::Handlers;

pub type Cb = Rc<dyn Fn()>;
pub type DrawCb = Rc<dyn Fn(&Cr, f64, f64)>;

/// How a view lays out its children (see `layout.rs`).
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
    /// Scrolled window: `parts[0]` NSScrollView, `parts[1]` document view.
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
    /// NSSplitView (the delegate sizes the two panes).
    Paned {
        vertical: bool,
        pos: f64,
        resize_start: bool,
    },
    /// NSButton showing a tk child.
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

#[derive(Default)]
pub struct Entry {
    pub kind: Kind,
    pub p: Props,
    pub label: LabelProps,
    /// Where `add` puts children (group → list, row → suffix box...).
    pub add_to: Option<usize>,
    /// Inner views, meaning depends on the widget.
    pub parts: Vec<usize>,
    pub classes: Vec<String>,
    pub name: String,
    /// Target-action callback (button click, value change, Enter...).
    pub action: Option<Cb>,
    /// Text field edited.
    pub changed: Option<Cb>,
    pub destroy: Vec<Cb>,
    pub draw: Option<DrawCb>,
    pub ev: Handlers,
    pub focusable: bool,
    /// Clicks go to the parent (a tk child inside a button).
    pub passthrough: bool,
    pub selected: bool,
    /// List rows: the list's selection callback, for selectable lists.
    pub on_select: Option<Rc<dyn Fn(usize)>>,
    /// Spin buttons: value, min, max, step, digits.
    pub num: [f64; 5],
    /// The registry holds a retain on this object.
    owned: bool,
    /// Action rows: the control a click on the row toggles.
    pub activates: usize,
    /// Scales: values with a tick mark.
    pub marks: Vec<f64>,
    /// Paned: initial position applied.
    pub applied: bool,
}

thread_local! {
    static REG: RefCell<HashMap<usize, Entry>> = RefCell::new(HashMap::new());
    static PENDING_RELEASE: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static RELEASE_QUEUED: Cell<bool> = const { Cell::new(false) };
}

/// Register a new object; the registry keeps the retain.
pub fn own<T: Message>(obj: Retained<T>, kind: Kind) -> W {
    let p = Retained::into_raw(obj) as usize;
    REG.with(|r| {
        r.borrow_mut().insert(
            p,
            Entry {
                kind,
                owned: true,
                ..Default::default()
            },
        )
    });
    W(p as *mut _)
}

/// Run `f` on the entry of `w` (made on first use for foreign views).
pub fn with<R>(w: W, f: impl FnOnce(&mut Entry) -> R) -> R {
    REG.with(|r| f(r.borrow_mut().entry(w.0 as usize).or_default()))
}

/// Like [`with`], but only for registered objects.
pub fn get<R>(w: W, f: impl FnOnce(&Entry) -> R) -> Option<R> {
    REG.with(|r| r.borrow().get(&(w.0 as usize)).map(f))
}

pub fn kind(w: W) -> Kind {
    get(w, |e| e.kind).unwrap_or_default()
}

pub fn props(w: W) -> Props {
    get(w, |e| e.p).unwrap_or_default()
}

pub fn part(w: W, i: usize) -> W {
    W(get(w, |e| e.parts.get(i).copied().unwrap_or(0)).unwrap_or(0) as *mut _)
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

/// All views in the subtree of `root` (root first).
pub fn subtree(root: &NSView) -> Vec<Retained<NSView>> {
    let mut out = vec![root.retain()];
    let mut i = 0;
    while i < out.len() {
        let v = out[i].clone();
        for c in v.subviews().iter() {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// Run destroy hooks of `root` and everything below it, take it out of its
/// parent and drop the registry's retains (after the current event).
pub fn destroy_tree(root: W) {
    let view = super::view(root);
    let all = subtree(view);
    let hooks: Vec<Cb> = REG.with(|r| {
        let r = r.borrow();
        all.iter()
            .filter_map(|v| r.get(&(Retained::as_ptr(v) as usize)))
            .flat_map(|e| e.destroy.iter().cloned())
            .collect()
    });
    for h in hooks {
        h();
    }
    view.removeFromSuperview();
    forget(all.iter().map(|v| Retained::as_ptr(v) as usize));
}

/// Drop the entries (and retains) of these objects.
pub fn forget(ptrs: impl Iterator<Item = usize>) {
    let owned: Vec<usize> = REG.with(|r| {
        let mut r = r.borrow_mut();
        ptrs.filter_map(|p| r.remove(&p).filter(|e| e.owned).map(|_| p))
            .collect()
    });
    if owned.is_empty() {
        return;
    }
    PENDING_RELEASE.with(|p| p.borrow_mut().extend(owned));
    if !RELEASE_QUEUED.with(|q| q.replace(true)) {
        super::sys::idle_local(|| {
            RELEASE_QUEUED.with(|q| q.set(false));
            let list = PENDING_RELEASE.with(|p| std::mem::take(&mut *p.borrow_mut()));
            for p in list {
                // SAFETY: `own` leaked exactly one retain for each of these.
                unsafe {
                    let _: () = msg_send![p as *mut AnyObject, release];
                }
            }
        });
    }
}
