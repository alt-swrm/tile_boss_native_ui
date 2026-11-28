//! `dlopen`/`dlsym` loader and the `dynlib!` macro that declares a library as
//! a table of function pointers plus C-like free functions calling through it.
//!
//! Nothing here is linked at build time: no headers, `.pc` files or import
//! stubs are needed, the binary only depends on libc (`dlopen` is in libdl on
//! glibc < 2.34, which std already links).

use std::ffi::{CStr, CString, c_void};

/// An open shared library (never closed: GTK can't be unloaded).
pub struct Handle(*mut c_void);

unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Handle {
    /// Open the first of `names` that loads. `RTLD_GLOBAL` so libraries
    /// loaded later (e.g. libadwaita after GTK) resolve against these.
    pub fn open(names: &[&str]) -> Result<(Handle, String), String> {
        let mut errors = Vec::new();
        for name in names {
            let c = CString::new(*name).unwrap();
            let h = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
            if !h.is_null() {
                return Ok((Handle(h), name.to_string()));
            }
            errors.push(dl_error());
        }
        Err(errors.join("; "))
    }

    /// Address of `name` (nul-terminated), or null when missing.
    pub fn sym(&self, name: &CStr) -> *mut c_void {
        unsafe { libc::dlsym(self.0, name.as_ptr()) }
    }
}

fn dl_error() -> String {
    let e = unsafe { libc::dlerror() };
    if e.is_null() {
        "unknown dlopen error".into()
    } else {
        unsafe { CStr::from_ptr(e) }.to_string_lossy().into_owned()
    }
}

/// Declare a runtime-loaded library.
///
/// ```ignore
/// dynlib! {
///     pub mod gtk4 = ["libgtk-4.so.1"] {
///         fn gtk_box_append(b: P, child: P);
///     }
///     optional {
///         fn gtk_widget_set_cursor_from_name(w: P, name: S);
///     }
/// }
/// ```
///
/// Generates `load()`/`load_from()`, `loaded()`, `syms()`, and one
/// `unsafe fn` per symbol. Missing required symbols fail `load`; optional
/// ones are `Option`s (check with `has::name()`), calling a missing one panics.
#[macro_export]
macro_rules! dynlib {
    (
        $(#[$meta:meta])*
        $vis:vis mod $m:ident = [$($so:literal),+ $(,)?] {
            $( fn $f:ident ( $($a:ident : $t:ty),* $(,)? ) $(-> $r:ty)? ; )*
        }
        $( optional {
            $( fn $of:ident ( $($oa:ident : $ot:ty),* $(,)? ) $(-> $or:ty)? ; )*
        } )?
    ) => {
        $(#[$meta])*
        $vis mod $m {
            #![allow(non_snake_case, dead_code, clippy::missing_safety_doc, clippy::too_many_arguments)]
            #[allow(unused_imports)]
            use $crate::types::*;

            pub const SONAMES: &[&str] = &[$($so),+];

            pub struct Syms {
                $( pub $f: unsafe extern "C" fn($($t),*) $(-> $r)?, )*
                $($( pub $of: Option<unsafe extern "C" fn($($ot),*) $(-> $or)?>, )*)?
            }

            static LIB: std::sync::OnceLock<Syms> = std::sync::OnceLock::new();
            static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();

            /// Load from the default sonames.
            pub fn load() -> Result<(), String> {
                load_from(SONAMES)
            }

            /// Load from the first of `names` that opens and has every
            /// required symbol. Loading twice is a no-op.
            pub fn load_from(names: &[&str]) -> Result<(), String> {
                if LIB.get().is_some() {
                    return Ok(());
                }
                let (h, name) = $crate::dynlib::Handle::open(names)?;
                let mut missing: Vec<&str> = Vec::new();
                let syms = unsafe {
                    Syms {
                        $( $f: {
                            let p = h.sym(
                                std::ffi::CStr::from_bytes_with_nul(concat!(stringify!($f), "\0").as_bytes()).unwrap(),
                            );
                            if p.is_null() {
                                missing.push(stringify!($f));
                                std::mem::transmute::<*const (), unsafe extern "C" fn($($t),*) $(-> $r)?>(
                                    $crate::dynlib::missing_symbol as *const ())
                            } else {
                                std::mem::transmute::<*mut std::ffi::c_void, unsafe extern "C" fn($($t),*) $(-> $r)?>(p)
                            }
                        }, )*
                        $($( $of: {
                            let p = h.sym(
                                std::ffi::CStr::from_bytes_with_nul(concat!(stringify!($of), "\0").as_bytes()).unwrap(),
                            );
                            if p.is_null() {
                                None
                            } else {
                                Some(std::mem::transmute::<*mut std::ffi::c_void, unsafe extern "C" fn($($ot),*) $(-> $or)?>(p))
                            }
                        }, )*)?
                    }
                };
                if !missing.is_empty() {
                    return Err(format!("{name}: missing {}", missing.join(", ")));
                }
                let _ = NAME.set(name);
                let _ = LIB.set(syms);
                Ok(())
            }

            pub fn loaded() -> bool {
                LIB.get().is_some()
            }

            /// The soname that was loaded.
            pub fn soname() -> &'static str {
                NAME.get().map(|s| s.as_str()).unwrap_or("")
            }

            #[inline]
            pub fn syms() -> &'static Syms {
                LIB.get().expect(concat!(stringify!($m), " is not loaded"))
            }

            $(
                #[inline]
                pub unsafe fn $f($($a: $t),*) $(-> $r)? {
                    unsafe { (syms().$f)($($a),*) }
                }
            )*

            $($(
                #[inline]
                pub unsafe fn $of($($oa: $ot),*) $(-> $or)? {
                    let f = syms().$of.expect(concat!(stringify!($of), " is not available in this version"));
                    unsafe { f($($oa),*) }
                }
            )*)?

            /// Which optional symbols exist.
            pub mod has {
                $($(
                    pub fn $of() -> bool {
                        super::LIB.get().map(|l| l.$of.is_some()).unwrap_or(false)
                    }
                )*)?
            }
        }
    };
}

/// Stand-in for a missing required symbol (never called: `load` fails first).
pub extern "C" fn missing_symbol() {
    panic!("called a missing dynamic symbol");
}
