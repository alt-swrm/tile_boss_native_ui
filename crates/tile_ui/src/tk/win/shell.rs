//! Application, main window, menu (W1): stub.

use super::super::{Menu, W};

/// Run the Win32 message loop; `activate` builds the UI.
/// Returns the exit code.
pub fn run(_app_id: &str, _name: &str, activate: impl Fn() + 'static) -> i32 {
    todo!()
}

/// Documents the system asks the app to open (on Windows: the command line only, each launch is a new process).
/// Ones that arrived during launch are delivered right away.
pub fn on_open_files(f: impl Fn(Vec<String>) + 'static) {
    todo!()
}

/// The app icon comes from the exe's icon resource on Windows.
pub fn app_icon(_name: &str, _svg: &[u8]) {
    todo!()
}

pub fn quit() {
    todo!()
}

/// Register an application action (menus refer to it by name) with
/// keyboard shortcuts in GTK accelerator syntax (`<Primary>z` = Ctrl+Z).
pub fn action(name: &str, accels: &[&str], f: impl Fn() + 'static) {
    todo!()
}

/// What the main window shows.
pub struct MainWindow<'a> {
    pub title: &'a str,
    pub icon: &'a str,
    pub width: i32,
    pub height: i32,
    /// (name, title, icon, page)
    pub pages: &'a [(&'a str, &'a str, &'a str, W)],
    /// Widgets at the start of the header bar / toolbar.
    pub start: &'a [W],
    /// The main menu.
    pub menu: Menu,
}

/// The parts of the main window the app talks to later.
#[derive(Clone, Copy)]
pub struct Shell {
    pub window: W,
    pub stack: W,
    pub toasts: W,
}

/// Build and show the main window.
pub fn main_window(spec: MainWindow) -> Shell {
    todo!()
}

pub fn show_page(stack: W, name: &str) {
    todo!()
}

pub fn current_page(stack: W) -> String {
    todo!()
}

/// About information.
pub struct About<'a> {
    pub name: &'a str,
    pub icon: &'a str,
    pub version: &'a str,
    pub comments: &'a str,
    pub details: &'a str,
}

pub fn about(_parent: W, a: About) {
    todo!()
}

/// Save `win` (title bar and toolbar included) as PNG.
pub fn screenshot(win: W, path: &str) {
    todo!()
}
