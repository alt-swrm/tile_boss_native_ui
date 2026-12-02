//! Tile Boss: GTK / libadwaita loaded at runtime on Linux, AppKit on macOS,
//! Win32 on Windows; everything else built in.

// No console window on Windows (scripted runs still get redirected stdout/stderr).
#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(tile_ui::run());
}
