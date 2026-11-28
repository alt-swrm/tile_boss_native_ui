//! Main loop, timers and desktop integration (GCD, NSTimer, NSWorkspace).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr::NonNull;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSProcessInfo, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer, NSURL};

thread_local! {
    static TIMERS: RefCell<HashMap<u32, Retained<NSTimer>>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u32> = const { Cell::new(1) };
}

/// Run `f` once on the main thread, from any thread.
pub fn idle_once(f: impl FnOnce() + Send + 'static) {
    DispatchQueue::main().exec_async(f);
}

struct MainOnly<F>(F);
// SAFETY: only created on the main thread and run by the main queue.
unsafe impl<F> Send for MainOnly<F> {}

/// Run `f` once from the main loop (call on the main thread).
pub fn idle_local(f: impl FnOnce() + 'static) {
    let job = MainOnly(f);
    DispatchQueue::main().exec_async(move || {
        let job = job;
        (job.0)()
    });
}

fn schedule(ms: u32, repeat: bool, f: impl Fn(u32) -> bool + 'static) -> u32 {
    let id = NEXT.with(|n| {
        let id = n.get();
        n.set(id.wrapping_add(1).max(1));
        id
    });
    let block = RcBlock::new(move |_t: NonNull<NSTimer>| {
        if !f(id) || !repeat {
            cancel(id);
        }
    });
    let t =
        unsafe { NSTimer::timerWithTimeInterval_repeats_block(ms as f64 / 1000.0, repeat, &block) };
    unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&t, NSRunLoopCommonModes) };
    TIMERS.with(|m| m.borrow_mut().insert(id, t));
    id
}

/// Run `f` every `ms` milliseconds while it returns true; returns a timer id.
pub fn timeout(ms: u32, f: impl Fn() -> bool + 'static) -> u32 {
    schedule(ms, true, move |_| f())
}

/// Run `f` once after `ms` milliseconds; returns a timer id.
pub fn timeout_once(ms: u32, f: impl FnOnce() + 'static) -> u32 {
    let f = Cell::new(Some(f));
    schedule(ms, false, move |_| {
        if let Some(f) = f.take() {
            f()
        }
        false
    })
}

/// Stop a timer that hasn't fired (or finished) yet.
pub fn cancel(id: u32) {
    if let Some(t) = TIMERS.with(|m| m.borrow_mut().remove(&id)) {
        t.invalidate();
    }
}

/// Open a file or folder with the default application (Finder for folders).
pub fn open_path(path: &str) -> Result<(), String> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    if NSWorkspace::sharedWorkspace().openURL(&url) {
        Ok(())
    } else {
        Err(format!("cannot open {path}"))
    }
}

fn macos_version() -> String {
    let v = NSProcessInfo::processInfo().operatingSystemVersion();
    format!("{}.{}.{}", v.majorVersion, v.minorVersion, v.patchVersion)
}

/// One line for Preferences: which toolkit is in use.
pub fn toolkit_summary() -> String {
    format!("AppKit on macOS {}", macos_version())
}

/// Lines for the About dialog's debug info.
pub fn toolkit_details() -> String {
    format!(
        "toolkit: AppKit\nmacOS {} ({})\n",
        macos_version(),
        std::env::consts::ARCH
    )
}
