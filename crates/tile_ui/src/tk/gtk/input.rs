//! Pointer, scroll, gesture and key input for GTK 3 and GTK 4 alike.
//!
//! GTK 3.24 has the same event controllers as GTK 4, only created with the
//! widget as argument and not owned by it (kept alive with object data).

use std::cell::Cell;

use gdl::{P, gtk, gtk3, gtk4, is_gtk4};

use super::W;

pub const SHIFT: u32 = 1;
pub const CTRL: u32 = 4;
pub const ALT: u32 = 8;

pub const KEY_ESCAPE: u32 = 0xff1b;
pub const KEY_DELETE: u32 = 0xffff;
pub const KEY_BACKSPACE: u32 = 0xff08;
pub const KEY_LEFT: u32 = 0xff51;
pub const KEY_UP: u32 = 0xff52;
pub const KEY_RIGHT: u32 = 0xff53;
pub const KEY_DOWN: u32 = 0xff54;
pub const KEY_RETURN: u32 = 0xff0d;

thread_local! {
    static NEXT: Cell<u32> = const { Cell::new(0) };
}

/// Attach controller `c` (made by `make4` or `make3`) to `w`.
fn attach(w: W, make4: impl FnOnce() -> P, make3: impl FnOnce(P) -> P) -> P {
    unsafe {
        if is_gtk4() {
            let c = make4();
            gtk4::gtk_widget_add_controller(w.0, c);
            c
        } else {
            // Button, motion, scroll, smooth scroll, touch, enter/leave, key events.
            gtk3::gtk_widget_add_events(
                w.0,
                (1 << 8)
                    | (1 << 9)
                    | (1 << 2)
                    | (1 << 21)
                    | (1 << 23)
                    | (1 << 22)
                    | (1 << 12)
                    | (1 << 13)
                    | (1 << 10),
            );
            let c = make3(w.0);
            let n = NEXT.with(|n| {
                n.set(n.get() + 1);
                n.get()
            });
            gdl::keep_alive(w.0, &format!("tk-ctrl-{n}"), c);
            c
        }
    }
}

/// Current modifier state (Shift / Ctrl / Alt bits).
pub fn mods(controller: P) -> u32 {
    unsafe {
        if is_gtk4() {
            gtk4::gtk_event_controller_get_current_event_state(controller)
        } else {
            let mut s = 0u32;
            gtk3::gtk_get_current_event_state(&mut s);
            s
        }
    }
}

/// Clicks: `f(n_press, x, y, button, mods)`; `button` 0 = any button.
pub fn on_click(w: W, button: u32, f: impl Fn(i32, f64, f64, u32, u32) + 'static) -> P {
    let c = attach(
        w,
        || unsafe { gtk4::gtk_gesture_click_new() },
        |w| unsafe { gtk3::gtk_gesture_multi_press_new(w) },
    );
    unsafe { gtk::gtk_gesture_single_set_button(c, button) };
    gdl::on_press(c, "pressed", move |n, x, y| {
        let b = unsafe { gtk::gtk_gesture_single_get_current_button(c) };
        f(n, x, y, b, mods(c))
    });
    c
}

/// Released clicks: `f(n_press, x, y, button)`.
pub fn on_release(click: P, f: impl Fn(i32, f64, f64, u32) + 'static) {
    gdl::on_press(click, "released", move |n, x, y| {
        let b = unsafe { gtk::gtk_gesture_single_get_current_button(click) };
        f(n, x, y, b)
    });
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
    let c = attach(
        w,
        || unsafe { gtk4::gtk_gesture_drag_new() },
        |w| unsafe { gtk3::gtk_gesture_drag_new(w) },
    );
    unsafe { gtk::gtk_gesture_single_set_button(c, button) };
    let Drag { begin, update, end } = d;
    gdl::on_f64_f64(c, "drag-begin", move |x, y| {
        let b = unsafe { gtk::gtk_gesture_single_get_current_button(c) };
        begin(x, y, b, mods(c))
    });
    gdl::on_f64_f64(c, "drag-update", update);
    gdl::on_f64_f64(c, "drag-end", end);
    c
}

/// Scroll wheel / touchpad: `f(dx, dy, mods) -> handled`.
pub fn on_scroll(w: W, f: impl Fn(f64, f64, u32) -> bool + 'static) -> P {
    let c = attach(
        w,
        || unsafe { gtk4::gtk_event_controller_scroll_new(3) },
        |w| unsafe { gtk3::gtk_event_controller_scroll_new(w, 3) },
    );
    gdl::on_f64_f64_bool(c, "scroll", move |dx, dy| f(dx, dy, mods(c)));
    c
}

/// Pointer motion `f(x, y)` and leave `leave()`.
pub fn on_motion(w: W, f: impl Fn(f64, f64) + 'static, leave: impl Fn() + 'static) -> P {
    let c = attach(
        w,
        || unsafe { gtk4::gtk_event_controller_motion_new() },
        |w| unsafe { gtk3::gtk_event_controller_motion_new(w) },
    );
    gdl::on_f64_f64(c, "motion", f);
    gdl::on(c, "leave", leave);
    c
}

/// Pinch: `f(scale since begin)`; `begin()`/`end()` around it.
pub fn on_zoom(
    w: W,
    begin: impl Fn() + 'static,
    f: impl Fn(f64) + 'static,
    end: impl Fn() + 'static,
) -> P {
    let c = attach(
        w,
        || unsafe { gtk4::gtk_gesture_zoom_new() },
        |w| unsafe { gtk3::gtk_gesture_zoom_new(w) },
    );
    gdl::on_ptr(c, "begin", move |_| begin());
    gdl::on_f64(c, "scale-changed", f);
    gdl::on_ptr(c, "end", move |_| end());
    c
}

/// Two-finger rotate: `f(angle delta since begin, radians)`.
pub fn on_rotate(w: W, f: impl Fn(f64) + 'static) -> P {
    let c = attach(
        w,
        || unsafe { gtk4::gtk_gesture_rotate_new() },
        |w| unsafe { gtk3::gtk_gesture_rotate_new(w) },
    );
    gdl::on_f64_f64(c, "angle-changed", move |_angle, delta| f(delta));
    c
}

/// Two-finger centre point of a zoom/rotate gesture.
pub fn gesture_center(g: P) -> Option<(f64, f64)> {
    let (mut x, mut y) = (0.0, 0.0);
    (unsafe { gtk::gtk_gesture_get_bounding_box_center(g, &mut x, &mut y) } != 0).then_some((x, y))
}

/// Key presses: `f(keyval, mods) -> handled`.
pub fn on_key(w: W, f: impl Fn(u32, u32) -> bool + 'static) -> P {
    let c = attach(
        w,
        || unsafe { gtk4::gtk_event_controller_key_new() },
        |w| unsafe { gtk3::gtk_event_controller_key_new(w) },
    );
    gdl::on_key(c, "key-pressed", move |keyval, _code, state| {
        f(keyval, state)
    });
    c
}

/// Lower-case a Latin keyval (so Ctrl+Shift+Z matches 'z').
pub fn lower(keyval: u32) -> u32 {
    if (b'A' as u32..=b'Z' as u32).contains(&keyval) {
        keyval + 32
    } else {
        keyval
    }
}

/// Make a widget able to take keyboard focus.
pub fn focusable(w: W) {
    unsafe {
        if is_gtk4() {
            gtk4::gtk_widget_set_focusable(w.0, 1);
        }
        gtk::gtk_widget_set_can_focus(w.0, 1);
    }
}

/// Mouse cursor over `w` (GTK 4 only; ignored on GTK 3).
pub fn set_cursor(w: W, name: &str) {
    if is_gtk4() && gtk4::has::gtk_widget_set_cursor_from_name() {
        let c = gdl::cs(name);
        unsafe {
            gtk4::gtk_widget_set_cursor_from_name(
                w.0,
                if name.is_empty() {
                    std::ptr::null()
                } else {
                    c.as_ptr()
                },
            )
        };
    }
}
