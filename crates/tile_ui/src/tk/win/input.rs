//! Pointer, wheel, touch gesture and key input.
//!
//! Canvases get mouse messages in `classes::canvas_proc` → [`canvas_message`]:
//! press / release / move with mouse capture (GTK-style drags: begin at
//! the press, offsets from there), wheel (fractions of a notch from
//! precision touchpads; a touchpad pinch arrives as Ctrl+wheel), leave
//! tracking, cursors, and touchscreen pinch / rotate (`WM_GESTURE`).
//! Keys: handlers registered with [`on_key`] run for the focused window and
//! its ancestors before the control itself sees the key.

use std::cell::Cell;
use std::ffi::c_void;
use std::rc::Rc;

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows_sys::Win32::System::SystemServices::GC_ROTATE;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_MENU,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows_sys::Win32::UI::Input::Touch::{
    CloseGestureInfoHandle, GESTURECONFIG, GESTUREINFO, GID_ROTATE, GID_ZOOM, GetGestureInfo,
    HGESTUREINFO, SetGestureConfig,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::super::W;
use super::reg::{self, Role};
use super::{hwnd, ui_scale, wh};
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

/// Input callbacks and gesture state of one window.
#[derive(Default)]
pub struct Handlers {
    click: Vec<(u32, ClickCb)>,
    release: Vec<(u32, ReleaseCb)>,
    drag: Vec<(u32, Rc<Drag>)>,
    scroll: Option<ScrollCb>,
    motion: Option<MotionCbs>,
    zoom: Option<ZoomCbs>,
    rotate: Option<Rc<dyn Fn(f64)>>,
    key: Vec<KeyCb>,
    /// Drag in progress: start point, button, last offset.
    drag_from: Option<(f64, f64, u32, f64, f64)>,
    /// Leave tracking requested (until WM_MOUSELEAVE).
    tracking: bool,
    /// Touch pinch session (bit 1 = zoom, 2 = rotate), start distance and angle.
    pinch: u8,
    zoom_from: f64,
    angle_from: f64,
    center: Option<(f64, f64)>,
    /// Cursor name set with `set_cursor` ("" = default).
    pub cursor: String,
}

thread_local! {
    /// Modifiers of the mouse message being handled (synthetic ones carry
    /// Alt here, which mouse messages can't).
    static MODS: Cell<Option<u32>> = const { Cell::new(None) };
    static SIM_MODS: Cell<Option<u32>> = const { Cell::new(None) };
}

fn key_mods() -> u32 {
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

/// Modifier state (Shift / Ctrl / Alt bits) of the input being handled.
pub fn mods(_controller: P) -> u32 {
    SIM_MODS
        .get()
        .or_else(|| MODS.get())
        .unwrap_or_else(key_mods)
}

/// Modifiers of a mouse message (`MK_*` in wParam, Alt from the keyboard).
fn mods_of(wp: WPARAM) -> u32 {
    if let Some(m) = SIM_MODS.get() {
        return m;
    }
    let mut m = 0;
    if wp & 0x4 != 0 {
        m |= SHIFT;
    }
    if wp & 0x8 != 0 {
        m |= CTRL;
    }
    // SAFETY: plain key-state query.
    if unsafe { GetKeyState(VK_MENU as i32) } < 0 {
        m |= ALT;
    }
    m
}

fn handle(w: W) -> P {
    w.0
}

fn matches(want: u32, got: u32) -> bool {
    want == 0 || want == got
}

/// Whether `w` has click, release or drag handlers: a box with any gets
/// the mouse messages canvases get.
pub(crate) fn takes_pointer(w: W) -> bool {
    reg::get(w, |e| {
        !e.ev.click.is_empty() || !e.ev.release.is_empty() || !e.ev.drag.is_empty()
    })
    .unwrap_or(false)
}

/// Clicks: `f(n_press, x, y, button, mods)`; `button` 0 = any button.
pub fn on_click(w: W, button: u32, f: impl Fn(i32, f64, f64, u32, u32) + 'static) -> P {
    reg::with(w, |e| e.ev.click.push((button, Rc::new(f))));
    handle(w)
}

/// Released clicks: `f(n_press, x, y, button)`.
pub fn on_release(click: P, f: impl Fn(i32, f64, f64, u32) + 'static) {
    let w = W(click);
    let button = reg::get(w, |e| e.ev.click.last().map_or(0, |c| c.0)).unwrap_or(0);
    reg::with(w, |e| e.ev.release.push((button, Rc::new(f))));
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

/// Two-finger rotation: `f(angle since the start, radians, clockwise)`.
pub fn on_rotate(w: W, f: impl Fn(f64) + 'static) -> P {
    reg::with(w, |e| e.ev.rotate = Some(Rc::new(f)));
    // Windows reports touch rotation only when asked for.
    let cfg = GESTURECONFIG {
        dwID: GID_ROTATE,
        dwWant: GC_ROTATE,
        dwBlock: 0,
    };
    // SAFETY: one config entry for our window.
    unsafe {
        SetGestureConfig(
            hwnd(w),
            0,
            1,
            &cfg,
            std::mem::size_of::<GESTURECONFIG>() as u32,
        )
    };
    handle(w)
}

/// Centre of the current pinch, in the widget's coordinates.
pub fn gesture_center(g: P) -> Option<(f64, f64)> {
    reg::get(W(g), |e| e.ev.center).flatten()
}

pub fn on_key(w: W, f: impl Fn(u32, u32) -> bool + 'static) -> P {
    reg::with(w, |e| e.ev.key.push(Rc::new(f)));
    handle(w)
}

/// Let `w` take keyboard focus (canvases).
pub fn focusable(w: W) {
    reg::with(w, |e| e.focusable = true);
}

fn cursor_id(name: &str) -> Option<windows_sys::core::PCWSTR> {
    Some(match name {
        // Windows has no stock open / closed hand.
        "grab" | "pointer" => IDC_HAND,
        "grabbing" | "move" | "all-scroll" => IDC_SIZEALL,
        "crosshair" => IDC_CROSS,
        "text" => IDC_IBEAM,
        "not-allowed" => IDC_NO,
        _ => return None,
    })
}

fn apply_cursor(name: &str) {
    let id = cursor_id(name).unwrap_or(IDC_ARROW);
    // SAFETY: stock cursor, shared.
    unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), id)) };
}

/// Pointer shape over `w` ("grab", "grabbing", "" = default).
pub fn set_cursor(w: W, name: &str) {
    reg::with(w, |e| e.ev.cursor = name.to_string());
    // Now, if the pointer is over `w` (no WM_SETCURSOR while captured).
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: plain queries.
    let over = unsafe {
        GetCursorPos(&mut p);
        GetCapture() == hwnd(w) || WindowFromPoint(p) == hwnd(w)
    };
    if over {
        apply_cursor(name);
    }
}

// --- Canvas messages -------------------------------------------------------------------------

/// Client point of a mouse message in logical px.
fn point(lp: LPARAM) -> (f64, f64) {
    let k = ui_scale();
    (
        (lp & 0xFFFF) as u16 as i16 as f64 / k,
        ((lp >> 16) & 0xFFFF) as u16 as i16 as f64 / k,
    )
}

/// A message for canvas `w`; `Some` = handled.
pub(crate) fn canvas_message(w: W, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let button = |m: u32| match m {
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK => 1,
        WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MBUTTONDBLCLK => 2,
        _ => 3,
    };
    match msg {
        WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN => {
            MODS.set(Some(mods_of(wp)));
            mouse_down(w, point(lp), button(msg), 1);
            MODS.set(None);
            Some(0)
        }
        WM_LBUTTONDBLCLK | WM_MBUTTONDBLCLK | WM_RBUTTONDBLCLK => {
            MODS.set(Some(mods_of(wp)));
            mouse_down(w, point(lp), button(msg), 2);
            MODS.set(None);
            Some(0)
        }
        WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP => {
            MODS.set(Some(mods_of(wp)));
            mouse_up(w, point(lp), button(msg));
            MODS.set(None);
            // Last button up: give the mouse back.
            if wp & 0x13 == 0 {
                // SAFETY: releases our own capture (no-op otherwise).
                unsafe { ReleaseCapture() };
            }
            Some(0)
        }
        WM_MOUSEMOVE => {
            MODS.set(Some(mods_of(wp)));
            mouse_move(w, point(lp));
            MODS.set(None);
            Some(0)
        }
        WM_MOUSELEAVE => {
            reg::with(w, |e| e.ev.tracking = false);
            if let Some(Some((_, leave))) = reg::get(w, |e| e.ev.motion.clone()) {
                leave();
            }
            Some(0)
        }
        WM_CAPTURECHANGED => {
            // Capture taken away mid-drag (a dialog, Alt+Tab): finish it.
            if let Some(Some((_, _, b, dx, dy))) = reg::get(w, |e| e.ev.drag_from) {
                reg::with(w, |e| e.ev.drag_from = None);
                for d in drags(w, b) {
                    (d.end)(dx, dy);
                }
            }
            Some(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let notches = ((wp >> 16) & 0xFFFF) as u16 as i16 as f64 / WHEEL_DELTA as f64;
            // Screen coordinates → client.
            let mut p = POINT {
                x: (lp & 0xFFFF) as u16 as i16 as i32,
                y: ((lp >> 16) & 0xFFFF) as u16 as i16 as i32,
            };
            // SAFETY: our window, one point.
            unsafe { ScreenToClient(hwnd(w), &mut p) };
            let k = ui_scale();
            let (x, y) = (p.x as f64 / k, p.y as f64 / k);
            let m = mods_of(wp);
            let f = reg::get(w, |e| e.ev.scroll.clone()).flatten()?;
            report_motion(w, x, y);
            // Wheel up is positive on Windows; GTK's dy is positive down.
            let (dx, dy) = if msg == WM_MOUSEWHEEL {
                (0.0, -notches)
            } else {
                (notches, 0.0)
            };
            MODS.set(Some(m));
            let used = f(dx, dy, m);
            MODS.set(None);
            used.then_some(0)
        }
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT => {
            let name = reg::get(w, |e| e.ev.cursor.clone()).unwrap_or_default();
            cursor_id(&name).map(|_| {
                apply_cursor(&name);
                1
            })
        }
        WM_GESTURE => gesture(w, lp as HGESTUREINFO).then_some(0),
        _ => None,
    }
}

fn drags(w: W, button: u32) -> Vec<Rc<Drag>> {
    reg::get(w, |e| {
        e.ev.drag
            .iter()
            .filter(|d| matches(d.0, button))
            .map(|d| d.1.clone())
            .collect()
    })
    .unwrap_or_default()
}

fn mouse_down(w: W, (x, y): (f64, f64), button: u32, n: i32) {
    let m = mods(std::ptr::null_mut());
    let (clicks, focusable) = reg::get(w, |e| {
        (
            e.ev.click
                .iter()
                .filter(|c| matches(c.0, button))
                .map(|c| c.1.clone())
                .collect::<Vec<_>>(),
            e.focusable,
        )
    })
    .unwrap_or_default();
    let ds = drags(w, button);
    // SAFETY: our window takes focus / the mouse until release.
    unsafe {
        if focusable {
            SetFocus(hwnd(w));
        }
        SetCapture(hwnd(w));
    }
    if !ds.is_empty() {
        reg::with(w, |e| e.ev.drag_from = Some((x, y, button, 0.0, 0.0)));
    }
    for d in &ds {
        (d.begin)(x, y, button, m);
    }
    for c in &clicks {
        c(n, x, y, button, m);
    }
}

fn mouse_up(w: W, (x, y): (f64, f64), button: u32) {
    let from = reg::get(w, |e| e.ev.drag_from).flatten();
    let rels: Vec<ReleaseCb> = reg::get(w, |e| {
        e.ev.release
            .iter()
            .filter(|c| matches(c.0, button))
            .map(|c| c.1.clone())
            .collect()
    })
    .unwrap_or_default();
    if let Some((x0, y0, b, _, _)) = from
        && b == button
    {
        reg::with(w, |e| e.ev.drag_from = None);
        for d in drags(w, b) {
            (d.end)(x - x0, y - y0);
        }
    }
    for r in rels {
        r(1, x, y, button);
    }
}

/// GTK's motion controller also reports the pointer during drags and
/// before scrolls.
fn report_motion(w: W, x: f64, y: f64) {
    if let Some(Some((f, _))) = reg::get(w, |e| e.ev.motion.clone()) {
        f(x, y);
    }
}

fn mouse_move(w: W, (x, y): (f64, f64)) {
    let track = reg::with(w, |e| {
        let t = !e.ev.tracking && e.ev.motion.is_some();
        if t {
            e.ev.tracking = true;
        }
        t
    });
    if track {
        let mut t = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd(w),
            dwHoverTime: 0,
        };
        // SAFETY: asks for WM_MOUSELEAVE on our window.
        unsafe { TrackMouseEvent(&mut t) };
    }
    report_motion(w, x, y);
    if let Some(Some((x0, y0, b, _, _))) = reg::get(w, |e| e.ev.drag_from) {
        let (dx, dy) = (x - x0, y - y0);
        reg::with(w, |e| e.ev.drag_from = Some((x0, y0, b, dx, dy)));
        for d in drags(w, b) {
            (d.update)(dx, dy);
        }
    }
}

/// Touchscreen pinch / rotate. Returns true when handled.
fn gesture(w: W, h: HGESTUREINFO) -> bool {
    // SAFETY: GESTUREINFO with its size set; the handle is closed when
    // the message is handled here (else DefWindowProc closes it).
    let gi = unsafe {
        let mut gi: GESTUREINFO = std::mem::zeroed();
        gi.cbSize = std::mem::size_of::<GESTUREINFO>() as u32;
        if GetGestureInfo(h, &mut gi) == 0 {
            return false;
        }
        gi
    };
    let mut p = POINT {
        x: gi.ptsLocation.x as i32,
        y: gi.ptsLocation.y as i32,
    };
    // SAFETY: our window, one point.
    unsafe { ScreenToClient(hwnd(w), &mut p) };
    let k = ui_scale();
    let center = (p.x as f64 / k, p.y as f64 / k);
    let (zoom, rotate) =
        reg::get(w, |e| (e.ev.zoom.clone(), e.ev.rotate.clone())).unwrap_or_default();
    let begin = gi.dwFlags & GF_BEGIN != 0;
    let end = gi.dwFlags & GF_END != 0;
    let bit = match gi.dwID {
        GID_ZOOM if zoom.is_some() => 1u8,
        GID_ROTATE if rotate.is_some() => 2,
        _ => return false,
    };
    let arg = gi.ullArguments as f64;
    let first = reg::with(w, |e| {
        e.ev.center = Some(center);
        let first = begin && e.ev.pinch == 0;
        if begin {
            e.ev.pinch |= bit;
            if bit == 1 {
                e.ev.zoom_from = arg.max(1.0);
            } else {
                e.ev.angle_from = arg;
            }
        }
        first
    });
    if first && let Some((b, _, _)) = &zoom {
        b();
    }
    if bit == 1 {
        let d0 = reg::get(w, |e| e.ev.zoom_from).unwrap_or(1.0);
        if let Some((_, f, _)) = &zoom {
            f(arg / d0);
        }
    } else if let Some(f) = &rotate {
        // Argument: 0..65535 ↔ -2π..2π, counter-clockwise; GTK's is clockwise.
        let rad = |a: f64| a / 65535.0 * 4.0 * std::f64::consts::PI - 2.0 * std::f64::consts::PI;
        let a0 = reg::get(w, |e| e.ev.angle_from).unwrap_or(0.0);
        f(-(rad(arg) - rad(a0)));
    }
    if end {
        let last = reg::with(w, |e| {
            let was = e.ev.pinch != 0;
            e.ev.pinch &= !bit;
            was && e.ev.pinch == 0
        });
        if last {
            if let Some((_, _, e)) = &zoom {
                e();
            }
            reg::with(w, |e| e.ev.center = None);
        }
    }
    // SAFETY: handled here, so we close the handle.
    unsafe { CloseGestureInfoHandle(h) };
    true
}

/// Synthetic input for scripted runs: mouse messages sent straight to the
/// canvas window (no focus or real pointer needed); Alt travels as an
/// override because mouse messages can't carry it.
pub fn simulate(w: W, s: Sim) -> bool {
    if reg::role(w) != Role::Canvas {
        return false;
    }
    let k = ui_scale();
    let lp = |x: f64, y: f64| -> LPARAM {
        let (px, py) = ((x * k).round() as i32, (y * k).round() as i32);
        ((py as u16 as isize) << 16) | (px as u16 as isize)
    };
    let mk = |m: u32| -> WPARAM {
        let mut v = 0;
        if m & SHIFT != 0 {
            v |= 0x4;
        }
        if m & CTRL != 0 {
            v |= 0x8;
        }
        v
    };
    let send = |msg: u32, wp: WPARAM, lp: LPARAM| {
        // SAFETY: a message to our own window, handled synchronously.
        unsafe { SendMessageW(hwnd(w), msg, wp, lp) };
    };
    let mods = match s {
        Sim::Click { mods, .. } | Sim::Drag { mods, .. } | Sim::Scroll { mods, .. } => mods,
    };
    SIM_MODS.set(Some(mods));
    match s {
        Sim::Click { x, y, mods } => {
            send(WM_LBUTTONDOWN, 0x1 | mk(mods), lp(x, y));
            send(WM_LBUTTONUP, mk(mods), lp(x, y));
        }
        Sim::Drag { x, y, dx, dy, mods } => {
            send(WM_LBUTTONDOWN, 0x1 | mk(mods), lp(x, y));
            const STEPS: i32 = 8;
            for i in 1..=STEPS {
                let f = i as f64 / STEPS as f64;
                send(WM_MOUSEMOVE, 0x1 | mk(mods), lp(x + dx * f, y + dy * f));
            }
            send(WM_LBUTTONUP, mk(mods), lp(x + dx, y + dy));
        }
        Sim::Scroll { x, y, dy, mods } => {
            let mut p = POINT {
                x: (x * k).round() as i32,
                y: (y * k).round() as i32,
            };
            // SAFETY: our window, one point.
            unsafe { ClientToScreen(hwnd(w), &mut p) };
            let delta = (-dy * WHEEL_DELTA as i32) as i16 as u16 as usize;
            let screen = ((p.y as u16 as isize) << 16) | (p.x as u16 as isize);
            send(WM_MOUSEWHEEL, (delta << 16) | mk(mods), screen);
        }
    }
    SIM_MODS.set(None);
    true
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

/// Ctrl+A / C / V / X / Z / Y in an edit field: the field's own select
/// all, copy, paste, cut, undo (not the page's or app's shortcuts).
pub(crate) fn edit_owns(focus: W, vk: u32, m: u32) -> bool {
    reg::role(focus) == Role::Edit
        && m == CTRL
        && matches!(vk, 0x41 | 0x43 | 0x56 | 0x58 | 0x5A | 0x59)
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
    if edit_owns(focus, vk, m) {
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
