//! A small toolkit-neutral widget layer.
//!
//! Pages are written once against these functions. The backend picks the
//! native calls: `gtk` (GTK 3, GTK 4, libadwaita, loaded at runtime) on
//! Linux, `mac` (AppKit) on macOS. This module holds what all backends
//! share: widget handle, enums, the menu model, the segmented control built
//! from toggles, and drawing helpers.
//!
//! Value callbacks are not called for changes made inside [`quietly`], so
//! refreshing widgets from state never feeds back into state.

pub mod draw;
pub mod input;

#[cfg(not(target_os = "macos"))]
mod gtk;
#[cfg(not(target_os = "macos"))]
use gtk as backend;
#[cfg(not(target_os = "macos"))]
pub use gtk::*;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as backend;
#[cfg(target_os = "macos")]
pub use mac::*;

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

/// Mutually exclusive toggle buttons (a segmented control).
pub struct Segmented {
    pub widget: W,
    buttons: Vec<W>,
}

impl Segmented {
    pub fn new(items: &[&str], selected: usize, f: impl Fn(usize) + 'static) -> Segmented {
        let row = linked();
        let f = std::rc::Rc::new(f);
        let buttons: std::rc::Rc<std::cell::RefCell<Vec<W>>> = Default::default();
        for (i, it) in items.iter().enumerate() {
            let f = f.clone();
            let bs = buttons.clone();
            let b = toggle(it, i == selected, move |on| {
                let bs = bs.borrow();
                if on {
                    quietly(|| {
                        for (j, b) in bs.iter().enumerate() {
                            if j != i {
                                set_toggle(*b, false);
                            }
                        }
                    });
                    f(i);
                } else {
                    // Clicking the active one keeps it active.
                    quietly(|| set_toggle(bs[i], true));
                }
            });
            add(row, b);
            buttons.borrow_mut().push(b);
        }
        let list = buttons.borrow().clone();
        Segmented {
            widget: row,
            buttons: list,
        }
    }

    pub fn set(&self, i: usize) {
        quietly(|| {
            for (j, b) in self.buttons.iter().enumerate() {
                set_toggle(*b, j == i);
            }
        })
    }
}

/// A file type filter for file dialogs: name and glob patterns ("*.jpg").
pub struct Filter<'a> {
    pub name: &'a str,
    pub patterns: &'a [&'a str],
}
