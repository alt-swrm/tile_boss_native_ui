//! Application shell: message loop, actions with Ctrl shortcuts, the main
//! window, menus, About, screenshots.
//!
//! Two layouts of the main window are being compared (`TB_WIN_CHROME`):
//! - `menubar` (default): a classic menu bar (File, Edit, Help) and a
//!   command strip under it with undo / redo and the page switcher;
//! - `commandbar`: one Windows-11-style bar with undo / redo, the page
//!   switcher and a "…" button opening the menu.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, HGDIOBJ, SelectObject,
};
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
};
use windows_sys::Win32::UI::Controls::{
    ICC_BAR_CLASSES, ICC_PROGRESS_CLASS, ICC_STANDARD_CLASSES, ICC_UPDOWN_CLASS, ICC_WIN95_CLASSES,
    INITCOMMONCONTROLSEX, InitCommonControlsEx, TASKDIALOGCONFIG, TDCBF_OK_BUTTON,
    TDF_ALLOW_DIALOG_CANCELLATION, TDF_POSITION_RELATIVE_TO_WINDOW, TDF_USE_HICON_MAIN,
    TaskDialogIndirect,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_OEM_2, VK_OEM_COMMA};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::super::{Align, Menu, MenuEntry, Segmented, W};
use super::reg::{self, Kind};
use super::{add, hbox, hwnd, layout, vbox, wh, wide};
use crate::tk::input::{CTRL, SHIFT};

type Action = (String, Option<Rc<dyn Fn()>>);

/// Menu command ids are action slots + this (below are dialog ids).
const FIRST_ID: usize = 1000;

thread_local! {
    static ACTIONS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
    /// (virtual key, modifiers, action slot)
    static ACCELS: RefCell<Vec<(u32, u32, usize)>> = const { RefCell::new(Vec::new()) };
    static MAIN: Cell<W> = const { Cell::new(W::NULL) };
    static PAGES: RefCell<Option<Segmented>> = const { RefCell::new(None) };
}

/// Start the UI and run the message loop; `activate` builds the UI.
/// Returns the exit code.
pub fn run(_app_id: &str, _name: &str, activate: impl Fn() + 'static) -> i32 {
    // SAFETY: COM for the shell dialogs, on the UI thread; common controls.
    unsafe {
        CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES
                | ICC_BAR_CLASSES
                | ICC_PROGRESS_CLASS
                | ICC_UPDOWN_CLASS
                | ICC_WIN95_CLASSES,
        };
        InitCommonControlsEx(&icc);
    }
    super::init();
    activate();
    // SAFETY: the standard message loop of the UI thread.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let r = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if r <= 0 {
                break;
            }
            if (msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN)
                && pre_key(wh(msg.hwnd), msg.wParam as u32)
            {
                continue;
            }
            let root = GetAncestor(msg.hwnd, GA_ROOT);
            if !root.is_null() && IsDialogMessageW(root, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        msg.wParam as i32
    }
}

/// Key handlers, then application shortcuts.
fn pre_key(focus: W, vk: u32) -> bool {
    if super::input::key_down(focus, vk) {
        return true;
    }
    let m = super::input::mods(std::ptr::null_mut());
    let slot = ACCELS.with(|a| {
        a.borrow()
            .iter()
            .find(|(k, mm, _)| *k == vk && *mm == m)
            .map(|x| x.2)
    });
    if let Some(s) = slot {
        // Text editing keys stay with an edit field (Ctrl+Z, Ctrl+A...).
        let in_edit = reg::role(focus) == super::reg::Role::Edit;
        if in_edit && m == CTRL && matches!(vk, 0x41 | 0x43 | 0x56 | 0x58 | 0x5A | 0x59) {
            return false;
        }
        menu_action(s + FIRST_ID);
        return true;
    }
    false
}

type OpenFiles = Box<dyn Fn(Vec<String>)>;

thread_local! {
    static OPEN: RefCell<Option<Rc<OpenFiles>>> = const { RefCell::new(None) };
}

/// Documents the system asks the app to open: on Windows only the command
/// line (each launch is a new process), which the app reads itself.
pub fn on_open_files(f: impl Fn(Vec<String>) + 'static) {
    OPEN.with(|o| *o.borrow_mut() = Some(Rc::new(Box::new(f))));
}

/// The app icon comes from the exe's icon resource on Windows.
pub fn app_icon(_name: &str, _svg: &[u8]) {}

/// Give a window the exe's icon (resource 1), big and small.
pub(crate) fn set_icon(win: W) {
    let k = super::ui_scale();
    for (which, px) in [(ICON_BIG, 32.0), (ICON_SMALL, 16.0)] {
        let side = (px * k).round() as i32;
        // SAFETY: icon resource 1 of our exe (build.rs); shared, not freed.
        unsafe {
            let icon = LoadImageW(super::hinst(), 1 as _, IMAGE_ICON, side, side, LR_SHARED);
            if !icon.is_null() {
                SendMessageW(hwnd(win), WM_SETICON, which as usize, icon as isize);
            }
        }
    }
}

pub fn quit() {
    // SAFETY: ends the message loop of this thread.
    unsafe { PostQuitMessage(0) };
}

fn slot_of(name: &str) -> usize {
    ACTIONS.with(|a| {
        let mut a = a.borrow_mut();
        if let Some(i) = a.iter().position(|x| x.0 == name) {
            return i;
        }
        a.push((name.to_string(), None));
        a.len() - 1
    })
}

/// A menu item or shortcut: run the action in slot `id - FIRST_ID`.
pub(crate) fn menu_action(id: usize) {
    if id < FIRST_ID {
        return;
    }
    let (name, f) = ACTIONS.with(|a| {
        a.borrow()
            .get(id - FIRST_ID)
            .map(|x| (x.0.clone(), x.1.clone()))
            .unwrap_or_default()
    });
    match f {
        Some(f) => f(),
        None if name == "quit" => quit(),
        None => {}
    }
}

/// GTK accelerator (`<Primary><Shift>z`) → (virtual key, modifiers).
fn parse_accel(accel: &str) -> Option<(u32, u32)> {
    let mut mods = 0;
    let mut rest = accel;
    while let Some(r) = rest.strip_prefix('<') {
        let (m, r) = r.split_once('>')?;
        match m.to_lowercase().as_str() {
            "primary" | "control" | "ctrl" => mods |= CTRL,
            "shift" => mods |= SHIFT,
            "alt" => mods |= crate::tk::input::ALT,
            _ => {}
        }
        rest = r;
    }
    let vk = match rest {
        "comma" => VK_OEM_COMMA as u32,
        // US layout: "?" is Shift + "/".
        "question" => {
            mods |= SHIFT;
            VK_OEM_2 as u32
        }
        "Delete" => 0x2E,
        "F1" => 0x70,
        k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => {
            k.to_ascii_uppercase().as_bytes()[0] as u32
        }
        _ => return None,
    };
    Some((vk, mods))
}

/// "Ctrl+Shift+Z" for a menu item.
fn accel_text(accel: &str) -> String {
    let Some((vk, mods)) = parse_accel(accel) else {
        return String::new();
    };
    let mut s = String::new();
    if mods & CTRL != 0 {
        s.push_str("Ctrl+");
    }
    if mods & SHIFT != 0 && vk != VK_OEM_2 as u32 {
        s.push_str("Shift+");
    }
    let key = match vk {
        x if x == VK_OEM_COMMA as u32 => ",".to_string(),
        x if x == VK_OEM_2 as u32 => "?".to_string(),
        0x2E => "Del".to_string(),
        0x70 => "F1".to_string(),
        k => (k as u8 as char).to_string(),
    };
    s + &key
}

thread_local! {
    static ACCEL_TEXT: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

/// Register an application action (menus refer to it by name) with
/// keyboard shortcuts in GTK accelerator syntax (`<Primary>z` = Ctrl+Z).
pub fn action(name: &str, accels: &[&str], f: impl Fn() + 'static) {
    let slot = slot_of(name);
    ACTIONS.with(|a| a.borrow_mut()[slot].1 = Some(Rc::new(f)));
    for a in accels {
        if let Some((vk, m)) = parse_accel(a) {
            ACCELS.with(|x| x.borrow_mut().push((vk, m, slot)));
        }
    }
    if let Some(first) = accels.first() {
        ACCEL_TEXT.with(|t| t.borrow_mut().push((name.to_string(), accel_text(first))));
    }
}

fn shortcut_of(action: &str) -> String {
    ACCEL_TEXT.with(|t| {
        t.borrow()
            .iter()
            .find(|x| x.0 == action)
            .map(|x| x.1.clone())
            .unwrap_or_default()
    })
}

// --- Menus --------------------------------------------------------------------------------------

/// Append a menu model to a Win32 menu (sections become separators).
fn fill_menu(m: HMENU, menu: &Menu) {
    let mut first = true;
    for e in &menu.0 {
        match e {
            MenuEntry::Item(label, action) => append_item(m, label, action),
            MenuEntry::Section(_, sub) => {
                // SAFETY: our menu.
                if !first {
                    unsafe { AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null()) };
                }
                fill_menu(m, sub);
            }
            MenuEntry::Submenu(label, sub) => {
                // SAFETY: a new popup appended to our menu (owned by it).
                unsafe {
                    let p = CreatePopupMenu();
                    fill_menu(p, sub);
                    let t = wide(label);
                    AppendMenuW(m, MF_POPUP, p as usize, t.as_ptr());
                }
            }
        }
        first = false;
    }
}

fn append_item(m: HMENU, label: &str, action: &str) {
    let key = shortcut_of(action);
    let text = if key.is_empty() {
        label.to_string()
    } else {
        format!("{label}\t{key}")
    };
    let t = wide(&text);
    // SAFETY: our menu; the id is the action slot.
    unsafe { AppendMenuW(m, MF_STRING, slot_of(action) + FIRST_ID, t.as_ptr()) };
}

fn separator(m: HMENU) {
    // SAFETY: our menu.
    unsafe { AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null()) };
}

/// Show `menu` at screen point (x, y) and run the chosen action.
pub(crate) fn popup_menu(owner: W, menu: &Menu, x: i32, y: i32) {
    // SAFETY: a temporary popup menu, destroyed after the (modal) tracking.
    let id = unsafe {
        let m = CreatePopupMenu();
        fill_menu(m, menu);
        let id = TrackPopupMenuEx(
            m,
            TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN,
            x,
            y,
            hwnd(super::toplevel(owner)),
            std::ptr::null(),
        );
        DestroyMenu(m);
        id
    };
    if id > 0 {
        menu_action(id as usize);
    }
}

/// Actions that belong in Help; Settings goes at the end of File.
const HELP: &[&str] = &["shortcuts", "about"];

/// The classic menu bar: File (the app's items, Settings, Exit), Edit
/// (Undo, Redo), Help.
fn menu_bar(menu: &Menu) -> HMENU {
    fn collect(menu: &Menu, out: &mut Vec<(String, String)>) {
        for e in &menu.0 {
            match e {
                MenuEntry::Item(l, a) => out.push((l.clone(), a.clone())),
                MenuEntry::Section(_, m) | MenuEntry::Submenu(_, m) => {
                    out.push((String::new(), String::new()));
                    collect(m, out);
                }
            }
        }
    }
    let mut entries = Vec::new();
    collect(menu, &mut entries);
    // SAFETY: menus owned by the bar, which the window owns.
    unsafe {
        let bar = CreateMenu();
        let file = CreatePopupMenu();
        let mut need_sep = false;
        let mut any = false;
        for (label, action) in &entries {
            if action.is_empty() {
                need_sep = any;
            } else if !HELP.contains(&action.as_str()) && action != "preferences" {
                if need_sep {
                    separator(file);
                    need_sep = false;
                }
                append_item(file, label, action);
                any = true;
            }
        }
        separator(file);
        append_item(file, "Settings", "preferences");
        separator(file);
        append_item(file, "Exit", "quit");
        let edit = CreatePopupMenu();
        append_item(edit, "Undo", "undo");
        append_item(edit, "Redo", "redo");
        let help = CreatePopupMenu();
        for (label, action) in &entries {
            if HELP.contains(&action.as_str()) {
                append_item(help, label, action);
            }
        }
        AppendMenuW(bar, MF_POPUP, file as usize, wide("&File").as_ptr());
        AppendMenuW(bar, MF_POPUP, edit as usize, wide("&Edit").as_ptr());
        AppendMenuW(bar, MF_POPUP, help as usize, wide("&Help").as_ptr());
        bar
    }
}

// --- Main window ----------------------------------------------------------------------------

/// What the main window shows.
pub struct MainWindow<'a> {
    pub title: &'a str,
    pub icon: &'a str,
    pub width: i32,
    pub height: i32,
    /// (name, title, icon, page)
    pub pages: &'a [(&'a str, &'a str, &'a str, W)],
    /// Widgets at the start of the header bar / toolbar.
    pub start: &'a [W],
    /// The main menu.
    pub menu: Menu,
}

/// The parts of the main window the app talks to later.
#[derive(Clone, Copy)]
pub struct Shell {
    pub window: W,
    pub stack: W,
    pub toasts: W,
}

pub(crate) fn is_main(win: W) -> bool {
    MAIN.with(|m| m.get()) == win
}

/// Which main-window layout to show (`TB_WIN_CHROME`).
fn command_bar() -> bool {
    std::env::var("TB_WIN_CHROME").is_ok_and(|v| v == "commandbar")
}

/// Build and show the main window.
pub fn main_window(spec: MainWindow) -> Shell {
    let stack = super::tkbox(Kind::Stack);
    for (i, (name, _, _, page)) in spec.pages.iter().enumerate() {
        add(stack, page.name(name).expand());
        if i != 0 {
            page.visible(false);
        }
    }
    let toasts = super::toast_overlay(stack.expand());

    // Page switcher, centred over the whole bar.
    let names: Vec<String> = spec.pages.iter().map(|p| p.0.to_string()).collect();
    let titles: Vec<&str> = spec.pages.iter().map(|p| p.1).collect();
    let seg = Segmented::new(&titles, 0, move |i| {
        if let Some(n) = names.get(i) {
            show_page(stack, n);
        }
    });
    let start = super::linked();
    for w in spec.start {
        add(start, *w);
    }
    let row = hbox(6);
    add(row, start.valign(Align::Center));
    add(row, super::spacer());
    let bar_menu = command_bar();
    if bar_menu {
        let mut menu = spec.menu.clone();
        menu = menu.section(None, Menu::new().item("Exit", "quit"));
        let more = super::menu_button("view-more-symbolic", "Menu", menu);
        add(row, more.valign(Align::Center));
    }
    let bar = super::overlay(row);
    add(bar, seg.widget.halign(Align::Center).valign(Align::Center));
    reg::with(bar, |e| e.p.pad = [6.0, 10.0, 6.0, 10.0]);
    PAGES.with(|p| *p.borrow_mut() = Some(seg));

    let root = vbox(0);
    add(root, bar);
    add(root, super::separator(super::super::HORIZONTAL));
    add(root, toasts.expand());
    let win = super::new_window(
        spec.title,
        spec.width as f64,
        spec.height as f64,
        root,
        W::NULL,
    );
    MAIN.with(|m| m.set(win));
    if !bar_menu {
        // SAFETY: the window owns the menu from here on.
        unsafe { SetMenu(hwnd(win), menu_bar(&spec.menu)) };
    }
    super::on_destroy(win, quit);
    Shell {
        window: win,
        stack,
        toasts,
    }
}

pub fn show_page(stack: W, name: &str) {
    let mut index = None;
    for (i, c) in layout::children(stack, true).into_iter().enumerate() {
        let on = reg::get(c, |e| e.name == name).unwrap_or(false);
        c.visible(on);
        if on {
            index = Some(i);
        }
    }
    if let Some(i) = index {
        PAGES.with(|p| {
            if let Some(s) = p.borrow().as_ref() {
                s.set(i)
            }
        });
    }
    layout::queue();
}

pub fn current_page(stack: W) -> String {
    layout::children(stack, false)
        .first()
        .and_then(|c| reg::get(*c, |e| e.name.clone()))
        .unwrap_or_default()
}

/// About information.
pub struct About<'a> {
    pub name: &'a str,
    pub icon: &'a str,
    pub version: &'a str,
    pub comments: &'a str,
    pub details: &'a str,
}

/// A task dialog with the app icon, version and comments; the debug
/// details are behind "Details".
pub fn about(parent: W, a: About) {
    let (title, main) = (wide(&format!("About {}", a.name)), wide(a.name));
    let content = wide(&format!("Version {}\n\n{}", a.version, a.comments));
    let details = wide(&a.details.replace('\n', "\r\n"));
    let (more, less) = (wide("Details"), wide("Hide details"));
    let k = super::ui_scale();
    let side = (48.0 * k) as i32;
    // SAFETY: the config and strings live until the modal call returns.
    unsafe {
        let icon = LoadImageW(super::hinst(), 1 as _, IMAGE_ICON, side, side, LR_SHARED);
        let mut cfg: TASKDIALOGCONFIG = std::mem::zeroed();
        cfg.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
        cfg.hwndParent = hwnd(super::toplevel(parent));
        cfg.hInstance = super::hinst();
        cfg.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW;
        if !icon.is_null() {
            cfg.dwFlags |= TDF_USE_HICON_MAIN;
            cfg.Anonymous1.hMainIcon = icon as _;
        }
        cfg.dwCommonButtons = TDCBF_OK_BUTTON;
        cfg.pszWindowTitle = title.as_ptr();
        cfg.pszMainInstruction = main.as_ptr();
        cfg.pszContent = content.as_ptr();
        cfg.pszExpandedInformation = details.as_ptr();
        cfg.pszCollapsedControlText = more.as_ptr();
        cfg.pszExpandedControlText = less.as_ptr();
        TaskDialogIndirect(
            &cfg,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
    }
}

/// Save `win` (frame and title bar included) as PNG.
pub fn screenshot(win: W, path: &str) {
    let r: RECT = super::classes::window_rect(win);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        eprintln!("screenshot: empty window");
        return;
    }
    // SAFETY: a top-down 32-bit DIB section the window prints itself into;
    // GDI objects are released before returning.
    let px = unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let old = SelectObject(dc, bmp as HGDIOBJ);
        let ok = PrintWindow(hwnd(win), dc, PW_RENDERFULLCONTENT) != 0;
        let n = (w * h * 4) as usize;
        let mut out = vec![0u8; n];
        if ok && !bits.is_null() {
            let src = std::slice::from_raw_parts(bits as *const u8, n);
            for (d, s) in out
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src.as_chunks::<4>().0)
            {
                d.copy_from_slice(&[s[2], s[1], s[0], 255]);
            }
        }
        SelectObject(dc, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(dc);
        if !ok {
            eprintln!("screenshot: PrintWindow failed");
            return;
        }
        out
    };
    if let Err(e) = image::save_buffer(path, &px, w as u32, h as u32, image::ColorType::Rgba8) {
        eprintln!("screenshot: {e}");
    }
}
