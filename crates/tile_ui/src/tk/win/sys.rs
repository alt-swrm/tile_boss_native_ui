//! Main-thread jobs, timers and desktop integration: a message-only window
//! receives `WM_APP_IDLE` (queued jobs) and `WM_TIMER`; `ShellExecuteW`
//! opens files and folders.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, HWND_MESSAGE, KillTimer, PostMessageW, RegisterClassW,
    SW_SHOWNORMAL, SetTimer, WM_APP, WM_TIMER, WNDCLASSW,
};

use super::{hinst, wide};

/// Posted to the message window: run the queued jobs.
const WM_APP_IDLE: u32 = WM_APP + 1;

type Job = Box<dyn FnOnce() + Send>;
type LocalJob = Box<dyn FnOnce()>;

/// Jobs from any thread.
static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
/// The message window (0 until `init`).
static MSG_HWND: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static LOCAL: RefCell<VecDeque<LocalJob>> = const { RefCell::new(VecDeque::new()) };
    static TIMERS: RefCell<HashMap<u32, Timer>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u32> = const { Cell::new(1) };
}

struct Timer {
    f: std::rc::Rc<dyn Fn() -> bool>,
    repeat: bool,
}

/// Create the message window (UI thread, before the first job).
pub(super) fn init() {
    let class = wide("TkMessages");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(msg_proc),
        hInstance: hinst(),
        lpszClassName: class.as_ptr(),
        // SAFETY: all-zero is valid for the remaining fields.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: valid class description; the window is message-only.
    let h = unsafe {
        RegisterClassW(&wc);
        CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            hinst(),
            std::ptr::null(),
        )
    };
    MSG_HWND.store(h as isize, Ordering::SeqCst);
}

fn msg_hwnd() -> HWND {
    MSG_HWND.load(Ordering::SeqCst) as HWND
}

fn wake() {
    let h = msg_hwnd();
    if !h.is_null() {
        // SAFETY: posting to our own window; fails harmlessly once it's gone.
        unsafe { PostMessageW(h, WM_APP_IDLE, 0, 0) };
    }
}

unsafe extern "system" fn msg_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_APP_IDLE => {
            run_jobs();
            0
        }
        WM_TIMER => {
            fire_timer(wp as u32);
            0
        }
        // SAFETY: default handling of other messages.
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

fn run_jobs() {
    // Jobs queued while these run get their own wake-up.
    let local: Vec<LocalJob> = LOCAL.with(|l| l.borrow_mut().drain(..).collect());
    for j in local {
        j();
    }
    let jobs: Vec<Job> = JOBS
        .lock()
        .map(|mut q| q.drain(..).collect())
        .unwrap_or_default();
    for j in jobs {
        j();
    }
}

/// Run `f` once on the main thread, from any thread.
pub fn idle_once(f: impl FnOnce() + Send + 'static) {
    if let Ok(mut q) = JOBS.lock() {
        q.push_back(Box::new(f));
    }
    wake();
}

/// Run `f` once from the main loop (call on the main thread).
pub fn idle_local(f: impl FnOnce() + 'static) {
    LOCAL.with(|l| l.borrow_mut().push_back(Box::new(f)));
    wake();
}

fn schedule(ms: u32, repeat: bool, f: std::rc::Rc<dyn Fn() -> bool>) -> u32 {
    let id = NEXT.with(|n| {
        let id = n.get();
        n.set(id.wrapping_add(1).max(1));
        id
    });
    TIMERS.with(|t| t.borrow_mut().insert(id, Timer { f, repeat }));
    // SAFETY: timer on our message window, identified by `id`.
    unsafe { SetTimer(msg_hwnd(), id as usize, ms.max(1), None) };
    id
}

fn fire_timer(id: u32) {
    let Some((f, repeat)) = TIMERS.with(|t| t.borrow().get(&id).map(|x| (x.f.clone(), x.repeat)))
    else {
        // SAFETY: stray timer of ours.
        unsafe { KillTimer(msg_hwnd(), id as usize) };
        return;
    };
    if !repeat {
        cancel(id);
    }
    if !f() && repeat {
        cancel(id);
    }
}

/// Run `f` every `ms` milliseconds while it returns true; returns a timer id.
pub fn timeout(ms: u32, f: impl Fn() -> bool + 'static) -> u32 {
    schedule(ms, true, std::rc::Rc::new(f))
}

/// Run `f` once after `ms` milliseconds; returns a timer id.
pub fn timeout_once(ms: u32, f: impl FnOnce() + 'static) -> u32 {
    let f = Cell::new(Some(f));
    schedule(
        ms,
        false,
        std::rc::Rc::new(move || {
            if let Some(f) = f.take() {
                f()
            }
            false
        }),
    )
}

/// Stop a timer that hasn't fired (or finished) yet.
pub fn cancel(id: u32) {
    if TIMERS.with(|t| t.borrow_mut().remove(&id)).is_some() {
        // SAFETY: our own timer id.
        unsafe { KillTimer(msg_hwnd(), id as usize) };
    }
}

/// Open a file or folder with the default application (Explorer for folders).
pub fn open_path(path: &str) -> Result<(), String> {
    let (verb, file) = (wide("open"), wide(path));
    // SAFETY: NUL-terminated strings; no parent window.
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean success.
    if r as usize > 32 {
        Ok(())
    } else {
        Err(format!("cannot open {path}"))
    }
}

/// Put `text` on the clipboard.
pub(super) fn copy_text(text: &str) {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    const CF_UNICODETEXT: u32 = 13;
    let t = wide(text);
    // SAFETY: a movable global block filled with the NUL-terminated text;
    // the clipboard owns it after SetClipboardData succeeds.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, t.len() * 2);
        if !h.is_null() {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(t.as_ptr(), p, t.len());
                GlobalUnlock(h);
                SetClipboardData(CF_UNICODETEXT, h as _);
            }
        }
        CloseClipboard();
    }
}

/// "Windows 11 (build 26100)" / "Windows 10 (build 19045)"; Server builds
/// report the client name of the same kernel.
pub(super) fn windows_version() -> (u32, u32, u32) {
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    type RtlGetVersion = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32;
    let ntdll = wide("ntdll.dll");
    // SAFETY: ntdll is always loaded; RtlGetVersion fills the struct (unlike
    // GetVersionEx it isn't capped by the manifest).
    unsafe {
        let m = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(ntdll.as_ptr());
        let Some(p) = windows_sys::Win32::System::LibraryLoader::GetProcAddress(
            m,
            c"RtlGetVersion".as_ptr().cast(),
        ) else {
            return (0, 0, 0);
        };
        let f: RtlGetVersion = std::mem::transmute(p);
        let mut v: OSVERSIONINFOW = std::mem::zeroed();
        v.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
        f(&mut v);
        (v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber)
    }
}

fn version_text() -> String {
    let (major, _, build) = windows_version();
    let name = if major >= 10 && build >= 22000 {
        "Windows 11"
    } else {
        "Windows 10"
    };
    format!("{name} (build {build})")
}

/// One line for Preferences: which toolkit is in use.
pub fn toolkit_summary() -> String {
    format!("Win32 on {}", version_text())
}

/// Lines for the About dialog's debug info.
pub fn toolkit_details() -> String {
    format!(
        "toolkit: Win32 (Common Controls 6)\n{} ({})\n",
        version_text(),
        std::env::consts::ARCH
    )
}

// --- File association ----------------------------------------------------------------

/// `HKCU\Software\Classes\<key>`.
fn classes_key(key: &str) -> Vec<u16> {
    wide(&format!("Software\\Classes\\{key}"))
}

/// A string value under `HKCU\Software\Classes` (None when missing).
fn read_class_value(key: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let (k, n) = (classes_key(key), wide(name));
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: reads at most `size` bytes into buf.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            k.as_ptr(),
            if name.is_empty() {
                std::ptr::null()
            } else {
                n.as_ptr()
            },
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if r != 0 {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
}

fn this_exe() -> Result<String, String> {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

/// Whether `.tbalbum` / `.tblayout` open with this copy.
pub fn file_types_state() -> crate::model::assoc::State {
    let exe = this_exe().unwrap_or_default();
    let cmd = read_class_value(&crate::model::assoc::command_key(), "");
    crate::model::assoc::state(cmd.as_deref(), &exe)
}

/// Tell Explorer the associations changed (icons, Open with).
fn assoc_changed() {
    use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    // SAFETY: a notification without items.
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
}

/// Open `.tbalbum` / `.tblayout` with this exe (per user, no admin).
pub fn register_file_types() -> Result<(), String> {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };
    let exe = this_exe()?;
    for v in crate::model::assoc::values(&exe) {
        let (k, n, d) = (classes_key(&v.key), wide(&v.name), wide(&v.data));
        let mut h: HKEY = std::ptr::null_mut();
        // SAFETY: creates / opens a key of the current user, sets one
        // string value (length in bytes including the NUL), closes it.
        let r = unsafe {
            let r = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                k.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut h,
                std::ptr::null_mut(),
            );
            if r == 0 {
                let r = RegSetValueExW(
                    h,
                    if v.name.is_empty() {
                        std::ptr::null()
                    } else {
                        n.as_ptr()
                    },
                    0,
                    REG_SZ,
                    d.as_ptr().cast(),
                    (d.len() * 2) as u32,
                );
                RegCloseKey(h);
                r
            } else {
                r
            }
        };
        if r != 0 {
            return Err(format!(
                "cannot write HKCU\\Software\\Classes\\{} ({r})",
                v.key
            ));
        }
    }
    assoc_changed();
    Ok(())
}

/// Undo [`register_file_types`]: our ProgIDs, and the extensions while
/// they still point to them.
pub fn unregister_file_types() -> Result<(), String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};
    let delete = |key: &str| -> Result<(), String> {
        let k = classes_key(key);
        // SAFETY: deletes a key of the current user (missing is fine).
        let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr()) };
        if r == 0 || r == 2 {
            // 2: ERROR_FILE_NOT_FOUND
            Ok(())
        } else {
            Err(format!(
                "cannot remove HKCU\\Software\\Classes\\{key} ({r})"
            ))
        }
    };
    for (ext, progid, _) in crate::model::assoc::TYPES {
        let ext_key = format!(".{ext}");
        if read_class_value(&ext_key, "").as_deref() == Some(progid) {
            delete(&ext_key)?;
        }
        delete(progid)?;
    }
    assoc_changed();
    Ok(())
}
