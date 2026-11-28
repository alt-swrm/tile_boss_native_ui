//! Album templates: where every visible pocket window sits on a spread.
//!
//! Only the visible windows matter for picture continuity, so a template is
//! described by what the user can measure with a ruler: pocket sizes, gaps
//! between visible areas, the spine gap and how much of each print the
//! pocket hides.

pub mod model;
pub mod presets;
pub mod resolve;

pub use model::*;
pub use presets::album_presets;
pub use resolve::{PageSide, ResolvedSlot, ResolvedSpread, TemplateError, resolve, to_freeform};
