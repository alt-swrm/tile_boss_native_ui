//! Application actions (menu items, keyboard shortcuts).

use std::collections::BTreeSet;

use gdl::{P, cs, gio, gtk};

use crate::app::{Tab, Topic, app};
use crate::filedlg;
use crate::model::settings::DialogKind;
use crate::tk::{self, W, input};

pub fn undo() {
    app().edit(|h| h.undo());
}

pub fn redo() {
    app().edit(|h| h.redo());
}

fn add_action(application: P, name: &str, f: impl Fn() + 'static) {
    let n = cs(name);
    unsafe {
        let a = gio::g_simple_action_new(n.as_ptr(), std::ptr::null());
        gdl::on_activate(a, move |_| f());
        gio::g_action_map_add_action(application, a);
        gdl::gobject::g_object_unref(a);
    }
}

fn accels(application: P, action: &str, keys: &[&str]) {
    let a = cs(action);
    let cstrs: Vec<_> = keys.iter().map(|k| cs(k)).collect();
    let mut ptrs: Vec<gdl::S> = cstrs.iter().map(|c| c.as_ptr()).collect();
    ptrs.push(std::ptr::null());
    unsafe { gtk::gtk_application_set_accels_for_action(application, a.as_ptr(), ptrs.as_ptr()) };
}

pub fn install(application: P, win: W) {
    add_action(application, "undo", undo);
    add_action(application, "redo", redo);
    add_action(application, "open-photos", || {
        app().show_tab(Tab::Photos);
        crate::photos::pick_photos();
    });
    add_action(application, "open-project", open_project);
    add_action(application, "save-project", || save_project(false));
    add_action(application, "save-project-as", || save_project(true));
    add_action(application, "preferences", crate::prefs::show);
    add_action(application, "about", about);
    add_action(application, "shortcuts", shortcuts);
    add_action(application, "quit", || tk::close(app().window.get()));
    accels(application, "app.undo", &["<Primary>z"]);
    accels(
        application,
        "app.redo",
        &["<Primary><Shift>z", "<Primary>y"],
    );
    accels(application, "app.open-photos", &["<Primary>o"]);
    accels(application, "app.open-project", &["<Primary><Shift>o"]);
    accels(application, "app.save-project", &["<Primary>s"]);
    accels(application, "app.save-project-as", &["<Primary><Shift>s"]);
    accels(application, "app.preferences", &["<Primary>comma"]);
    accels(application, "app.shortcuts", &["<Primary>question"]);
    accels(application, "app.quit", &["<Primary>q"]);

    // Delete / Backspace remove the selection (when no text field took it).
    input::on_key(win, |key, mods| {
        if (key == input::KEY_DELETE || key == input::KEY_BACKSPACE)
            && mods & (input::CTRL | input::ALT) == 0
        {
            delete_selection();
            return true;
        }
        if input::lower(key) == 'a' as u32
            && mods & input::CTRL != 0
            && app().current_tab() == Tab::Spreads
        {
            crate::spreads::select_all();
            return true;
        }
        false
    });
}

/// Photos tab: remove the selected photo; Spreads tab: empty the selected pockets.
pub fn delete_selection() {
    let a = app();
    match a.current_tab() {
        Tab::Photos => {
            let sel = a.st.borrow().lib.selected.clone();
            if let Some(p) = sel {
                crate::photos::remove_photo(&p);
            }
        }
        Tab::Spreads => {
            let (spread, selected): (usize, BTreeSet<String>) = {
                let st = a.st.borrow();
                (st.sel.spread, st.sel.selected.clone())
            };
            if !selected.is_empty() {
                a.edit(|h| h.clear_slots(spread, &selected));
            }
        }
        Tab::Album => crate::template::delete_selected(),
    }
}

// --- Project files -------------------------------------------------------------------

pub fn open_project() {
    filedlg::open(
        DialogKind::Project,
        "Open Project",
        Some(&filedlg::JSON),
        false,
        |paths| {
            if let Some(p) = paths.first() {
                load_project_file(p);
            }
        },
    );
}

/// Load a project JSON and open its photos.
pub fn load_project_file(path: &str) {
    let a = app();
    let project = std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|s| tile_core::compose::Project::from_json(&s).map_err(|e| e.to_string()));
    match project {
        Ok(p) => {
            let paths: BTreeSet<String> = p
                .spreads
                .iter()
                .flat_map(|s| s.groups.iter().map(|g| g.image_path.clone()))
                .collect();
            {
                let mut st = a.st.borrow_mut();
                st.hist.load(p);
                st.sel.show_spread(0);
                st.project_path = Some(path.to_string());
                st.saved_revision = st.hist.revision;
            }
            a.notify(&[Topic::Project, Topic::Selection]);
            for p in paths {
                crate::photos::open_photo(&p, false);
            }
            a.show_tab(Tab::Spreads);
        }
        Err(e) => crate::errors::show("Cannot open project", &e),
    }
}

pub fn save_project(ask: bool) {
    let a = app();
    let current = a.st.borrow().project_path.clone();
    match current {
        Some(p) if !ask => write_project(&p),
        _ => {
            let name = current
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "album.tileboss.json".into());
            filedlg::save(
                DialogKind::Project,
                "Save Project",
                Some(&filedlg::JSON),
                &name,
                |p| write_project(&p),
            );
        }
    }
}

fn write_project(path: &str) {
    let a = app();
    let json = a.st.borrow().hist.project.to_json();
    let result = json.map_err(|e| e.to_string()).and_then(|j| {
        crate::model::settings::write_atomic(std::path::Path::new(path), &j)
            .map_err(|e| e.to_string())
    });
    match result {
        Ok(()) => {
            {
                let mut st = a.st.borrow_mut();
                st.project_path = Some(path.to_string());
                st.saved_revision = st.hist.revision;
            }
            a.notify(&[Topic::Project]);
            a.toast("Project saved");
        }
        Err(e) => crate::errors::show("Cannot save project", &e),
    }
}

// --- About & shortcuts -----------------------------------------------------------------

fn debug_info() -> String {
    let (ma, mi, mc) = gdl::gtk_version();
    let mut s = format!(
        "Tile Boss {}\ncore {}\ntoolkit: {:?}\nGTK {ma}.{mi}.{mc} ({})\n",
        env!("CARGO_PKG_VERSION"),
        tile_core::core_version(),
        gdl::tier(),
        gdl::gtk::soname()
    );
    if gdl::is_adw() {
        unsafe {
            s += &format!(
                "libadwaita {}.{}.{}\n",
                gdl::adw::adw_get_major_version(),
                gdl::adw::adw_get_minor_version(),
                gdl::adw::adw_get_micro_version()
            );
        }
    }
    s += &format!(
        "data: {}\n",
        crate::model::settings::Settings::data_dir().display()
    );
    s
}

const COMMENTS: &str = "Cut photos into separate prints that read as one picture across the pockets, gaps and spine of a slip-in photo album.";

pub fn about() {
    let a = app();
    let win = a.window.get();
    let version = cs(env!("CARGO_PKG_VERSION"));
    let name = cs("Tile Boss");
    let icon = cs(crate::app::APP_ID);
    let comments = cs(COMMENTS);
    let debug = cs(&debug_info());
    unsafe {
        use gdl::adw;
        if gdl::adw_at_least(5) {
            let d = adw::adw_about_dialog_new();
            adw::adw_about_dialog_set_application_name(d, name.as_ptr());
            adw::adw_about_dialog_set_application_icon(d, icon.as_ptr());
            adw::adw_about_dialog_set_version(d, version.as_ptr());
            adw::adw_about_dialog_set_comments(d, comments.as_ptr());
            adw::adw_about_dialog_set_debug_info(d, debug.as_ptr());
            adw::adw_dialog_present(d, win.0);
            return;
        }
        if gdl::adw_at_least(2) {
            let d = adw::adw_about_window_new();
            adw::adw_about_window_set_application_name(d, name.as_ptr());
            adw::adw_about_window_set_application_icon(d, icon.as_ptr());
            adw::adw_about_window_set_version(d, version.as_ptr());
            adw::adw_about_window_set_comments(d, comments.as_ptr());
            adw::adw_about_window_set_debug_info(d, debug.as_ptr());
            gtk::gtk_window_set_transient_for(d, win.0);
            gtk::gtk_window_present(d);
            return;
        }
    }
    let info = tk::label(&debug_info()).xalign(0.0).class("dim-label");
    tk::alert(
        win,
        &format!("Tile Boss {}", env!("CARGO_PKG_VERSION")),
        COMMENTS,
        &[("close", "Close", tk::Appearance::Default)],
        Some(info),
        |_| {},
    );
}

fn shortcuts() {
    let rows = [
        ("Open photos", "Ctrl+O"),
        ("Open project", "Ctrl+Shift+O"),
        ("Save project", "Ctrl+S"),
        ("Save project as", "Ctrl+Shift+S"),
        ("Undo", "Ctrl+Z"),
        ("Redo", "Ctrl+Shift+Z / Ctrl+Y"),
        ("Remove selected photo / empty selected pockets", "Delete"),
        ("Select several pockets", "Ctrl+click / Shift+click"),
        ("Select all pockets of the spread", "Ctrl+A"),
        ("Zoom the photo", "Scroll wheel / pinch"),
        ("Rotate the photo", "Shift+scroll / two-finger rotate"),
        ("Move a freeform pocket without snapping", "Alt+drag"),
        ("Preferences", "Ctrl+,"),
        ("Quit", "Ctrl+Q"),
    ];
    let g = tk::group("", "");
    for (what, keys) in rows {
        let r = tk::action_row(what, "");
        tk::add(r, tk::label(keys).class("dim-label"));
        tk::add(g, r);
    }
    let (win, _h, content) = tk::modal_window(app().window.get(), "Keyboard Shortcuts", 520, 620);
    tk::add(content, tk::scrolled(g.margin(18)).expand());
    tk::close_on_escape(win);
    tk::present(win);
}
