//! Pointer and key input (W3): stub.

use std::ffi::c_void;

use super::super::W;
use crate::tk::input::Sim;

/// A gesture / controller handle: the view it is attached to.
pub type P = *mut c_void;

/// Input callbacks and gesture state of one view.
#[derive(Default)]
pub struct Handlers {
    _todo: (),
}

/// Current modifier state (Shift / Ctrl / Alt bits).
pub fn mods(_controller: P) -> u32 {
    todo!()
}

/// Clicks: `f(n_press, x, y, button, mods)`; `button` 0 = any button.
pub fn on_click(w: W, button: u32, f: impl Fn(i32, f64, f64, u32, u32) + 'static) -> P {
    todo!()
}

/// Released clicks: `f(n_press, x, y, button)`.
pub fn on_release(click: P, f: impl Fn(i32, f64, f64, u32) + 'static) {
    todo!()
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
    todo!()
}

/// Scroll wheel / touchpad: `f(dx, dy, mods) -> handled`.
pub fn on_scroll(w: W, f: impl Fn(f64, f64, u32) -> bool + 'static) -> P {
    todo!()
}

/// Pointer motion `f(x, y)` and leave `leave()`.
pub fn on_motion(w: W, f: impl Fn(f64, f64) + 'static, leave: impl Fn() + 'static) -> P {
    todo!()
}

/// Pinch: `f(scale since begin)`; `begin()`/`end()` around it.
pub fn on_zoom(
    w: W,
    begin: impl Fn() + 'static,
    f: impl Fn(f64) + 'static,
    end: impl Fn() + 'static,
) -> P {
    todo!()
}

/// Two-finger rotate: `f(angle delta since begin, radians)`.
pub fn on_rotate(w: W, f: impl Fn(f64) + 'static) -> P {
    todo!()
}

/// Two-finger centre point of a zoom/rotate gesture.
pub fn gesture_center(g: P) -> Option<(f64, f64)> {
    todo!()
}

/// Key presses: `f(keyval, mods) -> handled`.
pub fn on_key(w: W, f: impl Fn(u32, u32) -> bool + 'static) -> P {
    todo!()
}

/// Make a widget able to take keyboard focus.
pub fn focusable(w: W) {
    todo!()
}

/// Mouse cursor over `w` (named like CSS cursors; "" = default). Kept as
/// the view's cursor rect, so `WM_SETCURSOR` restores it when the pointer comes back.
pub fn set_cursor(w: W, name: &str) {
    todo!()
}

/// Send synthetic events to `w`'s window through `sendEvent:`, so they
/// take the real path (hit testing, responder methods, dispatch above).
pub fn simulate(w: W, s: Sim) -> bool {
    todo!()
}
