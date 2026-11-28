//! System file dialogs: `GtkFileDialog` on GTK ≥ 4.10, else
//! `GtkFileChooserNative` (GTK 3 and older GTK 4). Each kind of dialog opens
//! in the folder used last time for the same purpose.

use std::cell::RefCell;
use std::rc::Rc;

use gdl::{P, cs, gio, gobject, gtk, gtk3, gtk4, is_gtk4};

use crate::app::app;
use crate::model::settings::DialogKind;

/// A file type filter: name and glob patterns ("*.jpg").
pub struct Filter<'a> {
    pub name: &'a str,
    pub patterns: &'a [&'a str],
}

pub const IMAGES: Filter = Filter {
    name: "Images",
    patterns: &[
        "*.jpg", "*.jpeg", "*.png", "*.webp", "*.tif", "*.tiff", "*.heic", "*.heif", "*.hif",
        "*.JPG", "*.JPEG", "*.PNG", "*.WEBP", "*.TIF", "*.TIFF", "*.HEIC", "*.HEIF", "*.HIF",
    ],
};

pub const JSON: Filter = Filter {
    name: "JSON",
    patterns: &["*.json", "*.JSON"],
};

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

/// Pick one or more files to open.
pub fn open(
    kind: DialogKind,
    title: &str,
    filter: Option<&Filter>,
    many: bool,
    f: impl Fn(Vec<String>) + 'static,
) {
    run(
        kind,
        title,
        filter,
        if many { Mode::OpenMany } else { Mode::Open },
        None,
        None,
        f,
    );
}

/// Pick where to save; `name` is the suggested file name.
pub fn save(
    kind: DialogKind,
    title: &str,
    filter: Option<&Filter>,
    name: &str,
    f: impl Fn(String) + 'static,
) {
    run(
        kind,
        title,
        filter,
        Mode::Save,
        Some(name),
        None,
        move |v| {
            if let Some(p) = v.into_iter().next() {
                f(p)
            }
        },
    );
}

/// Pick a folder; `current` (when it exists) wins over the remembered one.
pub fn folder(kind: DialogKind, title: &str, current: Option<&str>, f: impl Fn(String) + 'static) {
    run(kind, title, None, Mode::Folder, None, current, move |v| {
        if let Some(p) = v.into_iter().next() {
            f(p)
        }
    });
}

fn run(
    kind: DialogKind,
    title: &str,
    filter: Option<&Filter>,
    mode: Mode,
    name: Option<&str>,
    current: Option<&str>,
    f: impl Fn(Vec<String>) + 'static,
) {
    let a = app();
    let initial = current
        .filter(|c| !c.is_empty() && std::path::Path::new(c).is_dir())
        .map(str::to_string)
        .or_else(|| a.st.borrow().settings.last_dir(kind));
    let done = move |paths: Vec<String>| {
        if let Some(first) = paths.first() {
            app()
                .st
                .borrow_mut()
                .settings
                .remember(kind, first, mode == Mode::Folder);
        }
        if !paths.is_empty() {
            f(paths);
        }
    };
    let parent = a.window.get().0;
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
            if let Some(fl) = filter {
                let ff = make_filter(fl);
                gtk4::gtk_file_dialog_set_default_filter(d, ff);
                gobject::g_object_unref(ff);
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
        if let Some(fl) = filter {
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
