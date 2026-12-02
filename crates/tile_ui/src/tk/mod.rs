//! A small toolkit-neutral widget layer.
//!
//! Pages are written once against these functions. The backend picks the
//! native calls: `gtk` (GTK 3, GTK 4, libadwaita, loaded at runtime) on
//! Linux, `mac` (AppKit) on macOS, `win` (Win32) on Windows. This module holds what all backends
//! share: widget handle, enums, the menu model, the segmented control built
//! from toggles, and drawing helpers.
//!
//! Value callbacks are not called for changes made inside [`quietly`], so
//! refreshing widgets from state never feeds back into state.

pub mod draw;
pub mod input;
mod layout;

#[cfg(all(unix, not(target_os = "macos")))]
mod gtk;
#[cfg(all(unix, not(target_os = "macos")))]
use gtk as backend;
#[cfg(all(unix, not(target_os = "macos")))]
pub use gtk::*;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as backend;
#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as backend;
#[cfg(windows)]
pub use win::*;

/// A native widget handle (owned by its parent in the widget tree).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct W(pub *mut std::ffi::c_void);

impl W {
    pub const NULL: W = W(std::ptr::null_mut());

    pub fn is_null(self) -> bool {
        self.0.is_null()
    }
}

pub const HORIZONTAL: i32 = 0;
pub const VERTICAL: i32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Fill = 0,
    Start = 1,
    End = 2,
    Center = 3,
}

pub const POLICY_ALWAYS: i32 = 0;
pub const POLICY_AUTOMATIC: i32 = 1;
pub const POLICY_NEVER: i32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    System,
    Light,
    Dark,
}

/// Look of an alert button.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Appearance {
    Default,
    Suggested,
    Destructive,
}

/// A menu: items refer to actions registered with [`shell::action`].
#[derive(Debug, Clone, Default)]
pub struct Menu(pub Vec<MenuEntry>);

#[derive(Debug, Clone)]
pub enum MenuEntry {
    /// (label, action name)
    Item(String, String),
    Section(Option<String>, Menu),
    Submenu(String, Menu),
}

impl Menu {
    pub fn new() -> Menu {
        Menu(Vec::new())
    }

    pub fn item(mut self, label: &str, action: &str) -> Menu {
        self.0.push(MenuEntry::Item(label.into(), action.into()));
        self
    }

    pub fn section(mut self, label: Option<&str>, section: Menu) -> Menu {
        self.0
            .push(MenuEntry::Section(label.map(str::to_string), section));
        self
    }

    pub fn submenu(mut self, label: &str, sub: Menu) -> Menu {
        self.0.push(MenuEntry::Submenu(label.into(), sub));
        self
    }
}

/// Built-in icon: an upright print (outlined 2:3 rounded rectangle). Drawn
/// by the GTK backend (themes have no such icon); an SF Symbol on macOS.
pub const ICON_PORTRAIT: &str = "tb-portrait-symbolic";
/// Built-in icon: a landscape print, see [`ICON_PORTRAIT`].
pub const ICON_LANDSCAPE: &str = "tb-landscape-symbolic";

/// Mutually exclusive choices (a segmented control): linked toggle buttons
/// on GTK, `NSSegmentedControl` on macOS.
pub struct Segmented {
    pub widget: W,
    /// The toggle buttons (GTK backend only).
    #[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
    buttons: Vec<W>,
}

impl Segmented {
    pub fn new(items: &[&str], selected: usize, f: impl Fn(usize) + 'static) -> Segmented {
        let items: Vec<(Option<&str>, &str)> = items.iter().map(|t| (None, *t)).collect();
        backend::segmented(&items, selected, f)
    }

    /// Like [`Segmented::new`], each item an (icon name, label) pair.
    pub fn with_icons(
        items: &[(&str, &str)],
        selected: usize,
        f: impl Fn(usize) + 'static,
    ) -> Segmented {
        let items: Vec<(Option<&str>, &str)> = items.iter().map(|(i, t)| (Some(*i), *t)).collect();
        backend::segmented(&items, selected, f)
    }

    /// Select item `i` (without calling the callback).
    pub fn set(&self, i: usize) {
        backend::segmented_set(self, i)
    }
}

/// A file type filter for file dialogs: name and glob patterns ("*.jpg").
pub struct Filter<'a> {
    pub name: &'a str,
    pub patterns: &'a [&'a str],
}

/// Lower-case extensions of a filter's `*.ext` patterns, without duplicates.
pub fn filter_extensions(f: &Filter) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for e in f.patterns.iter().filter_map(|p| p.strip_prefix("*.")) {
        let e = e.to_lowercase();
        if !e.is_empty() && !e.contains(['*', '?', '[']) && !v.contains(&e) {
            v.push(e);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::{Filter, filter_extensions};

    #[test]
    fn extensions_of_filter() {
        let f = Filter {
            name: "Images",
            patterns: &["*.jpg", "*.JPG", "*.heic", "*.HEIC", "*", "photo-*.png"],
        };
        assert_eq!(filter_extensions(&f), ["jpg", "heic"]);
    }
}
