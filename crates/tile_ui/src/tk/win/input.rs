//! Pointer and key input. Keys: handlers registered with [`on_key`] run
//! for the focused window and its ancestors, before the control itself
//! sees the key. Canvas pointer input (clicks, drags, wheel zoom, pinch)
//! comes with W3: the callbacks are stored but not called yet.

use std::ffi::c_void;
use std::rc::Rc;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_MENU, VK_RETURN,
    VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetParent;

use super::super::W;
use super::reg::{self, Role};
use super::{hwnd, wh};
use crate::tk::input::{
    ALT, CTRL, KEY_BACKSPACE, KEY_DELETE, KEY_DOWN, KEY_ESCAPE, KEY_LEFT, KEY_RETURN, KEY_RIGHT,
    KEY_UP, SHIFT, Sim,
};

/// A gesture / controller handle: the window it is attached to.
pub type P = *mut c_void;

type ClickCb = Rc<dyn Fn(i32, f64, f64, u32, u32)>;
type ReleaseCb = Rc<dyn Fn(i32, f64, f64, u32)>;
type ScrollCb = Rc<dyn Fn(f64, f64, u32) -> bool>;
type KeyCb = Rc<dyn Fn(u32, u32) -> bool>;
type MotionCbs = (Rc<dyn Fn(f64, f64)>, Rc<dyn Fn()>);
type ZoomCbs = (Rc<dyn Fn()>, Rc<dyn Fn(f64)>, Rc<dyn Fn()>);

/// Input callbacks of one window.
#[derive(Default)]
#[allow(dead_code)] // pointer callbacks are wired up in W3
pub struct Handlers {
    click: Vec<(u32, ClickCb)>,
    release: Vec<ReleaseCb>,
    drag: Vec<(u32, Rc<Drag>)>,
    scroll: Option<ScrollCb>,
    motion: Option<MotionCbs>,
    zoom: Option<ZoomCbs>,
    rotate: Option<Rc<dyn Fn(f64)>>,
    key: Vec<KeyCb>,
    /// Cursor name set with `set_cursor` ("" = default).
    pub cursor: String,
}

/// Modifier state now (Shift / Ctrl / Alt bits).
pub fn mods(_controller: P) -> u32 {
    // SAFETY: plain key-state queries.
    let down = |vk: u16| unsafe { GetKeyState(vk as i32) } < 0;
    let mut m = 0;
    if down(VK_SHIFT) {
        m |= SHIFT;
    }
    if down(VK_CONTROL) {
        m |= CTRL;
    }
    if down(VK_MENU) {
        m |= ALT;
    }
    m
}

fn handle(w: W) -> P {
    w.0
}

pub fn on_click(w: W, button: u32, f: impl Fn(i32, f64, f64, u32, u32) + 'static) -> P {
    reg::with(w, |e| e.ev.click.push((button, Rc::new(f))));
    handle(w)
}

pub fn on_release(click: P, f: impl Fn(i32, f64, f64, u32) + 'static) {
    reg::with(W(click), |e| e.ev.release.push(Rc::new(f)));
}

/// Drag callbacks: begin(x, y, button, mods), update(dx, dy), end(dx, dy).
pub struct Drag {
    /// (x, y, button, modifiers) at the start.
    pub begin: Box<dyn Fn(f64, f64, u32, u32)>,
    /// Offset from the start.
    pub update: Box<dyn Fn(f64, f64)>,
    /// Final offset.
    pub end: Box<dyn Fn(f64, f64)>,
}

pub fn on_drag(w: W, button: u32, d: Drag) -> P {
    reg::with(w, |e| e.ev.drag.push((button, Rc::new(d))));
    handle(w)
}

pub fn on_scroll(w: W, f: impl Fn(f64, f64, u32) -> bool + 'static) -> P {
    reg::with(w, |e| e.ev.scroll = Some(Rc::new(f)));
    handle(w)
}

pub fn on_motion(w: W, f: impl Fn(f64, f64) + 'static, leave: impl Fn() + 'static) -> P {
    reg::with(w, |e| e.ev.motion = Some((Rc::new(f), Rc::new(leave))));
    handle(w)
}

/// Pinch zoom: `begin`, `scale` (relative to the start), `end`.
pub fn on_zoom(
    w: W,
    begin: impl Fn() + 'static,
    scale: impl Fn(f64) + 'static,
    end: impl Fn() + 'static,
) -> P {
    reg::with(w, |e| {
        e.ev.zoom = Some((Rc::new(begin), Rc::new(scale), Rc::new(end)))
    });
    handle(w)
}

pub fn on_rotate(w: W, f: impl Fn(f64) + 'static) -> P {
    reg::with(w, |e| e.ev.rotate = Some(Rc::new(f)));
    handle(w)
}

/// Centre of the current pinch, in the widget's coordinates.
pub fn gesture_center(_g: P) -> Option<(f64, f64)> {
    None
}

pub fn on_key(w: W, f: impl Fn(u32, u32) -> bool + 'static) -> P {
    reg::with(w, |e| e.ev.key.push(Rc::new(f)));
    handle(w)
}

/// Let `w` take keyboard focus (canvases).
pub fn focusable(w: W) {
    reg::with(w, |e| e.focusable = true);
}

/// Pointer shape over `w` ("grab", "grabbing", "" = default).
pub fn set_cursor(w: W, name: &str) {
    reg::with(w, |e| e.ev.cursor = name.to_string());
}

/// Synthetic pointer input for scripted runs (W3).
pub fn simulate(_w: W, _s: Sim) -> bool {
    false
}

/// A virtual key as a GTK key value (what tk callbacks get).
fn keyval(vk: u32) -> u32 {
    match vk as u16 {
        VK_ESCAPE => KEY_ESCAPE,
        VK_RETURN => KEY_RETURN,
        VK_DELETE => KEY_DELETE,
        VK_BACK => KEY_BACKSPACE,
        VK_LEFT => KEY_LEFT,
        VK_UP => KEY_UP,
        VK_RIGHT => KEY_RIGHT,
        VK_DOWN => KEY_DOWN,
        k @ 0x41..=0x5A => k as u32 + 32,
        k @ 0x30..=0x39 => k as u32,
        k => 0xFE00 + k as u32,
    }
}

/// A key press for `focus` (the window with keyboard focus): Enter in edit
/// fields, then key handlers from `focus` up to its top-level window.
/// Returns true when handled (the control doesn't see it).
pub(crate) fn key_down(focus: W, vk: u32) -> bool {
    let m = mods(std::ptr::null_mut());
    let key = keyval(vk);
    let in_edit = reg::role(focus) == Role::Edit;
    if key == KEY_RETURN && super::widgets::edit_enter(focus) {
        return true;
    }
    // Typing and caret keys belong to the edit field.
    if in_edit && m & (CTRL | ALT) == 0 && key != KEY_ESCAPE && key != KEY_RETURN {
        return false;
    }
    let mut w = focus;
    while !w.is_null() {
        let hs: Vec<KeyCb> = reg::get(w, |e| e.ev.key.clone()).unwrap_or_default();
        for h in hs {
            if h(key, m) {
                return true;
            }
        }
        // SAFETY: parent of our window (null at the top).
        w = wh(unsafe { GetParent(hwnd(w)) });
    }
    false
}
