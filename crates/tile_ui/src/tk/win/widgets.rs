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

/// Pango markup as plain text (tags dropped, entities decoded).
fn strip_markup(m: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in m.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

pub fn markup(m: &str) -> W {
    let l = label("");
    set_markup(l, m);
    l
}

pub fn set_text(l: W, text: &str) {
    let same = reg::get(l, |e| e.text == text).unwrap_or(true);
    if !same {
        reg::with(l, |e| e.text = text.to_string());
        l.redraw();
        changed();
    }
}

/// Markup subset: shown as plain text for now (W2 draws the styles).
pub fn set_markup(l: W, m: &str) {
    set_text(l, &strip_markup(m));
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

    /// Selectable text: needs an edit control (W2); plain label for now.
    pub fn selectable(self) -> W {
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
        "folder" => 0xE8B7,
        "folder-open" => 0xE838,
        "folder-pictures" => 0xE8B9,
        "folder-download" => 0xE896,
        "zoom-fit-best" => 0xE9A6,
        "view-reveal" => 0xE838,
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
        "document-open" => 0xE8E5,
        "tb-portrait" => 0xE7C3,
        "tb-landscape" => 0xE7C4,
        _ => 0xE783,
    };
    char::from_u32(cp).unwrap_or('?')
}

pub fn icon(name: &str, px: i32) -> W {
    let l = new_label(&glyph(name).to_string(), Role::Icon);
    reg::with(l, |e| e.icon_px = px as f64);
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

/// A button with an icon and a label (the label only for now; W2 draws both).
pub fn icon_text_button(_icon_name: &str, text: &str, f: impl Fn() + 'static) -> W {
    button(text, f)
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
    changed();
}

fn set_state(b: W, on: bool) {
    send(b, BM_SETCHECK, if on { 1 } else { 0 }, 0);
}

fn state_of(b: W) -> bool {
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

/// A switch: a check box for now (W2 draws a Windows 11 toggle switch).
pub fn switch(active: bool, f: impl Fn(bool) + 'static) -> W {
    check("", active, f)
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
    set_state(w, !state_of(w));
    reg::fire(w);
    true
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
    h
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
    let class = wide(super::classes::TOP);
    // SAFETY: a popup of our top-level class, owned by the button's window.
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
    win
}

fn show_popup(b: W, win: W) {
    if win.is_visible() {
        win.visible(false);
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
    if POPUPS.with(|p| p.borrow().iter().any(|(_, w)| *w == win)) {
        win.visible(false);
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
    extra: Option<W>,
) -> String {
    if extra.is_some() {
        eprintln!("tk/win: alert extra content not shown yet (W2)");
    }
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
