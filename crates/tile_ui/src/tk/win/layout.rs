//! Win32 side of the shared GTK-style layout (`tk/layout.rs`): native
//! control sizes, window positions (logical px × DPI scale), scrolled
//! windows, paned dividers, relayout of all windows.

use std::cell::Cell;

use windows_sys::Win32::Foundation::{RECT, SIZE};
use windows_sys::Win32::UI::Controls::BCM_GETIDEALSIZE;
use windows_sys::Win32::UI::Controls::SetScrollInfo;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CB_GETITEMHEIGHT, GWL_STYLE, GetClientRect, GetWindowLongPtrW, SB_HORZ, SB_VERT, SCROLLINFO,
    SIF_PAGE, SIF_POS, SIF_RANGE, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetWindowPos,
    WS_VISIBLE,
};

use super::super::layout::{self as shared, Host, Rect};
use super::super::{POLICY_NEVER, W};
use super::classes::{self, base_px, label_font, label_text_size, text_size};
use super::reg::{self, Kind, Role};
use super::{hwnd, ui_scale};

thread_local! {
    static PLACING: Cell<u32> = const { Cell::new(0) };
    static QUEUED: Cell<bool> = const { Cell::new(false) };
}

/// Width of a paned divider (logical px).
pub const DIVIDER: f64 = 6.0;

struct Win;

impl Host for Win {
    fn kind(&self, w: W) -> Kind {
        reg::kind(w)
    }

    fn props(&self, w: W) -> shared::Props {
        reg::props(w)
    }

    fn children(&self, w: W, all: bool) -> Vec<W> {
        children(w, all)
    }

    fn scroll_policy(&self, w: W) -> (i32, i32) {
        scroll_policy(w)
    }

    fn leaf_width(&self, w: W) -> (f64, f64) {
        leaf_width(w)
    }

    fn leaf_height(&self, w: W, width: f64) -> (f64, f64) {
        leaf_height(w, width)
    }

    fn centre_vertically(&self, w: W) -> bool {
        matches!(
            reg::role(w),
            Role::Label | Role::Icon | Role::Check | Role::Switch
        )
    }

    fn size(&self, w: W) -> (f64, f64) {
        size(w)
    }

    fn set_frame(&self, w: W, r: Rect) {
        set_frame(w, r);
    }

    fn layout_native(&self, w: W) {
        match reg::kind(w) {
            Kind::Scroll => layout_scroll(w),
            Kind::Paned { .. } => layout_paned(w),
            _ => {}
        }
    }
}

fn visible(w: W) -> bool {
    // SAFETY: style bits of our window (its own WS_VISIBLE, not its parents').
    (unsafe { GetWindowLongPtrW(hwnd(w), GWL_STYLE) } as u32) & WS_VISIBLE != 0
}

/// Children that take part in layout (visible ones unless `all`).
pub fn children(w: W, all: bool) -> Vec<W> {
    let of = match reg::kind(w) {
        Kind::Leaf | Kind::Separator { .. } => return Vec::new(),
        Kind::Scroll => reg::part(w, 1),
        _ => w,
    };
    if of.is_null() {
        return Vec::new();
    }
    reg::kids(of)
        .into_iter()
        .filter(|c| all || visible(*c))
        .collect()
}

pub fn scroll_policy(w: W) -> (i32, i32) {
    reg::get(w, |e| (e.num[0] as i32, e.num[1] as i32)).unwrap_or((POLICY_NEVER, 1))
}

/// Client size in logical px.
pub fn size(w: W) -> (f64, f64) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd(w), &mut r) };
    let s = ui_scale();
    ((r.right - r.left) as f64 / s, (r.bottom - r.top) as f64 / s)
}

/// Move `w` to `r` (logical px in its parent) without laying it out again
/// from its own WM_SIZE.
pub fn set_frame(w: W, r: Rect) {
    let s = ui_scale();
    let (x, y) = ((r.x * s).round() as i32, (r.y * s).round() as i32);
    let (cw, mut ch) = ((r.w * s).round() as i32, (r.h * s).round() as i32);
    if reg::role(w) == Role::Combo {
        // A drop-down list's window height includes its open list.
        ch += (240.0 * s) as i32;
    }
    PLACING.with(|c| c.set(c.get() + 1));
    // SAFETY: our window; position only.
    unsafe {
        SetWindowPos(
            hwnd(w),
            std::ptr::null_mut(),
            x,
            y,
            cw.max(0),
            ch.max(0),
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
    PLACING.with(|c| c.set(c.get() - 1));
    reg::with(w, |e| e.last_size = (r.w, r.h));
}

/// Ideal size of a button-class control (logical px).
fn ideal_size(w: W) -> (f64, f64) {
    let mut s = SIZE { cx: 0, cy: 0 };
    // SAFETY: BCM_GETIDEALSIZE fills a SIZE (Common Controls 6).
    unsafe { SendMessageW(hwnd(w), BCM_GETIDEALSIZE, 0, &mut s as *mut SIZE as isize) };
    let k = ui_scale();
    (s.cx as f64 / k, s.cy as f64 / k)
}

fn line_height(w: W) -> f64 {
    text_size("Ag", label_font(w), None).1
}

fn char_width() -> f64 {
    base_px() * 0.55
}

fn leaf_width(w: W) -> (f64, f64) {
    let p = reg::props(w);
    match reg::role(w) {
        Role::Label | Role::Placeholder => {
            let lp = reg::get(w, |e| e.label).unwrap_or_default();
            let cw = char_width();
            let full = label_text_size(w, None).0.ceil();
            let mut nat = full;
            if lp.max_width_chars > 0 {
                nat = nat.min(lp.max_width_chars as f64 * cw);
            } else if lp.wrap {
                nat = nat.min(60.0 * cw);
            }
            let min = if lp.wrap || lp.ellipsize {
                if lp.width_chars > 0 {
                    (lp.width_chars as f64 * cw).min(full)
                } else if lp.wrap {
                    nat.min(12.0 * cw)
                } else {
                    nat.min(3.0 * cw)
                }
            } else {
                nat
            };
            (min, nat.max(min))
        }
        Role::Icon => {
            let px = reg::get(w, |e| e.icon_px).unwrap_or(16.0);
            (px, px)
        }
        Role::Button | Role::Toggle => {
            let (iw, _) = ideal_size(w);
            let n = (iw + 16.0).max(32.0);
            (n, n)
        }
        Role::Check => {
            let n = ideal_size(w).0.max(20.0);
            (n, n)
        }
        // The track (40) and the focus ring around it.
        Role::Switch => (48.0, 48.0),
        Role::Edit => {
            let wc = reg::get(w, |e| e.label.width_chars).unwrap_or(0);
            let n = if wc > 0 {
                wc as f64 * char_width() + 16.0
            } else {
                160.0
            };
            (n.min(60.0), n)
        }
        Role::Combo => {
            let n = reg::get(w, |e| e.num[0]).unwrap_or(0.0) + 40.0;
            (n, n)
        }
        Role::Trackbar => (80.0, 160.0),
        Role::UpDown => (18.0, 18.0),
        Role::Progress => (40.0, 120.0),
        Role::Text => (40.0, 240.0),
        Role::Canvas => (0.0, 0.0),
        Role::Container => {
            let n = p.req.0.max(0.0);
            (n, n)
        }
    }
}

fn leaf_height(w: W, width: f64) -> (f64, f64) {
    match reg::role(w) {
        Role::Label | Role::Placeholder => {
            let wrap = reg::get(w, |e| e.label.wrap).unwrap_or_default();
            let h = if wrap {
                label_text_size(w, Some(width.max(1.0))).1
            } else {
                line_height(w)
            }
            .ceil();
            (h, h)
        }
        Role::Icon => {
            let px = reg::get(w, |e| e.icon_px).unwrap_or(16.0);
            (px, px)
        }
        Role::Button | Role::Toggle => {
            let n = (line_height(w) + 12.0).max(30.0);
            (n, n)
        }
        Role::Check => {
            let (_, ih) = ideal_size(w);
            let n = ih.max(line_height(w));
            (n, n)
        }
        Role::Switch => (28.0, 28.0),
        Role::Edit | Role::UpDown => {
            let n = (line_height(w) + 12.0).max(30.0);
            (n, n)
        }
        Role::Combo => {
            // SAFETY: height of the selection field (item -1) in px.
            let ih = unsafe { SendMessageW(hwnd(w), CB_GETITEMHEIGHT, usize::MAX, 0) } as f64;
            let n = (ih / ui_scale() + 12.0).max(30.0);
            (n, n)
        }
        Role::Trackbar => (30.0, 30.0),
        Role::Progress => (6.0, 6.0),
        Role::Text => (20.0, 120.0),
        Role::Canvas | Role::Container => (0.0, 0.0),
    }
}

/// Scrolled window: the document child is moved by the scroll offset
/// (`num[2]`, `num[3]`: x, y in logical px) and sized by the shared layout.
fn layout_scroll(w: W) {
    let doc = reg::part(w, 1);
    if doc.is_null() {
        return;
    }
    let (vw, vh) = size(w);
    let (dw, dh) = shared::scroll_content(&Win, w, (vw, vh));
    let (hp, vp) = scroll_policy(w);
    let (mut ox, mut oy) = reg::get(w, |e| (e.num[2], e.num[3])).unwrap_or_default();
    ox = ox.clamp(0.0, (dw - vw).max(0.0));
    oy = oy.clamp(0.0, (dh - vh).max(0.0));
    reg::with(w, |e| {
        e.num[2] = ox;
        e.num[3] = oy;
    });
    set_frame(
        doc,
        Rect {
            x: -ox,
            y: -oy,
            w: dw,
            h: dh,
        },
    );
    let s = ui_scale();
    for (bar, policy, total, page, pos) in [(SB_VERT, vp, dh, vh, oy), (SB_HORZ, hp, dw, vw, ox)] {
        if policy == POLICY_NEVER {
            continue;
        }
        let si = SCROLLINFO {
            cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
            nMin: 0,
            nMax: ((total * s).round() as i32 - 1).max(0),
            nPage: (page * s).round().max(0.0) as u32,
            nPos: (pos * s).round() as i32,
            nTrackPos: 0,
        };
        // SAFETY: our window; the bar shows / hides as the range needs.
        unsafe { SetScrollInfo(hwnd(w), bar, &si, 1) };
    }
    for c in children(w, false) {
        place(c, 0.0, 0.0, dw, dh);
    }
}

/// Two panes and a divider; `num[2]` = first pane size, `num[3]` = the
/// total it was computed for.
fn layout_paned(w: W) {
    let Kind::Paned {
        vertical,
        pos,
        resize_start,
    } = reg::kind(w)
    else {
        return;
    };
    let kids = children(w, true);
    let (a, b) = match kids.as_slice() {
        [a, b] => (*a, *b),
        _ => return,
    };
    let (sw, sh) = size(w);
    let total = if vertical { sh } else { sw };
    let (cur, old_total, applied) =
        reg::get(w, |e| (e.num[2], e.num[3], e.applied)).unwrap_or_default();
    let initial = (!applied).then(|| {
        reg::with(w, |e| e.applied = total > 0.0);
        if pos >= 0.0 {
            pos
        } else if vertical {
            shared::outer_height(&Win, a, sw).1
        } else {
            shared::outer_width(&Win, a).1
        }
    });
    let first = shared::paned_first(initial, resize_start, cur, total, old_total, DIVIDER);
    reg::with(w, |e| {
        e.num[2] = first;
        e.num[3] = total;
    });
    let second = (total - DIVIDER - first).max(0.0);
    let raw = |c: W, r: Rect| {
        set_frame(c, r);
        layout_children(c);
    };
    if vertical {
        raw(
            a,
            Rect {
                x: 0.0,
                y: 0.0,
                w: sw,
                h: first,
            },
        );
        raw(
            b,
            Rect {
                x: 0.0,
                y: first + DIVIDER,
                w: sw,
                h: second,
            },
        );
    } else {
        raw(
            a,
            Rect {
                x: 0.0,
                y: 0.0,
                w: first,
                h: sh,
            },
        );
        raw(
            b,
            Rect {
                x: first + DIVIDER,
                y: 0.0,
                w: second,
                h: sh,
            },
        );
    }
}

/// Minimum and natural height for `width` (without margins).
pub fn height(w: W, width: f64) -> (f64, f64) {
    shared::height(&Win, w, width)
}

/// Put `w` into the slot (x, y, width, height) of its parent.
pub fn place(w: W, x: f64, y: f64, sw: f64, sh: f64) {
    shared::place(&Win, w, Rect { x, y, w: sw, h: sh })
}

/// Lay out the children of `w` in its current bounds.
pub fn layout_children(w: W) {
    shared::layout_children(&Win, w);
    classes::invalidate(w);
}

/// Natural size of `w` (with margins) at its natural width, capped.
pub fn natural_size(w: W, max_w: f64) -> (f64, f64) {
    shared::natural_size(&Win, w, max_w)
}

/// Minimum size (logical px, with margins) of `w`.
pub fn min_size(w: W) -> (f64, f64) {
    let ow = shared::outer_width(&Win, w).0;
    (ow, shared::outer_height(&Win, w, ow).0)
}

/// A container got a new size from Windows (not from us).
pub fn frame_changed(w: W) {
    if PLACING.with(|c| c.get()) > 0 || !reg::exists(w) {
        return;
    }
    layout_children(w);
}

/// Something changed size: lay out all windows again soon.
pub fn queue() {
    if QUEUED.with(|q| q.replace(true)) {
        return;
    }
    super::sys::idle_local(|| {
        QUEUED.with(|q| q.set(false));
        relayout_all();
    });
}

pub fn relayout_all() {
    for win in super::windows() {
        super::window_resized(win);
    }
}
