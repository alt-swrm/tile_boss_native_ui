//! Scripted runs for tests and screenshots (no input tools needed).
//!
//! `TB_SCRIPT` holds `;`-separated steps run in order after start:
//!
//! | step | does |
//! |---|---|
//! | `wait:MS` | wait |
//! | `open:PATH[,PATH…]` | open photos |
//! | `project:PATH` | load a project |
//! | `tab:photos\|album\|spreads` | switch tab |
//! | `select:ID[,ID…]` | select pockets on the current spread |
//! | `assign` | put the selected photo on the selected pockets |
//! | `pocket:ID` | select a pocket in the album editor |
//! | `freeform:L\|R` | make a page freeform |
//! | `spread:N` | show spread N (1-based) |
//! | `addspread` | add a spread |
//! | `export:DIR` | export the project to DIR |
//! | `calibration:DIR` | export calibration prints |
//! | `browser:DIR` | open the built-in photo browser at DIR |
//! | `prefs` | open preferences |
//! | `about` | open the about dialog |
//! | `shot:PATH` | screenshot the active window to PATH (PNG) |
//! | `save:PATH` | save the project |
//! | `quit` | quit |
//!
//! Waits for photo loading and exports to finish before each step.

use std::cell::RefCell;
use std::collections::VecDeque;

use gdl::{cs, gtk, gtk3, gtk4, is_gtk4};

use crate::app::{Tab, Topic, app};

thread_local! {
    static STEPS: RefCell<VecDeque<String>> = const { RefCell::new(VecDeque::new()) };
}

pub fn startup() {
    let Ok(script) = std::env::var("TB_SCRIPT") else {
        return;
    };
    STEPS.with(|s| {
        s.borrow_mut().extend(
            script
                .split(';')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty()),
        )
    });
    gdl::timeout_once(600, next);
}

fn busy() -> bool {
    let st = app().st.borrow();
    st.lib.loading > 0 || crate::export::running()
}

fn next() {
    if busy() {
        gdl::timeout_once(100, next);
        return;
    }
    let Some(step) = STEPS.with(|s| s.borrow_mut().pop_front()) else {
        return;
    };
    let (cmd, arg) = step.split_once(':').unwrap_or((step.as_str(), ""));
    let mut delay = 250;
    eprintln!("script: {step}");
    let a = app();
    match cmd {
        "wait" => delay = arg.parse().unwrap_or(500),
        "open" => {
            for (i, p) in arg.split(',').enumerate() {
                crate::photos::open_photo(p, i == 0);
            }
        }
        "project" => crate::actions::load_project_file(arg),
        "tab" => a.show_tab(match arg {
            "album" => Tab::Album,
            "spreads" => Tab::Spreads,
            _ => Tab::Photos,
        }),
        "select" => {
            a.st.borrow_mut().sel.selected = arg.split(',').map(str::to_string).collect();
            a.notify(&[Topic::Selection]);
        }
        "assign" => crate::spreads::assign_selected_photo(),
        "pocket" => crate::template::select_pocket(arg),
        "freeform" => crate::template::make_freeform(if arg == "R" {
            crate::model::edit::EditPage::Right
        } else {
            crate::model::edit::EditPage::Left
        }),
        "spread" => {
            let n: usize = arg.parse().unwrap_or(1);
            a.st.borrow_mut().sel.show_spread(n.saturating_sub(1));
            a.notify(&[Topic::Selection]);
        }
        "addspread" => a.edit(|h| h.add_spread(None)),
        "export" => crate::export::export_project_to(arg),
        "calibration" => crate::export::export_calibration_to(arg),
        "browser" => crate::browser::show(Some(arg.to_string()), true, |p| {
            for (i, x) in p.iter().enumerate() {
                crate::photos::open_photo(x, i == 0);
            }
        }),
        "prefs" => crate::prefs::show(),
        "about" => crate::actions::about(),
        "shot" => screenshot(arg),
        "save" => {
            a.st.borrow_mut().project_path = Some(arg.to_string());
            crate::actions::save_project(false);
        }
        "quit" => {
            unsafe { gdl::gio::g_application_quit(a.application.get()) };
            return;
        }
        _ => eprintln!("script: unknown step {step}"),
    }
    gdl::timeout_once(delay, next);
}

/// Save the active window (dialogs included) as PNG.
pub fn screenshot(path: &str) {
    let a = app();
    let win = crate::tk::top_modal().unwrap_or_else(|| a.window.get());
    let p = cs(path);
    unsafe {
        let (w, h) = (
            gtk::gtk_widget_get_allocated_width(win.0),
            gtk::gtk_widget_get_allocated_height(win.0),
        );
        if is_gtk4() {
            let paintable = gtk4::gtk_widget_paintable_new(win.0);
            let snap = gtk4::gtk_snapshot_new();
            gtk4::gdk_paintable_snapshot(paintable, snap, w as f64, h as f64);
            let node = gtk4::gtk_snapshot_free_to_node(snap);
            if node.is_null() {
                eprintln!("screenshot: nothing to render");
                return;
            }
            let renderer = gtk4::gtk_native_get_renderer(win.0);
            let tex = gtk4::gsk_renderer_render_texture(renderer, node, std::ptr::null_mut());
            gtk4::gdk_texture_save_to_png(tex, p.as_ptr());
            gdl::gobject::g_object_unref(tex);
            gtk4::gsk_render_node_unref(node);
            gdl::gobject::g_object_unref(paintable);
        } else {
            let s = gdl::cairo::cairo_image_surface_create(0, w, h);
            let cr = gdl::cairo::cairo_create(s);
            gtk3::gtk_widget_draw(win.0, cr);
            gdl::cairo::cairo_destroy(cr);
            gdl::cairo::cairo_surface_write_to_png(s, p.as_ptr());
            gdl::cairo::cairo_surface_destroy(s);
        }
    }
    eprintln!("screenshot: {path}");
}
