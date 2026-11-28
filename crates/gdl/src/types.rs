//! C types used in the declarations. Every GObject is an untyped pointer:
//! GTK's inheritance would need casts everywhere anyway.

use std::ffi::{c_char, c_ulong, c_void};

/// Any object / struct pointer.
pub type P = *mut c_void;
/// A C string (input).
pub type S = *const c_char;
/// gboolean.
pub type B = i32;
pub type GType = usize;
pub type GQuark = u32;
pub type Gulong = c_ulong;
/// Callback pointer passed to `g_signal_connect_data` (cast to the real type).
pub type GCallback = *const c_void;
pub type GDestroyNotify = Option<unsafe extern "C" fn(P)>;
pub type GClosureNotify = Option<unsafe extern "C" fn(P, P)>;
pub type GSourceFunc = Option<unsafe extern "C" fn(P) -> B>;
pub type GAsyncReadyCallback = Option<unsafe extern "C" fn(P, P, P)>;
/// GtkDrawingAreaDrawFunc (GTK 4).
pub type DrawFunc = Option<unsafe extern "C" fn(P, P, i32, i32, P)>;

pub const TRUE: B = 1;
pub const FALSE: B = 0;

/// `GValue`: a type tag and two 64-bit data words.
#[repr(C)]
pub struct GValue {
    pub g_type: GType,
    pub data: [u64; 2],
}

impl GValue {
    pub const fn zeroed() -> Self {
        GValue {
            g_type: 0,
            data: [0; 2],
        }
    }
}

/// `GError`.
#[repr(C)]
pub struct GError {
    pub domain: GQuark,
    pub code: i32,
    pub message: *mut c_char,
}

/// `GList` / `GSList` node (GSList simply has no `prev`; only `data`/`next`
/// are read, and in GSList `next` directly follows `data` too).
#[repr(C)]
pub struct GSList {
    pub data: P,
    pub next: *mut GSList,
}

/// `GdkRGBA` (GTK 3 and 4: four doubles in GTK 3, four floats in GTK 4).
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Rgba4 {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Rgba3 {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub alpha: f64,
}

// Fundamental GTypes (G_TYPE_MAKE_FUNDAMENTAL(n) = n << 2).
pub const G_TYPE_BOOLEAN: GType = 5 << 2;
pub const G_TYPE_INT: GType = 6 << 2;
pub const G_TYPE_UINT: GType = 7 << 2;
pub const G_TYPE_LONG: GType = 8 << 2;
pub const G_TYPE_ULONG: GType = 9 << 2;
pub const G_TYPE_INT64: GType = 10 << 2;
pub const G_TYPE_UINT64: GType = 11 << 2;
pub const G_TYPE_ENUM: GType = 12 << 2;
pub const G_TYPE_FLAGS: GType = 13 << 2;
pub const G_TYPE_FLOAT: GType = 14 << 2;
pub const G_TYPE_DOUBLE: GType = 15 << 2;
pub const G_TYPE_STRING: GType = 16 << 2;
pub const G_TYPE_OBJECT: GType = 20 << 2;
