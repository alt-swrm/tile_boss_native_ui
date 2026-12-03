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
    BeginPaint, CreateFontIndirectW, CreateSolidBrush, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_PATH_ELLIPSIS, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK,
    DeleteObject, DrawTextW, EndPaint, FillRect, GetDC, GetTextFaceW, HBRUSH, HDC, HFONT, HGDIOBJ,
    InvalidateRect, LOGFONTW, MapWindowPoints, PAINTSTRUCT, ReleaseDC, ScreenToClient,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, DefWindowProcW, GetClientRect, GetParent, GetWindowRect,
    HTTRANSPARENT, IDC_ARROW, LoadCursorW, MINMAXINFO, NONCLIENTMETRICSW, RegisterClassW,
    SPI_GETNONCLIENTMETRICS, WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_HSCROLL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCHITTEST, WM_NOTIFY, WM_PAINT, WM_SETCURSOR, WM_SETTINGCHANGE, WM_SIZE,
    WM_VSCROLL, WNDCLASSW,
};

use windows_sys::Win32::Graphics::Gdi::{COLOR_HIGHLIGHT, GetSysColor, SetViewportOrgEx};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_SPACE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DROPSHADOW, DLGC_BUTTON, DLGC_WANTARROWS, DLGC_WANTCHARS, IDOK, PRF_CLIENT, SendMessageW,
    WM_CAPTURECHANGED, WM_CONTEXTMENU, WM_GETDLGCODE, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDBLCLK,
    WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_PRINTCLIENT, WM_RBUTTONDBLCLK,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETFOCUS,
};

use super::super::W;
use super::paint::Buf;
use super::reg::{self, Kind, Role, Run};
use super::{hinst, hwnd, layout, ui_scale, wide};

pub const BOX: &str = "TkBox";
pub const TOP: &str = "TkTop";
pub const LABEL: &str = "TkLabel";
pub const CANVAS: &str = "TkCanvas";
pub const SWITCH: &str = "TkSwitch";
/// Popovers: like TOP, with a drop shadow.
pub const POPUP: &str = "TkPopup";

/// Register the window classes (once, at startup).
pub fn register() {
    for (name, proc_, style) in [
        (BOX, box_proc as WndProc, CS_DBLCLKS),
        (TOP, top_proc as WndProc, CS_DBLCLKS),
        (POPUP, top_proc as WndProc, CS_DROPSHADOW),
        (LABEL, label_proc as WndProc, CS_DBLCLKS),
        // Drawings scale and centre to the canvas size: repaint all of it
        // when it changes, not just the uncovered strip.
        (
            CANVAS,
            canvas_proc as WndProc,
            CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
        ),
        (SWITCH, switch_proc as WndProc, 0),
    ] {
        let class = wide(name);
        let wc = WNDCLASSW {
            style,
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

/// The palette (light or dark, see `theme`).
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
    /// Insensitive text and icons.
    pub disabled: COLORREF,
    /// Edit fields and drop-down lists (dark mode).
    pub field: COLORREF,
    /// Off switch: track outline and knob.
    pub switch_edge: COLORREF,
    pub switch_knob: COLORREF,
}

pub fn colors() -> Colors {
    if super::theme::is_dark() {
        // Windows 11 dark (Settings / Explorer).
        return Colors {
            page: rgb(32, 32, 32),
            card: rgb(43, 43, 43),
            card_border: rgb(29, 29, 29),
            separator: rgb(29, 29, 29),
            text: rgb(255, 255, 255),
            dim: rgb(197, 197, 197),
            error: rgb(255, 153, 164),
            warning: rgb(252, 225, 0),
            ok: rgb(108, 203, 95),
            selected: rgb(56, 56, 56),
            osd: rgb(60, 60, 60),
            osd_text: rgb(255, 255, 255),
            placeholder: rgb(230, 150, 40),
            disabled: rgb(120, 120, 120),
            field: rgb(45, 45, 45),
            switch_edge: rgb(205, 205, 205),
            switch_knob: rgb(205, 205, 205),
        };
    }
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
        disabled: rgb(160, 160, 160),
        field: rgb(255, 255, 255),
        switch_edge: rgb(134, 134, 134),
        switch_knob: rgb(93, 93, 93),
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

/// The UI font face (the system message font), NUL-terminated.
pub fn ui_face() -> Vec<u16> {
    let (_, face) = base_font();
    let n = face.iter().position(|c| *c == 0).unwrap_or(face.len());
    face[..n].iter().copied().chain([0]).collect()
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

/// Coverage (0..255) of glyph `ch` of the icon font drawn centred in a
/// `side` × `side` px square (grey-scale anti-aliasing).
pub fn glyph_alpha(ch: char, side: i32) -> Vec<u8> {
    let mut buf = Buf::new(side, side);
    buf.fill(0, 0, side, side, 0);
    let face = icon_face();
    // SAFETY: LOGFONTW is plain data; the font is deleted below.
    let f = unsafe {
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -side;
        lf.lfQuality = 4; // ANTIALIASED_QUALITY: no colour fringes
        for (d, s) in lf.lfFaceName.iter_mut().zip(face.iter().take(31)) {
            *d = *s;
        }
        CreateFontIndirectW(&lf)
    };
    let mut r = RECT {
        left: 0,
        top: 0,
        right: side,
        bottom: side,
    };
    let fl = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
    draw_text(buf.dc(), &ch.to_string(), f, rgb(255, 255, 255), &mut r, fl);
    // SAFETY: our font, no longer selected.
    unsafe { DeleteObject(f as HGDIOBJ) };
    buf.pixels()
        .iter()
        .map(|p| ((p >> 16) & 0xFF).max((p >> 8) & 0xFF).max(p & 0xFF) as u8)
        .collect()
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
    if reg::role(x) == Role::Icon || reg::has_class(x, "icon-button") {
        let px = reg::get(x, |e| e.icon_px).unwrap_or(16.0);
        return font(px, false, false, true);
    }
    let (size, bold, mono) = label_style(x);
    // Markup in one style (one run) applies to the whole label.
    match reg::get(x, |e| e.runs.first().cloned()).flatten() {
        Some(run) => font(size * run.scale, bold || run.bold, mono || run.mono, false),
        None => font(size, bold, mono, false),
    }
}

/// Size, bold and monospace from a widget's style classes.
fn label_style(x: W) -> (f64, bool, bool) {
    let has = |c: &str| reg::has_class(x, c);
    let b = base_px();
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
    (size, bold, has("monospace"))
}

pub fn label_color(x: W) -> COLORREF {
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
        c.disabled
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

fn client_size(x: W) -> (i32, i32) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd(x), &mut r) };
    (r.right - r.left, r.bottom - r.top)
}

/// A buffer the size of `x` showing what `x`'s ancestors draw at its
/// place (page colour, cards, selected rows), then x's own decoration.
pub fn background(x: W) -> Buf {
    let (cw, ch) = client_size(x);
    background_part(
        x,
        RECT {
            left: 0,
            top: 0,
            right: cw,
            bottom: ch,
        },
    )
}

/// Like [`background`], for the part `r` of x's client area only (big
/// canvases paint what's invalid, not their whole area).
pub fn background_part(x: W, r: RECT) -> Buf {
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
    let (cw, ch) = (r.right - r.left, r.bottom - r.top);
    let mut buf = Buf::new(cw, ch);
    buf.fill(0, 0, cw, ch, colors().page);
    let at = |a: W| {
        let (ox, oy) = offset_in(a, x);
        (ox - r.left, oy - r.top)
    };
    // Inside a native button (content set with set_button_child): the
    // button paints its face (theme, state) and covers what's behind it.
    let button = chain
        .iter()
        .position(|a| matches!(reg::role(*a), Role::Button | Role::Toggle));
    let from = match button {
        Some(i) => {
            let b = chain[i];
            let (ox, oy) = at(b);
            // SAFETY: the button draws its client area into our DC, moved
            // so its origin lands at its place in `x`.
            unsafe {
                SetViewportOrgEx(buf.dc(), ox, oy, std::ptr::null_mut());
                SendMessageW(
                    hwnd(b),
                    WM_PRINTCLIENT,
                    buf.dc() as usize,
                    PRF_CLIENT as isize,
                );
                SetViewportOrgEx(buf.dc(), 0, 0, std::ptr::null_mut());
            }
            i
        }
        None => chain.len(),
    };
    for a in chain[..from].iter().rev() {
        if reg::role(*a) == Role::Container || *a == x {
            let (ox, oy) = at(*a);
            decorate(*a, &mut buf, ox, oy);
        }
    }
    buf
}

/// The decoration of widget `x`, whose top-left is at (ox, oy) in `buf`.
fn decorate(x: W, buf: &mut Buf, ox: i32, oy: i32) {
    let c = colors();
    let (cw, ch) = client_size(x);
    let s = ui_scale();
    let line = s.round().max(1.0);
    let r = (ox as f64, oy as f64, cw as f64, ch as f64);
    match reg::kind(x) {
        Kind::List if reg::has_class(x, "boxed-list") => {
            buf.rrect(r, 8.0 * s, Some(c.card), Some((c.card_border, line)));
            // Separators between visible rows.
            for row in layout::children(x, false).iter().skip(1) {
                let (_, ry) = offset_in(*row, x);
                let y = oy + ry;
                buf.fill(ox + 1, y, ox + cw - 1, y + line as i32, c.separator);
            }
        }
        Kind::Separator { vertical } => {
            if vertical {
                let mx = ox + cw / 2;
                buf.fill(mx, oy, mx + line as i32, oy + ch, c.separator);
            } else {
                let my = oy + ch / 2;
                buf.fill(ox, my, ox + cw, my + line as i32, c.separator);
            }
        }
        _ => {}
    }
    if reg::has_class(x, "osd") {
        buf.rrect(r, 8.0 * s, Some(c.osd), None);
    }
    if reg::has_class(x, "frame") {
        buf.rrect(r, 4.0 * s, Some(bg_color(x)), Some((c.card_border, line)));
    }
    if reg::get(x, |e| e.selected).unwrap_or(false) && reg::role(x) == Role::Container {
        let inset = (r.0 + 4.0 * s, r.1 + s, r.2 - 8.0 * s, r.3 - 2.0 * s);
        buf.rrect(inset, 6.0 * s, Some(c.selected), None);
        // The accent mark of a selected sidebar row (Windows 11 style).
        let mark = (
            inset.0 + 1.0 * s,
            r.1 + r.3 / 2.0 - 8.0 * s,
            3.0 * s,
            16.0 * s,
        );
        buf.rrect(mark, 1.5 * s, Some(accent_color()), None);
    }
}

fn paint_box(h: HWND) {
    let buf = background(w(h));
    // SAFETY: standard WM_PAINT handling on our window.
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(h, &mut ps);
        buf.blit(dc);
        EndPaint(h, &ps);
    }
}

/// Draw `text` in `font` / `colour` into `r` with DrawText `flags`.
pub fn draw_text_on(dc: HDC, text: &str, f: HFONT, colour: COLORREF, r: &mut RECT, flags: u32) {
    draw_text(dc, text, f, colour, r, flags)
}

fn draw_text(dc: HDC, text: &str, f: HFONT, colour: COLORREF, r: &mut RECT, flags: u32) {
    let t = wide(text);
    // SAFETY: valid DC; font selected and restored; string length passed.
    unsafe {
        let old = SelectObject(dc, f as HGDIOBJ);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, colour);
        DrawTextW(dc, t.as_ptr(), (t.len() - 1) as i32, r, flags);
        SelectObject(dc, old);
    }
}

fn paint_label(h: HWND) {
    let x = w(h);
    let mut buf = background(x);
    let (cw, ch) = (buf.w, buf.h);
    let (text, xalign, lp, middle, runs, icon_name) = reg::get(x, |e| {
        (
            e.text.clone(),
            e.xalign,
            e.label,
            e.ellipsize_middle,
            e.runs.clone(),
            e.icon_name.clone(),
        )
    })
    .unwrap_or_default();
    let mut r = RECT {
        left: 0,
        top: 0,
        right: cw,
        bottom: ch,
    };
    if reg::role(x) == Role::Icon && icon_name.starts_with("tb-") {
        // Print orientation: a rounded 2:3 outline.
        let s = ui_scale();
        let px = reg::get(x, |e| e.icon_px).unwrap_or(16.0) * s;
        let (long, short) = (px * 0.85, px * 0.85 * 2.0 / 3.0);
        let (bw, bh) = if icon_name.starts_with("tb-landscape") {
            (long, short)
        } else {
            (short, long)
        };
        let rect = ((cw as f64 - bw) / 2.0, (ch as f64 - bh) / 2.0, bw, bh);
        buf.rrect(rect, 2.0 * s, None, Some((label_color(x), 1.5 * s)));
    } else {
        let mut flags = DT_NOPREFIX;
        flags |= if xalign < 0.25 {
            DT_LEFT
        } else if xalign > 0.75 {
            DT_RIGHT
        } else {
            DT_CENTER
        };
        if runs.len() > 1 {
            // Mixed styles: the runs side by side on one line.
            let total: f64 = runs.iter().map(|run| run_size(x, run).0).sum();
            let s = ui_scale();
            let free = (cw as f64 - total * s).max(0.0);
            let mut left = (free * xalign as f64) as i32;
            for run in &runs {
                let (rw, _) = run_size(x, run);
                let mut rr = RECT {
                    left,
                    top: 0,
                    right: left + (rw * s).ceil() as i32,
                    bottom: ch,
                };
                let colour = run_color(x, run);
                let fl = DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_LEFT;
                draw_text(buf.dc(), &run.text, run_font(x, run), colour, &mut rr, fl);
                left = rr.right;
            }
        } else {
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
            let colour = match runs.first() {
                Some(run) => run_color(x, run),
                None => label_color(x),
            };
            draw_text(buf.dc(), &text, label_font(x), colour, &mut r, flags);
        }
    }
    // SAFETY: standard WM_PAINT handling on our window.
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(h, &mut ps);
        buf.blit(dc);
        EndPaint(h, &ps);
    }
}

/// The colour of one markup run (insensitive labels stay grey).
fn run_color(x: W, run: &Run) -> COLORREF {
    match run.color {
        Some((r, g, b)) if super::effective_sensitive(x) => rgb(r, g, b),
        _ => label_color(x),
    }
}

/// The font of one markup run of label `x`.
fn run_font(x: W, run: &Run) -> HFONT {
    let (size, bold, mono) = label_style(x);
    font(size * run.scale, bold || run.bold, mono || run.mono, false)
}

fn run_size(x: W, run: &Run) -> (f64, f64) {
    text_size(&run.text, run_font(x, run), None)
}

/// Natural size of label `x` (markup runs included), wrapped at `wrap_w`.
pub fn label_text_size(x: W, wrap_w: Option<f64>) -> (f64, f64) {
    let (text, runs) = reg::get(x, |e| (e.text.clone(), e.runs.clone())).unwrap_or_default();
    if runs.len() > 1 {
        let sizes: Vec<(f64, f64)> = runs.iter().map(|r| run_size(x, r)).collect();
        return (
            sizes.iter().map(|s| s.0).sum(),
            sizes.iter().map(|s| s.1).fold(0.0, f64::max),
        );
    }
    text_size(&text, label_font(x), wrap_w)
}

/// Accent colour of the system theme (selection highlight).
pub fn accent_color() -> COLORREF {
    // SAFETY: plain query.
    unsafe { GetSysColor(COLOR_HIGHLIGHT) }
}

/// A Windows 11 style toggle switch.
fn paint_switch(h: HWND) {
    let x = w(h);
    let mut buf = background(x);
    let s = ui_scale();
    let on = reg::get(x, |e| e.selected).unwrap_or(false);
    let enabled = super::effective_sensitive(x);
    let focused = super::has_focus(x);
    let (tw, th) = (40.0 * s, 20.0 * s);
    let tx = ((buf.w as f64 - tw) / 2.0).floor();
    let ty = ((buf.h as f64 - th) / 2.0).floor();
    let grey = colors().disabled;
    if on {
        let fill = if enabled { accent_color() } else { grey };
        buf.rrect((tx, ty, tw, th), th / 2.0, Some(fill), None);
        buf.circle(
            tx + tw - th / 2.0,
            ty + th / 2.0,
            7.0 * s,
            rgb(255, 255, 255),
        );
    } else {
        let edge = if enabled { colors().switch_edge } else { grey };
        buf.rrect(
            (tx, ty, tw, th),
            th / 2.0,
            Some(bg_color(x)),
            Some((edge, s.max(1.0))),
        );
        let knob = if enabled { colors().switch_knob } else { grey };
        buf.circle(tx + th / 2.0, ty + th / 2.0, 6.0 * s, knob);
    }
    if focused {
        let o = 3.0 * s;
        let ring = (tx - o, ty - o, tw + 2.0 * o, th + 2.0 * o);
        buf.rrect(ring, th / 2.0 + o, None, Some((colors().text, 2.0 * s)));
    }
    // SAFETY: standard WM_PAINT handling on our window.
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(h, &mut ps);
        buf.blit(dc);
        EndPaint(h, &ps);
    }
}

/// Toggle a switch from the user (click, Space).
pub fn toggle_switch(x: W) {
    if !super::effective_sensitive(x) {
        return;
    }
    reg::with(x, |e| e.selected = !e.selected);
    invalidate(x);
    reg::fire(x);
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
        // Content of a button: clicks belong to the button.
        WM_NCHITTEST if super::widgets::in_button(w(h)) => HTTRANSPARENT as LRESULT,
        WM_COMMAND | WM_NOTIFY | WM_HSCROLL | WM_VSCROLL | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN
        | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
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
        // A box with click / drag handlers (a tile of the photo browser).
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP
        | WM_RBUTTONDBLCLK | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MBUTTONDBLCLK | WM_MOUSEMOVE
        | WM_MOUSELEAVE | WM_CAPTURECHANGED
            if super::input::takes_pointer(w(h)) =>
        {
            match super::input::canvas_message(w(h), msg, wp, lp) {
                Some(r) => r,
                // SAFETY: default handling.
                None => unsafe { DefWindowProcW(h, msg, wp, lp) },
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
        WM_COMMAND if lp == 0 && wp & 0xFFFF == IDOK as usize => {
            // Enter where no button has focus (dialog manager).
            super::default_button(w(h));
            0
        }
        WM_COMMAND if lp == 0 => {
            // Menu item or accelerator: the id is the action slot.
            super::shell::menu_action(wp & 0xFFFF);
            0
        }
        WM_COMMAND | WM_NOTIFY | WM_HSCROLL | WM_VSCROLL | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN
        | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            match super::control_message(w(h), msg, wp, lp) {
                Some(r) => r,
                // SAFETY: default handling.
                None => unsafe { DefWindowProcW(h, msg, wp, lp) },
            }
        }
        WM_SETTINGCHANGE => {
            super::theme::setting_changed(lp);
            // SAFETY: default handling.
            unsafe { DefWindowProcW(h, msg, wp, lp) }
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
        // Clicks go through, except on selectable labels (Copy menu).
        WM_NCHITTEST if !reg::get(w(h), |e| e.selectable).unwrap_or(false) => {
            HTTRANSPARENT as LRESULT
        }
        WM_CONTEXTMENU => {
            super::widgets::label_menu(w(h), lp);
            0
        }
        // SAFETY: default handling of other messages.
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Switches: drawn by us; click or Space toggles.
unsafe extern "system" fn switch_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint_switch(h);
            0
        }
        WM_LBUTTONDOWN => {
            // SAFETY: our window takes focus like a button.
            unsafe { SetFocus(h) };
            0
        }
        WM_LBUTTONUP => {
            toggle_switch(w(h));
            0
        }
        WM_KEYUP if wp as u16 == VK_SPACE => {
            toggle_switch(w(h));
            0
        }
        WM_GETDLGCODE => DLGC_BUTTON as LRESULT,
        WM_SETFOCUS | WM_KILLFOCUS => {
            invalidate(w(h));
            0
        }
        // SAFETY: default handling of other messages.
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Drawing areas (Direct2D comes with W3): background only for now.
unsafe extern "system" fn canvas_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            super::draw::paint_canvas(h);
            0
        }
        // Content of a button (e.g. a thumbnail): clicks belong to the button.
        WM_NCHITTEST if super::widgets::in_button(w(h)) => HTTRANSPARENT as LRESULT,
        // Keys go to the canvas's key handlers (arrows included).
        WM_GETDLGCODE => (DLGC_WANTARROWS | DLGC_WANTCHARS) as LRESULT,
        _ => match super::input::canvas_message(w(h), msg, wp, lp) {
            Some(r) => r,
            // SAFETY: default handling (unhandled wheel goes to the parent).
            None => unsafe { DefWindowProcW(h, msg, wp, lp) },
        },
    }
}

/// Repaint a whole window: frame, client area, every child.
pub fn invalidate_all(x: W) {
    use windows_sys::Win32::Graphics::Gdi::{
        RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow,
    };
    // SAFETY: our window.
    unsafe {
        RedrawWindow(
            hwnd(x),
            std::ptr::null(),
            std::ptr::null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
        )
    };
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
