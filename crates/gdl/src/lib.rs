//! gdl — GTK 3 / GTK 4 / libadwaita loaded at runtime.
//!
//! [`init`] picks the best toolkit present: libadwaita (on GTK 4), plain
//! GTK 4, or GTK 3, and loads GLib, cairo and pango. GTK 3 and GTK 4 are never
//! both loaded (they can't share a process).
//!
//! The raw declarations live in [`libs`]; this module adds the few safe-ish
//! helpers every caller needs: C strings, signal closures, properties,
//! main-loop callbacks.

// Widget and object pointers are GTK handles, checked by GTK itself.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

pub mod dynlib;
pub mod libs;
pub mod types;

use std::cell::Cell;
use std::ffi::{CStr, CString, c_char};
use std::sync::OnceLock;

pub use libs::*;
pub use types::*;

/// The toolkit in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Gtk3,
    Gtk4,
    /// libadwaita on GTK 4, with its minor version (1.x).
    Adw(u32),
}

static TIER: OnceLock<Tier> = OnceLock::new();

/// The tier chosen by [`init`].
pub fn tier() -> Tier {
    *TIER.get().expect("gdl::init was not called")
}

pub fn is_gtk4() -> bool {
    !matches!(tier(), Tier::Gtk3)
}

pub fn is_adw() -> bool {
    matches!(tier(), Tier::Adw(_))
}

/// libadwaita is in use and at least 1.`minor`.
pub fn adw_at_least(minor: u32) -> bool {
    matches!(tier(), Tier::Adw(m) if m >= minor)
}

/// GTK version (major, minor, micro).
pub fn gtk_version() -> (u32, u32, u32) {
    unsafe {
        (
            gtk::gtk_get_major_version(),
            gtk::gtk_get_minor_version(),
            gtk::gtk_get_micro_version(),
        )
    }
}

/// Load the libraries. `force`: "adw", "gtk4" or "gtk3" (else best available).
pub fn init(force: Option<&str>) -> Result<Tier, String> {
    if let Some(t) = TIER.get() {
        return Ok(*t);
    }
    glib::load()?;
    gobject::load()?;
    gio::load()?;

    let want = force.unwrap_or("");
    let mut errors = Vec::new();
    let mut tier = None;
    if want.is_empty() || want == "adw" || want == "gtk4" {
        match load_gtk4() {
            Ok(()) => {
                tier = Some(Tier::Gtk4);
                if want != "gtk4" {
                    match adw::load() {
                        Ok(()) => tier = Some(Tier::Adw(unsafe { adw::adw_get_minor_version() })),
                        Err(e) => errors.push(format!("libadwaita: {e}")),
                    }
                }
            }
            Err(e) => errors.push(format!("GTK 4: {e}")),
        }
    }
    if tier.is_none() && (want.is_empty() || want == "gtk3") {
        match load_gtk3() {
            Ok(()) => tier = Some(Tier::Gtk3),
            Err(e) => errors.push(format!("GTK 3: {e}")),
        }
    }
    let Some(tier) = tier else {
        return Err(format!("no usable GTK found ({})", errors.join("; ")));
    };
    if want == "adw" && !matches!(tier, Tier::Adw(_)) {
        return Err(format!(
            "libadwaita requested but not usable ({})",
            errors.join("; ")
        ));
    }
    cairo::load()?;
    pango::load()?;
    pangocairo::load()?;
    let _ = TIER.set(tier);
    Ok(tier)
}

fn load_gtk4() -> Result<(), String> {
    gtk4::load()?;
    gtk::load_from(&["libgtk-4.so.1"])
}

fn load_gtk3() -> Result<(), String> {
    gtk3::load()?;
    gdk3::load()?;
    gtk::load_from(&["libgtk-3.so.0"])
}

// --- Strings -----------------------------------------------------------------

/// A nul-terminated copy of `s` (interior nuls are dropped).
pub fn cs(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}

/// Borrowed C string → String (empty for null).
pub fn from_cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

/// Owned (g_malloc'ed) C string → String, freeing it.
pub fn take_cstr(p: *mut c_char) -> String {
    let s = from_cstr(p);
    if !p.is_null() {
        unsafe { glib::g_free(p.cast()) };
    }
    s
}

/// A GError's message, freeing it.
pub fn take_error(e: *mut GError) -> String {
    if e.is_null() {
        return "unknown error".into();
    }
    let msg = from_cstr(unsafe { (*e).message });
    unsafe { glib::g_error_free(e) };
    msg
}

/// Escape text for Pango markup.
pub fn markup_escape(s: &str) -> String {
    let c = cs(s);
    take_cstr(unsafe { glib::g_markup_escape_text(c.as_ptr(), -1) })
}

// --- Signals -----------------------------------------------------------------

// Programmatic widget updates set this so change handlers can ignore them.
thread_local! {
    static SYNCING: Cell<u32> = const { Cell::new(0) };
}

/// Run `f` with [`syncing`] true: value changes made by code, not the user.
pub fn quietly<R>(f: impl FnOnce() -> R) -> R {
    SYNCING.with(|s| s.set(s.get() + 1));
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            SYNCING.with(|s| s.set(s.get() - 1));
        }
    }
    let _g = Guard;
    f()
}

/// True inside [`quietly`].
pub fn syncing() -> bool {
    SYNCING.with(|s| s.get() > 0)
}

unsafe extern "C" fn drop_closure<F>(data: P, _closure: P) {
    drop(unsafe { Box::from_raw(data as *mut F) });
}

unsafe extern "C" fn drop_box<F>(data: P) {
    drop(unsafe { Box::from_raw(data as *mut F) });
}

fn connect_raw<F>(obj: P, signal: &str, tramp: GCallback, f: F) -> Gulong {
    let sig = cs(signal);
    let data = Box::into_raw(Box::new(f)) as P;
    unsafe {
        gobject::g_signal_connect_data(obj, sig.as_ptr(), tramp, data, Some(drop_closure::<F>), 0)
    }
}

/// `void handler(instance, data)`.
pub fn on<F: Fn() + 'static>(obj: P, signal: &str, f: F) -> Gulong {
    unsafe extern "C" fn tramp<F: Fn() + 'static>(_i: P, data: P) {
        guard(|| unsafe { &*(data as *const F) }());
    }
    connect_raw(obj, signal, tramp::<F> as GCallback, f)
}

/// `gboolean handler(instance, data)` (close-request...).
pub fn on_bool<F: Fn() -> bool + 'static>(obj: P, signal: &str, f: F) -> Gulong {
    unsafe extern "C" fn tramp<F: Fn() -> bool + 'static>(_i: P, data: P) -> B {
        guard(|| unsafe { &*(data as *const F) }()) as B
    }
    connect_raw(obj, signal, tramp::<F> as GCallback, f)
}

/// `void handler(instance, gpointer arg, data)`: notify::x (pspec), row-activated (row)...
pub fn on_ptr<F: Fn(P) + 'static>(obj: P, signal: &str, f: F) -> Gulong {
    unsafe extern "C" fn tramp<F: Fn(P) + 'static>(_i: P, a: P, data: P) {
        guard(|| unsafe { &*(data as *const F) }(a));
    }
    connect_raw(obj, signal, tramp::<F> as GCallback, f)
}

/// `gboolean handler(instance, gpointer arg, data)`: GTK 3 draw (cairo_t), delete-event.
pub fn on_ptr_bool<F: Fn(P) -> bool + 'static>(obj: P, signal: &str, f: F) -> Gulong {
    unsafe extern "C" fn tramp<F: Fn(P) -> bool + 'static>(_i: P, a: P, data: P) -> B {
        guard(|| unsafe { &*(data as *const F) }(a)) as B
    }
    connect_raw(obj, signal, tramp::<F> as GCallback, f)
}

/// `void handler(instance, gint, data)`: native dialog response.
pub fn on_int<F: Fn(i32) + 'static>(obj: P, signal: &str, f: F) -> Gulong {
    unsafe extern "C" fn tramp<F: Fn(i32) + 'static>(_i: P, a: i32, data: P) {
        guard(|| unsafe { &*(data as *const F) }(a));
    }
    connect_raw(obj, signal, tramp::<F> as GCallback, f)
}

/// `void handler(instance, const char*, data)`: AdwMessageDialog/AlertDialog response.
pub fn on_str<F: Fn(String) + 'static>(obj: P, signal: &str, f: F) -> Gulong {
    unsafe extern "C" fn tramp<F: Fn(String) + 'static>(_i: P, a: S, data: P) {
        let s = from_cstr(a);
        guard(|| unsafe { &*(data as *const F) }(s));
    }
    connect_raw(obj, signal, tramp::<F> as GCallback, f)
}

/// `void handler(instance, gdouble, data)`: zoom scale-changed.
pub fn on_f64<F: Fn(f64) + 'static>(obj: P, signal: &str, f: F) -> Gulong {
    unsafe extern "C" fn tramp<F: Fn(f64) + 'static>(_i: P, a: f64, data: P) {
        guard(|| unsafe { &*(data as *const F) }(a));
    }
    connect_raw(obj, signal, tramp::<F> as GCallback, f)
}

/// `void handler(instance, gdouble, gdouble, data)`: drag-begin/update/end, motion, rotate angle-changed.
pub fn on_f64_f64<F: Fn(f64, f64) + 'static>(obj: P, signal: &str, f: F) -> Gulong {
    unsafe extern "C" fn tramp<F: Fn(f64, f64) + 'static>(_i: P, a: f64, b: f64, data: P) {
        guard(|| unsafe { &*(data as *const F) }(a, b));
    }
    connect_raw(obj, signal, tramp::<F> as GCallback, f)
}

/// `gboolean handler(instance, gdouble, gdouble, data)`: scroll.
pub fn on_f64_f64_bool<F: Fn(f64, f64) -> bool + 'static>(obj: P, signal: &str, f: F) -> Gulong {
    unsafe extern "C" fn tramp<F: Fn(f64, f64) -> bool + 'static>(
        _i: P,
        a: f64,
        b: f64,
        data: P,
    ) -> B {
        guard(|| unsafe { &*(data as *const F) }(a, b)) as B
    }
    connect_raw(obj, signal, tramp::<F> as GCallback, f)
}

/// `void handler(instance, gint n_press, gdouble x, gdouble y, data)`: click pressed/released.
pub fn on_press<F: Fn(i32, f64, f64) + 'static>(obj: P, signal: &str, f: F) -> Gulong {
    unsafe extern "C" fn tramp<F: Fn(i32, f64, f64) + 'static>(
        _i: P,
        n: i32,
        x: f64,
        y: f64,
        data: P,
    ) {
        guard(|| unsafe { &*(data as *const F) }(n, x, y));
    }
    connect_raw(obj, signal, tramp::<F> as GCallback, f)
}

/// `gboolean handler(instance, guint keyval, guint keycode, GdkModifierType, data)`: key-pressed.
pub fn on_key<F: Fn(u32, u32, u32) -> bool + 'static>(obj: P, signal: &str, f: F) -> Gulong {
    unsafe extern "C" fn tramp<F: Fn(u32, u32, u32) -> bool + 'static>(
        _i: P,
        keyval: u32,
        keycode: u32,
        state: u32,
        data: P,
    ) -> B {
        guard(|| unsafe { &*(data as *const F) }(keyval, keycode, state)) as B
    }
    connect_raw(obj, signal, tramp::<F> as GCallback, f)
}

/// GAction `activate(action, GVariant *parameter, data)`.
pub fn on_activate<F: Fn(P) + 'static>(action: P, f: F) -> Gulong {
    on_ptr(action, "activate", f)
}

/// Abort instead of unwinding across C frames.
fn guard<R>(f: impl FnOnce() -> R) -> R {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => v,
        Err(_) => std::process::abort(),
    }
}

pub fn block(obj: P, id: Gulong) {
    unsafe { gobject::g_signal_handler_block(obj, id) }
}

pub fn unblock(obj: P, id: Gulong) {
    unsafe { gobject::g_signal_handler_unblock(obj, id) }
}

pub fn disconnect(obj: P, id: Gulong) {
    unsafe { gobject::g_signal_handler_disconnect(obj, id) }
}

// --- GTK 4 drawing area ------------------------------------------------------

/// `gtk_drawing_area_set_draw_func` with a closure `(cr, width, height)`.
pub fn set_draw_func<F: Fn(P, i32, i32) + 'static>(area: P, f: F) {
    unsafe extern "C" fn tramp<F: Fn(P, i32, i32) + 'static>(
        _a: P,
        cr: P,
        w: i32,
        h: i32,
        data: P,
    ) {
        guard(|| unsafe { &*(data as *const F) }(cr, w, h));
    }
    let data = Box::into_raw(Box::new(f)) as P;
    unsafe {
        gtk4::gtk_drawing_area_set_draw_func(area, Some(tramp::<F>), data, Some(drop_box::<F>))
    }
}

// --- Main loop ---------------------------------------------------------------

/// Run `f` once on the GTK main thread, from any thread.
pub fn idle_once<F: FnOnce() + Send + 'static>(f: F) {
    unsafe extern "C" fn tramp<F: FnOnce() + Send + 'static>(data: P) -> B {
        let slot = unsafe { &mut *(data as *mut Option<F>) };
        if let Some(f) = slot.take() {
            guard(f);
        }
        FALSE
    }
    let data = Box::into_raw(Box::new(Some(f))) as P;
    unsafe {
        glib::g_idle_add_full(200, Some(tramp::<F>), data, Some(drop_box::<Option<F>>));
    }
}

/// Run `f` once from the main loop (call on the main thread only).
pub fn idle_once_local<F: FnOnce() + 'static>(f: F) {
    unsafe extern "C" fn tramp<F: FnOnce() + 'static>(data: P) -> B {
        let slot = unsafe { &mut *(data as *mut Option<F>) };
        if let Some(f) = slot.take() {
            guard(f);
        }
        FALSE
    }
    let data = Box::into_raw(Box::new(Some(f))) as P;
    unsafe {
        glib::g_idle_add_full(200, Some(tramp::<F>), data, Some(drop_box::<Option<F>>));
    }
}

/// Run `f` every `ms` milliseconds on the main thread while it returns true.
/// Returns the source id (for [`source_remove`]).
pub fn timeout<F: Fn() -> bool + 'static>(ms: u32, f: F) -> u32 {
    unsafe extern "C" fn tramp<F: Fn() -> bool + 'static>(data: P) -> B {
        guard(|| unsafe { &*(data as *const F) }()) as B
    }
    let data = Box::into_raw(Box::new(f)) as P;
    unsafe { glib::g_timeout_add_full(0, ms, Some(tramp::<F>), data, Some(drop_box::<F>)) }
}

/// Run `f` once after `ms` milliseconds on the main thread.
pub fn timeout_once<F: FnOnce() + 'static>(ms: u32, f: F) -> u32 {
    let cell = Cell::new(Some(f));
    timeout(ms, move || {
        if let Some(f) = cell.take() {
            f();
        }
        false
    })
}

pub fn source_remove(id: u32) {
    unsafe {
        glib::g_source_remove(id);
    }
}

/// `GAsyncReadyCallback` with a one-shot closure `(source, result)`.
pub fn async_callback<F: FnOnce(P, P) + 'static>(f: F) -> (GAsyncReadyCallback, P) {
    unsafe extern "C" fn tramp<F: FnOnce(P, P) + 'static>(src: P, res: P, data: P) {
        let f = unsafe { Box::from_raw(data as *mut F) };
        guard(move || f(src, res));
    }
    (Some(tramp::<F>), Box::into_raw(Box::new(f)) as P)
}

// --- Objects & properties ----------------------------------------------------

/// Owned GObject reference, unref'ed on drop.
pub struct Obj(pub P);

impl Obj {
    /// Take ownership of a full reference.
    pub fn take(p: P) -> Obj {
        Obj(p)
    }

    /// Add a reference.
    pub fn retain(p: P) -> Obj {
        unsafe { gobject::g_object_ref(p) };
        Obj(p)
    }

    pub fn ptr(&self) -> P {
        self.0
    }
}

impl Drop for Obj {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { gobject::g_object_unref(self.0) }
        }
    }
}

/// A property value for [`set_prop`].
pub enum Val<'a> {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(&'a str),
    Obj(P),
}

/// `g_object_set` for one property; the value is converted to the
/// property's type (int → enum/flags/uint, float → float/double).
pub fn set_prop(obj: P, name: &str, v: Val) {
    unsafe {
        let n = cs(name);
        let class = *(obj as *const P);
        let pspec = gobject::g_object_class_find_property(class, n.as_ptr());
        if pspec.is_null() {
            eprintln!("gdl: no property {name}");
            return;
        }
        // GParamSpec { GTypeInstance; const gchar *name; GParamFlags; GType value_type; ... }
        let value_type = *((pspec as *const u8).add(24) as *const GType);
        let mut gv = GValue::zeroed();
        gobject::g_value_init(&mut gv, value_type);
        let fundamental = gobject::g_type_fundamental(value_type);
        let s;
        match (v, fundamental) {
            (Val::Bool(b), _) => gobject::g_value_set_boolean(&mut gv, b as B),
            (Val::Int(i), G_TYPE_ENUM) => gobject::g_value_set_enum(&mut gv, i as i32),
            (Val::Int(i), G_TYPE_FLAGS) => gobject::g_value_set_flags(&mut gv, i as u32),
            (Val::Int(i), G_TYPE_UINT) => gobject::g_value_set_uint(&mut gv, i as u32),
            (Val::Int(i), G_TYPE_DOUBLE) => gobject::g_value_set_double(&mut gv, i as f64),
            (Val::Int(i), _) => gobject::g_value_set_int(&mut gv, i as i32),
            (Val::Float(f), G_TYPE_FLOAT) => gobject::g_value_set_float(&mut gv, f as f32),
            (Val::Float(f), _) => gobject::g_value_set_double(&mut gv, f),
            (Val::Str(t), _) => {
                s = cs(t);
                gobject::g_value_set_string(&mut gv, s.as_ptr())
            }
            (Val::Obj(o), _) => gobject::g_value_set_object(&mut gv, o),
        }
        gobject::g_object_set_property(obj, n.as_ptr(), &gv);
        gobject::g_value_unset(&mut gv);
    }
}

/// Attach owned Rust data to an object (dropped with the object).
pub fn set_data<T: 'static>(obj: P, key: &str, value: T) {
    let k = cs(key);
    let data = Box::into_raw(Box::new(value)) as P;
    unsafe { gobject::g_object_set_data_full(obj, k.as_ptr(), data, Some(drop_box::<T>)) }
}

/// Keep `other` alive as long as `obj` (GTK 3 gestures aren't owned by their widget).
pub fn keep_alive(obj: P, key: &str, other: P) {
    let k = cs(key);
    unsafe extern "C" fn unref(p: P) {
        unsafe { gobject::g_object_unref(p) }
    }
    unsafe { gobject::g_object_set_data_full(obj, k.as_ptr(), other, Some(unref)) }
}
