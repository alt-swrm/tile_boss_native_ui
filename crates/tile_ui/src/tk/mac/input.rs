//! Pointer, scroll, gesture and key input from `TkView` / `TkWindow`
//! event methods. ⌘ plays Ctrl's role (`CTRL` bit), ⌥ is Alt.

use std::cell::Cell;
use std::ffi::c_void;
use std::rc::Rc;

use objc2::AnyThread;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSCursor, NSEvent, NSEventModifierFlags, NSEventPhase, NSEventType, NSScreen, NSTrackingArea,
    NSTrackingAreaOptions,
};
use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{CGEvent, CGEventField, CGEventFlags, CGScrollEventUnit};
use objc2_foundation::{NSPoint, NSRect};

use super::classes::TkView;
use super::reg;
use super::{W, view, wp};
use crate::tk::input::{
    ALT, CTRL, KEY_BACKSPACE, KEY_DELETE, KEY_DOWN, KEY_ESCAPE, KEY_LEFT, KEY_RETURN, KEY_RIGHT,
    KEY_UP, SHIFT, Sim,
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
    /// Pinch session: AppKit sends magnify and rotate as separate event
    /// streams; GTK's zoom gesture spans both (bit 1 = magnify, 2 = rotate).
    pinch: u8,
    /// Button reported for the current press (left with ⌃ = 3).
    down_button: u32,
    scale: f64,
    angle: f64,
    center: Option<(f64, f64)>,
    /// Cursor name set with `set_cursor` ("" = default).
    pub cursor: String,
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

thread_local! {
    /// Modifiers of the last pointer event handled here (GTK's "current
    /// event state"; also right for synthetic events).
    static MODS: Cell<Option<u32>> = const { Cell::new(None) };
    /// Window point used instead of the event's (synthetic scrolls that
    /// AppKit placed elsewhere).
    static AT: Cell<Option<NSPoint>> = const { Cell::new(None) };
}

/// Current modifier state (Shift / Ctrl (= ⌘) / Alt (= ⌥) bits).
pub fn mods(_controller: P) -> u32 {
    MODS.get()
        .unwrap_or_else(|| mods_of(NSEvent::modifierFlags_class()))
}

/// Pointer position of `e` in `v`; also records the event's modifiers.
fn loc(v: &TkView, e: &NSEvent) -> (f64, f64) {
    MODS.set(Some(mods_of(e.modifierFlags())));
    let p = v.convertPoint_fromView(AT.get().unwrap_or_else(|| e.locationInWindow()), None);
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
        | NSTrackingAreaOptions::ActiveInActiveApp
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

/// Mouse cursor over `w` (named like CSS cursors; "" = default). Kept as
/// the view's cursor rect, so AppKit restores it when the pointer comes back.
pub fn set_cursor(w: W, name: &str) {
    if reg::with(w, |e| std::mem::replace(&mut e.ev.cursor, name.to_string())) == name {
        return;
    }
    let v = view(w);
    if let Some(win) = v.window() {
        win.invalidateCursorRectsForView(v);
    }
    // Cursor rects are only re-checked on pointer movement (and not while a
    // button is down): switch now if the pointer is over the view.
    if v.window().is_some_and(|win| {
        let p = v.convertPoint_fromView(win.mouseLocationOutsideOfEventStream(), None);
        v.mouse_inRect(p, v.visibleRect())
    }) {
        cursor(name).set();
    }
}

fn cursor(name: &str) -> Retained<NSCursor> {
    match name {
        "grabbing" => NSCursor::closedHandCursor(),
        "grab" => NSCursor::openHandCursor(),
        "pointer" => NSCursor::pointingHandCursor(),
        "crosshair" => NSCursor::crosshairCursor(),
        "text" => NSCursor::IBeamCursor(),
        _ => NSCursor::arrowCursor(),
    }
}

/// `resetCursorRects` of a TkView.
pub(super) fn reset_cursor_rects(v: &TkView) {
    let name = reg::get(wp(v), |e| e.ev.cursor.clone()).unwrap_or_default();
    if !name.is_empty() {
        v.addCursorRect_cursor(v.visibleRect(), &cursor(&name));
    }
}

// --- Event dispatch from TkView / TkWindow -----------------------------------------

/// ⌃-click is the Mac's secondary click.
pub(super) fn button_of(e: &NSEvent, button: u32) -> u32 {
    if button == 1 && e.modifierFlags().contains(NSEventModifierFlags::Control) {
        3
    } else {
        button
    }
}

pub(super) fn mouse_down(v: &TkView, e: &NSEvent, button: u32) -> bool {
    let w = wp(v);
    let button = button_of(e, button);
    reg::with(w, |en| en.ev.down_button = button);
    let (x, y) = loc(v, e);
    let m = mods(w.0);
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

/// GTK's motion controller also reports the pointer during drags and
/// before scrolls; AppKit sends `mouseMoved:` only with no button down.
fn report_motion(v: &TkView, x: f64, y: f64) {
    if let Some(Some((f, _))) = reg::get(wp(v), |en| en.ev.motion.clone()) {
        f(x, y);
    }
}

pub(super) fn mouse_dragged(v: &TkView, e: &NSEvent) -> bool {
    let w = wp(v);
    let (x, y) = loc(v, e);
    report_motion(v, x, y);
    let Some(Some((x0, y0, b))) = reg::get(w, |en| en.ev.drag_from) else {
        return false;
    };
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
    // The button the press was reported as (⌃-click → 3).
    let button = reg::with(w, |en| {
        if button == 1 {
            en.ev.down_button.max(1)
        } else {
            button
        }
    });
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
    // Canvases zoom/rotate on scroll: momentum after the fingers lift would
    // keep zooming (GTK reports it separately, as deceleration).
    if e.momentumPhase() != NSEventPhase::None {
        return true;
    }
    let (x, y) = loc(v, e);
    report_motion(v, x, y);
    let m = mods(std::ptr::null_mut());
    let (dx, dy) = scroll_delta(
        e.scrollingDeltaX(),
        e.scrollingDeltaY(),
        e.hasPreciseScrollingDeltas(),
        m,
    );
    f(dx, dy, m)
}

/// AppKit scroll deltas → GTK's: positive dy scrolls down, wheel notches
/// are ±1, precise (touchpad) pixels are scaled down. macOS turns
/// Shift+wheel into horizontal scrolling; GTK keeps it vertical.
pub(crate) fn scroll_delta(dx: f64, dy: f64, precise: bool, mods: u32) -> (f64, f64) {
    let k = if precise { 0.1 } else { 1.0 };
    let (dx, dy) = (-dx * k, -dy * k);
    if mods & SHIFT != 0 && dy == 0.0 && !precise {
        (0.0, dx)
    } else {
        (dx, dy)
    }
}

/// Start (`Began`) or finish (`Ended`/`Cancelled`) one stream of the pinch
/// session; `begin`/`end` of the zoom handler run for the whole session.
/// Returns false for events outside a session (a stream that began before
/// the handlers existed).
fn pinch_phase(w: W, bit: u8, phase: NSEventPhase, c: (f64, f64)) -> bool {
    let zoom = reg::get(w, |en| en.ev.zoom.clone()).flatten();
    if phase.contains(NSEventPhase::Began) {
        let first = reg::with(w, |en| {
            let first = en.ev.pinch == 0;
            if first {
                en.ev.scale = 1.0;
                en.ev.angle = 0.0;
            }
            en.ev.pinch |= bit;
            en.ev.center = Some(c);
            first
        });
        if first && let Some((begin, _, _)) = &zoom {
            begin();
        }
    }
    reg::with(w, |en| {
        en.ev.center = Some(c);
        en.ev.pinch & bit != 0
    })
}

fn pinch_done(w: W, bit: u8, phase: NSEventPhase) {
    if !(phase.contains(NSEventPhase::Ended) || phase.contains(NSEventPhase::Cancelled)) {
        return;
    }
    let last = reg::with(w, |en| {
        let was = en.ev.pinch != 0;
        en.ev.pinch &= !bit;
        was && en.ev.pinch == 0
    });
    if last {
        if let Some(Some((_, _, end))) = reg::get(w, |en| en.ev.zoom.clone()) {
            end();
        }
        reg::with(w, |en| en.ev.center = None);
    }
}

pub(super) fn magnify(v: &TkView, e: &NSEvent) -> bool {
    let w = wp(v);
    let Some(Some((_, f, _))) = reg::get(w, |en| en.ev.zoom.clone()) else {
        return false;
    };
    let phase = e.phase();
    if pinch_phase(w, 1, phase, loc(v, e)) {
        let s = reg::with(w, |en| {
            en.ev.scale *= 1.0 + e.magnification();
            en.ev.scale
        });
        f(s);
    }
    pinch_done(w, 1, phase);
    true
}

pub(super) fn rotate(v: &TkView, e: &NSEvent) -> bool {
    let w = wp(v);
    let Some(Some(f)) = reg::get(w, |en| en.ev.rotate.clone()) else {
        return false;
    };
    let phase = e.phase();
    if pinch_phase(w, 2, phase, loc(v, e)) {
        // AppKit: degrees counter-clockwise; GTK: radians clockwise on screen.
        let a = reg::with(w, |en| {
            en.ev.angle -= (e.rotation() as f64).to_radians();
            en.ev.angle
        });
        f(a);
    }
    pinch_done(w, 2, phase);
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

// --- Synthetic input (scripted runs) ------------------------------------------------

fn flags_of(mods: u32) -> NSEventModifierFlags {
    let mut f = NSEventModifierFlags::empty();
    if mods & SHIFT != 0 {
        f |= NSEventModifierFlags::Shift;
    }
    if mods & CTRL != 0 {
        f |= NSEventModifierFlags::Command;
    }
    if mods & ALT != 0 {
        f |= NSEventModifierFlags::Option;
    }
    f
}

/// Send synthetic events to `w`'s window through `sendEvent:`, so they
/// take the real path (hit testing, responder methods, dispatch above).
pub fn simulate(w: W, s: Sim) -> bool {
    let v = view(w);
    let Some(win) = v.window() else {
        return false;
    };
    let at = |x: f64, y: f64| v.convertPoint_toView(NSPoint::new(x, y), None);
    let mouse = |ty: NSEventType, x: f64, y: f64, mods: u32| {
        let e = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            ty,
            at(x, y),
            flags_of(mods),
            0.0,
            win.windowNumber(),
            None,
            0,
            1,
            if ty == NSEventType::LeftMouseUp { 0.0 } else { 1.0 },
        );
        if let Some(e) = e {
            win.sendEvent(&e);
        }
    };
    match s {
        Sim::Click { x, y, mods } => {
            mouse(NSEventType::LeftMouseDown, x, y, mods);
            mouse(NSEventType::LeftMouseUp, x, y, mods);
        }
        Sim::Drag { x, y, dx, dy, mods } => {
            mouse(NSEventType::LeftMouseDown, x, y, mods);
            const STEPS: i32 = 8;
            for i in 1..=STEPS {
                let k = i as f64 / STEPS as f64;
                mouse(NSEventType::LeftMouseDragged, x + dx * k, y + dy * k, mods);
            }
            mouse(NSEventType::LeftMouseUp, x + dx, y + dy, mods);
        }
        Sim::Scroll { x, y, dy, mods } => {
            // CG wheel units: positive scrolls up (content down).
            let Some(e) =
                CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Line, 1, -dy, 0, 0)
            else {
                return false;
            };
            // Global display coordinates: y down from the primary screen's top.
            let p = win.convertPointToScreen(at(x, y));
            let top = NSScreen::screens(MainThreadMarker::from(v))
                .firstObject()
                .map_or(0.0, |s| s.frame().size.height);
            CGEvent::set_location(Some(&e), CGPoint::new(p.x, top - p.y));
            let mut f = CGEventFlags::empty();
            if mods & SHIFT != 0 {
                f |= CGEventFlags::MaskShift;
            }
            if mods & CTRL != 0 {
                f |= CGEventFlags::MaskCommand;
            }
            if mods & ALT != 0 {
                f |= CGEventFlags::MaskAlternate;
            }
            CGEvent::set_flags(Some(&e), f);
            let n = win.windowNumber() as i64;
            for field in [
                CGEventField::MouseEventWindowUnderMousePointer,
                CGEventField::MouseEventWindowUnderMousePointerThatCanHandleThisEvent,
            ] {
                CGEvent::set_integer_value_field(Some(&e), field, n);
            }
            let Some(ev) = NSEvent::eventWithCGEvent(&e) else {
                return false;
            };
            let want = at(x, y);
            let got = ev.locationInWindow();
            if ev.windowNumber() == win.windowNumber()
                && (got.x - want.x).abs() < 1.0
                && (got.y - want.y).abs() < 1.0
            {
                win.sendEvent(&ev);
            } else {
                // Seen on the Intel runner: the converted event lands
                // elsewhere. Deliver it to the view under the point.
                eprintln!(
                    "simulate: scroll event at window {} ({:.0}, {:.0}), want {} ({:.0}, {:.0}); direct",
                    ev.windowNumber(),
                    got.x,
                    got.y,
                    win.windowNumber(),
                    want.x,
                    want.y
                );
                let Some(content) = win.contentView() else {
                    return false;
                };
                let Some(sup) = (unsafe { content.superview() }) else {
                    return false;
                };
                let Some(hit) = content.hitTest(sup.convertPoint_fromView(want, None)) else {
                    return false;
                };
                AT.set(Some(want));
                hit.scrollWheel(&ev);
                AT.set(None);
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{SHIFT, scroll_delta};

    #[test]
    fn scroll_deltas_like_gtk() {
        // Wheel down one notch: AppKit -1, GTK +1.
        assert_eq!(scroll_delta(0.0, -1.0, false, 0), (-0.0, 1.0));
        // Shift+wheel arrives horizontal on macOS; GTK keeps it vertical.
        assert_eq!(scroll_delta(-1.0, 0.0, false, SHIFT), (0.0, 1.0));
        // Touchpad pixels are scaled, never swapped.
        assert_eq!(scroll_delta(-20.0, 0.0, true, SHIFT), (2.0, -0.0));
    }
}
