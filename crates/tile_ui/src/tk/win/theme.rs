//! Light / dark mode.
//!
//! Our own drawing reads `classes::colors()`, which follows [`is_dark`].
//! Native parts:
//! - title bars: `DWMWA_USE_IMMERSIVE_DARK_MODE` (documented; attribute
//!   20 from build 18985, 19 before, back to 1809);
//! - common controls, scroll bars, tooltips: the `DarkMode_Explorer` /
//!   `DarkMode_CFD` themes, plus colours from `WM_CTLCOLOR*`;
//! - popup menus: uxtheme's app mode (ordinal 135: `SetPreferredAppMode`
//!   from 1903, `AllowDarkModeForApp` in 1809) and `FlushMenuThemes`
//!   (136), as Explorer and Notepad do. These are undocumented, looked up
//!   by ordinal and skipped when missing.
//!
//! Task dialogs stay light (Windows draws them; there is no dark variant).

use std::cell::Cell;

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::Controls::SetWindowTheme;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongPtrW, IsWindowVisible, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetWindowPos, WM_NCACTIVATE, WM_THEMECHANGED,
    WS_HSCROLL, WS_VSCROLL,
};

use super::super::{Scheme, W};
use super::reg::{self, Role};
use super::{hwnd, wide};

thread_local! {
    static SCHEME: Cell<Scheme> = const { Cell::new(Scheme::System) };
    static DARK: Cell<bool> = const { Cell::new(false) };
}

/// Whether the UI is dark now.
pub fn is_dark() -> bool {
    DARK.with(|d| d.get())
}

/// Follow the system, or force light / dark.
pub fn set_scheme(s: Scheme) {
    SCHEME.with(|c| c.set(s));
    apply();
}

/// "Apps" light / dark choice in Windows Settings → Personalization → Colours.
fn system_dark() -> bool {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let mut v: u32 = 1;
    let mut size = 4u32;
    // SAFETY: reads one DWORD into `v`; missing value leaves light.
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut v as *mut u32).cast(),
            &mut size,
        )
    } == 0;
    ok && v == 0
}

fn build() -> u32 {
    super::sys::windows_version().2
}

/// A uxtheme function by ordinal (undocumented dark mode API).
fn uxtheme(ordinal: u16) -> Option<unsafe extern "system" fn() -> isize> {
    if build() < 17763 {
        return None;
    }
    let name = wide("uxtheme.dll");
    // SAFETY: uxtheme is a system DLL (already loaded by comctl32);
    // ordinals are looked up the documented MAKEINTRESOURCE way.
    unsafe {
        let m = LoadLibraryW(name.as_ptr());
        if m.is_null() {
            return None;
        }
        GetProcAddress(m, ordinal as usize as *const u8)
    }
}

/// App-wide mode for menus (ordinal 135) and a menu theme refresh (136).
fn app_mode(dark: bool) {
    if let Some(f) = uxtheme(135) {
        // 1809: AllowDarkModeForApp(BOOL); 1903+: SetPreferredAppMode(
        // Default 0, AllowDark 1, ForceDark 2, ForceLight 3).
        let arg: i32 = if build() < 18362 {
            dark as i32
        } else if dark {
            2
        } else {
            3
        };
        // SAFETY: both variants take one 32-bit argument.
        let f: unsafe extern "system" fn(i32) -> i32 = unsafe { std::mem::transmute(f) };
        unsafe { f(arg) };
    }
    if let Some(f) = uxtheme(136) {
        // SAFETY: FlushMenuThemes(void).
        let f: unsafe extern "system" fn() = unsafe { std::mem::transmute(f) };
        unsafe { f() };
    }
}

/// Dark or light title bar and window mode for a top-level window.
pub(super) fn window(win: W) {
    let dark = is_dark();
    let h = hwnd(win);
    if let Some(f) = uxtheme(133) {
        // SAFETY: AllowDarkModeForWindow(HWND, BOOL).
        let f: unsafe extern "system" fn(HWND, i32) -> i32 = unsafe { std::mem::transmute(f) };
        unsafe { f(h, dark as i32) };
    }
    let attr = if build() >= 18985 { 20 } else { 19 };
    let v: i32 = dark as i32;
    // SAFETY: one BOOL attribute of our window; fails harmlessly on
    // systems without it.
    unsafe {
        DwmSetWindowAttribute(h, attr, (&v as *const i32).cast(), 4);
        // Repaint the frame now, not at the next activation.
        SetWindowPos(
            h,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        // A caption already on screen keeps its old colours until the
        // activation state changes: flip it and back.
        if IsWindowVisible(h) != 0 {
            let active = (GetActiveWindow() == h) as usize;
            SendMessageW(h, WM_NCACTIVATE, active ^ 1, 0);
            SendMessageW(h, WM_NCACTIVATE, active, 0);
        }
    }
}

/// The dark theme for a native control (or back to the default).
pub(super) fn control(w: W) {
    let h = hwnd(w);
    // SAFETY: style bits of our window.
    let style = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32;
    let class = match reg::role(w) {
        Role::Button | Role::Toggle | Role::Check | Role::UpDown | Role::Text => {
            "DarkMode_Explorer"
        }
        Role::Edit | Role::Combo => "DarkMode_CFD",
        // Scrolled windows: dark scroll bars.
        Role::Container if style & (WS_VSCROLL | WS_HSCROLL) != 0 => "DarkMode_Explorer",
        _ => return,
    };
    set_theme(h, class);
}

/// `SetWindowTheme` with the dark class when dark, the default when light.
pub(super) fn set_theme(h: HWND, dark_class: &str) {
    let name = wide(dark_class);
    let dark = is_dark();
    // SAFETY: our window; a null name restores the default theme.
    unsafe {
        if let Some(f) = uxtheme(133) {
            let f: unsafe extern "system" fn(HWND, i32) -> i32 = std::mem::transmute(f);
            f(h, dark as i32);
        }
        SetWindowTheme(
            h,
            if dark {
                name.as_ptr()
            } else {
                std::ptr::null()
            },
            std::ptr::null(),
        );
        SendMessageW(h, WM_THEMECHANGED, 0, 0);
    }
}

/// Work out light / dark and restyle everything that's open.
pub(super) fn apply() {
    let dark = match SCHEME.with(|s| s.get()) {
        Scheme::Light => false,
        Scheme::Dark => true,
        Scheme::System => system_dark(),
    };
    let changed = DARK.with(|d| d.replace(dark)) != dark;
    app_mode(dark);
    if !changed {
        return;
    }
    super::widgets::retheme_tooltips();
    for win in super::windows() {
        window(win);
        for x in reg::subtree(win) {
            control(x);
            super::restyle(x);
        }
        super::classes::invalidate_all(win);
    }
}

/// `WM_SETTINGCHANGE`: the system's light / dark choice may have changed.
pub(super) fn setting_changed(lp: LPARAM) {
    if lp == 0 || SCHEME.with(|s| s.get()) != Scheme::System {
        return;
    }
    // SAFETY: for this message lParam is a NUL-terminated string (or 0).
    let name = unsafe {
        let p = lp as *const u16;
        let n = (0..64).take_while(|i| *p.add(*i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    };
    if name == "ImmersiveColorSet" {
        apply();
    }
}
