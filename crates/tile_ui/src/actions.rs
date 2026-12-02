//! Application actions (menu items, keyboard shortcuts).

use std::collections::BTreeSet;

use crate::app::{Tab, Topic, app};
use crate::filedlg;
use crate::model::doc::{self, DocKind};
use crate::model::settings::DialogKind;
use crate::tk::{self, W, input};

pub fn undo() {
    app().edit(|h| h.undo());
}

pub fn redo() {
    app().edit(|h| h.redo());
}

pub fn install(win: W) {
    tk::shell::action("undo", &["<Primary>z"], undo);
    tk::shell::action("redo", &["<Primary><Shift>z", "<Primary>y"], redo);
    tk::shell::action("open-photos", &["<Primary>o"], || {
        app().show_tab(Tab::Photos);
        crate::photos::pick_photos();
    });
    tk::shell::action("new-project", &["<Primary>n"], new_project);
    tk::shell::action("open-project", &["<Primary><Shift>o"], open_project);
    tk::shell::action("save-project", &["<Primary>s"], || save_project(false));
    tk::shell::action("save-project-as", &["<Primary><Shift>s"], || {
        save_project(true)
    });
    tk::shell::action("preferences", &["<Primary>comma"], crate::prefs::show);
    tk::shell::action("about", &[], about);
    // F1 is where Windows users look for help.
    let help: &[&str] = if cfg!(windows) {
        &["<Primary>question", "F1"]
    } else {
        &["<Primary>question"]
    };
    tk::shell::action("shortcuts", help, shortcuts);
    tk::shell::action("quit", &["<Primary>q"], || tk::close(app().window.get()));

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

/// Start over with the current album: asks first when there are unsaved changes.
pub fn new_project() {
    let a = app();
    let dirty = {
        let st = a.st.borrow();
        st.hist.revision != st.saved_revision
    };
    if !dirty {
        new_project_now();
        return;
    }
    tk::alert(
        a.window.get(),
        "Start a new project?",
        "The current project has unsaved changes. They will be lost, and its photos closed. The album setup is kept.",
        &[
            ("cancel", "Cancel", tk::Appearance::Default),
            ("discard", "Discard Changes", tk::Appearance::Destructive),
        ],
        None,
        |id| {
            if id == "discard" {
                new_project_now();
            }
        },
    );
}

/// [`new_project`] without asking: one empty spread on the current album,
/// no undo history, all photos closed.
pub fn new_project_now() {
    let a = app();
    {
        let mut st = a.st.borrow_mut();
        let t = st.hist.project.template.clone();
        st.hist.reset(t);
        st.sel.show_spread(0);
        st.project_path = None;
        st.saved_revision = st.hist.revision;
    }
    a.notify(&[Topic::Project, Topic::Selection]);
    crate::photos::close_all();
    a.show_tab(Tab::Photos);
}

pub fn open_project() {
    filedlg::open(
        DialogKind::Project,
        "Open Project",
        &[filedlg::ALBUMS, filedlg::OLD_JSON],
        false,
        |paths| {
            if let Some(p) = paths.first() {
                load_project_file(p);
            }
        },
    );
}

/// Open files handed over by the system (command line, Finder, Files):
/// albums load as the project, layouts become the album template; a
/// `.json` is tried as an album, then as a layout.
pub fn open_files(paths: Vec<String>) {
    for p in paths {
        match doc::kind_of(&p) {
            Some(DocKind::Album) => load_project_file(&p),
            Some(DocKind::Layout) => crate::template::open_layout_file(&p),
            Some(DocKind::Json) => {
                let is_album = std::fs::read_to_string(&p)
                    .ok()
                    .is_some_and(|s| tile_core::compose::Project::from_json(&s).is_ok());
                if is_album {
                    load_project_file(&p)
                } else {
                    crate::template::open_layout_file(&p)
                }
            }
            None => {
                crate::errors::show("Cannot open file", &format!("{p}: not an album or layout"))
            }
        }
    }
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
            let name = doc::suggest_name(current.as_deref(), "album", doc::ALBUM_EXT);
            filedlg::save(
                DialogKind::Project,
                "Save Project",
                &[filedlg::ALBUMS],
                &name,
                |p| write_project(&doc::ensure_ext(&p, doc::ALBUM_EXT)),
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
    format!(
        "Tile Boss {}\ncore {}\n{}data: {}\n",
        env!("CARGO_PKG_VERSION"),
        tile_core::core_version(),
        tk::sys::toolkit_details(),
        crate::model::settings::Settings::data_dir().display()
    )
}

const COMMENTS: &str = "Cut photos into separate prints that read as one picture across the pockets, gaps and spine of a slip-in photo album.";

pub fn about() {
    let details = debug_info();
    tk::shell::about(
        app().window.get(),
        tk::shell::About {
            name: "Tile Boss",
            icon: crate::app::APP_ID,
            version: env!("CARGO_PKG_VERSION"),
            comments: COMMENTS,
            details: &details,
        },
    );
}

pub fn shortcuts() {
    let rows = [
        ("Open photos", "Ctrl+O"),
        ("New project", "Ctrl+N"),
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
        (
            "Photo browser: parent folder",
            if cfg!(target_os = "macos") {
                "Ctrl+Up / Backspace"
            } else {
                "Alt+Up / Backspace"
            },
        ),
        ("Photo browser: open selected", "Enter"),
        (
            if cfg!(target_os = "macos") {
                "Settings"
            } else {
                "Preferences"
            },
            "Ctrl+,",
        ),
        (
            "Keyboard shortcuts",
            if cfg!(windows) {
                "F1 / Ctrl+?"
            } else {
                "Ctrl+?"
            },
        ),
        ("Quit", "Ctrl+Q"),
    ];
    let g = tk::group("", "");
    for (what, keys) in rows {
        let r = tk::action_row(what, "");
        tk::add(r, tk::label(&input::keys(keys)).class("dim-label"));
        tk::add(g, r);
    }
    let (win, _h, content) = tk::modal_window(app().window.get(), "Keyboard Shortcuts", 520, 620);
    tk::add(content, tk::scrolled(g.margin(18)).expand());
    tk::close_on_escape(win);
    tk::present(win);
}
