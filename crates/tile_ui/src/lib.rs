//! Tile Boss user interface: one set of pages over GTK 3, GTK 4 or
//! libadwaita, whichever the system has (see `gdl`).

// Widget pointers are GTK handles, checked by GTK itself.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

pub mod actions;
pub mod app;
pub mod browser;
pub mod canvas;
pub mod errors;
pub mod export;
pub mod filedlg;
pub mod model;
pub mod photos;
pub mod prefs;
pub mod spreads;
pub mod style;
pub mod template;
pub mod testing;
pub mod thumbs;
pub mod tk;

pub use app::run;
