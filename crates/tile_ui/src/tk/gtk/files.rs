//! System file dialogs: `GtkFileDialog` on GTK ≥ 4.10, else
//! `GtkFileChooserNative` (GTK 3 and older GTK 4).

use std::cell::RefCell;
use std::rc::Rc;

use gdl::{P, cs, gio, gobject, gtk, gtk3, gtk4, is_gtk4};

use super::super::{Filter, W};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Open,
    OpenMany,
    Save,
    Folder,
}

fn make_filter(f: &Filter) -> P {
    unsafe {
        let ff = gtk::gtk_file_filter_new();
        let n = cs(f.name);
        gtk::gtk_file_filter_set_name(ff, n.as_ptr());
        for p in f.patterns {
            let c = cs(p);
            gtk::gtk_file_filter_add_pattern(ff, c.as_ptr());
        }
        ff
    }
}

fn file_path(file: P) -> Option<String> {
    if file.is_null() {
        return None;
    }
    let p = gdl::take_cstr(unsafe { gio::g_file_get_path(file) });
    (!p.is_empty()).then_some(p)
}

/// Pick one or more files to open in `initial` (when it exists).
pub fn open(
    parent: W,
    title: &str,
    initial: Option<&str>,
    filters: &[Filter<'_>],
    many: bool,
    f: impl Fn(Vec<String>) + 'static,
) {
    run(
        parent,
        title,
        filters,
        if many { Mode::OpenMany } else { Mode::Open },
        None,
        initial,
        f,
    );
}

/// Pick where to save; `name` is the suggested file name.
pub fn save(
    parent: W,
    title: &str,
    initial: Option<&str>,
    filters: &[Filter<'_>],
    name: &str,
    f: impl Fn(String) + 'static,
) {
    run(
        parent,
        title,
        filters,
        Mode::Save,
        Some(name),
        initial,
        move |v| {
            if let Some(p) = v.into_iter().next() {
                f(p)
            }
        },
    );
}

/// Pick a folder.
pub fn folder(parent: W, title: &str, initial: Option<&str>, f: impl Fn(String) + 'static) {
    run(parent, title, &[], Mode::Folder, None, initial, move |v| {
        if let Some(p) = v.into_iter().next() {
            f(p)
        }
    });
}

fn run(
    parent: W,
    title: &str,
    filters: &[Filter<'_>],
    mode: Mode,
    name: Option<&str>,
    initial: Option<&str>,
    f: impl Fn(Vec<String>) + 'static,
) {
    let initial = initial
        .filter(|d| !d.is_empty() && std::path::Path::new(d).is_dir())
        .map(str::to_string);
    let done = move |paths: Vec<String>| {
        if !paths.is_empty() {
            f(paths);
        }
    };
    let parent = parent.0;
    let t = cs(title);
    unsafe {
        if is_gtk4() && gtk4::has::gtk_file_dialog_new() {
            let d = gtk4::gtk_file_dialog_new();
            gtk4::gtk_file_dialog_set_title(d, t.as_ptr());
            if let Some(dir) = &initial {
                let c = cs(dir);
                let file = gio::g_file_new_for_path(c.as_ptr());
                gtk4::gtk_file_dialog_set_initial_folder(d, file);
                gobject::g_object_unref(file);
            }
            if let Some(n) = name {
                let c = cs(n);
                gtk4::gtk_file_dialog_set_initial_name(d, c.as_ptr());
            }
            if !filters.is_empty() {
                // The list is the dialog's filter menu; the first is chosen.
                let store = gio::g_list_store_new(gtk::gtk_file_filter_get_type());
                for fl in filters {
                    let ff = make_filter(fl);
                    gio::g_list_store_append(store, ff);
                    gobject::g_object_unref(ff);
                }
                gtk4::gtk_file_dialog_set_filters(d, store);
                gobject::g_object_unref(store);
                let first = make_filter(&filters[0]);
                gtk4::gtk_file_dialog_set_default_filter(d, first);
                gobject::g_object_unref(first);
            }
            let (cb, data) = gdl::async_callback(move |src, res| {
                let mut err = std::ptr::null_mut();
                let mut out = Vec::new();
                match mode {
                    Mode::OpenMany => {
                        let list = gtk4::gtk_file_dialog_open_multiple_finish(src, res, &mut err);
                        if !list.is_null() {
                            for i in 0..gio::g_list_model_get_n_items(list) {
                                let file = gio::g_list_model_get_item(list, i);
                                out.extend(file_path(file));
                                gobject::g_object_unref(file);
                            }
                            gobject::g_object_unref(list);
                        }
                    }
                    _ => {
                        let file = match mode {
                            Mode::Open => gtk4::gtk_file_dialog_open_finish(src, res, &mut err),
                            Mode::Save => gtk4::gtk_file_dialog_save_finish(src, res, &mut err),
                            _ => gtk4::gtk_file_dialog_select_folder_finish(src, res, &mut err),
                        };
                        out.extend(file_path(file));
                        if !file.is_null() {
                            gobject::g_object_unref(file);
                        }
                    }
                }
                if !err.is_null() {
                    let _ = gdl::take_error(err); // dismissed
                }
                gobject::g_object_unref(src);
                done(out);
            });
            let null = std::ptr::null_mut();
            match mode {
                Mode::Open => gtk4::gtk_file_dialog_open(d, parent, null, cb, data),
                Mode::OpenMany => gtk4::gtk_file_dialog_open_multiple(d, parent, null, cb, data),
                Mode::Save => gtk4::gtk_file_dialog_save(d, parent, null, cb, data),
                Mode::Folder => gtk4::gtk_file_dialog_select_folder(d, parent, null, cb, data),
            }
            return;
        }

        // GtkFileChooserNative: OPEN 0, SAVE 1, SELECT_FOLDER 2.
        let action = match mode {
            Mode::Open | Mode::OpenMany => 0,
            Mode::Save => 1,
            Mode::Folder => 2,
        };
        let accept = cs(match mode {
            Mode::Save => "_Save",
            Mode::Folder => "_Select",
            _ => "_Open",
        });
        let cancel = cs("_Cancel");
        let d = gtk::gtk_file_chooser_native_new(
            t.as_ptr(),
            parent,
            action,
            accept.as_ptr(),
            cancel.as_ptr(),
        );
        gtk::gtk_native_dialog_set_modal(d, 1);
        if mode == Mode::OpenMany {
            gtk::gtk_file_chooser_set_select_multiple(d, 1);
        }
        // The first filter added is the chosen one.
        for fl in filters {
            gtk::gtk_file_chooser_add_filter(d, make_filter(fl));
        }
        if let Some(n) = name {
            let c = cs(n);
            gtk::gtk_file_chooser_set_current_name(d, c.as_ptr());
        }
        if let Some(dir) = &initial {
            let c = cs(dir);
            if is_gtk4() {
                let file = gio::g_file_new_for_path(c.as_ptr());
                gtk4::gtk_file_chooser_set_current_folder(d, file, std::ptr::null_mut());
                gobject::g_object_unref(file);
            } else {
                gtk3::gtk_file_chooser_set_current_folder(d, c.as_ptr());
            }
        }
        let done = Rc::new(RefCell::new(Some(done)));
        gdl::on_int(d, "response", move |resp| {
            let mut out = Vec::new();
            if resp == -3 {
                // GTK_RESPONSE_ACCEPT
                if is_gtk4() {
                    let list = gtk4::gtk_file_chooser_get_files(d);
                    for i in 0..gio::g_list_model_get_n_items(list) {
                        let file = gio::g_list_model_get_item(list, i);
                        out.extend(file_path(file));
                        gobject::g_object_unref(file);
                    }
                    gobject::g_object_unref(list);
                } else {
                    let list = gtk3::gtk_file_chooser_get_files(d);
                    let mut node = list;
                    while !node.is_null() {
                        out.extend(file_path((*node).data));
                        gobject::g_object_unref((*node).data);
                        node = (*node).next;
                    }
                    gdl::glib::g_slist_free(list);
                }
            }
            if let Some(done) = done.borrow_mut().take() {
                gdl::idle_once_local(move || done(out));
            }
            gtk::gtk_native_dialog_destroy(d);
            gdl::idle_once_local(move || gobject::g_object_unref(d));
        });
        gtk::gtk_native_dialog_show(d);
    }
}
