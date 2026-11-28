//! Pointer, scroll, gesture and key input from `TkView` / `TkWindow`
//! event methods. ⌘ plays Ctrl's role (`CTRL` bit), ⌥ is Alt.

use std::ffi::c_void;
use std::rc::Rc;

use objc2::AnyThread;
use objc2_app_kit::{
    NSCursor, NSEvent, NSEventModifierFlags, NSEventPhase, NSTrackingArea, NSTrackingAreaOptions,
};
use objc2_foundation::NSRect;

use super::classes::TkView;
use super::reg;
use super::{W, view, wp};
use crate::tk::input::{
    ALT, CTRL, KEY_BACKSPACE, KEY_DELETE, KEY_DOWN, KEY_ESCAPE, KEY_LEFT, KEY_RETURN, KEY_RIGHT,
    KEY_UP, SHIFT,
};

/// A gesture / controller handle: the view it is attached to.
pub type P = *mut c_void;

type ClickCb = Rc<dyn Fn(i32, f64, f64, u32, u32)>;
type ReleaseCb = Rc<dyn Fn(i32, f64, f64, u32)>;
type ScrollCb = Rc<dyn Fn(f64, f64, u32) -> bool>;
type MotionCb = (Rc<dyn Fn(f64, f64)>, Rc<dyn Fn()>);
type ZoomCb = (Rc<dyn Fn()>, Rc<dyn Fn(f64)>, Rc<dyn Fn()>);

/// Input callbacks and gesture state of one view.
#[derive(Default)]
pub struct Handlers {
    click: Vec<(u32, ClickCb)>,
    release: Vec<(u32, ReleaseCb)>,
    drag: Vec<(u32, Rc<Drag>)>,
    scroll: Option<ScrollCb>,
    motion: Option<MotionCb>,
    zoom: Option<ZoomCb>,
    rotate: Option<Rc<dyn Fn(f64)>>,
    key: Vec<Rc<dyn Fn(u32, u32) -> bool>>,
    /// Drag in progress: start point and button.
    drag_from: Option<(f64, f64, u32)>,
    scale: f64,
    angle: f64,
    center: Option<(f64, f64)>,
}

fn mods_of(f: NSEventModifierFlags) -> u32 {
    let mut m = 0;
    if f.contains(NSEventModifierFlags::Shift) {
        m |= SHIFT;
    }
    if f.contains(NSEventModifierFlags::Command) {
        m |= CTRL;
    }
    if f.contains(NSEventModifierFlags::Option) {
        m |= ALT;
    }
    m
}

/// Current modifier state (Shift / Ctrl (= ⌘) / Alt (= ⌥) bits).
pub fn mods(_controller: P) -> u32 {
    mods_of(NSEvent::modifierFlags_class())
}

fn loc(v: &TkView, e: &NSEvent) -> (f64, f64) {
    let p = v.convertPoint_fromView(e.locationInWindow(), None);
    (p.x, p.y)
}

fn matches(want: u32, got: u32) -> bool {
    want == 0 || want == got
}

/// Clicks: `f(n_press, x, y, button, mods)`; `button` 0 = any button.
pub fn on_click(w: W, button: u32, f: impl Fn(i32, f64, f64, u32, u32) + 'static) -> P {
    reg::with(w, |e| e.ev.click.push((button, Rc::new(f))));
    w.0
}

/// Released clicks: `f(n_press, x, y, button)`.
pub fn on_release(click: P, f: impl Fn(i32, f64, f64, u32) + 'static) {
    let w = W(click);
    let button = reg::get(w, |e| e.ev.click.last().map_or(0, |c| c.0)).unwrap_or(0);
    reg::with(w, |e| e.ev.release.push((button, Rc::new(f))));
}

/// Callbacks of a drag.
pub struct Drag {
    /// (start x, start y, button, mods)
    pub begin: Box<dyn Fn(f64, f64, u32, u32)>,
    /// (offset x, offset y) from the start point
    pub update: Box<dyn Fn(f64, f64)>,
    /// (offset x, offset y)
    pub end: Box<dyn Fn(f64, f64)>,
}

pub fn on_drag(w: W, button: u32, d: Drag) -> P {
    reg::with(w, |e| e.ev.drag.push((button, Rc::new(d))));
    w.0
}

/// Scroll wheel / touchpad: `f(dx, dy, mods) -> handled`.
pub fn on_scroll(w: W, f: impl Fn(f64, f64, u32) -> bool + 'static) -> P {
    reg::with(w, |e| e.ev.scroll = Some(Rc::new(f)));
    w.0
}

/// Pointer motion `f(x, y)` and leave `leave()`.
pub fn on_motion(w: W, f: impl Fn(f64, f64) + 'static, leave: impl Fn() + 'static) -> P {
    reg::with(w, |e| e.ev.motion = Some((Rc::new(f), Rc::new(leave))));
    let opts = NSTrackingAreaOptions::MouseMoved
        | NSTrackingAreaOptions::MouseEnteredAndExited
        | NSTrackingAreaOptions::ActiveInKeyWindow
        | NSTrackingAreaOptions::InVisibleRect;
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            NSRect::ZERO,
            opts,
            Some(view(w)),
            None,
        )
    };
    view(w).addTrackingArea(&area);
    w.0
}

/// Pinch: `f(scale since begin)`; `begin()`/`end()` around it.
pub fn on_zoom(
    w: W,
    begin: impl Fn() + 'static,
    f: impl Fn(f64) + 'static,
    end: impl Fn() + 'static,
) -> P {
    reg::with(w, |e| {
        e.ev.zoom = Some((Rc::new(begin), Rc::new(f), Rc::new(end)))
    });
    w.0
}

/// Two-finger rotate: `f(angle delta since begin, radians)`.
pub fn on_rotate(w: W, f: impl Fn(f64) + 'static) -> P {
    reg::with(w, |e| e.ev.rotate = Some(Rc::new(f)));
    w.0
}

/// Two-finger centre point of a zoom/rotate gesture.
pub fn gesture_center(g: P) -> Option<(f64, f64)> {
    if g.is_null() {
        return None;
    }
    reg::get(W(g), |e| e.ev.center).flatten()
}

/// Key presses: `f(keyval, mods) -> handled`.
pub fn on_key(w: W, f: impl Fn(u32, u32) -> bool + 'static) -> P {
    reg::with(w, |e| e.ev.key.push(Rc::new(f)));
    w.0
}

/// Make a widget able to take keyboard focus.
pub fn focusable(w: W) {
    reg::with(w, |e| e.focusable = true);
}

/// Mouse cursor (named like CSS cursors; "" = default).
pub fn set_cursor(_w: W, name: &str) {
    let c = match name {
        "grabbing" => NSCursor::closedHandCursor(),
        "grab" => NSCursor::openHandCursor(),
        "pointer" => NSCursor::pointingHandCursor(),
        "crosshair" => NSCursor::crosshairCursor(),
        "text" => NSCursor::IBeamCursor(),
        _ => NSCursor::arrowCursor(),
    };
    c.set();
}

// --- Event dispatch from TkView / TkWindow -----------------------------------------

pub(super) fn mouse_down(v: &TkView, e: &NSEvent, button: u32) -> bool {
    let w = wp(v);
    let (x, y) = loc(v, e);
    let m = mods_of(e.modifierFlags());
    let n = e.clickCount() as i32;
    let (clicks, drags, focusable) = reg::get(w, |en| {
        (
            en.ev
                .click
                .iter()
                .filter(|c| matches(c.0, button))
                .map(|c| c.1.clone())
                .collect::<Vec<_>>(),
            en.ev
                .drag
                .iter()
                .filter(|d| matches(d.0, button))
                .map(|d| d.1.clone())
                .collect::<Vec<_>>(),
            en.focusable,
        )
    })
    .unwrap_or_default();
    if focusable && let Some(win) = v.window() {
        win.makeFirstResponder(Some(v));
    }
    if !drags.is_empty() {
        reg::with(w, |en| en.ev.drag_from = Some((x, y, button)));
    }
    for d in &drags {
        (d.begin)(x, y, button, m);
    }
    for c in &clicks {
        c(n, x, y, button, m);
    }
    if clicks.is_empty() && drags.is_empty() {
        return super::activate_row(w) || select_row(w) || focusable;
    }
    true
}

/// A click on a row of a selectable list selects it.
fn select_row(row: W) -> bool {
    let Some(parent) = (unsafe { view(row).superview() }) else {
        return false;
    };
    let l = wp(&*parent);
    let Some(f) = reg::get(l, |e| e.on_select.clone()).flatten() else {
        return false;
    };
    let kids = super::layout::children(l, true);
    let Some(i) = kids.iter().position(|k| *k == row) else {
        return false;
    };
    super::list_select(l, Some(i));
    if !super::syncing() {
        f(i);
    }
    true
}

pub(super) fn mouse_dragged(v: &TkView, e: &NSEvent) -> bool {
    let w = wp(v);
    let Some(Some((x0, y0, b))) = reg::get(w, |en| en.ev.drag_from) else {
        return false;
    };
    let (x, y) = loc(v, e);
    let drags: Vec<Rc<Drag>> = reg::get(w, |en| {
        en.ev
            .drag
            .iter()
            .filter(|d| matches(d.0, b))
            .map(|d| d.1.clone())
            .collect()
    })
    .unwrap_or_default();
    for d in drags {
        (d.update)(x - x0, y - y0);
    }
    true
}

pub(super) fn mouse_up(v: &TkView, e: &NSEvent, button: u32) -> bool {
    let w = wp(v);
    let (x, y) = loc(v, e);
    let n = e.clickCount() as i32;
    let from = reg::get(w, |en| en.ev.drag_from).flatten();
    let (rels, drags) = reg::get(w, |en| {
        (
            en.ev
                .release
                .iter()
                .filter(|c| matches(c.0, button))
                .map(|c| c.1.clone())
                .collect::<Vec<_>>(),
            en.ev
                .drag
                .iter()
                .filter(|d| matches(d.0, button))
                .map(|d| d.1.clone())
                .collect::<Vec<_>>(),
        )
    })
    .unwrap_or_default();
    let mut handled = !rels.is_empty();
    if let Some((x0, y0, _)) = from {
        reg::with(w, |en| en.ev.drag_from = None);
        for d in &drags {
            (d.end)(x - x0, y - y0);
        }
        handled = true;
    }
    for r in rels {
        r(n, x, y, button);
    }
    handled
}

pub(super) fn mouse_moved(v: &TkView, e: &NSEvent) -> bool {
    let w = wp(v);
    let Some(Some((f, _))) = reg::get(w, |en| en.ev.motion.clone()) else {
        return false;
    };
    let (x, y) = loc(v, e);
    f(x, y);
    true
}

pub(super) fn mouse_exited(v: &TkView) -> bool {
    let Some(Some((_, leave))) = reg::get(wp(v), |en| en.ev.motion.clone()) else {
        return false;
    };
    leave();
    true
}

pub(super) fn scroll_wheel(v: &TkView, e: &NSEvent) -> bool {
    let Some(Some(f)) = reg::get(wp(v), |en| en.ev.scroll.clone()) else {
        return false;
    };
    // GTK: positive dy scrolls down; precise (touchpad) deltas are pixels.
    let k = if e.hasPreciseScrollingDeltas() {
        0.1
    } else {
        1.0
    };
    f(
        -e.scrollingDeltaX() * k,
        -e.scrollingDeltaY() * k,
        mods_of(e.modifierFlags()),
    )
}

pub(super) fn magnify(v: &TkView, e: &NSEvent) -> bool {
    let w = wp(v);
    let Some(Some((begin, f, end))) = reg::get(w, |en| en.ev.zoom.clone()) else {
        return false;
    };
    let c = loc(v, e);
    let phase = e.phase();
    if phase.contains(NSEventPhase::Began) {
        reg::with(w, |en| {
            en.ev.scale = 1.0;
            en.ev.center = Some(c);
        });
        begin();
    }
    let s = reg::with(w, |en| {
        en.ev.center = Some(c);
        en.ev.scale *= 1.0 + e.magnification();
        en.ev.scale
    });
    f(s);
    if phase.contains(NSEventPhase::Ended) || phase.contains(NSEventPhase::Cancelled) {
        end();
        reg::with(w, |en| en.ev.center = None);
    }
    true
}

pub(super) fn rotate(v: &TkView, e: &NSEvent) -> bool {
    let w = wp(v);
    let Some(Some(f)) = reg::get(w, |en| en.ev.rotate.clone()) else {
        return false;
    };
    let c = loc(v, e);
    if e.phase().contains(NSEventPhase::Began) {
        reg::with(w, |en| en.ev.angle = 0.0);
    }
    // AppKit: degrees counter-clockwise; GTK: radians clockwise on screen.
    let a = reg::with(w, |en| {
        en.ev.center = Some(c);
        en.ev.angle -= (e.rotation() as f64).to_radians();
        en.ev.angle
    });
    f(a);
    true
}

/// GDK keyval for a key event.
fn keyval(e: &NSEvent) -> u32 {
    match e.keyCode() {
        53 => KEY_ESCAPE,
        51 => KEY_BACKSPACE,
        117 => KEY_DELETE,
        123 => KEY_LEFT,
        124 => KEY_RIGHT,
        125 => KEY_DOWN,
        126 => KEY_UP,
        36 | 76 => KEY_RETURN,
        _ => e
            .charactersIgnoringModifiers()
            .and_then(|s| s.to_string().chars().next())
            .map_or(0, |c| c as u32),
    }
}

pub(super) fn key_down(w: W, e: &NSEvent) -> bool {
    let keys = reg::get(w, |en| en.ev.key.clone()).unwrap_or_default();
    if keys.is_empty() {
        return false;
    }
    let (k, m) = (keyval(e), mods_of(e.modifierFlags()));
    keys.iter().any(|f| f(k, m))
}
