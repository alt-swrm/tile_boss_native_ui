//! Photo library (everything opened this session) and the Photos tab.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Instant;

use crate::app::{Topic, app};
use crate::filedlg;
use crate::model::settings::DialogKind;
use crate::tk::draw::{Cr, Palette, Rgba, Surface, drawing};
use crate::tk::{self, Align, W, input};

/// Longest side of the on-screen preview decoded from a source photo.
pub const PREVIEW_MAX_SIDE: u32 = 2048;

/// Photos decoding at the same time (each briefly needs its full size in
/// memory unless it's a JPEG, which decodes at reduced scale).
const MAX_PARALLEL_LOADS: usize = 3;

/// A source photo's size and previews; full resolution is only decoded when
/// exporting.
pub struct Photo {
    pub path: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub decode_ms: u32,
    pub preview: Rc<Surface>,
    pub thumb: Rc<Surface>,
}

#[derive(Default)]
pub struct Library {
    /// In opening order.
    pub photos: Vec<Photo>,
    /// Number of photos currently decoding.
    pub loading: usize,
    /// Last failure: (path, message).
    pub error: Option<(String, String)>,
    /// Photo shown on the Photos tab.
    pub selected: Option<String>,
    /// Paths whose last open failed (so automatic re-opening does not loop).
    pub failed: HashSet<String>,
    in_flight: HashSet<String>,
    select_when_loaded: HashSet<String>,
}

impl Library {
    pub fn get(&self, path: &str) -> Option<&Photo> {
        self.photos.iter().find(|p| p.path == path)
    }

    pub fn selected_photo(&self) -> Option<&Photo> {
        self.selected.as_deref().and_then(|p| self.get(p))
    }
}

pub fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// Decode `path` in the background unless it's already open or opening.
pub fn open_photo(path: &str, select: bool) {
    let a = app();
    {
        let mut st = a.st.borrow_mut();
        let lib = &mut st.lib;
        if lib.get(path).is_some() {
            if select {
                lib.selected = Some(path.to_string());
                drop(st);
                a.notify(&[Topic::Library]);
            }
            return;
        }
        if lib.in_flight.contains(path) {
            if select {
                lib.select_when_loaded.insert(path.to_string());
            }
            return;
        }
        lib.in_flight.insert(path.to_string());
        if select {
            lib.select_when_loaded.insert(path.to_string());
        }
        lib.loading += 1;
        lib.error = None;
    }
    a.notify(&[Topic::Library]);
    let path = path.to_string();
    std::thread::spawn(move || {
        let result = {
            let _slot = LoadSlot::take();
            let started = Instant::now();
            let p = std::path::Path::new(&path);
            tile_core::imaging::dimensions(p)
                .and_then(|(w, h)| {
                    let preview = tile_core::browse::thumbnail(p, PREVIEW_MAX_SIDE)?;
                    let ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
                    Ok((w, h, ms, preview))
                })
                .map_err(|e| e.to_string())
        };
        tk::sys::idle_once(move || loaded(path, result));
    });
}

/// One of [`MAX_PARALLEL_LOADS`] decoding slots, held while decoding.
struct LoadSlot;

static LOADS: (std::sync::Mutex<usize>, std::sync::Condvar) =
    (std::sync::Mutex::new(0), std::sync::Condvar::new());

impl LoadSlot {
    fn take() -> LoadSlot {
        let mut n = LOADS.0.lock().unwrap_or_else(|e| e.into_inner());
        while *n >= MAX_PARALLEL_LOADS {
            n = LOADS.1.wait(n).unwrap_or_else(|e| e.into_inner());
        }
        *n += 1;
        LoadSlot
    }
}

impl Drop for LoadSlot {
    fn drop(&mut self) {
        *LOADS.0.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        LOADS.1.notify_one();
    }
}

type Decoded = Result<(u32, u32, u32, image::RgbaImage), String>;

fn loaded(path: String, result: Decoded) {
    let a = app();
    {
        let mut st = a.st.borrow_mut();
        let lib = &mut st.lib;
        if !lib.in_flight.remove(&path) {
            // Dropped by `close_all` while decoding.
            return;
        }
        lib.loading = lib.loading.saturating_sub(1);
        let select = lib.select_when_loaded.remove(&path);
        match result {
            Ok((w, h, ms, preview)) => {
                let surface =
                    Surface::from_rgba(preview.width(), preview.height(), preview.as_raw());
                let thumb = surface.scaled(320);
                lib.failed.remove(&path);
                lib.photos.push(Photo {
                    name: file_name(&path),
                    path: path.clone(),
                    width: w,
                    height: h,
                    decode_ms: ms,
                    preview: Rc::new(surface),
                    thumb: Rc::new(thumb),
                });
                if select || lib.selected.is_none() {
                    lib.selected = Some(path);
                }
            }
            Err(e) => {
                lib.failed.insert(path.clone());
                lib.error = Some((path, e));
            }
        }
        if lib.loading == 0 {
            tile_core::imaging::trim_heap();
        }
    }
    a.notify(&[Topic::Library]);
}

/// Pick photos (several at once) and open them.
pub fn pick_photos() {
    let a = app();
    let built_in = a.st.borrow().settings.picker.built_in;
    let open = |paths: Vec<String>| {
        for (i, p) in paths.iter().enumerate() {
            open_photo(p, i == 0);
        }
    };
    if built_in {
        crate::browser::show(None, true, open);
    } else {
        filedlg::open(
            DialogKind::Photos,
            "Open Photos",
            &[filedlg::IMAGES],
            true,
            open,
        );
    }
}

/// Remove a photo from the library. When spreads use it, ask first and take
/// it off those pockets too (undoable; undo also brings the photo back).
pub fn remove_photo(path: &str) {
    let a = app();
    let used = a.st.borrow().hist.spreads_using(path);
    if used.is_empty() {
        close_photo(path);
        return;
    }
    let name = file_name(path);
    let list: Vec<String> = used.iter().map(|n| n.to_string()).collect();
    let body = format!(
        "“{name}” is placed on spread{} {}. Removing it also empties those pockets. You can undo this on the Spreads tab.",
        if used.len() == 1 { "" } else { "s" },
        list.join(", ")
    );
    let path = path.to_string();
    tk::alert(
        a.window.get(),
        "Remove photo?",
        &body,
        &[
            ("cancel", "Cancel", tk::Appearance::Default),
            ("remove", "Remove", tk::Appearance::Destructive),
        ],
        None,
        move |id| {
            if id == "remove" {
                app().edit(|h| h.remove_photo_everywhere(&path));
                close_photo(&path);
            }
        },
    );
}

/// [`remove_photo`] without asking (for scripts).
pub fn remove_photo_now(path: &str) {
    let a = app();
    if !a.st.borrow().hist.spreads_using(path).is_empty() {
        a.edit(|h| h.remove_photo_everywhere(path));
    }
    close_photo(path);
}

/// Close every photo (new project). Photos still decoding are dropped
/// when they arrive.
pub fn close_all() {
    let a = app();
    a.st.borrow_mut().lib = Library::default();
    a.notify(&[Topic::Library]);
    tile_core::imaging::trim_heap();
}

/// Close `path` and free its memory. The selection moves to the neighbour.
fn close_photo(path: &str) {
    let a = app();
    {
        let mut st = a.st.borrow_mut();
        let lib = &mut st.lib;
        let Some(i) = lib.photos.iter().position(|p| p.path == path) else {
            return;
        };
        lib.photos.remove(i);
        if lib.selected.as_deref() == Some(path) {
            lib.selected = if lib.photos.is_empty() {
                None
            } else {
                Some(lib.photos[i.min(lib.photos.len() - 1)].path.clone())
            };
        }
    }
    a.notify(&[Topic::Library]);
    tile_core::imaging::trim_heap();
}

pub fn select_photo(path: &str) {
    let a = app();
    a.st.borrow_mut().lib.selected = Some(path.to_string());
    a.notify(&[Topic::Library]);
}

/// Photos used by the project but not open (e.g. after undoing a removal)
/// are opened again in the background.
fn reopen_used() {
    let a = app();
    let missing: Vec<String> = {
        let st = a.st.borrow();
        let mut v: Vec<String> = Vec::new();
        for s in &st.hist.project.spreads {
            for g in &s.groups {
                let p = &g.image_path;
                if st.lib.get(p).is_none()
                    && !st.lib.failed.contains(p)
                    && !st.lib.in_flight.contains(p)
                    && !v.contains(p)
                {
                    v.push(p.clone());
                }
            }
        }
        v
    };
    if !missing.is_empty() {
        tk::sys::idle_local(move || {
            for p in missing {
                open_photo(&p, false);
            }
        });
    }
}

// --- Page ---------------------------------------------------------------------------

pub fn page() -> W {
    let a = app();
    a.on(Topic::Project, reopen_used);

    // Big preview of the selected photo.
    let preview = drawing(|cr, w, h| {
        let st = app().st.borrow();
        if let Some(p) = st.lib.selected_photo() {
            draw_contain(cr, &p.preview, 0.0, 0.0, w, h, 12.0);
        }
    })
    .expand();
    let empty = tk::status_page(
        "image-x-generic-symbolic",
        "Open photos to start",
        "Photos stay on your computer; only the prints you export are written.",
    );
    let add_big = tk::primary_button("Add Photos…", pick_photos)
        .halign(Align::Center)
        .class("pill");
    let empty_box = tk::vbox(0).expand();
    tk::add(empty_box, empty);
    tk::add(empty_box, add_big.margins(0, 0, 48, 0));
    let loading = tk::vbox(12)
        .halign(Align::Center)
        .valign(Align::Center)
        .expand();
    tk::add(loading, tk::spinner().size(32, 32));
    tk::add(loading, tk::label("Opening photo…").class("dim-label"));

    let info = tk::label("")
        .class("dim-label")
        .selectable()
        .ellipsize_middle();
    let error = tk::label("").class("error").wrap().xalign(0.0).selectable();
    let left = tk::vbox(8).expand().margins(12, 6, 12, 12);
    tk::add(left, preview);
    tk::add(left, empty_box);
    tk::add(left, loading);
    tk::add(left, info);
    tk::add(left, error);

    // Library sidebar.
    let title = tk::label("Library")
        .class("heading")
        .xalign(0.0)
        .hexpand(true);
    let busy = tk::spinner().size(16, 16);
    let add = tk::icon_text_button("list-add-symbolic", "Add Photos", pick_photos)
        .class("suggested-action");
    let head = tk::hbox(8).margins(12, 12, 6, 12);
    tk::add(head, title);
    tk::add(head, busy);
    tk::add(head, add);
    let grid = tk::flow().valign(Align::Start).margins(6, 12, 12, 12);
    tk::flow_min_per_line(grid, 2);
    let none = tk::label("No photos yet")
        .class("dim-label")
        .valign(Align::Center)
        .vexpand(true);
    let side = tk::vbox(0).size(340, -1).hexpand(false);
    tk::add(side, head);
    tk::add(side, tk::scrolled(grid).vexpand(true));
    tk::add(side, none);

    let root = tk::hbox(0);
    tk::add(root, left);
    tk::add(root, tk::separator(tk::VERTICAL));
    tk::add(root, side);

    let shown_paths: Rc<RefCell<Vec<(String, bool)>>> = Default::default();
    a.on(Topic::Library, move || {
        let st = app().st.borrow();
        let lib = &st.lib;
        let has = lib.selected_photo().is_some();
        preview.visible(has);
        empty_box.visible(!has && lib.loading == 0);
        loading.visible(!has && lib.loading > 0);
        preview.redraw();
        match lib.selected_photo() {
            Some(p) => {
                tk::set_text(
                    info,
                    &format!(
                        "{}   ·   {} × {}   ·   {:.1} MP   ·   decoded in {} ms",
                        p.name,
                        p.width,
                        p.height,
                        p.width as f64 * p.height as f64 / 1e6,
                        p.decode_ms
                    ),
                );
                info.visible(true);
            }
            None => {
                info.visible(false);
            }
        }
        match &lib.error {
            Some((path, e)) => {
                tk::set_text(error, &format!("Cannot open {}: {e}", file_name(path)));
                error.visible(true);
            }
            None => {
                error.visible(false);
            }
        }
        tk::set_text(
            title,
            &if lib.photos.is_empty() {
                "Library".to_string()
            } else {
                format!("Library · {}", lib.photos.len())
            },
        );
        busy.visible(lib.loading > 0);
        none.visible(lib.photos.is_empty());
        // Rebuild the tiles when photos or the selection changed.
        let want: Vec<(String, bool)> = lib
            .photos
            .iter()
            .map(|p| {
                (
                    p.path.clone(),
                    lib.selected.as_deref() == Some(p.path.as_str()),
                )
            })
            .collect();
        if *shown_paths.borrow() != want {
            tk::clear(grid);
            for (path, selected) in &want {
                tk::add(grid, photo_tile(path, *selected));
            }
            *shown_paths.borrow_mut() = want;
        }
    });
    root
}

/// A library tile: thumbnail, selection ring, remove button.
fn photo_tile(path: &str, selected: bool) -> W {
    let p = path.to_string();
    let area = drawing(move |cr, w, h| {
        let st = app().st.borrow();
        let Some(photo) = st.lib.get(&p) else { return };
        let pal = Palette::current();
        cr.save();
        cr.rounded(3.0, 3.0, w - 6.0, h - 6.0, 9.0);
        cr.clip();
        cr.image_in(&photo.thumb, 3.0, 3.0, w - 6.0, h - 6.0, true);
        cr.restore();
        if selected {
            cr.color(pal.accent);
            cr.line_width(3.0);
            cr.rounded(1.5, 1.5, w - 3.0, h - 3.0, 11.0);
            cr.stroke();
        }
    })
    .size(136, 136)
    .tooltip(&file_name(path));
    let p = path.to_string();
    input::on_click(area, 1, move |_, _, _, _, _| select_photo(&p));
    let p = path.to_string();
    let remove = tk::icon_button("window-close-symbolic", "Remove from library", move || {
        remove_photo(&p)
    })
    .class("osd")
    .class("circular")
    .halign(Align::End)
    .valign(Align::Start)
    .margins(6, 6, 0, 0);
    let o = tk::overlay(area);
    tk::add(o, remove);
    o
}

/// Draw `s` scaled to fit (x, y, w, h), centred, with rounded corners.
pub fn draw_contain(cr: &Cr, s: &Surface, x: f64, y: f64, w: f64, h: f64, radius: f64) {
    let (sw, sh) = (s.width() as f64, s.height() as f64);
    if sw <= 0.0 || sh <= 0.0 {
        return;
    }
    let k = (w / sw).min(h / sh);
    let (dw, dh) = (sw * k, sh * k);
    let (dx, dy) = (x + (w - dw) / 2.0, y + (h - dh) / 2.0);
    cr.save();
    cr.rounded(dx, dy, dw, dh, radius);
    cr.clip();
    cr.translate(dx, dy);
    cr.scale(k, k);
    cr.surface(s, 0.0, 0.0, k < 0.5);
    cr.paint();
    cr.restore();
    let _ = Rgba::hex(0);
}
