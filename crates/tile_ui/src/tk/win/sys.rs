//! Main loop, timers, opening files (W1): stub.

/// Run `f` once on the main thread, from any thread.
pub fn idle_once(f: impl FnOnce() + Send + 'static) {
    todo!()
}

/// Run `f` once from the main loop (call on the main thread).
pub fn idle_local(f: impl FnOnce() + 'static) {
    todo!()
}

/// Run `f` every `ms` milliseconds while it returns true; returns a timer id.
pub fn timeout(ms: u32, f: impl Fn() -> bool + 'static) -> u32 {
    todo!()
}

/// Run `f` once after `ms` milliseconds; returns a timer id.
pub fn timeout_once(ms: u32, f: impl FnOnce() + 'static) -> u32 {
    todo!()
}

/// Stop a timer that hasn't fired (or finished) yet.
pub fn cancel(id: u32) {
    todo!()
}

/// Open a file or folder with the default application (Explorer for folders).
pub fn open_path(path: &str) -> Result<(), String> {
    todo!()
}

/// One line for Preferences: which toolkit is in use.
pub fn toolkit_summary() -> String {
    todo!()
}

/// Lines for the About dialog's debug info.
pub fn toolkit_details() -> String {
    todo!()
}
