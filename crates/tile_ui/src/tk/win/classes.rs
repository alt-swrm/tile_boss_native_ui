//! Window classes of the Win32 backend and their window procedures:
//! `TkBox` (every tk container), `TkTop` (top-level windows), `TkLabel`
//! (labels and icon glyphs), `TkCanvas` (drawing areas); plus painting,
//! fonts and colours.
//!
//! Containers have no background of their own: each paints what its
//! ancestors draw at its place (page colour, a card, a selected row), so a
//! row looks transparent on its card and a label on whatever is behind it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontIndirectW, CreatePen, CreateSolidBrush, DT_CALCRECT, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_PATH_ELLIPSIS, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC, GetStockObject, GetTextFaceW,
    HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect, LOGFONTW, MapWindowPoints, NULL_BRUSH,
    PAINTSTRUCT, PS_SOLID, ReleaseDC, RoundRect, ScreenToClient, SelectObject, SetBkMode,
    SetTextColor, SetViewportOrgEx, TRANSPARENT,
};
use windows_sys::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, DefWindowProcW, GetClientRect, GetParent, GetWindowRect, HTTRANSPARENT, IDC_ARROW,
    LoadCursorW, MINMAXINFO, NONCLIENTMETRICSW, RegisterClassW, SPI_GETNONCLIENTMETRICS,
    WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLORSTATIC, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_HSCROLL, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_NOTIFY, WM_PAINT, WM_SETCURSOR,
    WM_SIZE, WM_VSCROLL, WNDCLASSW,
};

use super::super::W;
use super::reg::{self, Kind, Role};
use super::{hinst, hwnd, layout, ui_scale, wide};

pub const BOX: &str = "TkBox";
pub const TOP: &str = "TkTop";
pub const LABEL: &str = "TkLabel";
pub const CANVAS: &str = "TkCanvas";

/// Register the window classes (once, at startup).
pub fn register() {
    for (name, proc_) in [
        (BOX, box_proc as WndProc),
        (TOP, top_proc as WndProc),
        (LABEL, label_proc as WndProc),
        (CANVAS, canvas_proc as WndProc),
    ] {
        let class = wide(name);
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc_),
            hInstance: hinst(),
            // SAFETY: stock cursor.
            hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) },
            lpszClassName: class.as_ptr(),
            // SAFETY: all-zero is valid for the remaining fields.
            ..unsafe { std::mem::zeroed() }
        };
        // SAFETY: valid class description; the name outlives the call.
        unsafe { RegisterClassW(&wc) };
    }
}

type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

fn w(h: HWND) -> W {
    W(h as *mut _)
}

// --- Colours -------------------------------------------------------------------------

/// An RGB colour as GDI wants it.
pub fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

/// The palette (light; dark comes with W4).
pub struct Colors {
    pub page: COLORREF,
    pub card: COLORREF,
    pub card_border: COLORREF,
    pub separator: COLORREF,
    pub text: COLORREF,
    pub dim: COLORREF,
    pub error: COLORREF,
    pub warning: COLORREF,
    pub ok: COLORREF,
    pub selected: COLORREF,
    pub osd: COLORREF,
    pub osd_text: COLORREF,
    pub placeholder: COLORREF,
}

pub fn colors() -> Colors {
    Colors {
        page: rgb(243, 243, 243),
        card: rgb(251, 251, 251),
        card_border: rgb(229, 229, 229),
        separator: rgb(229, 229, 229),
        text: rgb(26, 26, 26),
        dim: rgb(96, 96, 96),
        error: rgb(196, 43, 28),
        warning: rgb(157, 93, 0),
        ok: rgb(15, 123, 15),
        selected: rgb(230, 230, 230),
        osd: rgb(44, 44, 44),
        osd_text: rgb(255, 255, 255),
        placeholder: rgb(200, 120, 0),
    }
}

thread_local! {
    static BRUSHES: RefCell<HashMap<COLORREF, HBRUSH>> = RefCell::new(HashMap::new());
}

/// A cached solid brush.
pub fn brush(c: COLORREF) -> HBRUSH {
    BRUSHES.with(|b| {
        // SAFETY: kept for the life of the process.
        *b.borrow_mut()
            .entry(c)
            .or_insert_with(|| unsafe { CreateSolidBrush(c) })
    })
}

/// Is `w` (or an ancestor) inside a boxed list's card?
fn on_card(mut x: W) -> bool {
    while !x.is_null() {
        if reg::kind(x) == Kind::List && reg::has_class(x, "boxed-list") {
            return true;
        }
        // SAFETY: parent of a window of ours (null at the top).
        x = w(unsafe { GetParent(hwnd(x)) });
    }
    false
}

/// The colour behind native controls in `parent` (for WM_CTLCOLOR*).
pub fn bg_color(parent: W) -> COLORREF {
    if on_card(parent) {
        colors().card
    } else {
        colors().page
    }
}

// --- Fonts ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FontKey {
    px: i32,
    bold: bool,
    mono: bool,
    icon: bool,
}

thread_local! {
    static FONTS: RefCell<HashMap<FontKey, HFONT>> = RefCell::new(HashMap::new());
    static BASE: Cell<Option<(f64, [u16; 32])>> = const { Cell::new(None) };
    static ICON_FACE: RefCell<Option<Vec<u16>>> = const { RefCell::new(None) };
}

/// The system's message font at 96 dpi: (size in logical px, face).
fn base_font() -> (f64, [u16; 32]) {
    if let Some(b) = BASE.with(|b| b.get()) {
        return b;
    }
    // SAFETY: NONCLIENTMETRICSW with its size set, as documented.
    let b = unsafe {
        let mut m: NONCLIENTMETRICSW = std::mem::zeroed();
        m.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
        if SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS,
            m.cbSize,
            (&mut m as *mut NONCLIENTMETRICSW).cast(),
            0,
            96,
        ) != 0
        {
            (
                (m.lfMessageFont.lfHeight.unsigned_abs() as f64).max(11.0),
                m.lfMessageFont.lfFaceName,
            )
        } else {
            let mut face = [0u16; 32];
            for (d, s) in face.iter_mut().zip("Segoe UI".encode_utf16()) {
                *d = s;
            }
            (12.0, face)
        }
    };
    BASE.with(|c| c.set(Some(b)));
    b
}

/// Body text size in logical px (the system message font, 12 px usually).
pub fn base_px() -> f64 {
    base_font().0
}

/// The icon font: Segoe Fluent Icons (Windows 11), else Segoe MDL2 Assets.
fn icon_face() -> Vec<u16> {
    if let Some(f) = ICON_FACE.with(|f| f.borrow().clone()) {
        return f;
    }
    let pick = |name: &str| -> bool {
        let f = make_font(&wide(name), 16, false);
        let mut got = [0u16; 64];
        // SAFETY: screen DC, font selected and restored; buffer length passed.
        let n = unsafe {
            let dc = GetDC(std::ptr::null_mut());
            let old = SelectObject(dc, f as HGDIOBJ);
            let n = GetTextFaceW(dc, got.len() as i32, got.as_mut_ptr());
            SelectObject(dc, old);
            ReleaseDC(std::ptr::null_mut(), dc);
            DeleteObject(f as HGDIOBJ);
            n
        };
        let got = String::from_utf16_lossy(&got[..(n.max(1) - 1) as usize]);
        got.eq_ignore_ascii_case(name)
    };
    let name = if pick("Segoe Fluent Icons") {
        "Segoe Fluent Icons"
    } else {
        "Segoe MDL2 Assets"
    };
    let f = wide(name);
    ICON_FACE.with(|c| *c.borrow_mut() = Some(f.clone()));
    f
}

fn make_font(face: &[u16], px: i32, bold: bool) -> HFONT {
    // SAFETY: LOGFONTW is plain data; the face is copied in (max 31 chars).
    unsafe {
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -px;
        lf.lfWeight = if bold { 600 } else { 400 };
        lf.lfQuality = 5; // CLEARTYPE_QUALITY
        for (d, s) in lf.lfFaceName.iter_mut().zip(face.iter().take(31)) {
            *d = *s;
        }
        CreateFontIndirectW(&lf)
    }
}

/// A font of `size` logical px at the current scale.
pub fn font(size: f64, bold: bool, mono: bool, icon: bool) -> HFONT {
    let key = FontKey {
        px: (size * ui_scale()).round() as i32,
        bold,
        mono,
        icon,
    };
    if let Some(f) = FONTS.with(|f| f.borrow().get(&key).copied()) {
        return f;
    }
    let face = if icon {
        icon_face()
    } else if mono {
        wide("Consolas")
    } else {
        let (_, face) = base_font();
        face.to_vec()
    };
    let f = make_font(&face, key.px, bold);
    FONTS.with(|c| c.borrow_mut().insert(key, f));
    f
}

/// Forget fonts made for another scale (after a DPI change).
pub fn reset_fonts() {
    FONTS.with(|f| {
        for (_, h) in f.borrow_mut().drain() {
            // SAFETY: our own fonts; windows using them get new ones on relayout.
            unsafe { DeleteObject(h as HGDIOBJ) };
        }
    });
}

/// Text size and weight for a widget's style classes (GTK / Adwaita names).
pub fn label_font(x: W) -> HFONT {
    let has = |c: &str| reg::has_class(x, c);
    let b = base_px();
    if reg::role(x) == Role::Icon || reg::has_class(x, "icon-button") {
        let px = reg::get(x, |e| e.icon_px).unwrap_or(16.0);
        return font(px, false, false, true);
    }
    let size = if has("title-1") {
        b * 2.0
    } else if has("title-2") {
        b * 1.55
    } else if has("title-3") {
        b * 1.3
    } else if has("caption") || has("subtitle") || has("pill") {
        b * 0.9
    } else {
        b * 1.1
    };
    let bold = has("heading") || has("title") || has("title-1") || has("title-2") || has("title-3");
    font(size, bold, has("monospace"), false)
}

fn label_color(x: W) -> COLORREF {
    let c = colors();
    let has = |cl: &str| reg::has_class(x, cl);
    // Text on the dark toast card.
    let mut p = x;
    while !p.is_null() {
        if reg::has_class(p, "osd") {
            return c.osd_text;
        }
        // SAFETY: parent of our window.
        p = w(unsafe { GetParent(hwnd(p)) });
    }
    if !super::effective_sensitive(x) {
        rgb(160, 160, 160)
    } else if has("error") || has("badge-error") {
        c.error
    } else if has("warning") {
        c.warning
    } else if has("badge-ok") {
        c.ok
    } else if has("dim-label") {
        c.dim
    } else if reg::role(x) == Role::Placeholder {
        c.placeholder
    } else {
        c.text
    }
}

// --- Text measuring ---------------------------------------------------------------------

/// Size of `text` in logical px with `font`, wrapped at `wrap_w` (if given).
pub fn text_size(text: &str, f: HFONT, wrap_w: Option<f64>) -> (f64, f64) {
    let s = ui_scale();
    let t = wide(text);
    let mut r = RECT {
        left: 0,
        top: 0,
        right: wrap_w.map_or(1 << 20, |w| (w * s).ceil().max(1.0) as i32),
        bottom: 0,
    };
    let mut flags = DT_CALCRECT | DT_NOPREFIX;
    flags |= if wrap_w.is_some() {
        DT_WORDBREAK
    } else {
        DT_SINGLELINE
    };
    // SAFETY: screen DC, font selected and restored; string length passed.
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let old = SelectObject(dc, f as HGDIOBJ);
        DrawTextW(dc, t.as_ptr(), (t.len() - 1) as i32, &mut r, flags);
        SelectObject(dc, old);
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    let h = if text.is_empty() {
        // An empty label is as tall as a line.
        text_size("Ag", f, None).1
    } else {
        r.bottom as f64 / s
    };
    (r.right as f64 / s, h)
}

// --- Painting -------------------------------------------------------------------------------

/// Position of `x` relative to `of` (an ancestor), in physical px.
fn offset_in(x: W, of: W) -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: two windows of ours; maps one point.
    unsafe { MapWindowPoints(hwnd(x), hwnd(of), &mut p, 1) };
    (p.x, p.y)
}

/// Draw what `x`'s ancestors show at its place into `dc` (x's client
/// coordinates), then x's own decoration.
pub fn paint_background(x: W, dc: HDC) {
    let mut chain = vec![x];
    let mut p = x;
    loop {
        // SAFETY: parent of our window.
        let parent = w(unsafe { GetParent(hwnd(p)) });
        if parent.is_null() || !reg::exists(parent) {
            break;
        }
        chain.push(parent);
        p = parent;
    }
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd(x), &mut rc) };
    // The top-most ancestor fills with the page colour.
    // SAFETY: valid DC and rect.
    unsafe { FillRect(dc, &rc, brush(colors().page)) };
    for a in chain.iter().rev() {
        let (ox, oy) = offset_in(*a, x);
        // SAFETY: shifts the DC origin to `a`'s top-left corner.
        unsafe { SetViewportOrgEx(dc, ox, oy, std::ptr::null_mut()) };
        decorate(*a, dc);
    }
    // SAFETY: back to x's own origin.
    unsafe { SetViewportOrgEx(dc, 0, 0, std::ptr::null_mut()) };
}

fn rounded(dc: HDC, r: RECT, radius: i32, fill: COLORREF, border: Option<COLORREF>) {
    // SAFETY: GDI objects made, selected, restored and deleted here.
    unsafe {
        let pen = CreatePen(PS_SOLID, 1, border.unwrap_or(fill));
        let old_pen = SelectObject(dc, pen as HGDIOBJ);
        let old_brush = SelectObject(dc, brush(fill) as HGDIOBJ);
        RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen as HGDIOBJ);
    }
}

fn hline(dc: HDC, x0: i32, x1: i32, y: i32, c: COLORREF) {
    let r = RECT {
        left: x0,
        top: y,
        right: x1,
        bottom: y + ui_scale().round().max(1.0) as i32,
    };
    // SAFETY: valid DC.
    unsafe { FillRect(dc, &r, brush(c)) };
}

/// The decoration of one widget (its own client coordinates).
fn decorate(x: W, dc: HDC) {
    let c = colors();
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd(x), &mut r) };
    let s = ui_scale();
    let radius = (8.0 * s) as i32;
    match reg::kind(x) {
        Kind::List if reg::has_class(x, "boxed-list") => {
            rounded(dc, r, radius, c.card, Some(c.card_border));
            // Separators between visible rows.
            let rows = layout::children(x, false);
            for row in rows.iter().skip(1) {
                let (_, oy) = offset_in(*row, x);
                hline(dc, r.left + 1, r.right - 1, oy, c.separator);
            }
        }
        Kind::Separator { vertical } => {
            if vertical {
                let mid = (r.right - r.left) / 2;
                let rr = RECT {
                    left: mid,
                    top: r.top,
                    right: mid + s.round().max(1.0) as i32,
                    bottom: r.bottom,
                };
                // SAFETY: valid DC.
                unsafe { FillRect(dc, &rr, brush(c.separator)) };
            } else {
                hline(dc, r.left, r.right, (r.bottom - r.top) / 2, c.separator);
            }
        }
        _ => {}
    }
    if reg::has_class(x, "osd") {
        rounded(dc, r, radius, c.osd, None);
    }
    if reg::has_class(x, "frame") {
        rounded(dc, r, (4.0 * s) as i32, bg_color(x), Some(c.card_border));
    }
    if reg::get(x, |e| e.selected).unwrap_or(false) {
        let inset = RECT {
            left: r.left + (4.0 * s) as i32,
            top: r.top + (1.0 * s) as i32,
            right: r.right - (4.0 * s) as i32,
            bottom: r.bottom - (1.0 * s) as i32,
        };
        rounded(dc, inset, (6.0 * s) as i32, c.selected, None);
    }
}

fn paint_box(h: HWND) {
    // SAFETY: standard WM_PAINT handling on our window.
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(h, &mut ps);
        paint_background(w(h), dc);
        EndPaint(h, &ps);
    }
}

fn paint_label(h: HWND) {
    let x = w(h);
    // SAFETY: standard WM_PAINT handling on our window.
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(h, &mut ps);
        paint_background(x, dc);
        let (text, xalign, lp, middle) = reg::get(x, |e| {
            (e.text.clone(), e.xalign, e.label, e.ellipsize_middle)
        })
        .unwrap_or_default();
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        GetClientRect(h, &mut r);
        let old = SelectObject(dc, label_font(x) as HGDIOBJ);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, label_color(x));
        let mut flags = DT_NOPREFIX;
        flags |= if xalign < 0.25 {
            DT_LEFT
        } else if xalign > 0.75 {
            DT_RIGHT
        } else {
            DT_CENTER
        };
        if lp.wrap {
            flags |= DT_WORDBREAK;
        } else {
            flags |= DT_SINGLELINE | DT_VCENTER;
            if middle {
                flags |= DT_PATH_ELLIPSIS;
            } else if lp.ellipsize {
                flags |= DT_END_ELLIPSIS;
            }
        }
        let t = wide(&text);
        DrawTextW(dc, t.as_ptr(), (t.len() - 1) as i32, &mut r, flags);
        SelectObject(dc, old);
        EndPaint(h, &ps);
    }
}

// --- Window procedures ----------------------------------------------------------------------

/// Messages every tk container handles: layout on resize, notifications
/// of the native controls inside it, clicks on rows.
unsafe extern "system" fn box_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => {
            layout::frame_changed(w(h));
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint_box(h);
            0
        }
        WM_COMMAND | WM_NOTIFY | WM_HSCROLL | WM_VSCROLL | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            match super::control_message(w(h), msg, wp, lp) {
                Some(r) => r,
                // SAFETY: default handling.
                None => unsafe { DefWindowProcW(h, msg, wp, lp) },
            }
        }
        WM_MOUSEWHEEL => {
            if super::scroll_wheel(w(h), wp) {
                0
            } else {
                // SAFETY: default handling passes the wheel to the parent.
                unsafe { DefWindowProcW(h, msg, wp, lp) }
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_SETCURSOR => {
            if super::box_mouse(w(h), msg, wp, lp) {
                return if msg == WM_SETCURSOR { 1 } else { 0 };
            }
            // SAFETY: default handling.
            unsafe { DefWindowProcW(h, msg, wp, lp) }
        }
        // SAFETY: default handling of other messages.
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Top-level windows: the root container fills the client area.
unsafe extern "system" fn top_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => {
            super::window_resized(w(h));
            0
        }
        WM_ERASEBKGND => {
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: wp is the DC to erase; our window.
            unsafe {
                GetClientRect(h, &mut r);
                FillRect(wp as HDC, &r, brush(colors().page));
            }
            1
        }
        WM_GETMINMAXINFO => {
            // SAFETY: lp points to the MINMAXINFO to fill.
            let mm = unsafe { &mut *(lp as *mut MINMAXINFO) };
            let (mw, mh) = super::min_window_size(w(h));
            mm.ptMinTrackSize = POINT { x: mw, y: mh };
            0
        }
        WM_COMMAND if lp == 0 => {
            // Menu item or accelerator: the id is the action slot.
            super::shell::menu_action(wp & 0xFFFF);
            0
        }
        WM_COMMAND | WM_NOTIFY | WM_HSCROLL | WM_VSCROLL | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            match super::control_message(w(h), msg, wp, lp) {
                Some(r) => r,
                // SAFETY: default handling.
                None => unsafe { DefWindowProcW(h, msg, wp, lp) },
            }
        }
        WM_ACTIVATE => {
            super::window_activated(w(h), (wp & 0xFFFF) != 0);
            // SAFETY: default handling (focus restore).
            unsafe { DefWindowProcW(h, msg, wp, lp) }
        }
        WM_CLOSE => {
            super::close(w(h));
            0
        }
        WM_DESTROY => {
            super::window_destroyed(w(h));
            0
        }
        WM_DPICHANGED => {
            // SAFETY: lp points to the suggested window rect.
            let r = unsafe { &*(lp as *const RECT) };
            super::dpi_changed(w(h), (wp & 0xFFFF) as u32, *r);
            0
        }
        WM_KEYDOWN => {
            if super::input::key_down(w(h), wp as u32) {
                0
            } else {
                // SAFETY: default handling.
                unsafe { DefWindowProcW(h, msg, wp, lp) }
            }
        }
        // SAFETY: default handling of other messages.
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Labels and icons: drawn by us; clicks go to the window below.
unsafe extern "system" fn label_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint_label(h);
            0
        }
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        // SAFETY: default handling of other messages.
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Drawing areas (Direct2D comes with W3): background only for now.
unsafe extern "system" fn canvas_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            // SAFETY: standard WM_PAINT handling on our window.
            unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(h, &mut ps);
                let mut r = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                GetClientRect(h, &mut r);
                FillRect(dc, &r, brush(rgb(232, 232, 232)));
                let old = SelectObject(dc, GetStockObject(NULL_BRUSH));
                SelectObject(dc, old);
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextColor(dc, colors().dim);
                let f = SelectObject(dc, font(base_px(), false, false, false) as HGDIOBJ);
                let t = wide("Canvas (Direct2D, W3)");
                DrawTextW(
                    dc,
                    t.as_ptr(),
                    (t.len() - 1) as i32,
                    &mut r,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                SelectObject(dc, f);
                EndPaint(h, &ps);
            }
            0
        }
        // SAFETY: default handling of other messages.
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Repaint `x` and its children.
pub fn invalidate(x: W) {
    // SAFETY: our window; erase flag off (we paint everything).
    unsafe { InvalidateRect(hwnd(x), std::ptr::null(), 0) };
}

/// Client-area point of a screen point.
pub fn to_client(x: W, sx: i32, sy: i32) -> (i32, i32) {
    let mut p = POINT { x: sx, y: sy };
    // SAFETY: our window, one point.
    unsafe { ScreenToClient(hwnd(x), &mut p) };
    (p.x, p.y)
}

/// Window rect in screen coordinates (physical px).
pub fn window_rect(x: W) -> RECT {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: our window.
    unsafe { GetWindowRect(hwnd(x), &mut r) };
    r
}
