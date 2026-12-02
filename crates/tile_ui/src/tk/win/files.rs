//! File dialogs (IFileDialog, W2): stub.

use super::super::{Filter, W};

/// Pick one or more files to open in `initial` (when it exists).
pub fn open(
    parent: W,
    title: &str,
    initial: Option<&str>,
    filters: &[Filter<'_>],
    many: bool,
    f: impl Fn(Vec<String>) + 'static,
) {
    todo!()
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
    todo!()
}

/// Pick a folder.
pub fn folder(parent: W, title: &str, initial: Option<&str>, f: impl Fn(String) + 'static) {
    todo!()
}
