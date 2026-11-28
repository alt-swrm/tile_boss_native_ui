//! System file dialogs: NSOpenPanel / NSSavePanel, as sheets on the
//! parent window.

use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSSavePanel};
use objc2_foundation::{NSArray, NSObjectProtocol, NSURL};
use objc2_uniform_type_identifiers::UTType;

use super::super::{Filter, W};
use super::{mtm, ns, window_of};

fn set_dir(p: &NSSavePanel, initial: Option<&str>) {
    if let Some(d) = initial.filter(|d| std::path::Path::new(d).is_dir()) {
        p.setDirectoryURL(Some(&NSURL::fileURLWithPath_isDirectory(&ns(d), true)));
    }
}

/// Content types of a filter's extensions ("*.jpg" → public.jpeg); an
/// unknown extension gets a dynamic type, so it still matches.
fn set_filter(p: &NSSavePanel, filter: Option<&Filter>) {
    let Some(f) = filter else {
        return;
    };
    let types: Vec<Retained<UTType>> = crate::tk::filter_extensions(f)
        .iter()
        .filter_map(|e| UTType::typeWithFilenameExtension(&ns(e)))
        .fold(Vec::new(), |mut v, t| {
            if !v.iter().any(|x: &Retained<UTType>| x.isEqual(Some(&t))) {
                v.push(t);
            }
            v
        });
    if !types.is_empty() {
        p.setAllowedContentTypes(&NSArray::from_retained_slice(&types));
    }
}

fn path_of(u: &NSURL) -> Option<String> {
    u.path().map(|p| p.to_string())
}

/// Show `panel` as a sheet on `parent` (or alone) and call `done(ok)`.
fn show(panel: &NSSavePanel, parent: W, done: impl Fn(bool) + 'static) {
    let block = RcBlock::new(move |resp: isize| done(resp == NSModalResponseOK));
    match window_of(parent) {
        Some(win) => panel.beginSheetModalForWindow_completionHandler(&win, &block),
        None => panel.beginWithCompletionHandler(&block),
    }
}

/// Pick one or more files to open in `initial` (when it exists).
pub fn open(
    parent: W,
    title: &str,
    initial: Option<&str>,
    filter: Option<&Filter>,
    many: bool,
    f: impl Fn(Vec<String>) + 'static,
) {
    let p = NSOpenPanel::openPanel(mtm());
    p.setCanChooseFiles(true);
    p.setCanChooseDirectories(false);
    p.setAllowsMultipleSelection(many);
    p.setMessage(Some(&ns(title)));
    set_dir(&p, initial);
    set_filter(&p, filter);
    let panel = p.clone();
    let f = Rc::new(f);
    show(&p, parent, move |ok| {
        if ok {
            f(panel.URLs().iter().filter_map(|u| path_of(&u)).collect());
        }
    });
}

/// Pick where to save; `name` is the suggested file name.
pub fn save(
    parent: W,
    title: &str,
    initial: Option<&str>,
    filter: Option<&Filter>,
    name: &str,
    f: impl Fn(String) + 'static,
) {
    let p = NSSavePanel::savePanel(mtm());
    p.setMessage(Some(&ns(title)));
    p.setNameFieldStringValue(&ns(name));
    p.setCanCreateDirectories(true);
    set_dir(&p, initial);
    set_filter(&p, filter);
    let panel = p.clone();
    show(&p, parent, move |ok| {
        if ok && let Some(path) = panel.URL().and_then(|u| path_of(&u)) {
            f(path)
        }
    });
}

/// Pick a folder.
pub fn folder(parent: W, title: &str, initial: Option<&str>, f: impl Fn(String) + 'static) {
    let p = NSOpenPanel::openPanel(mtm());
    p.setCanChooseFiles(false);
    p.setCanChooseDirectories(true);
    p.setCanCreateDirectories(true);
    p.setAllowsMultipleSelection(false);
    p.setMessage(Some(&ns(title)));
    set_dir(&p, initial);
    let panel = p.clone();
    show(&p, parent, move |ok| {
        if ok && let Some(path) = panel.URLs().iter().find_map(|u| path_of(&u)) {
            f(path)
        }
    });
}
