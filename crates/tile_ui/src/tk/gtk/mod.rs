//! GTK 3 / GTK 4 / libadwaita backend of the widget layer.
//!
//! Every function picks the calls for the loaded tier. Adwaita-only widgets
//! (preferences groups, action rows, status pages, toasts, dialogs) fall back
//! to plain GTK equivalents.

pub mod draw;
pub mod files;
pub mod input;
pub mod shell;
pub mod sys;

use gdl::{P, adw, cs, gtk, gtk3, gtk4, is_adw, is_gtk4};

pub use gdl::quietly;

use super::{Align, Appearance, Menu, MenuEntry, Scheme, Segmented, W};
use super::{HORIZONTAL, POLICY_AUTOMATIC, POLICY_NEVER, VERTICAL};

/// How `add` puts a child into a container (stored on the container).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
enum Kind {
    None = 0,
    Box = 1,
    List = 2,
    Flow = 3,
    /// Single-child container: window, scrolled window, frame, revealer, row...
    Bin = 4,
    /// Preferences group (adw) or its vbox+list fallback (list in data).
    Group = 5,
    /// Action row fallback: an hbox (in data "tk-suffix") takes suffixes.
    Row = 6,
    Overlay = 7,
    AdwBin = 8,
    Clamp = 9,
    Popover = 10,
    Button = 11,
    ToastOverlay = 12,
    AdwWindow = 13,
}

const KIND: &str = "tk-kind";

fn set_ptr(obj: P, key: &str, v: P) {
    let k = cs(key);
    unsafe { gdl::gobject::g_object_set_data_full(obj, k.as_ptr(), v, None) }
}

fn get_ptr(obj: P, key: &str) -> P {
    let k = cs(key);
    unsafe { gdl::gobject::g_object_get_data(obj, k.as_ptr()) }
}

fn tag(w: P, kind: Kind) -> W {
    set_ptr(w, KIND, kind as usize as P);
    W(w)
}

fn kind_of(w: P) -> Kind {
    match get_ptr(w, KIND) as usize {
        1 => Kind::Box,
        2 => Kind::List,
        3 => Kind::Flow,
        4 => Kind::Bin,
        5 => Kind::Group,
        6 => Kind::Row,
        7 => Kind::Overlay,
        8 => Kind::AdwBin,
        9 => Kind::Clamp,
        10 => Kind::Popover,
        11 => Kind::Button,
        12 => Kind::ToastOverlay,
        13 => Kind::AdwWindow,
        _ => Kind::None,
    }
}

/// GTK 3 widgets start hidden; GTK 4 ones visible.
fn shown(w: P) -> W {
    if !is_gtk4() {
        unsafe { gtk::gtk_widget_show(w) };
    }
    W(w)
}

// --- Common widget setters ----------------------------------------------------

impl W {
    pub fn hexpand(self, v: bool) -> W {
        unsafe { gtk::gtk_widget_set_hexpand(self.0, v as i32) };
        self
    }

    pub fn vexpand(self, v: bool) -> W {
        unsafe { gtk::gtk_widget_set_vexpand(self.0, v as i32) };
        self
    }

    pub fn expand(self) -> W {
        self.hexpand(true).vexpand(true)
    }

    pub fn halign(self, a: Align) -> W {
        unsafe { gtk::gtk_widget_set_halign(self.0, a as i32) };
        self
    }

    pub fn valign(self, a: Align) -> W {
        unsafe { gtk::gtk_widget_set_valign(self.0, a as i32) };
        self
    }

    /// Margins: top, end, bottom, start.
    pub fn margins(self, t: i32, r: i32, b: i32, l: i32) -> W {
        unsafe {
            gtk::gtk_widget_set_margin_top(self.0, t);
            gtk::gtk_widget_set_margin_end(self.0, r);
            gtk::gtk_widget_set_margin_bottom(self.0, b);
            gtk::gtk_widget_set_margin_start(self.0, l);
        }
        self
    }

    pub fn margin(self, m: i32) -> W {
        self.margins(m, m, m, m)
    }

    pub fn size(self, w: i32, h: i32) -> W {
        unsafe { gtk::gtk_widget_set_size_request(self.0, w, h) };
        self
    }

    pub fn class(self, c: &str) -> W {
        add_class(self, c);
        self
    }

    pub fn tooltip(self, t: &str) -> W {
        let c = cs(t);
        unsafe { gtk::gtk_widget_set_tooltip_text(self.0, c.as_ptr()) };
        self
    }

    pub fn visible(self, v: bool) -> W {
        unsafe { gtk::gtk_widget_set_visible(self.0, v as i32) };
        self
    }

    pub fn sensitive(self, v: bool) -> W {
        unsafe { gtk::gtk_widget_set_sensitive(self.0, v as i32) };
        self
    }

    pub fn name(self, n: &str) -> W {
        let c = cs(n);
        unsafe { gtk::gtk_widget_set_name(self.0, c.as_ptr()) };
        self
    }

    pub fn redraw(self) {
        unsafe { gtk::gtk_widget_queue_draw(self.0) }
    }

    pub fn width(self) -> i32 {
        unsafe { gtk::gtk_widget_get_allocated_width(self.0) }
    }

    pub fn height(self) -> i32 {
        unsafe { gtk::gtk_widget_get_allocated_height(self.0) }
    }

    pub fn focus(self) {
        unsafe {
            gtk::gtk_widget_grab_focus(self.0);
        }
    }

    pub fn is_visible(self) -> bool {
        unsafe { gtk::gtk_widget_get_visible(self.0) != 0 }
    }

    /// Append `child` (box, list, flow box, group, row suffix, bin...).
    #[allow(clippy::should_implement_trait)]
    pub fn add(self, child: W) -> W {
        add(self, child);
        self
    }

    /// Append several children.
    pub fn with(self, children: &[W]) -> W {
        for c in children {
            add(self, *c);
        }
        self
    }
}

pub fn add_class(w: W, c: &str) {
    let s = cs(c);
    unsafe {
        if is_gtk4() {
            gtk4::gtk_widget_add_css_class(w.0, s.as_ptr());
        } else {
            gtk::gtk_style_context_add_class(gtk::gtk_widget_get_style_context(w.0), s.as_ptr());
        }
    }
}

pub fn remove_class(w: W, c: &str) {
    let s = cs(c);
    unsafe {
        if is_gtk4() {
            gtk4::gtk_widget_remove_css_class(w.0, s.as_ptr());
        } else {
            gtk::gtk_style_context_remove_class(gtk::gtk_widget_get_style_context(w.0), s.as_ptr());
        }
    }
}

pub fn set_class(w: W, c: &str, on: bool) {
    if on {
        add_class(w, c)
    } else {
        remove_class(w, c)
    }
}

// --- Containers ---------------------------------------------------------------

pub fn vbox(spacing: i32) -> W {
    let b = unsafe { gtk::gtk_box_new(VERTICAL, spacing) };
    shown(b);
    tag(b, Kind::Box)
}

pub fn hbox(spacing: i32) -> W {
    let b = unsafe { gtk::gtk_box_new(HORIZONTAL, spacing) };
    shown(b);
    tag(b, Kind::Box)
}

/// Buttons joined into one control.
pub fn linked() -> W {
    hbox(0).class("linked")
}

/// Append `child` to `parent` according to the parent's kind.
pub fn add(parent: W, child: W) {
    let (p, c) = (parent.0, child.0);
    unsafe {
        match kind_of(p) {
            Kind::Box => {
                if is_gtk4() {
                    gtk4::gtk_box_append(p, c)
                } else {
                    gtk3::gtk_box_pack_start(p, c, 0, 1, 0)
                }
            }
            Kind::List => gtk::gtk_list_box_insert(p, c, -1),
            Kind::Flow => gtk::gtk_flow_box_insert(p, c, -1),
            Kind::Group => {
                if is_adw() {
                    adw::adw_preferences_group_add(p, c)
                } else {
                    gtk::gtk_list_box_insert(get_ptr(p, "tk-list"), c, -1)
                }
            }
            Kind::Row => {
                if is_adw() {
                    adw::adw_action_row_add_suffix(p, c)
                } else {
                    let s = get_ptr(p, "tk-suffix");
                    if is_gtk4() {
                        gtk4::gtk_box_append(s, c)
                    } else {
                        gtk3::gtk_box_pack_start(s, c, 0, 1, 0)
                    }
                }
            }
            Kind::Overlay => gtk::gtk_overlay_add_overlay(p, c),
            Kind::AdwBin => adw::adw_bin_set_child(p, c),
            Kind::Clamp => {
                if is_adw() {
                    adw::adw_clamp_set_child(p, c)
                } else {
                    add_bin(p, c)
                }
            }
            Kind::Popover => {
                if is_gtk4() {
                    gtk4::gtk_popover_set_child(p, c)
                } else {
                    gtk3::gtk_container_add(p, c)
                }
            }
            Kind::Button => {
                if is_gtk4() {
                    gtk4::gtk_button_set_child(p, c)
                } else {
                    gtk3::gtk_container_add(p, c)
                }
            }
            Kind::ToastOverlay => {
                if is_adw() {
                    adw::adw_toast_overlay_set_child(p, c)
                } else {
                    set_overlay_child(p, c)
                }
            }
            Kind::AdwWindow => adw::adw_window_set_content(p, c),
            Kind::Bin | Kind::None => add_bin(p, c),
        }
    }
}

/// Single child of a window / scrolled window / frame / revealer / list row.
unsafe fn add_bin(p: P, c: P) {
    unsafe {
        if !is_gtk4() {
            gtk3::gtk_container_add(p, c);
            return;
        }
        let k = get_ptr(p, "tk-bin") as usize;
        match k {
            1 => gtk4::gtk_window_set_child(p, c),
            2 => gtk4::gtk_scrolled_window_set_child(p, c),
            3 => gtk4::gtk_frame_set_child(p, c),
            4 => gtk4::gtk_revealer_set_child(p, c),
            5 => gtk4::gtk_list_box_row_set_child(p, c),
            _ => panic!("tk::add: unknown container"),
        }
    }
}

unsafe fn set_overlay_child(p: P, c: P) {
    unsafe {
        if is_gtk4() {
            gtk4::gtk_overlay_set_child(p, c)
        } else {
            gtk3::gtk_container_add(p, c)
        }
    }
}

fn bin(w: P, which: usize) -> W {
    set_ptr(w, "tk-bin", which as P);
    tag(w, Kind::Bin)
}

/// Remove every child of a box / list / flow box / group fallback.
pub fn clear(container: W) {
    let mut p = container.0;
    if kind_of(p) == Kind::Group && !is_adw() {
        p = get_ptr(p, "tk-list");
    }
    unsafe {
        if is_gtk4() {
            let k = kind_of(p);
            loop {
                let c = gtk4::gtk_widget_get_first_child(p);
                if c.is_null() {
                    break;
                }
                match k {
                    Kind::Box => gtk4::gtk_box_remove(p, c),
                    Kind::List | Kind::Group => gtk4::gtk_list_box_remove(p, c),
                    Kind::Flow => gtk4::gtk_flow_box_remove(p, c),
                    _ => gtk4::gtk_widget_unparent(c),
                }
            }
        } else {
            let list = gtk3::gtk_container_get_children(p);
            let mut node = list;
            while !node.is_null() {
                gtk3::gtk_widget_destroy((*node).data);
                node = (*node).next;
            }
            gdl::glib::g_slist_free(list);
        }
    }
}

/// Remove one child from a box.
pub fn remove(parent: W, child: W) {
    unsafe {
        if is_gtk4() {
            gtk4::gtk_box_remove(parent.0, child.0)
        } else {
            gtk3::gtk_widget_destroy(child.0)
        }
    }
}

pub fn scrolled(child: W) -> W {
    let s = unsafe {
        if is_gtk4() {
            gtk4::gtk_scrolled_window_new()
        } else {
            gtk3::gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut())
        }
    };
    shown(s);
    let s = bin(s, 2);
    unsafe { gtk::gtk_scrolled_window_set_policy(s.0, POLICY_NEVER, POLICY_AUTOMATIC) };
    add(s, child);
    s
}

pub fn scroll_policy(s: W, h: i32, v: i32) {
    unsafe { gtk::gtk_scrolled_window_set_policy(s.0, h, v) }
}

/// Paned with both children; `pos` = start child size in px (<0: default).
pub fn paned(orientation: i32, start: W, end: W, pos: i32, resize_start: bool) -> W {
    let p = unsafe { gtk::gtk_paned_new(orientation) };
    shown(p);
    unsafe {
        if is_gtk4() {
            gtk4::gtk_paned_set_start_child(p, start.0);
            gtk4::gtk_paned_set_end_child(p, end.0);
            gtk4::gtk_paned_set_resize_start_child(p, resize_start as i32);
            gtk4::gtk_paned_set_resize_end_child(p, (!resize_start) as i32);
            gtk4::gtk_paned_set_shrink_start_child(p, 0);
            gtk4::gtk_paned_set_shrink_end_child(p, 0);
        } else {
            gtk3::gtk_paned_pack1(p, start.0, resize_start as i32, 0);
            gtk3::gtk_paned_pack2(p, end.0, (!resize_start) as i32, 0);
        }
        if pos >= 0 {
            gtk::gtk_paned_set_position(p, pos);
        }
    }
    W(p)
}

pub fn frame(child: W) -> W {
    let f = unsafe { gtk::gtk_frame_new(std::ptr::null()) };
    shown(f);
    let f = bin(f, 3);
    add(f, child);
    f
}

pub fn revealer(child: W, slide_up: bool) -> W {
    let r = unsafe { gtk::gtk_revealer_new() };
    shown(r);
    unsafe { gtk::gtk_revealer_set_transition_type(r, if slide_up { 4 } else { 1 }) };
    let r = bin(r, 4);
    add(r, child);
    r
}

pub fn reveal(r: W, v: bool) {
    unsafe { gtk::gtk_revealer_set_reveal_child(r.0, v as i32) }
}

pub fn overlay(child: W) -> W {
    let o = unsafe { gtk::gtk_overlay_new() };
    shown(o);
    unsafe { set_overlay_child(o, child.0) };
    tag(o, Kind::Overlay)
}

pub fn separator(orientation: i32) -> W {
    shown(unsafe { gtk::gtk_separator_new(orientation) })
}

/// A box with a fixed child size: empty space.
pub fn spacer() -> W {
    hbox(0).hexpand(true)
}

/// Limits the width of its child (AdwClamp; plain box otherwise).
pub fn clamp(child: W, max: i32) -> W {
    if is_adw() {
        let c = unsafe { adw::adw_clamp_new() };
        unsafe {
            adw::adw_clamp_set_maximum_size(c, max);
            adw::adw_clamp_set_child(c, child.0);
        }
        return W(c);
    }
    let b = vbox(0);
    add(
        b,
        child
            .halign(Align::Center)
            .size(max.min(560), -1)
            .hexpand(true),
    );
    b
}

// --- Lists ---------------------------------------------------------------------

/// A boxed list (rounded card list in Adwaita).
pub fn list() -> W {
    let l = unsafe { gtk::gtk_list_box_new() };
    shown(l);
    unsafe { gtk::gtk_list_box_set_selection_mode(l, 0) };
    let l = tag(l, Kind::List);
    if is_gtk4() {
        add_class(l, "boxed-list");
    } else {
        add_class(l, "frame");
    }
    l
}

/// A selectable list (sidebar style).
pub fn nav_list(on_select: impl Fn(usize) + 'static) -> W {
    let l = unsafe { gtk::gtk_list_box_new() };
    shown(l);
    unsafe { gtk::gtk_list_box_set_selection_mode(l, 1) };
    let l = tag(l, Kind::List);
    add_class(l, "navigation-sidebar");
    gdl::on_ptr(l.0, "row-activated", move |row| {
        if gdl::syncing() {
            return;
        }
        let i = unsafe { gtk::gtk_list_box_row_get_index(row) };
        if i >= 0 {
            on_select(i as usize);
        }
    });
    l
}

pub fn list_select(l: W, i: Option<usize>) {
    unsafe {
        match i {
            Some(i) => {
                let row = gtk::gtk_list_box_get_row_at_index(l.0, i as i32);
                if !row.is_null() {
                    gtk::gtk_list_box_select_row(l.0, row);
                }
            }
            None => gtk::gtk_list_box_unselect_all(l.0),
        }
    }
}

/// A plain list row holding `child`.
pub fn list_row(child: W) -> W {
    let r = unsafe { gtk::gtk_list_box_row_new() };
    shown(r);
    let r = bin(r, 5);
    add(r, child);
    r
}

pub fn row_activatable(row: W, v: bool) {
    unsafe { gtk::gtk_list_box_row_set_activatable(row.0, v as i32) }
}

/// A titled group of rows (AdwPreferencesGroup, or heading + boxed list).
pub fn group(title: &str, description: &str) -> W {
    if is_adw() {
        let g = unsafe { adw::adw_preferences_group_new() };
        unsafe {
            if !title.is_empty() {
                let t = cs(&gdl::markup_escape(title));
                adw::adw_preferences_group_set_title(g, t.as_ptr());
            }
            if !description.is_empty() {
                let d = cs(&gdl::markup_escape(description));
                adw::adw_preferences_group_set_description(g, d.as_ptr());
            }
        }
        return tag(g, Kind::Group);
    }
    let b = vbox(6);
    if !title.is_empty() {
        add(
            b,
            label(title)
                .class("heading")
                .xalign(0.0)
                .margins(0, 0, 0, 2),
        );
    }
    if !description.is_empty() {
        add(b, label(description).class("dim-label").xalign(0.0).wrap());
    }
    let l = list();
    add(b, l);
    set_ptr(b.0, "tk-list", l.0);
    tag(b.0, Kind::Group)
}

/// Remove every row of a group.
pub fn group_clear(g: W, rows: &[W]) {
    if is_adw() {
        for r in rows {
            unsafe {
                if adw::has::adw_preferences_group_remove() {
                    adw::adw_preferences_group_remove(g.0, r.0);
                } else {
                    gtk4::gtk_widget_unparent(r.0);
                }
            }
        }
    } else {
        clear(g);
    }
}

/// A row with title, optional subtitle and suffix widgets (via `add`).
pub fn action_row(title: &str, subtitle: &str) -> W {
    if is_adw() {
        let r = unsafe { adw::adw_action_row_new() };
        unsafe {
            let t = cs(&gdl::markup_escape(title));
            adw::adw_preferences_row_set_title(r, t.as_ptr());
            if !subtitle.is_empty() {
                let s = cs(&gdl::markup_escape(subtitle));
                adw::adw_action_row_set_subtitle(r, s.as_ptr());
            }
        }
        return tag(r, Kind::Row);
    }
    let h = hbox(12).margins(8, 12, 8, 12);
    let texts = vbox(2).hexpand(true).valign(Align::Center);
    let tl = label(title).xalign(0.0).wrap();
    add(texts, tl);
    let sl = label(subtitle).xalign(0.0).class("dim-label").wrap();
    if subtitle.is_empty() {
        sl.visible(false);
    }
    add(texts, sl);
    add(h, texts);
    let suffix = hbox(6).valign(Align::Center);
    add(h, suffix);
    let row = list_row(h);
    row_activatable(row, false);
    set_ptr(row.0, "tk-suffix", suffix.0);
    set_ptr(row.0, "tk-title", tl.0);
    set_ptr(row.0, "tk-subtitle", sl.0);
    tag(row.0, Kind::Row)
}

pub fn row_set_subtitle(row: W, s: &str) {
    if is_adw() {
        let c = cs(&gdl::markup_escape(s));
        unsafe { adw::adw_action_row_set_subtitle(row.0, c.as_ptr()) };
    } else {
        let l = W(get_ptr(row.0, "tk-subtitle"));
        set_text(l, s);
        l.visible(!s.is_empty());
    }
}

pub fn row_set_title(row: W, s: &str) {
    if is_adw() {
        let c = cs(&gdl::markup_escape(s));
        unsafe { adw::adw_preferences_row_set_title(row.0, c.as_ptr()) };
    } else {
        set_text(W(get_ptr(row.0, "tk-title")), s);
    }
}

/// Put a widget before the title of an action row.
pub fn row_prefix(row: W, w: W) {
    if is_adw() {
        unsafe { adw::adw_action_row_add_prefix(row.0, w.0) };
        return;
    }
    let h = unsafe { gtk::gtk_widget_get_parent(get_ptr(row.0, "tk-suffix")) };
    unsafe {
        if is_gtk4() {
            gtk4::gtk_box_prepend(h, w.0);
        } else {
            gtk3::gtk_box_pack_start(h, w.0, 0, 1, 0);
            gtk3::gtk_box_reorder_child(h, w.0, 0);
        }
    }
}

/// Action row whose whole area activates `w` (a switch or check).
pub fn row_activates(row: W, w: W) {
    if is_adw() {
        unsafe { adw::adw_action_row_set_activatable_widget(row.0, w.0) };
    }
}

/// An action row with a switch.
pub fn switch_row(title: &str, subtitle: &str, active: bool, f: impl Fn(bool) + 'static) -> (W, W) {
    let row = action_row(title, subtitle);
    let s = switch(active, f).valign(Align::Center);
    add(row, s);
    row_activates(row, s);
    (row, s)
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
    let row = action_row(title, subtitle);
    let s = spin(range.0, range.1, range.2, digits, value, f).valign(Align::Center);
    add(row, s);
    if !unit.is_empty() {
        add(row, label(unit).class("dim-label"));
    }
    (row, s)
}

/// An action row with a drop-down.
pub fn combo_row(
    title: &str,
    subtitle: &str,
    items: &[&str],
    selected: usize,
    f: impl Fn(usize) + 'static,
) -> (W, W) {
    let row = action_row(title, subtitle);
    let d = dropdown(items, selected, f).valign(Align::Center);
    add(row, d);
    (row, d)
}

/// A collapsible row (AdwExpanderRow) — falls back to a group-like box.
pub fn expander_row(title: &str, subtitle: &str, expanded: bool) -> W {
    if is_adw() {
        let r = unsafe { adw::adw_expander_row_new() };
        unsafe {
            let t = cs(&gdl::markup_escape(title));
            adw::adw_preferences_row_set_title(r, t.as_ptr());
            if !subtitle.is_empty() {
                let s = cs(&gdl::markup_escape(subtitle));
                adw::adw_expander_row_set_subtitle(r, s.as_ptr());
            }
            adw::adw_expander_row_set_expanded(r, expanded as i32);
        }
        set_ptr(r, "tk-expander", 1 as P);
        return W(r);
    }
    action_row(title, subtitle)
}

/// Add a nested row to an expander row.
pub fn expander_add(exp: W, row: W) {
    if is_adw() {
        unsafe { adw::adw_expander_row_add_row(exp.0, row.0) };
    }
}

/// A widget in the header of an expander row.
pub fn expander_suffix(exp: W, w: W) {
    if is_adw() {
        unsafe { adw::adw_expander_row_add_action(exp.0, w.0) };
    } else {
        add(exp, w);
    }
}

pub fn flow() -> W {
    let f = unsafe { gtk::gtk_flow_box_new() };
    shown(f);
    unsafe {
        gtk::gtk_flow_box_set_selection_mode(f, 0);
        gtk::gtk_flow_box_set_homogeneous(f, 1);
        gtk::gtk_flow_box_set_column_spacing(f, 8);
        gtk::gtk_flow_box_set_row_spacing(f, 8);
        gtk::gtk_flow_box_set_max_children_per_line(f, 64);
        gtk::gtk_flow_box_set_activate_on_single_click(f, 1);
    }
    tag(f, Kind::Flow)
}

// --- Simple widgets -------------------------------------------------------------

pub fn label(text: &str) -> W {
    let c = cs(text);
    shown(unsafe { gtk::gtk_label_new(c.as_ptr()) })
}

pub fn markup(m: &str) -> W {
    let l = label("");
    set_markup(l, m);
    l
}

pub fn set_text(l: W, text: &str) {
    let c = cs(text);
    unsafe { gtk::gtk_label_set_text(l.0, c.as_ptr()) }
}

pub fn set_markup(l: W, m: &str) {
    let c = cs(m);
    unsafe { gtk::gtk_label_set_markup(l.0, c.as_ptr()) }
}

impl W {
    pub fn xalign(self, x: f32) -> W {
        unsafe { gtk::gtk_label_set_xalign(self.0, x) };
        self
    }

    pub fn wrap(self) -> W {
        unsafe {
            if is_gtk4() {
                gtk4::gtk_label_set_wrap(self.0, 1)
            } else {
                gtk3::gtk_label_set_line_wrap(self.0, 1)
            }
        }
        self
    }

    /// Ellipsize at the end.
    pub fn ellipsize(self) -> W {
        unsafe { gtk::gtk_label_set_ellipsize(self.0, 3) };
        self
    }

    pub fn ellipsize_middle(self) -> W {
        unsafe { gtk::gtk_label_set_ellipsize(self.0, 2) };
        self
    }

    pub fn selectable(self) -> W {
        unsafe { gtk::gtk_label_set_selectable(self.0, 1) };
        self
    }

    pub fn width_chars(self, n: i32) -> W {
        unsafe { gtk::gtk_label_set_width_chars(self.0, n) };
        self
    }

    pub fn max_width_chars(self, n: i32) -> W {
        unsafe { gtk::gtk_label_set_max_width_chars(self.0, n) };
        self
    }
}

pub fn icon(name: &str, px: i32) -> W {
    if let Some(d) = builtin_icon(name, px) {
        return d;
    }
    let c = cs(name);
    let i = unsafe {
        if is_gtk4() {
            gtk4::gtk_image_new_from_icon_name(c.as_ptr())
        } else {
            gtk3::gtk_image_new_from_icon_name(c.as_ptr(), 1)
        }
    };
    unsafe { gtk::gtk_image_set_pixel_size(i, px) };
    shown(i)
}

/// The tk built-in icons ([`super::ICON_PORTRAIT`] …), drawn in the text colour.
fn builtin_icon(name: &str, px: i32) -> Option<W> {
    let portrait = match name {
        super::ICON_PORTRAIT => true,
        super::ICON_LANDSCAPE => false,
        _ => return None,
    };
    let a = super::draw::drawing(move |cr, w, h| {
        // A 10x15 print in a 16 px box, like Material's crop_portrait.
        let k = px as f64 / 16.0;
        let (long, short) = (13.0 * k, 9.0 * k);
        let (pw, ph) = if portrait {
            (short, long)
        } else {
            (long, short)
        };
        let lw = 1.5 * k;
        let x = ((w - pw) / 2.0).round() + lw / 2.0;
        let y = ((h - ph) / 2.0).round() + lw / 2.0;
        cr.color(super::draw::Palette::current().fg);
        cr.line_width(lw);
        cr.rounded(x, y, pw - lw, ph - lw, 1.5 * k);
        cr.stroke();
    })
    .valign(Align::Center);
    super::draw::content_size(a, px, px);
    Some(a)
}

fn is_builtin_icon(name: &str) -> bool {
    matches!(name, super::ICON_PORTRAIT | super::ICON_LANDSCAPE)
}

fn connect_clicked(b: P, f: impl Fn() + 'static) {
    gdl::on(b, "clicked", move || {
        if !gdl::syncing() {
            f()
        }
    });
}

pub fn button(text: &str, f: impl Fn() + 'static) -> W {
    let c = cs(text);
    let b = unsafe { gtk::gtk_button_new_with_label(c.as_ptr()) };
    shown(b);
    connect_clicked(b, f);
    tag(b, Kind::Button)
}

/// A suggested-action (blue) button.
pub fn primary_button(text: &str, f: impl Fn() + 'static) -> W {
    button(text, f).class("suggested-action")
}

/// A button with an icon and a label.
pub fn icon_text_button(icon_name: &str, text: &str, f: impl Fn() + 'static) -> W {
    let b = unsafe { gtk::gtk_button_new() };
    shown(b);
    if is_adw() && !is_builtin_icon(icon_name) {
        let c = unsafe { adw::adw_button_content_new() };
        unsafe {
            let i = cs(icon_name);
            let t = cs(text);
            adw::adw_button_content_set_icon_name(c, i.as_ptr());
            adw::adw_button_content_set_label(c, t.as_ptr());
            gtk4::gtk_button_set_child(b, c);
        }
    } else {
        let h = hbox(6).halign(Align::Center);
        add(h, icon(icon_name, 16));
        add(h, label(text));
        unsafe {
            if is_gtk4() {
                gtk4::gtk_button_set_child(b, h.0)
            } else {
                gtk3::gtk_container_add(b, h.0)
            }
        }
    }
    connect_clicked(b, f);
    tag(b, Kind::Button)
}

/// A flat icon button with a tooltip.
pub fn icon_button(icon_name: &str, tip: &str, f: impl Fn() + 'static) -> W {
    let c = cs(icon_name);
    let b = unsafe {
        if is_gtk4() {
            gtk4::gtk_button_new_from_icon_name(c.as_ptr())
        } else {
            gtk3::gtk_button_new_from_icon_name(c.as_ptr(), 1)
        }
    };
    shown(b);
    connect_clicked(b, f);
    let w = tag(b, Kind::Button).tooltip(tip);
    flat(w);
    w
}

pub fn flat(b: W) {
    if is_gtk4() {
        add_class(b, "flat");
    } else {
        unsafe { gtk3::gtk_button_set_relief(b.0, 2) };
    }
}

pub fn set_button_label(b: W, text: &str) {
    let c = cs(text);
    unsafe { gtk::gtk_button_set_label(b.0, c.as_ptr()) }
}

pub fn toggle(text: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    let c = cs(text);
    let b = unsafe { gtk::gtk_toggle_button_new_with_label(c.as_ptr()) };
    shown(b);
    unsafe { gtk::gtk_toggle_button_set_active(b, active as i32) };
    gdl::on(b, "toggled", move || {
        if !gdl::syncing() {
            f(unsafe { gtk::gtk_toggle_button_get_active(b) } != 0)
        }
    });
    W(b)
}

pub fn set_toggle(b: W, v: bool) {
    unsafe { gtk::gtk_toggle_button_set_active(b.0, v as i32) }
}

pub fn toggle_active(b: W) -> bool {
    unsafe { gtk::gtk_toggle_button_get_active(b.0) != 0 }
}

pub fn check(text: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    let c = cs(text);
    let b = unsafe { gtk::gtk_check_button_new_with_label(c.as_ptr()) };
    shown(b);
    set_check(W(b), active);
    gdl::on(b, "toggled", move || {
        if !gdl::syncing() {
            f(check_active(W(b)))
        }
    });
    W(b)
}

pub fn set_check(b: W, v: bool) {
    unsafe {
        if is_gtk4() {
            gtk4::gtk_check_button_set_active(b.0, v as i32)
        } else {
            gtk::gtk_toggle_button_set_active(b.0, v as i32)
        }
    }
}

pub fn check_active(b: W) -> bool {
    unsafe {
        if is_gtk4() {
            gtk4::gtk_check_button_get_active(b.0) != 0
        } else {
            gtk::gtk_toggle_button_get_active(b.0) != 0
        }
    }
}

pub fn switch(active: bool, f: impl Fn(bool) + 'static) -> W {
    let s = unsafe { gtk::gtk_switch_new() };
    shown(s);
    unsafe { gtk::gtk_switch_set_active(s, active as i32) };
    gdl::on_ptr(s, "notify::active", move |_| {
        if !gdl::syncing() {
            f(unsafe { gtk::gtk_switch_get_active(s) } != 0)
        }
    });
    W(s)
}

pub fn set_switch(s: W, v: bool) {
    unsafe { gtk::gtk_switch_set_active(s.0, v as i32) }
}

pub fn spin(
    min: f64,
    max: f64,
    step: f64,
    digits: u32,
    value: f64,
    f: impl Fn(f64) + 'static,
) -> W {
    let s = unsafe { gtk::gtk_spin_button_new_with_range(min, max, step) };
    shown(s);
    unsafe {
        gtk::gtk_spin_button_set_digits(s, digits);
        gtk::gtk_spin_button_set_value(s, value);
    }
    gdl::on(s, "value-changed", move || {
        if !gdl::syncing() {
            f(unsafe { gtk::gtk_spin_button_get_value(s) })
        }
    });
    W(s)
}

pub fn set_spin(s: W, v: f64) {
    unsafe {
        if (gtk::gtk_spin_button_get_value(s.0) - v).abs() > 1e-9 {
            gtk::gtk_spin_button_set_value(s.0, v)
        }
    }
}

pub fn spin_range(s: W, min: f64, max: f64) {
    unsafe { gtk::gtk_spin_button_set_range(s.0, min, max) }
}

pub fn scale(min: f64, max: f64, step: f64, value: f64, f: impl Fn(f64) + 'static) -> W {
    let s = unsafe { gtk::gtk_scale_new_with_range(HORIZONTAL, min, max, step) };
    shown(s);
    unsafe {
        gtk::gtk_scale_set_draw_value(s, 0);
        gtk::gtk_range_set_value(s, value);
    }
    gdl::on(s, "value-changed", move || {
        if !gdl::syncing() {
            f(unsafe { gtk::gtk_range_get_value(s) })
        }
    });
    W(s)
}

pub fn set_scale(s: W, v: f64) {
    unsafe { gtk::gtk_range_set_value(s.0, v) }
}

pub fn scale_mark(s: W, v: f64) {
    unsafe { gtk::gtk_scale_add_mark(s.0, v, 3, std::ptr::null()) }
}

pub fn entry(text: &str, placeholder: &str, f: impl Fn(String) + 'static) -> W {
    let e = unsafe { gtk::gtk_entry_new() };
    shown(e);
    set_entry(W(e), text);
    if !placeholder.is_empty() {
        let p = cs(placeholder);
        unsafe { gtk::gtk_entry_set_placeholder_text(e, p.as_ptr()) };
    }
    gdl::on(e, "changed", move || {
        if !gdl::syncing() {
            f(entry_text(W(e)))
        }
    });
    W(e)
}

pub fn entry_text(e: W) -> String {
    unsafe {
        gdl::from_cstr(if is_gtk4() {
            gtk4::gtk_editable_get_text(e.0)
        } else {
            gtk3::gtk_entry_get_text(e.0)
        })
    }
}

pub fn set_entry(e: W, text: &str) {
    if entry_text(e) == text {
        return;
    }
    let c = cs(text);
    unsafe {
        if is_gtk4() {
            gtk4::gtk_editable_set_text(e.0, c.as_ptr())
        } else {
            gtk3::gtk_entry_set_text(e.0, c.as_ptr())
        }
    }
}

/// Call `f` when Enter is pressed in an entry.
pub fn on_activate(e: W, f: impl Fn() + 'static) {
    gdl::on(e.0, "activate", f);
}

pub fn dropdown(items: &[&str], selected: usize, f: impl Fn(usize) + 'static) -> W {
    if is_gtk4() {
        let cstrs: Vec<_> = items.iter().map(|s| cs(s)).collect();
        let mut ptrs: Vec<gdl::S> = cstrs.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let model = unsafe { gtk4::gtk_string_list_new(ptrs.as_ptr()) };
        let d = unsafe { gtk4::gtk_drop_down_new(model, std::ptr::null_mut()) };
        unsafe { gtk4::gtk_drop_down_set_selected(d, selected as u32) };
        gdl::on_ptr(d, "notify::selected", move |_| {
            if !gdl::syncing() {
                let i = unsafe { gtk4::gtk_drop_down_get_selected(d) };
                if i != u32::MAX {
                    f(i as usize)
                }
            }
        });
        W(d)
    } else {
        let c = unsafe { gtk3::gtk_combo_box_text_new() };
        for it in items {
            let s = cs(it);
            unsafe { gtk3::gtk_combo_box_text_append_text(c, s.as_ptr()) };
        }
        unsafe { gtk3::gtk_combo_box_set_active(c, selected as i32) };
        gdl::on(c, "changed", move || {
            if !gdl::syncing() {
                let i = unsafe { gtk3::gtk_combo_box_get_active(c) };
                if i >= 0 {
                    f(i as usize)
                }
            }
        });
        shown(c)
    }
}

pub fn set_dropdown(d: W, i: usize) {
    unsafe {
        if is_gtk4() {
            if gtk4::gtk_drop_down_get_selected(d.0) != i as u32 {
                gtk4::gtk_drop_down_set_selected(d.0, i as u32)
            }
        } else if gtk3::gtk_combo_box_get_active(d.0) != i as i32 {
            gtk3::gtk_combo_box_set_active(d.0, i as i32)
        }
    }
}

pub fn progress() -> W {
    shown(unsafe { gtk::gtk_progress_bar_new() })
}

pub fn set_progress(p: W, fraction: f64, text: Option<&str>) {
    unsafe {
        gtk::gtk_progress_bar_set_fraction(p.0, fraction.clamp(0.0, 1.0));
        match text {
            Some(t) => {
                let c = cs(t);
                gtk::gtk_progress_bar_set_text(p.0, c.as_ptr());
                gtk::gtk_progress_bar_set_show_text(p.0, 1);
            }
            None => gtk::gtk_progress_bar_set_show_text(p.0, 0),
        }
    }
}

pub fn spinner() -> W {
    let s = unsafe { gtk::gtk_spinner_new() };
    unsafe { gtk::gtk_spinner_start(s) };
    shown(s)
}

/// Read-only monospace text (error details).
pub fn text_view(text: &str) -> W {
    let v = unsafe { gtk::gtk_text_view_new() };
    unsafe {
        gtk::gtk_text_view_set_editable(v, 0);
        gtk::gtk_text_view_set_monospace(v, 1);
        gtk::gtk_text_view_set_wrap_mode(v, 3);
        let c = cs(text);
        gtk::gtk_text_buffer_set_text(gtk::gtk_text_view_get_buffer(v), c.as_ptr(), -1);
    }
    shown(v)
}

// --- Menus & popovers --------------------------------------------------------------

/// A GMenu for `menu` (actions are `app.<name>`).
pub fn gmenu(menu: &Menu) -> P {
    unsafe {
        let m = gdl::gio::g_menu_new();
        for e in &menu.0 {
            match e {
                MenuEntry::Item(label, action) => {
                    let l = cs(label);
                    let a = cs(&format!("app.{action}"));
                    gdl::gio::g_menu_append(m, l.as_ptr(), a.as_ptr());
                }
                MenuEntry::Section(label, sub) => {
                    let l = label.as_deref().map(cs);
                    gdl::gio::g_menu_append_section(
                        m,
                        l.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                        gmenu(sub),
                    );
                }
                MenuEntry::Submenu(label, sub) => {
                    let l = cs(label);
                    gdl::gio::g_menu_append_submenu(m, l.as_ptr(), gmenu(sub));
                }
            }
        }
        m
    }
}

pub fn menu_button(icon_name: &str, tip: &str, menu: Menu) -> W {
    let b = unsafe { gtk::gtk_menu_button_new() };
    shown(b);
    unsafe {
        gtk::gtk_menu_button_set_menu_model(b, gmenu(&menu));
        let c = cs(icon_name);
        if is_gtk4() {
            gtk4::gtk_menu_button_set_icon_name(b, c.as_ptr());
        } else {
            let img = gtk3::gtk_image_new_from_icon_name(c.as_ptr(), 1);
            gtk::gtk_widget_show(img);
            let child = gtk3_bin_child(b);
            if !child.is_null() {
                gtk3::gtk_container_remove(b, child);
            }
            gtk3::gtk_container_add(b, img);
        }
    }
    W(b).tooltip(tip)
}

unsafe fn gtk3_bin_child(b: P) -> P {
    unsafe {
        let list = gtk3::gtk_container_get_children(b);
        let c = if list.is_null() {
            std::ptr::null_mut()
        } else {
            (*list).data
        };
        gdl::glib::g_slist_free(list);
        c
    }
}

/// A popover attached to a menu button showing `content`.
pub fn popover_button(icon_name: &str, text: &str, content: W) -> W {
    let b = unsafe { gtk::gtk_menu_button_new() };
    shown(b);
    unsafe {
        let pop = if is_gtk4() {
            gtk4::gtk_popover_new()
        } else {
            gtk3::gtk_popover_new(b)
        };
        let pop = tag(pop, Kind::Popover);
        add(pop, content.margin(6));
        gtk::gtk_menu_button_set_popover(b, pop.0);
        if is_gtk4() {
            if !text.is_empty() {
                let t = cs(text);
                gtk4::gtk_menu_button_set_label(b, t.as_ptr());
            } else {
                let c = cs(icon_name);
                gtk4::gtk_menu_button_set_icon_name(b, c.as_ptr());
            }
        } else {
            let child = gtk3_bin_child(b);
            if !child.is_null() {
                gtk3::gtk_container_remove(b, child);
            }
            let w = if text.is_empty() {
                icon(icon_name, 16)
            } else {
                label(text)
            };
            gtk3::gtk_container_add(b, w.0);
        }
    }
    W(b)
}

// --- Status page & toast -------------------------------------------------------------

/// Empty-state placeholder: big icon, title, description.
pub fn status_page(icon_name: &str, title: &str, description: &str) -> W {
    if is_adw() {
        let p = unsafe { adw::adw_status_page_new() };
        unsafe {
            let i = cs(icon_name);
            let t = cs(title);
            adw::adw_status_page_set_icon_name(p, i.as_ptr());
            adw::adw_status_page_set_title(p, t.as_ptr());
            if !description.is_empty() {
                let d = cs(description);
                adw::adw_status_page_set_description(p, d.as_ptr());
            }
        }
        return W(p).expand();
    }
    let b = vbox(12)
        .valign(Align::Center)
        .halign(Align::Center)
        .expand();
    add(b, icon(icon_name, 96).class("dim-label"));
    add(b, label(title).class("title-1"));
    if !description.is_empty() {
        add(b, label(description).class("dim-label").wrap());
    }
    b
}

/// Wraps `child`; [`toast`] shows short messages over it.
pub fn toast_overlay(child: W) -> W {
    if is_adw() {
        let o = unsafe { adw::adw_toast_overlay_new() };
        unsafe { adw::adw_toast_overlay_set_child(o, child.0) };
        return tag(o, Kind::ToastOverlay);
    }
    let o = overlay(child);
    let l = label("").wrap().max_width_chars(60);
    let card = hbox(0).class("app-notification").class("osd");
    add(card, l.margins(10, 16, 10, 16));
    let r = revealer(card, false)
        .halign(Align::Center)
        .valign(Align::Start);
    unsafe { gtk::gtk_overlay_add_overlay(o.0, r.0) };
    set_ptr(o.0, "tk-toast-label", l.0);
    set_ptr(o.0, "tk-toast-revealer", r.0);
    tag(o.0, Kind::ToastOverlay)
}

thread_local! {
    static TOAST_TIMER: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

pub fn toast(overlay: W, text: &str) {
    if is_adw() {
        let c = cs(text);
        unsafe {
            let t = adw::adw_toast_new(c.as_ptr());
            adw::adw_toast_set_timeout(t, 4);
            adw::adw_toast_overlay_add_toast(overlay.0, t);
        }
        return;
    }
    let l = W(get_ptr(overlay.0, "tk-toast-label"));
    let r = W(get_ptr(overlay.0, "tk-toast-revealer"));
    set_text(l, text);
    reveal(r, true);
    TOAST_TIMER.with(|t| {
        if t.get() != 0 {
            gdl::source_remove(t.get());
        }
        t.set(gdl::timeout_once(4000, move || {
            TOAST_TIMER.with(|t| t.set(0));
            reveal(r, false);
        }));
    });
}

// --- CSS ---------------------------------------------------------------------------

pub fn load_css(css: &str) {
    unsafe {
        let p = gtk::gtk_css_provider_new();
        let c = cs(css);
        if is_gtk4() {
            if gtk4::has::gtk_css_provider_load_from_string() {
                gtk4::gtk_css_provider_load_from_string(p, c.as_ptr());
            } else {
                gtk4::gtk_css_provider_load_from_data(p, c.as_ptr(), -1);
            }
            gtk4::gtk_style_context_add_provider_for_display(
                gtk4::gdk_display_get_default(),
                p,
                600,
            );
        } else {
            let mut err = std::ptr::null_mut();
            gtk3::gtk_css_provider_load_from_data(p, c.as_ptr(), -1, &mut err);
            if !err.is_null() {
                eprintln!("css: {}", gdl::take_error(err));
            }
            gtk3::gtk_style_context_add_provider_for_screen(
                gdl::gdk3::gdk_screen_get_default(),
                p,
                600,
            );
        }
    }
}

// --- Color scheme --------------------------------------------------------------------

pub fn set_scheme(s: Scheme) {
    if is_adw() {
        // ADW_COLOR_SCHEME_DEFAULT 0, FORCE_LIGHT 1, FORCE_DARK 4
        let v = match s {
            Scheme::System => 0,
            Scheme::Light => 1,
            Scheme::Dark => 4,
        };
        unsafe { adw::adw_style_manager_set_color_scheme(adw::adw_style_manager_get_default(), v) };
        return;
    }
    let settings = unsafe { gtk::gtk_settings_get_default() };
    if settings.is_null() {
        return;
    }
    let dark = match s {
        Scheme::Dark => true,
        Scheme::Light => false,
        Scheme::System => system_prefers_dark(),
    };
    gdl::set_prop(
        settings,
        "gtk-application-prefer-dark-theme",
        gdl::Val::Bool(dark),
    );
}

/// Best guess for plain GTK: the theme name or GTK_THEME ends in "dark".
fn system_prefers_dark() -> bool {
    std::env::var("GTK_THEME").is_ok_and(|t| t.to_lowercase().contains("dark"))
}

/// Whether the UI is currently dark (for canvas colours).
/// System accent colour for canvases; GTK uses the Adwaita blue.
pub fn accent() -> Option<crate::tk::draw::Rgba> {
    None
}

pub fn is_dark() -> bool {
    if is_adw() {
        return unsafe {
            adw::adw_style_manager_get_dark(adw::adw_style_manager_get_default()) != 0
        };
    }
    let settings = unsafe { gtk::gtk_settings_get_default() };
    if settings.is_null() {
        return false;
    }
    let mut v = gdl::GValue::zeroed();
    unsafe {
        gdl::gobject::g_value_init(&mut v, gdl::G_TYPE_BOOLEAN);
        let n = cs("gtk-application-prefer-dark-theme");
        gdl::gobject::g_object_get_property(settings, n.as_ptr(), &mut v);
        let dark = gdl::gobject::g_value_get_boolean(&v) != 0;
        gdl::gobject::g_value_unset(&mut v);
        if dark {
            return true;
        }
        let mut s = gdl::GValue::zeroed();
        gdl::gobject::g_value_init(&mut s, gdl::G_TYPE_STRING);
        let n = cs("gtk-theme-name");
        gdl::gobject::g_object_get_property(settings, n.as_ptr(), &mut s);
        let name = gdl::from_cstr(gdl::gobject::g_value_get_string(&s));
        gdl::gobject::g_value_unset(&mut s);
        name.to_lowercase().contains("dark")
    }
}

// --- Windows -------------------------------------------------------------------------

/// The toplevel window containing `w`.
pub fn toplevel(w: W) -> W {
    unsafe {
        W(if is_gtk4() {
            gtk4::gtk_widget_get_root(w.0)
        } else {
            gtk3::gtk_widget_get_toplevel(w.0)
        })
    }
}

/// A header bar with a custom title widget.
pub fn header_bar(title: Option<W>) -> W {
    let h = unsafe {
        if is_adw() {
            adw::adw_header_bar_new()
        } else {
            gtk::gtk_header_bar_new()
        }
    };
    shown(h);
    if let Some(t) = title {
        unsafe {
            if is_adw() {
                adw::adw_header_bar_set_title_widget(h, t.0)
            } else if is_gtk4() {
                gtk4::gtk_header_bar_set_title_widget(h, t.0)
            } else {
                gtk3::gtk_header_bar_set_custom_title(h, t.0)
            }
        }
    }
    if !is_gtk4() {
        unsafe { gtk3::gtk_header_bar_set_show_close_button(h, 1) };
    }
    W(h)
}

pub fn header_start(h: W, w: W) {
    unsafe {
        if is_adw() {
            adw::adw_header_bar_pack_start(h.0, w.0)
        } else {
            gtk::gtk_header_bar_pack_start(h.0, w.0)
        }
    }
}

pub fn header_end(h: W, w: W) {
    unsafe {
        if is_adw() {
            adw::adw_header_bar_pack_end(h.0, w.0)
        } else {
            gtk::gtk_header_bar_pack_end(h.0, w.0)
        }
    }
}

/// A window title with subtitle (AdwWindowTitle; a two-line label otherwise).
pub fn window_title(title: &str, subtitle: &str) -> W {
    if is_adw() {
        let t = cs(title);
        let s = cs(subtitle);
        return W(unsafe { adw::adw_window_title_new(t.as_ptr(), s.as_ptr()) });
    }
    let b = vbox(0).valign(Align::Center);
    add(b, label(title).class("title"));
    if !subtitle.is_empty() {
        add(b, label(subtitle).class("subtitle").class("dim-label"));
    }
    b
}

/// A modal window (for the photo browser, preferences, dialogs) with a
/// header bar; returns (window, header bar, content box).
pub fn modal_window(parent: W, title: &str, width: i32, height: i32) -> (W, W, W) {
    let win = unsafe {
        if is_adw() {
            adw::adw_window_new()
        } else if is_gtk4() {
            gtk4::gtk_window_new()
        } else {
            gtk3::gtk_window_new(0)
        }
    };
    let t = cs(title);
    unsafe {
        gtk::gtk_window_set_title(win, t.as_ptr());
        gtk::gtk_window_set_default_size(win, width, height);
        gtk::gtk_window_set_modal(win, 1);
        if !parent.is_null() {
            gtk::gtk_window_set_transient_for(win, parent.0);
        }
        gtk::gtk_window_set_destroy_with_parent(win, 1);
    }
    let content = vbox(0);
    let header = header_bar(Some(window_title(title, "")));
    unsafe {
        if is_adw() {
            let outer = vbox(0);
            add(outer, header);
            add(outer, content.expand());
            adw::adw_window_set_content(win, outer.0);
        } else {
            gtk::gtk_window_set_titlebar(win, header.0);
            let w = bin(win, 1);
            add(w, content.expand());
        }
    }
    MODALS.with(|m| m.borrow_mut().push(W(win)));
    gdl::on(win, "destroy", move || {
        MODALS.with(|m| m.borrow_mut().retain(|w| w.0 != win))
    });
    (W(win), header, content)
}

thread_local! {
    static MODALS: std::cell::RefCell<Vec<W>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The most recently opened modal window that is still open.
pub fn top_modal() -> Option<W> {
    MODALS.with(|m| m.borrow().last().copied())
}

/// A toggle button showing an icon.
pub fn icon_toggle(icon_name: &str, tip: &str, active: bool, f: impl Fn(bool) + 'static) -> W {
    let b = unsafe { gtk::gtk_toggle_button_new() };
    shown(b);
    unsafe {
        gtk::gtk_toggle_button_set_active(b, active as i32);
        let i = icon(icon_name, 16);
        if is_gtk4() {
            gtk4::gtk_button_set_child(b, i.0);
        } else {
            gtk3::gtk_container_add(b, i.0);
        }
    }
    gdl::on(b, "toggled", move || {
        if !gdl::syncing() {
            f(unsafe { gtk::gtk_toggle_button_get_active(b) } != 0)
        }
    });
    W(b).tooltip(tip)
}

pub fn present(win: W) {
    unsafe { gtk::gtk_window_present(win.0) }
}

pub fn close(win: W) {
    unsafe { gtk::gtk_window_close(win.0) }
}

pub fn set_title(win: W, title: &str) {
    let c = cs(title);
    unsafe { gtk::gtk_window_set_title(win.0, c.as_ptr()) }
}

/// Call `f` when the window is closed/destroyed.
pub fn on_destroy(win: W, f: impl Fn() + 'static) {
    gdl::on(win.0, "destroy", f);
}

/// Escape closes the window.
pub fn close_on_escape(win: W) {
    input::on_key(win, move |key, _mods| {
        if key == crate::tk::input::KEY_ESCAPE {
            close(win);
            true
        } else {
            false
        }
    });
}

// --- Alert dialogs ---------------------------------------------------------------------

/// A message with buttons; `f` gets the id of the button chosen (or the
/// first id — the cancel response — when dismissed).
pub fn alert(
    parent: W,
    heading: &str,
    body: &str,
    responses: &[(&str, &str, Appearance)],
    extra: Option<W>,
    f: impl Fn(&str) + 'static,
) {
    let cancel = responses
        .first()
        .map(|r| r.0)
        .unwrap_or("close")
        .to_string();
    let h = cs(heading);
    let b = cs(body);
    unsafe {
        if gdl::adw_at_least(5) {
            let d = adw::adw_alert_dialog_new(h.as_ptr(), b.as_ptr());
            for (id, label, app) in responses {
                let i = cs(id);
                let l = cs(label);
                adw::adw_alert_dialog_add_response(d, i.as_ptr(), l.as_ptr());
                adw::adw_alert_dialog_set_response_appearance(d, i.as_ptr(), *app as i32);
                if *app != Appearance::Default {
                    adw::adw_alert_dialog_set_default_response(d, i.as_ptr());
                }
            }
            let c = cs(&cancel);
            adw::adw_alert_dialog_set_close_response(d, c.as_ptr());
            if let Some(x) = extra {
                adw::adw_alert_dialog_set_extra_child(d, x.0);
            }
            gdl::on_str(d, "response", move |id| f(&id));
            adw::adw_dialog_present(d, parent.0);
            return;
        }
        if gdl::adw_at_least(2) {
            let d = adw::adw_message_dialog_new(parent.0, h.as_ptr(), b.as_ptr());
            for (id, label, app) in responses {
                let i = cs(id);
                let l = cs(label);
                adw::adw_message_dialog_add_response(d, i.as_ptr(), l.as_ptr());
                adw::adw_message_dialog_set_response_appearance(d, i.as_ptr(), *app as i32);
                if *app != Appearance::Default {
                    adw::adw_message_dialog_set_default_response(d, i.as_ptr());
                }
            }
            let c = cs(&cancel);
            adw::adw_message_dialog_set_close_response(d, c.as_ptr());
            if let Some(x) = extra {
                adw::adw_message_dialog_set_extra_child(d, x.0);
            }
            gdl::on_str(d, "response", move |id| f(&id));
            gtk::gtk_window_present(d);
            return;
        }
    }
    // Plain GTK (and libadwaita 1.0/1.1): a small modal window.
    let (win, header, content) = modal_window(parent, "", 420, -1);
    unsafe {
        if is_gtk4() && !is_adw() {
            gtk4::gtk_header_bar_set_show_title_buttons(header.0, 0);
        } else if is_adw() {
            adw::adw_header_bar_set_show_end_title_buttons(header.0, 0);
        } else {
            gtk3::gtk_header_bar_set_show_close_button(header.0, 0);
        }
        gtk::gtk_window_set_resizable(win.0, 0);
    }
    let body_box = vbox(12).margins(12, 24, 24, 24);
    add(
        body_box,
        label(heading).class("title-2").wrap().max_width_chars(40),
    );
    if !body.is_empty() {
        add(body_box, label(body).wrap().max_width_chars(50));
    }
    if let Some(x) = extra {
        add(body_box, x);
    }
    let buttons = hbox(12).halign(Align::End).margins(12, 0, 0, 0);
    let f = std::rc::Rc::new(f);
    let answered = std::rc::Rc::new(std::cell::Cell::new(false));
    for (id, text, app) in responses {
        let id = id.to_string();
        let f = f.clone();
        let answered = answered.clone();
        let b = button(text, move || {
            answered.set(true);
            close(win);
            f(&id);
        });
        match app {
            Appearance::Suggested => add_class(b, "suggested-action"),
            Appearance::Destructive => add_class(b, "destructive-action"),
            Appearance::Default => {}
        }
        add(buttons, b);
    }
    add(body_box, buttons);
    add(content, body_box);
    {
        let f = f.clone();
        on_destroy(win, move || {
            if !answered.get() {
                f(&cancel);
            }
        });
    }
    close_on_escape(win);
    present(win);
}

/// A message with one OK button.
pub fn message(parent: W, heading: &str, body: &str) {
    alert(
        parent,
        heading,
        body,
        &[("ok", "OK", Appearance::Default)],
        None,
        |_| {},
    );
}

/// Close the popover of a menu button made by [`popover_button`].
pub fn popdown(menu_button: W) {
    unsafe {
        let p = gtk::gtk_menu_button_get_popover(menu_button.0);
        if !p.is_null() {
            gtk::gtk_popover_popdown(p);
        }
    }
}

/// A box that wraps its children onto more lines (chips).
pub fn wrap_box() -> W {
    let f = flow();
    unsafe {
        gtk::gtk_flow_box_set_homogeneous(f.0, 0);
        gtk::gtk_flow_box_set_column_spacing(f.0, 4);
        gtk::gtk_flow_box_set_row_spacing(f.0, 4);
        gtk::gtk_flow_box_set_min_children_per_line(f.0, 1);
    }
    f
}

/// A flat button for popover menus.
pub fn menu_item(text: &str, f: impl Fn() + 'static) -> W {
    let b = button(text, f);
    flat(b);
    if let Some(l) = first_child_label(b) {
        l.xalign(0.0);
    }
    b
}

fn first_child_label(b: W) -> Option<W> {
    unsafe {
        let c = if is_gtk4() {
            gtk4::gtk_widget_get_first_child(b.0)
        } else {
            gtk3_bin_child(b.0)
        };
        (!c.is_null()).then_some(W(c))
    }
}

// --- Small helpers pages need ----------------------------------------------------

/// Whether `w` has keyboard focus (don't overwrite what the user types).
pub fn has_focus(w: W) -> bool {
    unsafe { gtk::gtk_widget_has_focus(w.0) != 0 }
}

pub fn spin_value(s: W) -> f64 {
    unsafe { gtk::gtk_spin_button_get_value(s.0) }
}

/// Replace a button's content with `child`.
pub fn set_button_child(b: W, child: W) {
    unsafe {
        if is_gtk4() {
            gtk4::gtk_button_set_child(b.0, child.0);
        } else {
            let old = gtk3_bin_child(b.0);
            if !old.is_null() {
                gtk3::gtk_widget_destroy(old);
            }
            gtk3::gtk_container_add(b.0, child.0);
        }
    }
}

/// Undo [`flat`] (linked buttons look wrong when one is flat).
pub fn unflat(b: W) {
    remove_class(b, "flat");
    if !is_gtk4() {
        unsafe { gtk3::gtk_button_set_relief(b.0, 0) };
    }
}

/// Animate a progress bar whose total isn't known.
pub fn progress_pulse(p: W) {
    unsafe { gtk::gtk_progress_bar_pulse(p.0) }
}

/// At least `n` children per line in a flow box.
pub fn flow_min_per_line(f: W, n: u32) {
    unsafe { gtk::gtk_flow_box_set_min_children_per_line(f.0, n) }
}

/// Scroll a scrolled window back to the top.
pub fn scroll_to_top(s: W) {
    unsafe {
        let vadj = gtk::gtk_scrolled_window_get_vadjustment(s.0);
        gtk::gtk_adjustment_set_value(vadj, 0.0);
    }
}

/// Call `f` when a scrolled window scrolls vertically.
pub fn on_scrolled(s: W, f: impl Fn() + 'static) {
    let vadj = unsafe { gtk::gtk_scrolled_window_get_vadjustment(s.0) };
    gdl::on(vadj, "value-changed", f);
}

/// Is `child` (somewhere inside `content`, the scrolled window's child)
/// within `margin` px of the visible part of scrolled window `s`?
pub fn in_view(s: W, content: W, child: W, margin: f64) -> bool {
    unsafe {
        let vadj = gtk::gtk_scrolled_window_get_vadjustment(s.0);
        let (v, page) = (
            gtk::gtk_adjustment_get_value(vadj),
            gtk::gtk_adjustment_get_page_size(vadj),
        );
        let y = if is_gtk4() {
            let (mut x, mut y) = (0.0, 0.0);
            if gtk4::gtk_widget_translate_coordinates(child.0, content.0, 0.0, 0.0, &mut x, &mut y)
                == 0
            {
                return true;
            }
            y
        } else {
            let (mut x, mut y) = (0, 0);
            if gtk3::gtk_widget_translate_coordinates(child.0, content.0, 0, 0, &mut x, &mut y) == 0
            {
                return true;
            }
            y as f64
        };
        let h = child.height() as f64;
        y + h >= v - margin && y <= v + page + margin
    }
}

/// Call `f` when `w` is destroyed.
pub fn on_widget_destroy(w: W, f: impl Fn() + 'static) {
    gdl::on(w.0, "destroy", f);
}

// --- Segmented control ------------------------------------------------------------

/// Linked toggle buttons, one active at a time.
pub(crate) fn segmented(
    items: &[(Option<&str>, &str)],
    selected: usize,
    f: impl Fn(usize) + 'static,
) -> Segmented {
    let row = linked();
    let f = std::rc::Rc::new(f);
    let buttons: std::rc::Rc<std::cell::RefCell<Vec<W>>> = Default::default();
    for (i, &(icon_name, text)) in items.iter().enumerate() {
        let f = f.clone();
        let bs = buttons.clone();
        let b = toggle(text, i == selected, move |on| {
            let bs = bs.borrow();
            if on {
                quietly(|| {
                    for (j, b) in bs.iter().enumerate() {
                        if j != i {
                            set_toggle(*b, false);
                        }
                    }
                });
                f(i);
            } else {
                // Clicking the active one keeps it active.
                quietly(|| set_toggle(bs[i], true));
            }
        });
        if let Some(name) = icon_name {
            let h = hbox(6).halign(Align::Center);
            add(h, icon(name, 16));
            add(h, label(text));
            set_button_child(b, h);
        }
        add(row, b);
        buttons.borrow_mut().push(b);
    }
    let list = buttons.borrow().clone();
    Segmented {
        widget: row,
        buttons: list,
    }
}

pub(crate) fn segmented_set(s: &Segmented, i: usize) {
    quietly(|| {
        for (j, b) in s.buttons.iter().enumerate() {
            set_toggle(*b, j == i);
        }
    })
}
