//! System file dialogs: NSOpenPanel / NSSavePanel, as sheets on the
//! parent window.

use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadOnly, Message};
use objc2_app_kit::{NSControl, NSModalResponseOK, NSOpenPanel, NSSavePanel, NSView};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize, NSURL};
use objc2_uniform_type_identifiers::UTType;

use super::super::{Filter, W};
use super::{cast, mtm, ns, window_of};

fn set_dir(p: &NSSavePanel, initial: Option<&str>) {
    if let Some(d) = initial.filter(|d| std::path::Path::new(d).is_dir()) {
        p.setDirectoryURL(Some(&NSURL::fileURLWithPath_isDirectory(&ns(d), true)));
    }
}

/// Content types of a filter's extensions ("*.jpg" → public.jpeg); an
/// unknown extension gets a dynamic type, so it still matches.
fn set_filter(p: &NSSavePanel, f: &Filter) {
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

/// The first filter applies; with more than one, a pop-up below the file
/// list switches between them (NSOpenPanel has no filter menu of its own).
fn set_filters(p: &NSSavePanel, filters: &[Filter]) {
    let Some(first) = filters.first() else {
        return;
    };
    set_filter(p, first);
    if filters.len() < 2 {
        return;
    }
    let owned: Vec<(String, Vec<String>)> = filters
        .iter()
        .map(|f| {
            (
                f.name.to_string(),
                f.patterns.iter().map(|x| x.to_string()).collect(),
            )
        })
        .collect();
    let names: Vec<&str> = filters.iter().map(|f| f.name).collect();
    let weak = Weak::from_retained(&p.retain());
    let pop = super::dropdown(&names, 0, move |i| {
        if let (Some(p), Some((name, pats))) = (weak.load(), owned.get(i)) {
            let patterns: Vec<&str> = pats.iter().map(String::as_str).collect();
            set_filter(
                &p,
                &Filter {
                    name,
                    patterns: &patterns,
                },
            );
        }
    });
    let pv = super::view(pop);
    if let Some(c) = cast::<NSControl>(pop) {
        c.sizeToFit();
    }
    let size = pv.frame().size;
    let box_ = NSView::initWithFrame(
        NSView::alloc(mtm()),
        NSRect::new(
            NSPoint::ZERO,
            NSSize::new(size.width + 40.0, size.height + 16.0),
        ),
    );
    pv.setFrameOrigin(NSPoint::new(20.0, 8.0));
    box_.addSubview(pv);
    p.setAccessoryView(Some(&box_));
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
    filters: &[Filter<'_>],
    many: bool,
    f: impl Fn(Vec<String>) + 'static,
) {
    let p = NSOpenPanel::openPanel(mtm());
    p.setCanChooseFiles(true);
    p.setCanChooseDirectories(false);
    p.setAllowsMultipleSelection(many);
    p.setMessage(Some(&ns(title)));
    set_dir(&p, initial);
    set_filters(&p, filters);
    p.setAccessoryViewDisclosed(true);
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
    filters: &[Filter<'_>],
    name: &str,
    f: impl Fn(String) + 'static,
) {
    let p = NSSavePanel::savePanel(mtm());
    p.setMessage(Some(&ns(title)));
    p.setNameFieldStringValue(&ns(name));
    p.setCanCreateDirectories(true);
    set_dir(&p, initial);
    set_filters(&p, filters);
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
