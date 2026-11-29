//! File dialogs that open in the folder used last time for the same purpose.

use crate::app::app;
use crate::model::settings::DialogKind;
use crate::tk::{self, Filter};

pub const IMAGES: Filter = Filter {
    name: "Images",
    patterns: &[
        "*.jpg", "*.jpeg", "*.png", "*.webp", "*.tif", "*.tiff", "*.heic", "*.heif", "*.hif",
        "*.JPG", "*.JPEG", "*.PNG", "*.WEBP", "*.TIF", "*.TIFF", "*.HEIC", "*.HEIF", "*.HIF",
    ],
};

pub const ALBUMS: Filter = Filter {
    name: "Tile Boss albums",
    patterns: &["*.tbalbum", "*.TBALBUM"],
};

pub const LAYOUTS: Filter = Filter {
    name: "Album layouts",
    patterns: &["*.tblayout", "*.TBLAYOUT"],
};

/// Albums and layouts saved by older versions and the Flutter app; a
/// second choice in the open dialogs' filter menu.
pub const OLD_JSON: Filter = Filter {
    name: "Older files (.json)",
    patterns: &["*.json", "*.JSON"],
};

fn last_dir(kind: DialogKind) -> Option<String> {
    app().st.borrow().settings.last_dir(kind)
}

fn remember(kind: DialogKind, path: &str, is_dir: bool) {
    app().st.borrow_mut().settings.remember(kind, path, is_dir);
}

/// Pick one or more files to open.
pub fn open(
    kind: DialogKind,
    title: &str,
    filters: &[Filter<'_>],
    many: bool,
    f: impl Fn(Vec<String>) + 'static,
) {
    let dir = last_dir(kind);
    tk::files::open(
        app().window.get(),
        title,
        dir.as_deref(),
        filters,
        many,
        move |paths| {
            if let Some(p) = paths.first() {
                remember(kind, p, false);
            }
            f(paths)
        },
    );
}

/// Pick where to save; `name` is the suggested file name.
pub fn save(
    kind: DialogKind,
    title: &str,
    filters: &[Filter<'_>],
    name: &str,
    f: impl Fn(String) + 'static,
) {
    let dir = last_dir(kind);
    tk::files::save(
        app().window.get(),
        title,
        dir.as_deref(),
        filters,
        name,
        move |p| {
            remember(kind, &p, false);
            f(p)
        },
    );
}

/// Pick a folder; `current` (when it exists) wins over the remembered one.
pub fn folder(kind: DialogKind, title: &str, current: Option<&str>, f: impl Fn(String) + 'static) {
    let dir = current
        .filter(|c| !c.is_empty() && std::path::Path::new(c).is_dir())
        .map(str::to_string)
        .or_else(|| last_dir(kind));
    tk::files::folder(app().window.get(), title, dir.as_deref(), move |p| {
        remember(kind, &p, true);
        f(p)
    });
}
