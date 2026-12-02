//! Simple widgets on the common controls: labels (drawn by us), buttons,
//! toggles, check boxes, spin buttons (edit + up-down), scales (trackbar),
//! entries, drop-downs, progress bars, popovers, toasts, task dialogs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Controls::{
    TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TDF_ALLOW_DIALOG_CANCELLATION,
    TDF_POSITION_RELATIVE_TO_WINDOW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_SETMAXTIPWIDTH,
    TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW, TaskDialogIndirect,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::super::{Align, Appearance, Menu, Segmented, W};
use super::reg::{self, Kind, Role};
use super::{add, adopt, changed, hbox, hwnd, layout, make, send, sys, vbox, wh, wide};

// --- Labels ------------------------------------------------------------------------------

fn new_label(text: &str, role: Role) -> W {
    let l = make(super::classes::LABEL, "", 0, 0, Kind::Leaf, role);
    reg::with(l, |e| e.text = text.to_string());
    l
}

pub fn label(text: &str) -> W {
    new_label(text, Role::Label)
}

pub fn markup(m: &str) -> W {
    let l = label("");
    set_markup(l, m);
    l
}

pub fn set_text(l: W, text: &str) {
    let same = reg::get(l, |e| e.text == text && e.runs.is_empty()).unwrap_or(true);
    if !same {
        reg::with(l, |e| {
            e.text = text.to_string();
            e.runs.clear();
        });
        l.redraw();
        changed();
    }
}

/// Pango markup subset (`model::markup`): one style colours / sizes the
/// whole label, mixed styles are drawn side by side on one line.
pub fn set_markup(l: W, m: &str) {
    let runs = crate::model::markup::parse(m);
    let text: String = runs.iter().map(|r| r.text.as_str()).collect();
    let same = reg::get(l, |e| e.text == text && e.runs == runs).unwrap_or(true);
    if !same {
        reg::with(l, |e| {
            e.text = text;
            e.runs = runs;
        });
        l.redraw();
        changed();
    }
}

impl W {
    pub fn xalign(self, x: f32) -> W {
        reg::with(self, |e| e.xalign = x);
        self.redraw();
        self
    }

    pub fn wrap(self) -> W {
        reg::with(self, |e| e.label.wrap = true);
        changed();
        self
    }

    /// Ellipsize at the end.
    pub fn ellipsize(self) -> W {
        reg::with(self, |e| e.label.ellipsize = true);
        changed();
        self
    }

    pub fn ellipsize_middle(self) -> W {
        reg::with(self, |e| {
            e.label.ellipsize = true;
            e.ellipsize_middle = true;
        });
        changed();
        self
    }

    /// Selectable text: a right click offers Copy.
    pub fn selectable(self) -> W {
        reg::with(self, |e| e.selectable = true);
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

// --- Icons ---------------------------------------------------------------------------------

/// GNOME icon name → Segoe Fluent Icons / Segoe MDL2 Assets glyph (both
/// fonts share these code points).
fn glyph(name: &str) -> char {
    let n = name.trim_end_matches("-symbolic");
    let cp = match n {
        "list-add" => 0xE710,
        "window-close" => 0xE711,
        // E8B7 / E838 are upright (a page-like folder) in Segoe MDL2
        // Assets; these landscape ones are in both fonts.
        "folder" => 0xF12B,
        "folder-open" => 0xED25,
        "folder-pictures" => 0xE8B9,
        "folder-download" => 0xE896,
        "zoom-fit-best" => 0xE9A6,
        "view-reveal" => 0xED25,
        "user-trash" => 0xE74D,
        "image-x-generic" => 0xEB9F,
        "image-missing" => 0xE783,
        "video-x-generic" => 0xE714,
        "go-up" => 0xE74A,
        "go-down" => 0xE74B,
        "go-previous" => 0xE72B,
        "go-next" => 0xE72A,
        "dialog-warning" => 0xE7BA,
        "view-refresh" => 0xE72C,
        "view-paged" => 0xE7C3,
        "view-grid" => 0xE80A,
        "view-more" => 0xE712,
        "open-menu" => 0xE700,
        "user-home" => 0xE80F,
        "user-desktop" => 0xE7F4,
        "object-rotate-right" => 0xE7A6,
        "object-rotate-left" => 0xE7A7,
        "edit-undo" => 0xE7A7,
        "edit-redo" => 0xE7A6,
        "edit-copy" => 0xE8C8,
        "edit-clear-all" => 0xE894,
        "drive-harddisk" | "drive-harddisk-system" => 0xEDA2,
        "document-send" => 0xE724,
        "document-save" => 0xE74E,
        "document-print" => 0xE749,
        "document-open" => 0xE8B5,
        "tb-portrait" => 0xE7C3,
        "tb-landscape" => 0xE7C4,
        _ => 0xE783,
    };
    char::from_u32(cp).unwrap_or('?')
}

pub fn icon(name: &str, px: i32) -> W {
    let l = new_label(&glyph(name).to_string(), Role::Icon);
    reg::with(l, |e| {
        e.icon_px = px as f64;
        e.icon_name = name.to_string();
    });
    l
}

// --- Buttons -------------------------------------------------------------------------------

/// `&` shows as a mnemonic underline in Win32 buttons.
fn button_text(t: &str) -> String {
    t.replace('&', "&&")
}

fn new_button(text: &str, style: u32, role: Role) -> W {
    make(
        "BUTTON",
        &button_text(text),
        WS_TABSTOP | style,
        0,
        Kind::Leaf,
        role,
    )
}

pub fn button(text: &str, f: impl Fn() + 'static) -> W {
    let b = new_button(text, BS_PUSHBUTTON as u32, Role::Button);
    reg::with(b, |e| e.action = Some(Rc::new(f)));
    b
}

/// A suggested-action (accent) button.
pub fn primary_button(text: &str, f: impl Fn() + 'static) -> W {
    let b = new_button(text, BS_DEFPUSHBUTTON as u32, Role::Button).class("suggested-action");
    reg::with(b, |e| e.action = Some(Rc::new(f)));
    b
}

/// A button with an icon and a label (the glyph as the button's image).
pub fn icon_text_button(icon_name: &str, text: &str, f: impl Fn() + 'static) -> W {
    let b = button(text, f);
    reg::with(b, |e| e.icon_name = icon_name.to_string());
    set_button_image(b);
    b
}

/// Give a button the glyph of its icon name as image, in six states
/// (normal, hot, pressed, disabled, default, stylus hot); called again
/// after a DPI change.
pub(crate) fn set_button_image(b: W) {
    use windows_sys::Win32::UI::Controls::{
        BCM_GETIMAGELIST, BCM_SETIMAGELIST, BUTTON_IMAGELIST, BUTTON_IMAGELIST_ALIGN_LEFT,
        ILC_COLOR32, ImageList_Add, ImageList_Create, ImageList_Destroy,
    };
    let name = reg::get(b, |e| e.icon_name.clone()).unwrap_or_default();
    if name.is_empty() {
        return;
    }
    let k = super::ui_scale();
    let side = (16.0 * k).round() as i32;
    let alpha = super::classes::glyph_alpha(glyph(&name), side);
    let normal = super::classes::colors().text;
    let off = super::classes::colors().disabled;
    let mut strip = super::paint::Buf::new(side * 6, side);
    {
        let px = strip.pixels();
        for (state, c) in [normal, normal, normal, off, normal, normal]
            .iter()
            .enumerate()
        {
            let (r, g, bl) = (c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF);
            for y in 0..side {
                for x in 0..side {
                    let a = alpha[(y * side + x) as usize] as u32;
                    // Premultiplied ARGB.
                    px[(y * side * 6 + state as i32 * side + x) as usize] =
                        (a << 24) | ((r * a / 255) << 16) | ((g * a / 255) << 8) | (bl * a / 255);
                }
            }
        }
    }
    let bmp = strip.into_bitmap();
    // SAFETY: a new image list owning a copy of the strip; the button uses
    // it from now on, the previous one is destroyed after the switch.
    unsafe {
        let list = ImageList_Create(side, side, ILC_COLOR32, 6, 0);
        ImageList_Add(list, bmp, std::ptr::null_mut());
        windows_sys::Win32::Graphics::Gdi::DeleteObject(bmp as _);
        let mut old: BUTTON_IMAGELIST = std::mem::zeroed();
        SendMessageW(hwnd(b), BCM_GETIMAGELIST, 0, &mut old as *mut _ as isize);
        let bil = BUTTON_IMAGELIST {
            himl: list,
            margin: windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: (4.0 * k) as i32,
                bottom: 0,
            },
            uAlign: BUTTON_IMAGELIST_ALIGN_LEFT,
        };
        SendMessageW(hwnd(b), BCM_SETIMAGELIST, 0, &bil as *const _ as isize);
        if old.himl != 0 {
            ImageList_Destroy(old.himl);
        }
    }
    changed();
}

/// A flat icon button with a tooltip.
pub fn icon_button(icon_name: &str, tip: &str, f: impl Fn() + 'static) -> W {
    let b = new_button(
        &glyph(icon_name).to_string(),
        BS_PUSHBUTTON as u32,
        Role::Button,
    );
    reg::with(b, |e| {
        e.icon_px = 16.0;
        e.action = Some(Rc::new(f));
    });
    b.class("icon-button").tooltip(tip)
}

pub fn flat(b: W) {
    super::add_class(b, "flat");
}

/// Undo [`flat`] (linked buttons look wrong when one is flat).
pub fn unflat(b: W) {
    super::remove_class(b, "flat");
}

pub fn set_button_label(b: W, text: &str) {
    let t = wide(&button_text(text));
    // SAFETY: our button, NUL-terminated text.
    unsafe { SetWindowTextW(hwnd(b), t.as_ptr()) };
    changed();
}

/// Replace a button's content with `child` (shown on the button, clicks
/// go to the button).
pub fn set_button_child(b: W, child: W) {
    // SAFETY: our button; children are clipped out of its painting.
    unsafe {
        SetWindowTextW(hwnd(b), wide("").as_ptr());
        let style = GetWindowLongPtrW(hwnd(b), GWL_STYLE);
        SetWindowLongPtrW(hwnd(b), GWL_STYLE, style | WS_CLIPCHILDREN as isize);
    }
    for old in reg::kids(b) {
        reg::destroy_tree(old);
    }
    reg::with(b, |e| {
        e.kind = Kind::Button;
        e.p.pad = [4.0, 8.0, 4.0, 8.0];
    });
    adopt(b, child, false);
    // SAFETY: subclass id 1 on our button; removed with the window.
    unsafe {
        windows_sys::Win32::UI::Shell::SetWindowSubclass(hwnd(b), Some(button_subclass), 1, 0);
    }
    changed();
}

/// A button with content windows: when the button repaints (hover,
/// press, focus), its content repaints on the new face too.
unsafe extern "system" fn button_subclass(
    h: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _id: usize,
    _data: usize,
) -> isize {
    use windows_sys::Win32::Graphics::Gdi::{RDW_ALLCHILDREN, RDW_INVALIDATE, RedrawWindow};
    // SAFETY: default processing first, then children of our button.
    unsafe {
        let r = windows_sys::Win32::UI::Shell::DefSubclassProc(h, msg, wp, lp);
        if msg == WM_PAINT {
            for k in reg::kids(wh(h)) {
                RedrawWindow(
                    hwnd(k),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_ALLCHILDREN,
                );
            }
        }
        r
    }
}

/// Is `w` inside a native button (content set with `set_button_child`)?
pub(crate) fn in_button(mut w: W) -> bool {
    while !w.is_null() && reg::exists(w) {
        if matches!(reg::role(w), Role::Button | Role::Toggle) {
            return true;
        }
        // SAFETY: parent of our window.
        w = wh(unsafe { GetParent(hwnd(w)) });
    }
    false
}

fn set_state(b: W, on: bool) {
    if reg::role(b) == Role::Switch {
        if reg::get(b, |e| e.selected != on).unwrap_or(false) {
            reg::with(b, |e| e.selected = on);
            b.redraw();
        }
        return;
    }
    send(b, BM_SETCHECK, if on { 1 } else { 0 }, 0);
}

fn state_of(b: W) -> bool {
    if reg::role(b) == Role::Switch {
        return reg::get(b, |e| e.selected).unwrap_or(false);
    }
    send(b, BM_GETCHECK, 0, 0) == 1
}

pub fn toggle(text: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    let b = new_button(text, (BS_PUSHLIKE | BS_CHECKBOX) as u32, Role::Toggle);
    set_state(b, active);
    reg::with(b, |e| e.action = Some(Rc::new(move || f(state_of(b)))));
    b
}

pub fn set_toggle(b: W, v: bool) {
    set_state(b, v);
}

pub fn toggle_active(b: W) -> bool {
    state_of(b)
}

/// A toggle button showing an icon.
pub fn icon_toggle(icon_name: &str, tip: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    let b = toggle(&glyph(icon_name).to_string(), active, f);
    reg::with(b, |e| e.icon_px = 16.0);
    b.class("icon-button").tooltip(tip)
}

pub fn check(text: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    let b = new_button(text, BS_AUTOCHECKBOX as u32, Role::Check);
    set_state(b, active);
    reg::with(b, |e| e.action = Some(Rc::new(move || f(state_of(b)))));
    b
}

pub fn set_check(b: W, v: bool) {
    set_state(b, v);
}

pub fn check_active(b: W) -> bool {
    state_of(b)
}

/// A Windows 11 style toggle switch (drawn by us).
pub fn switch(active: bool, f: impl Fn(bool) + 'static) -> W {
    let s = make(
        super::classes::SWITCH,
        "",
        WS_TABSTOP,
        0,
        Kind::Leaf,
        Role::Switch,
    );
    reg::with(s, |e| {
        e.selected = active;
        e.action = Some(Rc::new(move || f(state_of(s))));
    });
    s
}

pub fn set_switch(s: W, v: bool) {
    set_state(s, v);
}

/// A click on an action row: toggle its switch / check box.
pub(crate) fn activate_row(row: W) -> bool {
    let w = W(reg::get(row, |e| e.activates).unwrap_or(0) as *mut _);
    if w.is_null() || !super::effective_sensitive(w) {
        return false;
    }
    if reg::role(w) == Role::Switch {
        super::classes::toggle_switch(w);
    } else {
        set_state(w, !state_of(w));
        reg::fire(w);
    }
    true
}

/// Right click on a selectable label: Copy.
pub(crate) fn label_menu(l: W, lp: isize) {
    let (mut x, mut y) = (
        (lp & 0xFFFF) as u16 as i16 as i32,
        ((lp >> 16) & 0xFFFF) as u16 as i16 as i32,
    );
    if lp == -1 {
        // From the keyboard: at the label.
        let r = super::classes::window_rect(l);
        (x, y) = (r.left, r.bottom);
    }
    // SAFETY: a temporary popup menu, destroyed after tracking.
    let id = unsafe {
        let m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, 1, wide("Copy").as_ptr());
        let id = TrackPopupMenuEx(
            m,
            TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN,
            x,
            y,
            hwnd(super::toplevel(l)),
            std::ptr::null(),
        );
        DestroyMenu(m);
        id
    };
    if id == 1 {
        let text = reg::get(l, |e| e.text.clone()).unwrap_or_default();
        sys::copy_text(&text);
    }
}

/// Mutually exclusive choices: linked push-like buttons.
pub(crate) fn segmented(
    items: &[(Option<&str>, &str)],
    selected: usize,
    f: impl Fn(usize) + 'static,
) -> Segmented {
    let row = super::linked();
    let f: Rc<dyn Fn(usize)> = Rc::new(f);
    let buttons: Vec<W> = items
        .iter()
        .map(|(_, text)| new_button(text, (BS_PUSHLIKE | BS_CHECKBOX) as u32, Role::Toggle))
        .collect();
    for (i, b) in buttons.iter().enumerate() {
        set_state(*b, i == selected);
        let (all, f) = (buttons.clone(), f.clone());
        reg::with(*b, |e| {
            e.action = Some(Rc::new(move || {
                for (j, x) in all.iter().enumerate() {
                    set_state(*x, j == i);
                }
                f(i)
            }))
        });
        add(row, *b);
    }
    Segmented {
        widget: row,
        buttons,
    }
}

pub(crate) fn segmented_set(s: &Segmented, i: usize) {
    for (j, b) in s.buttons.iter().enumerate() {
        set_state(*b, j == i);
    }
}

// --- Spin buttons, scales, entries, drop-downs -----------------------------------------------

/// Spin value text with `digits` decimals.
fn spin_text(v: f64, digits: u32) -> String {
    format!("{v:.prec$}", prec = digits as usize)
}

fn window_text(w: W) -> String {
    let mut buf = vec![0u16; 1024];
    // SAFETY: our control; buffer length passed.
    let n = unsafe { GetWindowTextW(hwnd(w), buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn set_window_text(w: W, text: &str) {
    let t = wide(text);
    // SAFETY: our control; NUL-terminated text.
    unsafe { SetWindowTextW(hwnd(w), t.as_ptr()) };
}

/// A number field with up / down arrows.
pub fn spin(
    min: f64,
    max: f64,
    step: f64,
    digits: u32,
    value: f64,
    f: impl Fn(f64) + 'static,
) -> W {
    use windows_sys::Win32::UI::Controls::{UDM_SETRANGE32, UDS_ARROWKEYS, UDS_HOTTRACK};
    let b = hbox(0);
    let edit = make(
        "EDIT",
        &spin_text(value, digits),
        WS_TABSTOP | ES_AUTOHSCROLL as u32 | ES_RIGHT as u32,
        WS_EX_CLIENTEDGE,
        Kind::Leaf,
        Role::Edit,
    );
    let chars = (max.abs().max(min.abs()).log10().floor() as i32 + 2 + digits as i32).max(3);
    reg::with(edit, |e| {
        e.label.width_chars = chars + 1;
        e.parts = vec![b.0 as usize];
    });
    let ud = make(
        "msctls_updown32",
        "",
        UDS_ARROWKEYS | UDS_HOTTRACK,
        0,
        Kind::Leaf,
        Role::UpDown,
    );
    // Any range with min < max: the arrows then report +1 / -1.
    send(ud, UDM_SETRANGE32, 0, 100);
    reg::with(ud, |e| e.parts = vec![b.0 as usize]);
    add(b, edit);
    add(b, ud);
    reg::with(b, |e| {
        e.num = [value, min, max, step, digits as f64];
        e.parts = vec![edit.0 as usize, ud.0 as usize];
        e.action = Some(Rc::new(move || f(spin_value(b))));
    });
    b
}

pub fn set_spin(s: W, v: f64) {
    let digits = reg::get(s, |e| e.num[4]).unwrap_or(0.0) as u32;
    reg::with(s, |e| e.num[0] = v);
    let edit = reg::part(s, 0);
    if !edit.is_null() {
        super::quietly(|| set_window_text(edit, &spin_text(v, digits)));
    }
}

pub fn spin_range(s: W, min: f64, max: f64) {
    reg::with(s, |e| {
        e.num[1] = min;
        e.num[2] = max;
    });
    let v = spin_value(s).clamp(min, max);
    set_spin(s, v);
}

pub fn spin_value(s: W) -> f64 {
    reg::get(s, |e| e.num[0]).unwrap_or(0.0)
}

/// Set a spin button to `v` (clamped) from the user: show it, call back.
fn spin_commit(s: W, v: f64) {
    let [_, min, max, ..] = reg::get(s, |e| e.num).unwrap_or_default();
    let v = v.clamp(min, max);
    let old = spin_value(s);
    set_spin(s, v);
    if v != old {
        reg::fire(s);
    }
}

/// The up-down arrows of a spin button moved by `delta` steps.
pub(crate) fn spin_step(ud: W, delta: i32) {
    let s = reg::part(ud, 0);
    if s.is_null() {
        return;
    }
    let step = reg::get(s, |e| e.num[3]).unwrap_or(1.0);
    spin_commit(s, spin_value(s) + delta as f64 * step);
}

/// The text of a spin button's field was edited and left (or Enter).
pub(crate) fn spin_edited(edit: W) {
    let s = reg::part(edit, 0);
    if s.is_null() || !matches!(reg::kind(s), Kind::Box { .. }) {
        return;
    }
    let text = window_text(edit).replace(',', ".");
    match text.trim().parse::<f64>() {
        Ok(v) => spin_commit(s, v),
        Err(_) => set_spin(s, spin_value(s)),
    }
}

const SCALE_STEPS: f64 = 1000.0;

pub fn scale(min: f64, max: f64, _step: f64, value: f64, f: impl Fn(f64) + 'static) -> W {
    use windows_sys::Win32::UI::Controls::{TBM_SETRANGEMAX, TBM_SETRANGEMIN, TBS_BOTTOM};
    let s = make(
        "msctls_trackbar32",
        "",
        WS_TABSTOP | TBS_BOTTOM,
        0,
        Kind::Leaf,
        Role::Trackbar,
    );
    send(s, TBM_SETRANGEMIN, 0, 0);
    send(s, TBM_SETRANGEMAX, 1, SCALE_STEPS as isize);
    reg::with(s, |e| {
        e.num = [value, min, max, 0.0, 0.0];
        e.action = Some(Rc::new(move || f(reg::get(s, |e| e.num[0]).unwrap_or(0.0))));
    });
    set_scale(s, value);
    s
}

fn scale_pos(s: W, v: f64) -> isize {
    let [_, min, max, ..] = reg::get(s, |e| e.num).unwrap_or_default();
    if max <= min {
        return 0;
    }
    (((v - min) / (max - min)).clamp(0.0, 1.0) * SCALE_STEPS).round() as isize
}

pub fn set_scale(s: W, v: f64) {
    use windows_sys::Win32::UI::Controls::TBM_SETPOS;
    reg::with(s, |e| e.num[0] = v);
    send(s, TBM_SETPOS, 1, scale_pos(s, v));
}

/// A tick mark on a scale at `v` (`TBM_SETTIC`).
pub fn scale_mark(s: W, v: f64) {
    use windows_sys::Win32::UI::Controls::TBM_SETTIC;
    send(s, TBM_SETTIC, 0, scale_pos(s, v));
}

/// A trackbar was moved (WM_HSCROLL to its parent).
pub(crate) fn scrolled_control(ctl: W) {
    if reg::role(ctl) != Role::Trackbar {
        return;
    }
    let pos = send(ctl, WM_USER, 0, 0) /* TBM_GETPOS */ as f64 / SCALE_STEPS;
    let [old, min, max, ..] = reg::get(ctl, |e| e.num).unwrap_or_default();
    let v = min + pos * (max - min);
    if v != old {
        reg::with(ctl, |e| e.num[0] = v);
        reg::fire(ctl);
    }
}

pub fn entry(text: &str, placeholder: &str, f: impl Fn(String) + 'static) -> W {
    use windows_sys::Win32::UI::Controls::EM_SETCUEBANNER;
    let e = make(
        "EDIT",
        text,
        WS_TABSTOP | ES_AUTOHSCROLL as u32,
        WS_EX_CLIENTEDGE,
        Kind::Leaf,
        Role::Edit,
    );
    let cue = wide(placeholder);
    send(e, EM_SETCUEBANNER, 0, cue.as_ptr() as isize);
    reg::with(e, |x| x.changed = Some(Rc::new(move || f(entry_text(e)))));
    e
}

pub fn entry_text(e: W) -> String {
    window_text(e)
}

pub fn set_entry(e: W, text: &str) {
    if entry_text(e) != text {
        super::quietly(|| set_window_text(e, text));
    }
}

/// Call `f` when Enter is pressed in an entry.
pub fn on_activate(e: W, f: impl Fn() + 'static) {
    reg::with(e, |x| x.action = Some(Rc::new(f)));
}

pub fn dropdown(items: &[&str], selected: usize, f: impl Fn(usize) + 'static) -> W {
    let d = make(
        "COMBOBOX",
        "",
        WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        0,
        Kind::Leaf,
        Role::Combo,
    );
    let font = super::classes::label_font(d);
    let mut widest = 0.0f64;
    for it in items {
        let t = wide(it);
        send(d, CB_ADDSTRING, 0, t.as_ptr() as isize);
        widest = widest.max(super::classes::text_size(it, font, None).0);
    }
    send(d, CB_SETCURSEL, selected, 0);
    reg::with(d, |e| {
        e.num[0] = widest;
        e.action = Some(Rc::new(move || {
            f(send(d, CB_GETCURSEL, 0, 0).max(0) as usize)
        }));
    });
    d
}

pub fn set_dropdown(d: W, i: usize) {
    send(d, CB_SETCURSEL, i, 0);
}

/// A notification from a button, edit or combo box (WM_COMMAND).
pub(crate) fn command(ctl: W, code: u32) {
    match reg::role(ctl) {
        Role::Button | Role::Check if code == BN_CLICKED => reg::fire(ctl),
        Role::Toggle if code == BN_CLICKED => {
            set_state(ctl, !state_of(ctl));
            reg::fire(ctl);
        }
        Role::Edit if code == EN_CHANGE => reg::fire_changed(ctl),
        Role::Edit if code == EN_KILLFOCUS => spin_edited(ctl),
        Role::Combo if code == CBN_SELCHANGE => reg::fire(ctl),
        _ => {}
    }
}

/// Enter in an edit field: spin value, or the entry's activate callback.
pub(crate) fn edit_enter(edit: W) -> bool {
    if reg::role(edit) != Role::Edit {
        return false;
    }
    let spin = reg::part(edit, 0);
    if !spin.is_null() && matches!(reg::kind(spin), Kind::Box { .. }) {
        spin_edited(edit);
        return true;
    }
    if reg::get(edit, |e| e.action.is_some()).unwrap_or(false) {
        reg::fire(edit);
        return true;
    }
    false
}

// --- Progress, spinner, text --------------------------------------------------------------------

/// A progress bar with an optional caption below.
pub fn progress() -> W {
    use windows_sys::Win32::UI::Controls::PBM_SETRANGE32;
    let b = vbox(4);
    let bar = make("msctls_progress32", "", 0, 0, Kind::Leaf, Role::Progress);
    send(bar, PBM_SETRANGE32, 0, 1000);
    let caption = label("").class("dim-label").class("caption");
    caption.visible(false);
    add(b, bar);
    add(b, caption);
    reg::with(b, |e| e.parts = vec![bar.0 as usize, caption.0 as usize]);
    b
}

fn set_marquee(bar: W, on: bool) {
    use windows_sys::Win32::UI::Controls::{PBM_SETMARQUEE, PBS_MARQUEE};
    // SAFETY: our progress bar; toggling the marquee style as documented.
    unsafe {
        let style = GetWindowLongPtrW(hwnd(bar), GWL_STYLE);
        let new = if on {
            style | PBS_MARQUEE as isize
        } else {
            style & !(PBS_MARQUEE as isize)
        };
        if new != style {
            SetWindowLongPtrW(hwnd(bar), GWL_STYLE, new);
        }
    }
    send(bar, PBM_SETMARQUEE, on as usize, 30);
}

pub fn set_progress(p: W, fraction: f64, text: Option<&str>) {
    use windows_sys::Win32::UI::Controls::PBM_SETPOS;
    let (bar, caption) = (reg::part(p, 0), reg::part(p, 1));
    if bar.is_null() {
        return;
    }
    set_marquee(bar, false);
    send(
        bar,
        PBM_SETPOS,
        (fraction.clamp(0.0, 1.0) * 1000.0) as usize,
        0,
    );
    match text {
        Some(t) if !t.is_empty() => {
            set_text(caption, t);
            caption.visible(true);
        }
        _ => {
            caption.visible(false);
        }
    }
}

/// Animate a progress bar whose total isn't known.
pub fn progress_pulse(p: W) {
    let bar = reg::part(p, 0);
    if !bar.is_null() {
        set_marquee(bar, true);
    }
}

pub fn spinner() -> W {
    let s = make("msctls_progress32", "", 0, 0, Kind::Leaf, Role::Progress);
    set_marquee(s, true);
    s.size(48, 6)
}

/// Read-only monospace text (error details).
pub fn text_view(text: &str) -> W {
    let t = make(
        "EDIT",
        &text.replace("\r\n", "\n").replace('\n', "\r\n"),
        WS_VSCROLL | ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32,
        WS_EX_CLIENTEDGE,
        Kind::Leaf,
        Role::Text,
    );
    super::add_class(t, "monospace");
    t
}

// --- Tooltips ----------------------------------------------------------------------------------

thread_local! {
    static TOOLTIP: Cell<usize> = const { Cell::new(0) };
}

fn tooltip_window() -> HWND {
    let t = TOOLTIP.with(|t| t.get());
    if t != 0 {
        return t as HWND;
    }
    let class = wide("tooltips_class32");
    // SAFETY: the system tooltip class (Common Controls 6).
    let h = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST,
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            super::hinst(),
            std::ptr::null(),
        )
    };
    // SAFETY: our tooltip; wrap long tips.
    unsafe { SendMessageW(h, TTM_SETMAXTIPWIDTH, 0, 400) };
    TOOLTIP.with(|t| t.set(h as usize));
    if super::theme::is_dark() {
        super::theme::set_theme(h, "DarkMode_Explorer");
    }
    h
}

/// The tooltip follows light / dark.
pub(super) fn retheme_tooltips() {
    let t = TOOLTIP.with(|t| t.get());
    if t != 0 {
        super::theme::set_theme(t as HWND, "DarkMode_Explorer");
    }
}

/// Paint a check box in dark mode: the themed box, then its label in
/// the palette's text colour (custom draw, pre-paint stage).
pub(super) fn draw_check(cd: &windows_sys::Win32::UI::Controls::NMCUSTOMDRAW) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        DT_HIDEPREFIX, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DrawFocusRect, FillRect,
    };
    use windows_sys::Win32::UI::Controls::{
        BP_CHECKBOX, CBS_CHECKEDDISABLED, CBS_CHECKEDHOT, CBS_CHECKEDNORMAL, CBS_CHECKEDPRESSED,
        CBS_UNCHECKEDDISABLED, CBS_UNCHECKEDHOT, CBS_UNCHECKEDNORMAL, CBS_UNCHECKEDPRESSED,
        CDIS_FOCUS, CDIS_HOT, CDIS_SELECTED, CloseThemeData, DrawThemeBackground, GetThemePartSize,
        OpenThemeData, TS_DRAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetParent;
    let h = cd.hdr.hwndFrom;
    let b = super::wh(h);
    let dc = cd.hdc;
    let rc = cd.rc;
    let on = state_of(b);
    let st = cd.uItemState;
    let enabled = super::effective_sensitive(b);
    let state = match (on, enabled, st & CDIS_SELECTED != 0, st & CDIS_HOT != 0) {
        (true, false, ..) => CBS_CHECKEDDISABLED,
        (true, _, true, _) => CBS_CHECKEDPRESSED,
        (true, _, _, true) => CBS_CHECKEDHOT,
        (true, ..) => CBS_CHECKEDNORMAL,
        (false, false, ..) => CBS_UNCHECKEDDISABLED,
        (false, _, true, _) => CBS_UNCHECKEDPRESSED,
        (false, _, _, true) => CBS_UNCHECKEDHOT,
        (false, ..) => CBS_UNCHECKEDNORMAL,
    };
    let c = super::classes::colors();
    // SAFETY: drawing on the control's DC during its paint; the theme
    // handle is closed before returning.
    unsafe {
        let parent = super::wh(GetParent(h));
        FillRect(
            dc,
            &rc,
            super::classes::brush(super::classes::bg_color(parent)),
        );
        let class = wide("Button");
        let theme = OpenThemeData(h, class.as_ptr());
        let k = super::ui_scale();
        let mut side = windows_sys::Win32::Foundation::SIZE {
            cx: (13.0 * k) as i32,
            cy: (13.0 * k) as i32,
        };
        if theme != 0 {
            GetThemePartSize(
                theme,
                dc,
                BP_CHECKBOX,
                state,
                std::ptr::null(),
                TS_DRAW,
                &mut side,
            );
        }
        let top = (rc.top + rc.bottom - side.cy) / 2;
        let bx = RECT {
            left: rc.left,
            top,
            right: rc.left + side.cx,
            bottom: top + side.cy,
        };
        if theme != 0 {
            DrawThemeBackground(theme, dc, BP_CHECKBOX, state, &bx, std::ptr::null());
            CloseThemeData(theme);
        }
        let mut buf = [0u16; 256];
        let n = windows_sys::Win32::UI::WindowsAndMessaging::GetWindowTextW(
            h,
            buf.as_mut_ptr(),
            buf.len() as i32,
        );
        let text = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        let font = super::classes::label_font(b);
        let mut tr = RECT {
            left: bx.right + (4.0 * k) as i32,
            ..rc
        };
        let colour = if enabled { c.text } else { c.disabled };
        super::classes::draw_text_on(
            dc,
            &text,
            font,
            colour,
            &mut tr,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_HIDEPREFIX,
        );
        if st & CDIS_FOCUS != 0 {
            let (tw, th) = super::classes::text_size(&text.replace('&', ""), font, None);
            let (tw, th) = (tw * k, th * k);
            let fr = RECT {
                left: tr.left - 1,
                top: (rc.top + rc.bottom - th as i32) / 2 - 1,
                right: tr.left + tw as i32 + 1,
                bottom: (rc.top + rc.bottom + th as i32) / 2 + 1,
            };
            DrawFocusRect(dc, &fr);
        }
    }
}

pub(crate) fn set_tooltip(w: W, text: &str) {
    if text.is_empty() || matches!(reg::role(w), Role::Label | Role::Icon | Role::Container) {
        return;
    }
    let mut t = wide(text);
    let ti = TTTOOLINFOW {
        cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
        uFlags: TTF_IDISHWND | TTF_SUBCLASS,
        hwnd: hwnd(w),
        uId: w.0 as usize,
        lpszText: t.as_mut_ptr(),
        // SAFETY: all-zero is valid for the remaining fields.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: the tooltip copies the text; the tool is the widget's window.
    unsafe { SendMessageW(tooltip_window(), TTM_ADDTOOLW, 0, &ti as *const _ as isize) };
}

// --- Menus and popovers ----------------------------------------------------------------------------

pub fn menu_button(icon_name: &str, tip: &str, menu: Menu) -> W {
    let b = icon_button(icon_name, tip, || {});
    reg::with(b, |e| {
        e.action = Some(Rc::new(move || {
            let r = super::classes::window_rect(b);
            super::shell::popup_menu(b, &menu, r.left, r.bottom);
        }))
    });
    b
}

thread_local! {
    /// (button, popup window) of each popover button.
    static POPUPS: RefCell<Vec<(W, W)>> = const { RefCell::new(Vec::new()) };
}

/// A button that shows `content` in a popover.
pub fn popover_button(icon_name: &str, text: &str, content: W) -> W {
    let b = if text.is_empty() {
        icon_button(icon_name, "", || {})
    } else {
        button(text, || {})
    };
    let bin = super::tkbox(Kind::Bin);
    add(bin, content.margin(6));
    let popup = Cell::new(W::NULL);
    reg::with(b, |e| {
        e.action = Some(Rc::new(move || {
            if popup.get().is_null() {
                popup.set(make_popup(b, bin));
            }
            show_popup(b, popup.get());
        }))
    });
    b
}

/// A borderless popup window (owned by the button's window) holding `root`.
fn make_popup(b: W, root: W) -> W {
    let class = wide(super::classes::POPUP);
    // SAFETY: a popup of our popup class, owned by the button's window.
    let h = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP | WS_BORDER | WS_CLIPCHILDREN,
            0,
            0,
            10,
            10,
            hwnd(super::toplevel(b)),
            std::ptr::null_mut(),
            super::hinst(),
            std::ptr::null(),
        )
    };
    let win = reg::own(wh(h), Kind::Bin, Role::Container);
    super::WINDOWS.with(|l| l.borrow_mut().push(win));
    adopt(win, root, false);
    POPUPS.with(|p| p.borrow_mut().push((b, win)));
    super::input::on_key(win, move |key, _| {
        if key == crate::tk::input::KEY_ESCAPE && win.is_visible() {
            win.visible(false);
            true
        } else {
            false
        }
    });
    win
}

thread_local! {
    /// When a popup last closed by losing activation (ms tick count).
    static POPUP_CLOSED: Cell<u64> = const { Cell::new(0) };
}

fn ticks() -> u64 {
    // SAFETY: plain query.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}

fn show_popup(b: W, win: W) {
    if win.is_visible() {
        win.visible(false);
        return;
    }
    // A click on the button of an open popup closes it (the popup hides
    // on deactivation just before the click arrives): don't reopen.
    if ticks().saturating_sub(POPUP_CLOSED.with(|c| c.get())) < 250 {
        return;
    }
    let root = reg::kids(win).first().copied().unwrap_or(W::NULL);
    if root.is_null() {
        return;
    }
    let (w, h) = layout::natural_size(root, 480.0);
    let k = super::ui_scale();
    let r = super::classes::window_rect(b);
    // SAFETY: our popup; shown below the button and activated.
    unsafe {
        SetWindowPos(
            hwnd(win),
            HWND_TOP,
            r.left,
            r.bottom + (2.0 * k) as i32,
            (w * k).ceil() as i32 + 2,
            (h * k).ceil() as i32 + 2,
            SWP_SHOWWINDOW,
        );
        SetForegroundWindow(hwnd(win));
    }
    super::window_resized(win);
}

/// A window lost activation: popups close.
pub(crate) fn popup_deactivated(win: W) {
    if POPUPS.with(|p| p.borrow().iter().any(|(_, w)| *w == win)) && win.is_visible() {
        win.visible(false);
        POPUP_CLOSED.with(|c| c.set(ticks()));
    }
}

/// Close the popover of a button made by [`popover_button`].
pub fn popdown(menu_button: W) {
    let win = POPUPS.with(|p| {
        p.borrow()
            .iter()
            .find(|(b, _)| *b == menu_button)
            .map(|x| x.1)
    });
    if let Some(w) = win {
        w.visible(false);
    }
}

/// A flat button for popover menus.
pub fn menu_item(text: &str, f: impl Fn() + 'static) -> W {
    let b = button(text, f);
    flat(b);
    b
}

// --- Status page & toast ---------------------------------------------------------------------------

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
    let o = super::overlay(child);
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

// --- Task dialogs ------------------------------------------------------------------------------------

/// A task dialog with one button per response (affirmative first, as
/// Windows orders them); returns the chosen id (Escape: the first one).
pub(crate) fn task_dialog(
    owner: W,
    heading: &str,
    body: &str,
    responses: &[(&str, &str, Appearance)],
) -> String {
    let labels: Vec<Vec<u16>> = responses.iter().map(|r| wide(&button_text(r.1))).collect();
    // Windows puts the affirmative button first; GTK lists it last.
    let buttons: Vec<TASKDIALOG_BUTTON> = (0..responses.len())
        .rev()
        .map(|i| TASKDIALOG_BUTTON {
            nButtonID: 100 + i as i32,
            pszButtonText: labels[i].as_ptr(),
        })
        .collect();
    let default = responses
        .iter()
        .position(|r| r.2 == Appearance::Suggested)
        .unwrap_or(responses.len().saturating_sub(1));
    let (title, main, content) = (wide("Tile Boss"), wide(heading), wide(body));
    let mut cfg: TASKDIALOGCONFIG = unsafe { std::mem::zeroed() };
    cfg.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
    cfg.hwndParent = hwnd(owner);
    cfg.hInstance = super::hinst();
    cfg.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW;
    cfg.pszWindowTitle = title.as_ptr();
    cfg.pszMainInstruction = main.as_ptr();
    if !body.is_empty() {
        cfg.pszContent = content.as_ptr();
    }
    cfg.cButtons = buttons.len() as u32;
    cfg.pButtons = buttons.as_ptr();
    cfg.nDefaultButton = 100 + default as i32;
    let mut chosen = 0i32;
    // SAFETY: the config and the strings / buttons it points to live
    // until the (modal) call returns.
    let hr = unsafe {
        TaskDialogIndirect(
            &cfg,
            &mut chosen,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    let cancel = responses.first().map_or("close", |r| r.0).to_string();
    if hr < 0 || chosen < 100 {
        return cancel;
    }
    responses
        .get((chosen - 100) as usize)
        .map_or(cancel, |r| r.0.to_string())
}
