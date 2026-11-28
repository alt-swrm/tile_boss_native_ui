//! tile_core — image pipeline and layout geometry for Tile Boss.
//!
//! Pure Rust logic, unit-tested on its own; the UI calls it directly.

pub mod browse;
pub mod compose;
pub mod export;
pub mod geometry;
pub mod imaging;
pub mod layout;

/// Version of the core, shown in the About dialog.
pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
