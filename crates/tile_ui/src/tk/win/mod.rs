//! Win32 backend (Windows 10 1809+): not written yet, every function is a
//! `todo!()` stub with the AppKit backend's signatures, so the app
//! type-checks for Windows. See PLAN.md, "Windows port", W1–W4.

#![allow(unused_variables)]

pub mod draw;
pub mod files;
pub mod input;
pub mod shell;
pub mod sys;

use super::{Align, Appearance, Menu, Scheme, Segmented, W};

/// Run `f` without firing value callbacks (refreshing widgets from state).
pub fn quietly<R>(f: impl FnOnce() -> R) -> R {
    todo!()
}

impl W {
    pub fn hexpand(self, v: bool) -> W {
        todo!()
    }

    pub fn vexpand(self, v: bool) -> W {
        todo!()
    }

    pub fn expand(self) -> W {
        todo!()
    }

    pub fn halign(self, a: Align) -> W {
        todo!()
    }

    pub fn valign(self, a: Align) -> W {
        todo!()
    }

    /// Margins: top, end, bottom, start.
    pub fn margins(self, t: i32, r: i32, b: i32, l: i32) -> W {
        todo!()
    }

    pub fn margin(self, m: i32) -> W {
        todo!()
    }

    pub fn size(self, w: i32, h: i32) -> W {
        todo!()
    }

    pub fn class(self, c: &str) -> W {
        todo!()
    }

    pub fn tooltip(self, t: &str) -> W {
        todo!()
    }

    pub fn visible(self, v: bool) -> W {
        todo!()
    }

    pub fn sensitive(self, v: bool) -> W {
        todo!()
    }

    pub fn name(self, n: &str) -> W {
        todo!()
    }

    pub fn redraw(self) {
        todo!()
    }

    pub fn width(self) -> i32 {
        todo!()
    }

    pub fn height(self) -> i32 {
        todo!()
    }

    pub fn focus(self) {
        todo!()
    }

    pub fn is_visible(self) -> bool {
        todo!()
    }

    /// Append `child` (box, list, flow box, group, row suffix, bin...).
    #[allow(clippy::should_implement_trait)]
    pub fn add(self, child: W) -> W {
        todo!()
    }

    /// Append several children.
    pub fn with(self, children: &[W]) -> W {
        todo!()
    }
}

pub fn add_class(w: W, c: &str) {
    todo!()
}

pub fn remove_class(w: W, c: &str) {
    todo!()
}

pub fn set_class(w: W, c: &str, on: bool) {
    todo!()
}

pub fn vbox(spacing: i32) -> W {
    todo!()
}

pub fn hbox(spacing: i32) -> W {
    todo!()
}

/// Buttons joined into one control.
pub fn linked() -> W {
    todo!()
}

/// Append `child` to `parent` according to the parent's kind.
pub fn add(parent: W, child: W) {
    todo!()
}

/// Remove every child of a box / list / flow box / group.
pub fn clear(container: W) {
    todo!()
}

/// Remove one child from a box.
pub fn remove(_parent: W, child: W) {
    todo!()
}

pub fn scrolled(child: W) -> W {
    todo!()
}

pub fn scroll_policy(s: W, h: i32, v: i32) {
    todo!()
}

/// Paned with both children; `pos` = start child size in px (<0: default).
pub fn paned(orientation: i32, start: W, end: W, pos: i32, resize_start: bool) -> W {
    todo!()
}

pub fn frame(child: W) -> W {
    todo!()
}

pub fn revealer(child: W, _slide_up: bool) -> W {
    todo!()
}

pub fn reveal(r: W, v: bool) {
    todo!()
}

pub fn overlay(child: W) -> W {
    todo!()
}

pub fn separator(orientation: i32) -> W {
    todo!()
}

/// A box with a fixed child size: empty space.
pub fn spacer() -> W {
    todo!()
}

/// Limits the width of its child.
pub fn clamp(child: W, max: i32) -> W {
    todo!()
}

/// A boxed list (rounded card).
pub fn list() -> W {
    todo!()
}

/// A selectable list (sidebar style).
pub fn nav_list(on_select: impl Fn(usize) + 'static) -> W {
    todo!()
}

pub fn list_select(l: W, i: Option<usize>) {
    todo!()
}

/// A plain list row holding `child`.
pub fn list_row(child: W) -> W {
    todo!()
}

pub fn row_activatable(_row: W, _v: bool) {
    todo!()
}

/// A titled group of rows (heading + boxed list).
pub fn group(title: &str, description: &str) -> W {
    todo!()
}

/// Remove every row of a group.
pub fn group_clear(g: W, _rows: &[W]) {
    todo!()
}

/// A row with title, optional subtitle and suffix widgets (via `add`).
pub fn action_row(title: &str, subtitle: &str) -> W {
    todo!()
}

pub fn row_set_subtitle(row: W, s: &str) {
    todo!()
}

pub fn row_set_title(row: W, s: &str) {
    todo!()
}

/// Put a widget before the title of an action row.
pub fn row_prefix(row: W, w: W) {
    todo!()
}

/// Action row whose whole area activates `w` (a switch or check).
pub fn row_activates(row: W, w: W) {
    todo!()
}

/// An action row with a switch.
pub fn switch_row(title: &str, subtitle: &str, active: bool, f: impl Fn(bool) + 'static) -> (W, W) {
    todo!()
}

/// An action row with a spin button and an optional unit label.
pub fn spin_row(
    title: &str,
    subtitle: &str,
    range: (f64, f64, f64),
    digits: u32,
    value: f64,
    unit: &str,
    f: impl Fn(f64) + 'static,
) -> (W, W) {
    todo!()
}

/// An action row with a drop-down.
pub fn combo_row(
    title: &str,
    subtitle: &str,
    items: &[&str],
    selected: usize,
    f: impl Fn(usize) + 'static,
) -> (W, W) {
    todo!()
}

pub fn expander_row(title: &str, subtitle: &str, _expanded: bool) -> W {
    todo!()
}

/// Add a nested row to an expander row.
pub fn expander_add(_exp: W, _row: W) {
    todo!()
}

/// A widget in the header of an expander row.
pub fn expander_suffix(exp: W, w: W) {
    todo!()
}

pub fn flow() -> W {
    todo!()
}

pub fn label(text: &str) -> W {
    todo!()
}

pub fn markup(m: &str) -> W {
    todo!()
}

pub fn set_text(l: W, text: &str) {
    todo!()
}

pub fn set_markup(l: W, m: &str) {
    todo!()
}

impl W {
    pub fn xalign(self, x: f32) -> W {
        todo!()
    }

    pub fn wrap(self) -> W {
        todo!()
    }

    /// Ellipsize at the end.
    pub fn ellipsize(self) -> W {
        todo!()
    }

    pub fn ellipsize_middle(self) -> W {
        todo!()
    }

    pub fn selectable(self) -> W {
        todo!()
    }

    pub fn width_chars(self, n: i32) -> W {
        todo!()
    }

    pub fn max_width_chars(self, n: i32) -> W {
        todo!()
    }
}

pub fn icon(name: &str, px: i32) -> W {
    todo!()
}

pub fn button(text: &str, f: impl Fn() + 'static) -> W {
    todo!()
}

/// A suggested-action (accent) button.
pub fn primary_button(text: &str, f: impl Fn() + 'static) -> W {
    todo!()
}

/// A button with an icon and a label.
pub fn icon_text_button(icon_name: &str, text: &str, f: impl Fn() + 'static) -> W {
    todo!()
}

/// A flat icon button with a tooltip.
pub fn icon_button(icon_name: &str, tip: &str, f: impl Fn() + 'static) -> W {
    todo!()
}

pub fn flat(b: W) {
    todo!()
}

pub fn set_button_label(b: W, text: &str) {
    todo!()
}

pub fn toggle(text: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    todo!()
}

pub fn set_toggle(b: W, v: bool) {
    todo!()
}

pub fn toggle_active(b: W) -> bool {
    todo!()
}

pub fn check(text: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    todo!()
}

pub fn set_check(b: W, v: bool) {
    todo!()
}

pub fn check_active(b: W) -> bool {
    todo!()
}

pub fn switch(active: bool, f: impl Fn(bool) + 'static) -> W {
    todo!()
}

pub fn set_switch(s: W, v: bool) {
    todo!()
}

/// A number field with a stepper: (field, stepper) in an hbox.
pub fn spin(
    min: f64,
    max: f64,
    step: f64,
    digits: u32,
    value: f64,
    f: impl Fn(f64) + 'static,
) -> W {
    todo!()
}

pub fn set_spin(s: W, v: f64) {
    todo!()
}

pub fn spin_range(s: W, min: f64, max: f64) {
    todo!()
}

pub fn scale(min: f64, max: f64, _step: f64, value: f64, f: impl Fn(f64) + 'static) -> W {
    todo!()
}

pub fn set_scale(s: W, v: f64) {
    todo!()
}

/// A tick mark on a scale at `v` (`TBM_SETTIC`).
pub fn scale_mark(s: W, v: f64) {
    todo!()
}

pub fn entry(text: &str, placeholder: &str, f: impl Fn(String) + 'static) -> W {
    todo!()
}

pub fn entry_text(e: W) -> String {
    todo!()
}

pub fn set_entry(e: W, text: &str) {
    todo!()
}

/// Call `f` when Enter is pressed in an entry.
pub fn on_activate(e: W, f: impl Fn() + 'static) {
    todo!()
}

pub fn dropdown(items: &[&str], selected: usize, f: impl Fn(usize) + 'static) -> W {
    todo!()
}

pub fn set_dropdown(d: W, i: usize) {
    todo!()
}

/// A progress bar with an optional caption below.
pub fn progress() -> W {
    todo!()
}

pub fn set_progress(p: W, fraction: f64, text: Option<&str>) {
    todo!()
}

pub fn spinner() -> W {
    todo!()
}

/// Read-only monospace text (error details).
pub fn text_view(text: &str) -> W {
    todo!()
}

pub fn menu_button(icon_name: &str, tip: &str, menu: Menu) -> W {
    todo!()
}

/// A button that shows `content` in a popover.
pub fn popover_button(icon_name: &str, text: &str, content: W) -> W {
    todo!()
}

/// Empty-state placeholder: big icon, title, description.
pub fn status_page(icon_name: &str, title: &str, description: &str) -> W {
    todo!()
}

/// Wraps `child`; [`toast`] shows short messages over it.
pub fn toast_overlay(child: W) -> W {
    todo!()
}

pub fn toast(overlay: W, text: &str) {
    todo!()
}

/// GTK CSS: nothing to do on Win32 (classes map to drawing in the backend).
pub fn load_css(_css: &str) {
    todo!()
}

pub fn set_scheme(s: Scheme) {
    todo!()
}

/// The system accent colour (System Settings → Appearance), resolved for
/// the app's current appearance, for canvases.
pub fn accent() -> Option<crate::tk::draw::Rgba> {
    todo!()
}

/// Whether the UI is currently dark (for canvas colours).
pub fn is_dark() -> bool {
    todo!()
}

/// The toplevel window containing `w`.
pub fn toplevel(w: W) -> W {
    todo!()
}

/// A header row (buttons at the start and end) for modal windows; the
/// title is in the window's own title bar.
pub fn header_bar(title: Option<W>) -> W {
    todo!()
}

pub fn header_start(h: W, w: W) {
    todo!()
}

pub fn header_end(h: W, w: W) {
    todo!()
}

/// A window title with subtitle.
pub fn window_title(title: &str, subtitle: &str) -> W {
    todo!()
}

/// A modal window (for the photo browser, preferences, dialogs) with a
/// header row; returns (window, header, content box).
pub fn modal_window(parent: W, title: &str, width: i32, height: i32) -> (W, W, W) {
    todo!()
}

/// The most recently opened modal window that is still open.
pub fn top_modal() -> Option<W> {
    todo!()
}

/// A toggle button showing an icon.
pub fn icon_toggle(icon_name: &str, tip: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    todo!()
}

pub fn present(win: W) {
    todo!()
}

pub fn close(win: W) {
    todo!()
}

pub fn set_title(win: W, title: &str) {
    todo!()
}

/// Call `f` when the window is closed/destroyed.
pub fn on_destroy(win: W, f: impl Fn() + 'static) {
    todo!()
}

/// Escape closes the window.
pub fn close_on_escape(win: W) {
    todo!()
}

/// A message with buttons; `f` gets the id of the button chosen (the first
/// id is the cancel response: Escape).
pub fn alert(
    parent: W,
    heading: &str,
    body: &str,
    responses: &[(&str, &str, Appearance)],
    extra: Option<W>,
    f: impl Fn(&str) + 'static,
) {
    todo!()
}

/// A message with one OK button.
pub fn message(parent: W, heading: &str, body: &str) {
    todo!()
}

/// Close the popover of a button made by [`popover_button`].
pub fn popdown(menu_button: W) {
    todo!()
}

/// A box that wraps its children onto more lines (chips).
pub fn wrap_box() -> W {
    todo!()
}

/// A flat button for popover menus.
pub fn menu_item(text: &str, f: impl Fn() + 'static) -> W {
    todo!()
}

/// Whether `w` has keyboard focus (don't overwrite what the user types).
pub fn has_focus(w: W) -> bool {
    todo!()
}

pub fn spin_value(s: W) -> f64 {
    todo!()
}

/// Replace a button's content with `child` (shown on the button, clicks
/// go to the button).
pub fn set_button_child(b: W, child: W) {
    todo!()
}

/// Undo [`flat`] (linked buttons look wrong when one is flat).
pub fn unflat(b: W) {
    todo!()
}

/// Animate a progress bar whose total isn't known.
pub fn progress_pulse(p: W) {
    todo!()
}

/// At least `n` children per line in a flow box.
pub fn flow_min_per_line(f: W, n: u32) {
    todo!()
}

/// Scroll a scrolled window back to the top.
pub fn scroll_to_top(s: W) {
    todo!()
}

/// Call `f` when a scrolled window scrolls vertically.
pub fn on_scrolled(s: W, f: impl Fn() + 'static) {
    todo!()
}

/// Is `child` (somewhere inside `content`, the scrolled window's child)
/// within `margin` px of the visible part of scrolled window `s`?
pub fn in_view(s: W, _content: W, child: W, margin: f64) -> bool {
    todo!()
}

/// Call `f` when `w` is destroyed.
pub fn on_widget_destroy(w: W, f: impl Fn() + 'static) {
    todo!()
}

pub(crate) fn segmented(
    items: &[(Option<&str>, &str)],
    selected: usize,
    f: impl Fn(usize) + 'static,
) -> Segmented {
    todo!()
}

pub(crate) fn segmented_set(s: &Segmented, i: usize) {
    todo!()
}
