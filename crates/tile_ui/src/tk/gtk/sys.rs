//! Main loop, timers and desktop integration (GLib / GIO).

use gdl::{cs, gio, gobject};

/// Run `f` once on the main thread, from any thread.
pub fn idle_once(f: impl FnOnce() + Send + 'static) {
    gdl::idle_once(f)
}

/// Run `f` once from the main loop (call on the main thread).
pub fn idle_local(f: impl FnOnce() + 'static) {
    gdl::idle_once_local(f)
}

/// Run `f` every `ms` milliseconds while it returns true; returns a timer id.
pub fn timeout(ms: u32, f: impl Fn() -> bool + 'static) -> u32 {
    gdl::timeout(ms, f)
}

/// Run `f` once after `ms` milliseconds; returns a timer id.
pub fn timeout_once(ms: u32, f: impl FnOnce() + 'static) -> u32 {
    gdl::timeout_once(ms, f)
}

/// Stop a timer that hasn't fired (or finished) yet.
pub fn cancel(id: u32) {
    gdl::source_remove(id)
}

/// Open a file or folder with the desktop's default application.
pub fn open_path(path: &str) -> Result<(), String> {
    let c = cs(path);
    unsafe {
        let f = gio::g_file_new_for_path(c.as_ptr());
        let uri = gdl::take_cstr(gio::g_file_get_uri(f));
        gobject::g_object_unref(f);
        let u = cs(&uri);
        let mut err = std::ptr::null_mut();
        if gio::g_app_info_launch_default_for_uri(u.as_ptr(), std::ptr::null_mut(), &mut err) == 0 {
            return Err(gdl::take_error(err));
        }
    }
    Ok(())
}

/// One line for Preferences: which toolkit is in use.
pub fn toolkit_summary() -> String {
    let (ma, mi, mc) = gdl::gtk_version();
    match gdl::tier() {
        gdl::Tier::Adw(m) => format!("libadwaita 1.{m} on GTK {ma}.{mi}.{mc}"),
        gdl::Tier::Gtk4 => format!("GTK {ma}.{mi}.{mc} (libadwaita not found)"),
        gdl::Tier::Gtk3 => format!("GTK {ma}.{mi}.{mc}"),
    }
}

/// Lines for the About dialog's debug info.
pub fn toolkit_details() -> String {
    let (ma, mi, mc) = gdl::gtk_version();
    let mut s = format!(
        "toolkit: {:?}\nGTK {ma}.{mi}.{mc} ({})\n",
        gdl::tier(),
        gdl::gtk::soname()
    );
    if gdl::is_adw() {
        unsafe {
            s += &format!(
                "libadwaita {}.{}.{}\n",
                gdl::adw::adw_get_major_version(),
                gdl::adw::adw_get_minor_version(),
                gdl::adw::adw_get_micro_version()
            );
        }
    }
    s
}
