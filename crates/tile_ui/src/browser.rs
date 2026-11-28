//! Built-in photo browser: places, a thumbnail grid and a large preview with
//! the print resolution the photo would have across the whole spread.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use tile_core::browse::{DirEntry, DirListing, UserPlace};

use crate::app::app;
use crate::model::settings::DialogKind;
use crate::thumbs::{self, Thumb};
use crate::tk::draw::{Palette, drawing};
use crate::tk::{self, Align, W, input};

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Name,
    Newest,
}

struct Browser {
    win: W,
    multiple: bool,
    places: Vec<UserPlace>,
    listing: Option<DirListing>,
    error: Option<String>,
    sort: Sort,
    show_others: bool,
    selected: BTreeSet<String>,
    focused: Option<String>,
    anchor: Option<usize>,
    last_tap: Option<(String, Instant)>,
    /// Image tiles currently shown (path, drawing area).
    tiles: Vec<(String, W)>,
    // Widgets.
    grid: W,
    scroller: W,
    path_label: W,
    up: W,
    footer: W,
    open_btn: W,
    others_btn: W,
    preview: W,
    preview_name: W,
    preview_info: W,
    preview_dpi: W,
    sidebar: W,
    on_pick: Rc<dyn Fn(Vec<String>)>,
}

type B = Rc<RefCell<Browser>>;

/// Openable: recognised photos, plus unknown content the decoder may handle.
fn is_photo(e: &DirEntry) -> bool {
    !e.is_dir && (e.kind == "photo" || e.kind == "unknown")
}

fn start_dir(places: &[UserPlace]) -> String {
    let st = app().st.borrow();
    st.settings
        .last_dir(DialogKind::Photos)
        .or_else(|| {
            places
                .iter()
                .find(|p| p.kind == "pictures")
                .map(|p| p.path.clone())
        })
        .or_else(|| {
            places
                .iter()
                .find(|p| p.kind == "home")
                .map(|p| p.path.clone())
        })
        .unwrap_or_else(|| "/".into())
}

/// Show the browser; `on_pick` gets the chosen paths.
pub fn show(dir: Option<String>, multiple: bool, on_pick: impl Fn(Vec<String>) + 'static) {
    let places = tile_core::browse::user_places();
    let dir = dir.unwrap_or_else(|| start_dir(&places));
    let (win, header, content) = tk::modal_window(app().window.get(), "Add Photos", 1180, 760);

    // Header: up, path, sort, hidden files, refresh.
    let b: B = Rc::new(RefCell::new(Browser {
        win,
        multiple,
        places: places.clone(),
        listing: None,
        error: None,
        sort: Sort::Name,
        show_others: false,
        selected: BTreeSet::new(),
        focused: None,
        anchor: None,
        last_tap: None,
        tiles: Vec::new(),
        grid: W::NULL,
        scroller: W::NULL,
        path_label: W::NULL,
        up: W::NULL,
        footer: W::NULL,
        open_btn: W::NULL,
        others_btn: W::NULL,
        preview: W::NULL,
        preview_name: W::NULL,
        preview_info: W::NULL,
        preview_dpi: W::NULL,
        sidebar: W::NULL,
        on_pick: Rc::new(on_pick),
    }));

    let bb = b.clone();
    let up = tk::icon_button("go-up-symbolic", "Up (Backspace)", move || go_up(&bb));
    tk::header_start(header, up);
    let bb = b.clone();
    let sort = tk::Segmented::new(&["Name", "Newest"], 0, move |i| {
        bb.borrow_mut().sort = if i == 0 { Sort::Name } else { Sort::Newest };
        rebuild(&bb);
    });
    let bb = b.clone();
    let refresh = tk::icon_button("view-refresh-symbolic", "Refresh", move || {
        let path = bb.borrow().listing.as_ref().map(|l| l.path.clone());
        if let Some(p) = path {
            open_dir(&bb, &p);
        }
    });
    let hidden = {
        let bb = b.clone();
        let on = app().st.borrow().settings.picker.show_hidden;
        tk::icon_toggle("view-reveal-symbolic", "Show hidden files", on, move |v| {
            {
                let mut st = app().st.borrow_mut();
                st.settings.picker.show_hidden = v;
                st.settings.save();
            }
            let path = bb.borrow().listing.as_ref().map(|l| l.path.clone());
            if let Some(p) = path {
                open_dir(&bb, &p);
            }
        })
    };
    tk::header_end(header, refresh);
    tk::header_end(header, hidden);
    tk::header_end(header, sort.widget);

    // Sidebar with places.
    let bb = b.clone();
    let sidebar = tk::nav_list(move |i| {
        let path = bb.borrow().places.get(i).map(|p| p.path.clone());
        if let Some(p) = path {
            open_dir(&bb, &p);
        }
    });
    for p in &places {
        let row = tk::hbox(10).margins(6, 6, 6, 6);
        let icon = match p.kind.as_str() {
            "home" => "user-home-symbolic",
            "pictures" => "folder-pictures-symbolic",
            "desktop" => "user-desktop-symbolic",
            "downloads" => "folder-download-symbolic",
            "drive" | "volume" => "drive-harddisk-symbolic",
            "root" => "drive-harddisk-system-symbolic",
            _ => "folder-symbolic",
        };
        tk::add(row, tk::icon(icon, 16));
        tk::add(
            row,
            tk::label(&p.label).ellipsize().xalign(0.0).tooltip(&p.path),
        );
        tk::add(sidebar, tk::list_row(row));
    }
    let side_box = tk::vbox(0).size(200, -1);
    tk::add(side_box, tk::scrolled(sidebar).vexpand(true));

    // Grid.
    let path_label = tk::label("")
        .class("dim-label")
        .ellipsize_middle()
        .xalign(0.0)
        .hexpand(true);
    let grid = tk::flow().valign(Align::Start).margins(12, 12, 12, 12);
    let scroller = tk::scrolled(grid).expand();
    let center = tk::vbox(0).expand();
    tk::add(center, path_label.margins(8, 12, 0, 14));
    tk::add(center, scroller);

    // Preview pane.
    let bb = b.clone();
    let preview = drawing(move |cr, w, h| {
        let focused = bb.borrow().focused.clone();
        let Some(path) = focused else { return };
        let area = bb.borrow().preview;
        match thumbs::get(&path, 640, move || area.redraw()) {
            Thumb::Ready(s) => crate::photos::draw_contain(cr, &s, 0.0, 0.0, w, h, 10.0),
            Thumb::Pending => {
                let pal = Palette::current();
                cr.color(pal.dim.alpha(0.08));
                cr.rounded(0.0, 0.0, w, h, 10.0);
                cr.fill();
            }
            Thumb::Failed => {}
        }
    })
    .size(300, 300);
    let preview_name = tk::label("Select a photo to see it larger")
        .wrap()
        .xalign(0.0)
        .class("heading");
    let preview_info = tk::label("")
        .wrap()
        .xalign(0.0)
        .class("dim-label")
        .selectable();
    let preview_dpi = tk::label("").wrap().xalign(0.0);
    let right = tk::vbox(8).size(320, -1).margins(12, 12, 12, 12);
    tk::add(right, preview);
    tk::add(right, preview_name);
    tk::add(right, preview_info);
    tk::add(right, preview_dpi);

    let body = tk::hbox(0).expand();
    tk::add(body, side_box);
    tk::add(body, tk::separator(tk::VERTICAL));
    tk::add(body, center);
    tk::add(body, tk::separator(tk::VERTICAL));
    tk::add(body, right);

    // Footer.
    let bb = b.clone();
    let others_btn = tk::button("", move || {
        let v = !bb.borrow().show_others;
        bb.borrow_mut().show_others = v;
        rebuild(&bb);
    });
    tk::flat(others_btn);
    let footer = tk::label("")
        .class("dim-label")
        .ellipsize()
        .xalign(0.0)
        .hexpand(true);
    let cancel = tk::button("Cancel", move || tk::close(win));
    let bb = b.clone();
    let open_btn = tk::primary_button("Open", move || confirm(&bb, None)).sensitive(false);
    let foot = tk::hbox(8).margins(10, 16, 12, 16);
    tk::add(foot, others_btn);
    tk::add(foot, footer);
    tk::add(foot, cancel);
    tk::add(foot, open_btn);

    tk::add(content, body);
    tk::add(content, tk::separator(tk::HORIZONTAL));
    tk::add(content, foot);

    {
        let mut s = b.borrow_mut();
        s.grid = grid;
        s.scroller = scroller;
        s.path_label = path_label;
        s.up = up;
        s.footer = footer;
        s.open_btn = open_btn;
        s.others_btn = others_btn;
        s.preview = preview;
        s.preview_name = preview_name;
        s.preview_info = preview_info;
        s.preview_dpi = preview_dpi;
        s.sidebar = sidebar;
    }

    // Thumbnails load as tiles scroll into view.
    let bb = b.clone();
    let vadj = unsafe { gdl::gtk::gtk_scrolled_window_get_vadjustment(scroller.0) };
    let pending = Rc::new(std::cell::Cell::new(0u32));
    gdl::on(vadj, "value-changed", move || {
        if pending.get() != 0 {
            return;
        }
        let bb = bb.clone();
        let p = pending.clone();
        pending.set(gdl::timeout_once(60, move || {
            p.set(0);
            for (_, t) in &bb.borrow().tiles {
                t.redraw();
            }
        }));
    });

    // Keys: Backspace / Alt+Up = up, Ctrl+A = all, Enter = open, Esc = close.
    let bb = b.clone();
    input::on_key(win, move |key, mods| {
        let key = input::lower(key);
        if key == input::KEY_ESCAPE {
            tk::close(win);
        } else if key == input::KEY_BACKSPACE || (key == input::KEY_UP && mods & input::ALT != 0) {
            go_up(&bb);
        } else if key == 'a' as u32 && mods & input::CTRL != 0 {
            select_all(&bb);
        } else if key == input::KEY_RETURN {
            confirm(&bb, None);
        } else {
            return false;
        }
        true
    });
    let bb = b.clone();
    tk::on_destroy(win, move || {
        thumbs::cancel_pending();
        bb.borrow_mut().tiles.clear();
    });

    tk::present(win);
    open_dir(&b, &dir);
}

fn open_dir(b: &B, dir: &str) {
    thumbs::cancel_pending();
    let show_hidden = app().st.borrow().settings.picker.show_hidden;
    match tile_core::browse::list_dir(std::path::Path::new(dir), show_hidden) {
        Ok(listing) => {
            // Reopen here next time (also after Cancel, and in later runs).
            app()
                .st
                .borrow_mut()
                .settings
                .remember(DialogKind::Photos, &listing.path, true);
            let mut s = b.borrow_mut();
            s.listing = Some(listing);
            s.error = None;
            s.selected.clear();
            s.focused = None;
            s.anchor = None;
        }
        Err(e) => {
            b.borrow_mut().error = Some(e.to_string());
        }
    }
    {
        let s = b.borrow();
        let i = s
            .listing
            .as_ref()
            .and_then(|l| s.places.iter().position(|p| p.path == l.path));
        tk::quietly(|| tk::list_select(s.sidebar, i));
    }
    rebuild(b);
    let s = b.borrow();
    unsafe {
        let vadj = gdl::gtk::gtk_scrolled_window_get_vadjustment(s.scroller.0);
        gdl::gtk::gtk_adjustment_set_value(vadj, 0.0);
    }
}

fn go_up(b: &B) {
    let parent = {
        let s = b.borrow();
        s.listing
            .as_ref()
            .and_then(|l| l.parent.clone().filter(|p| *p != l.path))
    };
    if let Some(p) = parent {
        open_dir(b, &p);
    }
}

fn images(s: &Browser) -> Vec<DirEntry> {
    let mut v: Vec<DirEntry> = s
        .listing
        .as_ref()
        .map(|l| l.entries.iter().filter(|e| is_photo(e)).cloned().collect())
        .unwrap_or_default();
    if s.sort == Sort::Newest {
        v.sort_by_key(|e| std::cmp::Reverse(e.modified_ms));
    }
    v
}

/// Rebuild the grid from the listing.
fn rebuild(b: &B) {
    let (grid, folders, imgs, others, extent, path, error) = {
        let s = b.borrow();
        let entries = s
            .listing
            .as_ref()
            .map(|l| l.entries.clone())
            .unwrap_or_default();
        let folders: Vec<DirEntry> = entries.iter().filter(|e| e.is_dir).cloned().collect();
        let others: Vec<DirEntry> = entries
            .iter()
            .filter(|e| !e.is_dir && !is_photo(e))
            .cloned()
            .collect();
        (
            s.grid,
            folders,
            images(&s),
            others,
            app().st.borrow().settings.picker.thumb_size.extent(),
            s.listing
                .as_ref()
                .map(|l| l.path.clone())
                .unwrap_or_default(),
            s.error.clone(),
        )
    };
    tk::clear(grid);
    let mut tiles = Vec::new();
    for f in &folders {
        tk::add(grid, folder_tile(b, f, extent));
    }
    for (i, e) in imgs.iter().enumerate() {
        let t = thumb_tile(b, e, i, extent);
        tiles.push((e.path.clone(), t.1));
        tk::add(grid, t.0);
    }
    let show_others = b.borrow().show_others;
    if show_others {
        for o in &others {
            tk::add(grid, other_tile(b, o, extent));
        }
    }
    if folders.is_empty() && imgs.is_empty() && (others.is_empty() || !show_others) {
        tk::add(
            grid,
            tk::label(error.as_deref().unwrap_or("No photos or folders here"))
                .class("dim-label")
                .margin(24),
        );
    }
    {
        let mut s = b.borrow_mut();
        s.tiles = tiles;
        tk::set_text(s.path_label, &path);
        let up_ok = s
            .listing
            .as_ref()
            .is_some_and(|l| l.parent.as_ref().is_some_and(|p| *p != l.path));
        s.up.sensitive(up_ok);
        let n = others.len();
        let label = if show_others {
            "Hide non-photos".to_string()
        } else {
            format!(
                "{n} non-photo file{} hidden · Show",
                if n == 1 { "" } else { "s" }
            )
        };
        tk::set_button_label(s.others_btn, &label);
        s.others_btn.visible(n > 0);
    }
    update_selection(b);
}

fn tile_box(extent: i32) -> W {
    tk::vbox(4).size(extent, -1)
}

fn folder_tile(b: &B, f: &DirEntry, extent: i32) -> W {
    let v = tile_box(extent);
    tk::add(
        v,
        tk::icon("folder-symbolic", extent / 2)
            .size(extent, extent * 3 / 4)
            .class("dim-label"),
    );
    tk::add(
        v,
        tk::label(&f.name)
            .ellipsize_middle()
            .max_width_chars(1)
            .hexpand(true),
    );
    let bb = b.clone();
    let path = f.path.clone();
    input::on_click(v, 1, move |_, _, _, _, _| {
        let bb = bb.clone();
        let p = path.clone();
        // Leave the click handler before the tile is destroyed.
        gdl::idle_once_local(move || open_dir(&bb, &p));
    });
    v.tooltip(&f.name)
}

fn other_tile(b: &B, o: &DirEntry, extent: i32) -> W {
    let v = tile_box(extent);
    v.sensitive(true).class("dim-label");
    let icon = if o.kind == "video" {
        "video-x-generic-symbolic"
    } else {
        "image-missing-symbolic"
    };
    tk::add(v, tk::icon(icon, extent / 3).size(extent, extent * 3 / 4));
    tk::add(
        v,
        tk::label(&o.name)
            .ellipsize_middle()
            .max_width_chars(1)
            .hexpand(true),
    );
    let bb = b.clone();
    let path = o.path.clone();
    input::on_click(v, 1, move |_, _, _, _, _| {
        bb.borrow_mut().focused = Some(path.clone());
        update_selection(&bb);
    });
    v
}

/// Is `w` within (or near) the visible part of the scrolled grid?
fn on_screen(b: &Browser, w: W) -> bool {
    unsafe {
        let vadj = gdl::gtk::gtk_scrolled_window_get_vadjustment(b.scroller.0);
        let (v, page) = (
            gdl::gtk::gtk_adjustment_get_value(vadj),
            gdl::gtk::gtk_adjustment_get_page_size(vadj),
        );
        let y = if gdl::is_gtk4() {
            let (mut x, mut y) = (0.0, 0.0);
            if gdl::gtk4::gtk_widget_translate_coordinates(w.0, b.grid.0, 0.0, 0.0, &mut x, &mut y)
                == 0
            {
                return true;
            }
            y
        } else {
            let (mut x, mut y) = (0, 0);
            if gdl::gtk3::gtk_widget_translate_coordinates(w.0, b.grid.0, 0, 0, &mut x, &mut y) == 0
            {
                return true;
            }
            y as f64
        };
        let h = w.height() as f64;
        y + h >= v - 300.0 && y <= v + page + 300.0
    }
}

fn thumb_tile(b: &B, e: &DirEntry, index: usize, extent: i32) -> (W, W) {
    let v = tile_box(extent);
    let bb = b.clone();
    let path = e.path.clone();
    let area_cell: Rc<std::cell::Cell<W>> = Rc::new(std::cell::Cell::new(W::NULL));
    let ac = area_cell.clone();
    let side = (extent as u32 * 2).min(512);
    let area = drawing(move |cr, w, h| {
        let pal = Palette::current();
        let (selected, focused) = {
            let s = bb.borrow();
            (
                s.selected.contains(&path),
                s.focused.as_deref() == Some(path.as_str()),
            )
        };
        let visible = on_screen(&bb.borrow(), ac.get());
        let me = ac.get();
        let thumb = if visible {
            thumbs::get(&path, side, move || me.redraw())
        } else {
            Thumb::Pending
        };
        match thumb {
            Thumb::Ready(s) => {
                cr.save();
                cr.rounded(4.0, 4.0, w - 8.0, h - 8.0, 8.0);
                cr.clip();
                cr.image_in(&s, 4.0, 4.0, w - 8.0, h - 8.0, true);
                cr.restore();
            }
            Thumb::Pending => {
                cr.color(pal.dim.alpha(0.08));
                cr.rounded(4.0, 4.0, w - 8.0, h - 8.0, 8.0);
                cr.fill();
            }
            Thumb::Failed => {
                cr.color(pal.error.alpha(0.12));
                cr.rounded(4.0, 4.0, w - 8.0, h - 8.0, 8.0);
                cr.fill();
                cr.color(pal.error);
                let (tw, th) = cr.text_size("Can't read", "Sans 9");
                cr.text((w - tw) / 2.0, (h - th) / 2.0, "Can't read", "Sans 9");
            }
        }
        if selected || focused {
            cr.color(if selected { pal.accent } else { pal.dim });
            cr.line_width(if selected { 3.0 } else { 1.5 });
            cr.rounded(1.5, 1.5, w - 3.0, h - 3.0, 10.0);
            cr.stroke();
        }
        if selected {
            cr.color(pal.accent);
            cr.circle(w - 16.0, 16.0, 9.0);
            cr.fill();
            cr.color(crate::tk::draw::Rgba::hex(0xffffff));
            cr.line_width(2.0);
            cr.move_to(w - 20.0, 16.0);
            cr.line_to(w - 17.0, 19.5);
            cr.line_to(w - 12.0, 12.5);
            cr.stroke();
        }
    })
    .size(extent, extent * 3 / 4);
    area_cell.set(area);
    tk::add(v, area);
    tk::add(
        v,
        tk::label(&e.name)
            .ellipsize_middle()
            .max_width_chars(1)
            .hexpand(true)
            .class("caption"),
    );
    let bb = b.clone();
    let path = e.path.clone();
    input::on_click(area, 1, move |n, _, _, _, mods| {
        tap(&bb, &path, index, n, mods)
    });
    (v.tooltip(&e.name), area)
}

fn tap(b: &B, path: &str, index: usize, n_press: i32, mods: u32) {
    let now = Instant::now();
    let double = n_press >= 2
        || b.borrow()
            .last_tap
            .as_ref()
            .is_some_and(|(p, t)| p == path && now.duration_since(*t) < Duration::from_millis(400));
    b.borrow_mut().last_tap = Some((path.to_string(), now));
    if double {
        let p = path.to_string();
        let bb = b.clone();
        gdl::idle_once_local(move || confirm(&bb, Some(p)));
        return;
    }
    {
        let mut s = b.borrow_mut();
        let imgs = images(&s);
        if s.multiple && mods & input::SHIFT != 0 && s.anchor.is_some() {
            let a = s.anchor.unwrap().min(imgs.len().saturating_sub(1));
            let (lo, hi) = if a < index { (a, index) } else { (index, a) };
            for e in &imgs[lo..=hi] {
                s.selected.insert(e.path.clone());
            }
        } else if s.multiple && mods & input::CTRL != 0 {
            if !s.selected.remove(path) {
                s.selected.insert(path.to_string());
            }
            s.anchor = Some(index);
        } else {
            s.selected.clear();
            s.selected.insert(path.to_string());
            s.anchor = Some(index);
        }
        s.focused = Some(path.to_string());
    }
    update_selection(b);
}

fn select_all(b: &B) {
    {
        let mut s = b.borrow_mut();
        if !s.multiple {
            return;
        }
        let imgs = images(&s);
        s.selected.extend(imgs.into_iter().map(|e| e.path));
    }
    update_selection(b);
}

fn confirm(b: &B, only: Option<String>) {
    let (chosen, win, f) = {
        let s = b.borrow();
        let order: Vec<String> = images(&s).into_iter().map(|e| e.path).collect();
        let chosen: Vec<String> = match only {
            Some(p) => vec![p],
            None if s.selected.is_empty() => s
                .focused
                .iter()
                .filter(|f| order.contains(f))
                .cloned()
                .collect(),
            None => order
                .into_iter()
                .filter(|p| s.selected.contains(p))
                .collect(),
        };
        (chosen, s.win, s.on_pick.clone())
    };
    if chosen.is_empty() {
        return;
    }
    tk::close(win);
    f(chosen);
}

/// Footer text, Open button, tile rings and the preview pane.
fn update_selection(b: &B) {
    let s = b.borrow();
    let count = s.selected.len();
    tk::set_text(
        s.footer,
        &if count == 0 {
            if s.multiple {
                "Click to select, Ctrl/Shift+click for more, double-click to open".to_string()
            } else {
                "Pick a photo".to_string()
            }
        } else {
            format!("{count} selected")
        },
    );
    tk::set_button_label(
        s.open_btn,
        &if count > 1 {
            format!("Open {count} Photos")
        } else {
            "Open".to_string()
        },
    );
    s.open_btn.sensitive(count > 0 || s.focused.is_some());
    for (_, t) in &s.tiles {
        t.redraw();
    }
    s.preview.redraw();
    let entry = s.focused.as_ref().and_then(|f| {
        s.listing
            .as_ref()
            .and_then(|l| l.entries.iter().find(|e| &e.path == f))
    });
    match entry {
        None => {
            tk::set_text(s.preview_name, "Select a photo to see it larger");
            tk::set_text(s.preview_info, "");
            tk::set_text(s.preview_dpi, "");
            s.preview.visible(false);
        }
        Some(e) if !is_photo(e) => {
            s.preview.visible(false);
            tk::set_text(s.preview_name, &e.name);
            tk::set_text(
                s.preview_info,
                &format!("{} · {:.1} MB", e.kind, e.size_bytes as f64 / 1e6),
            );
            tk::set_text(
                s.preview_dpi,
                if e.kind == "video" {
                    "This is a video, not a photo."
                } else {
                    "The content is not a supported photo format (the extension says otherwise)."
                },
            );
        }
        Some(e) => {
            s.preview.visible(true);
            tk::set_text(s.preview_name, &e.name);
            match tile_core::browse::image_info(std::path::Path::new(&e.path)) {
                Ok(info) => {
                    tk::set_text(
                        s.preview_info,
                        &format!(
                            "{} × {}  ·  {:.1} MP\n{:.1} MB  ·  {}",
                            info.width,
                            info.height,
                            info.width as f64 * info.height as f64 / 1e6,
                            info.size_bytes as f64 / 1e6,
                            format_time(e.modified_ms)
                        ),
                    );
                    match spread_dpi(info.width, info.height) {
                        Some(dpi) => {
                            let low = dpi < tile_core::export::LOW_DPI;
                            tk::set_markup(
                                s.preview_dpi,
                                &format!(
                                    "{}Across the whole spread: {} DPI{}",
                                    if low {
                                        "<span foreground=\"#e01b24\">⚠ "
                                    } else {
                                        ""
                                    },
                                    dpi.round(),
                                    if low { "</span>" } else { "" }
                                ),
                            );
                        }
                        None => tk::set_text(s.preview_dpi, ""),
                    }
                }
                Err(err) => {
                    tk::set_text(s.preview_info, &format!("Cannot read photo info: {err}"));
                    tk::set_text(s.preview_dpi, "");
                }
            }
        }
    }
}

/// Resolution if this photo covered every pocket of the current album.
fn spread_dpi(w: u32, h: u32) -> Option<f64> {
    let st = app().st.borrow();
    let spread = tile_core::layout::resolve(&st.hist.project.template).ok()?;
    let ids: Vec<String> = spread.slots.iter().map(|s| s.id.clone()).collect();
    tile_core::compose::inspect_group(
        &spread,
        &ids,
        tile_core::compose::GapMode::Window,
        None,
        w,
        h,
    )
    .map(|g| g.effective_dpi)
}

/// Local "YYYY-MM-DD HH:MM" (UTC offset from the TZ environment is ignored).
pub fn format_time(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_utc_times() {
        assert_eq!(super::format_time(0), "1970-01-01 00:00 UTC");
        assert_eq!(
            super::format_time(1_700_000_000_000),
            "2023-11-14 22:13 UTC"
        );
    }
}
