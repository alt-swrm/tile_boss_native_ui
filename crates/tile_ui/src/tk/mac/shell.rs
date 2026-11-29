//! Application shell: NSApplication start, main window with a unified
//! toolbar (undo/redo, centred page switcher), the Mac menu bar built from
//! the app's menu model, actions with ⌘ shortcuts, About panel, screenshots.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{MainThreadOnly, Message, sel};
use objc2_app_kit::{
    NSAboutPanelOptionApplicationName, NSAboutPanelOptionApplicationVersion,
    NSAboutPanelOptionCredits, NSAboutPanelOptionVersion, NSApplication,
    NSApplicationActivationPolicy, NSEvent, NSEventModifierFlags, NSMenu, NSMenuItem,
    NSSegmentSwitchTracking, NSSegmentedControl, NSToolbar, NSToolbarDisplayMode,
    NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem, NSWindow, NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSAttributedString, NSDictionary, NSSize, NSString};

use super::reg::{self, Kind};
use super::{Menu, MenuEntry, W, cast, classes, layout, mtm, ns, view, wp};

type Action = (String, Option<Rc<dyn Fn()>>);

/// A window's toolbar: identifier, items, order (`None` = flexible space).
struct Bar {
    id: String,
    items: Vec<(String, Retained<NSToolbarItem>)>,
    order: Vec<Option<String>>,
}

thread_local! {
    /// Action slots: menu items carry the index as tag.
    static ACTIONS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
    static EXTRA: RefCell<Vec<(String, NSEventModifierFlags, isize)>> = const { RefCell::new(Vec::new()) };
    static ACCELS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    static ITEMS: RefCell<Vec<(isize, Retained<NSMenuItem>)>> = const { RefCell::new(Vec::new()) };
    static TOOLBARS: RefCell<Vec<Bar>> = const { RefCell::new(Vec::new()) };
}

fn app() -> Retained<NSApplication> {
    NSApplication::sharedApplication(mtm())
}

/// Start AppKit and run the application; `activate` builds the UI.
/// Returns the exit code.
pub fn run(_app_id: &str, _name: &str, activate: impl Fn() + 'static) -> i32 {
    let app = app();
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    classes::on_launch(move || {
        activate();
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm()).activateIgnoringOtherApps(true);
    });
    let t = classes::target();
    app.setDelegate(Some(ProtocolObject::from_ref(&*t)));
    // Accent / highlight colour changed in System Settings: canvases use it.
    let block = block2::RcBlock::new(|_n: std::ptr::NonNull<objc2_foundation::NSNotification>| {
        super::redraw_all()
    });
    let observer = unsafe {
        objc2_foundation::NSNotificationCenter::defaultCenter()
            .addObserverForName_object_queue_usingBlock(
                Some(objc2_app_kit::NSSystemColorsDidChangeNotification),
                None,
                None,
                &block,
            )
    };
    std::mem::forget(observer);
    app.run();
    0
}

type OpenFiles = Box<dyn Fn(Vec<String>)>;

thread_local! {
    /// Where opened documents go, and those that came before it was set.
    static OPEN: RefCell<(Option<Rc<OpenFiles>>, Vec<String>)> = const { RefCell::new((None, Vec::new())) };
}

/// Documents the system asks the app to open (Finder, Dock, Open With).
/// Ones that arrived during launch are delivered right away.
pub fn on_open_files(f: impl Fn(Vec<String>) + 'static) {
    let pending = OPEN.with(|o| {
        let mut o = o.borrow_mut();
        o.0 = Some(Rc::new(Box::new(f)));
        std::mem::take(&mut o.1)
    });
    if !pending.is_empty() {
        files_opened(pending);
    }
}

pub(super) fn files_opened(paths: Vec<String>) {
    let f = OPEN.with(|o| {
        let mut o = o.borrow_mut();
        if o.0.is_none() {
            o.1.extend(paths.iter().cloned());
        }
        o.0.clone()
    });
    if let Some(f) = f {
        f(paths);
    }
}

/// The app icon comes from the bundle (`AppIcon.icns`) on macOS.
pub fn app_icon(_name: &str, _svg: &[u8]) {}

pub fn quit() {
    app().terminate(None);
}

fn tag_of(name: &str) -> isize {
    ACTIONS.with(|a| {
        let mut a = a.borrow_mut();
        if let Some(i) = a.iter().position(|x| x.0 == name) {
            return i as isize;
        }
        a.push((name.to_string(), None));
        (a.len() - 1) as isize
    })
}

/// A menu item: menu clicked → `menu_action(tag)`.
pub(super) fn menu_item(label: &str, action: &str) -> Retained<NSMenuItem> {
    let it = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm()),
            &ns(label),
            Some(sel!(menuAction:)),
            &ns(""),
        )
    };
    let t = classes::target();
    let t: &AnyObject = &t;
    unsafe { it.setTarget(Some(t)) };
    let tag = tag_of(action);
    it.setTag(tag);
    if let Some(a) = ACCELS.with(|m| m.borrow().get(action).cloned()) {
        set_key(&it, &a);
    }
    ITEMS.with(|i| i.borrow_mut().push((tag, it.clone())));
    it
}

/// A menu item sending a standard selector up the responder chain.
fn std_item(
    label: &str,
    action: Sel,
    key: &str,
    mods: NSEventModifierFlags,
) -> Retained<NSMenuItem> {
    let it = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm()),
            &ns(label),
            Some(action),
            &ns(key),
        )
    };
    it.setKeyEquivalentModifierMask(mods);
    it
}

pub(super) fn menu_action(tag: isize) {
    let (name, f) = ACTIONS.with(|a| {
        a.borrow()
            .get(tag as usize)
            .map(|x| (x.0.clone(), x.1.clone()))
            .unwrap_or_default()
    });
    match f {
        Some(f) => f(),
        None if name == "quit" => quit(),
        None => {}
    }
}

/// GTK accelerator (`<Primary><Shift>z`) → (key equivalent, modifiers).
fn parse_accel(accel: &str) -> Option<(String, NSEventModifierFlags)> {
    let mut mods = NSEventModifierFlags::empty();
    let mut rest = accel;
    while let Some(r) = rest.strip_prefix('<') {
        let (m, r) = r.split_once('>')?;
        match m.to_lowercase().as_str() {
            "primary" | "control" | "ctrl" | "meta" => mods |= NSEventModifierFlags::Command,
            "shift" => mods |= NSEventModifierFlags::Shift,
            "alt" => mods |= NSEventModifierFlags::Option,
            _ => {}
        }
        rest = r;
    }
    let key = match rest {
        "comma" => ",".to_string(),
        "period" => ".".to_string(),
        "question" => {
            mods.remove(NSEventModifierFlags::Shift);
            "?".to_string()
        }
        "slash" => "/".to_string(),
        "plus" => "+".to_string(),
        "minus" => "-".to_string(),
        k if k.chars().count() == 1 => k.to_lowercase(),
        _ => return None,
    };
    Some((key, mods))
}

fn set_key(it: &NSMenuItem, accel: &str) {
    if let Some((key, mods)) = parse_accel(accel) {
        it.setKeyEquivalent(&ns(&key));
        it.setKeyEquivalentModifierMask(mods);
    }
}

/// Second and further accelerators of an action (⌘Y for redo): checked by
/// the window before the menu bar.
pub(super) fn extra_key(e: &NSEvent) -> bool {
    let relevant = NSEventModifierFlags::Command
        | NSEventModifierFlags::Shift
        | NSEventModifierFlags::Option
        | NSEventModifierFlags::Control;
    let mods = e.modifierFlags() & relevant;
    let Some(chars) = e.charactersIgnoringModifiers() else {
        return false;
    };
    let chars = chars.to_string().to_lowercase();
    let tag = EXTRA.with(|x| {
        x.borrow()
            .iter()
            .find(|(k, m, _)| *k == chars && *m == mods)
            .map(|x| x.2)
    });
    match tag {
        Some(t) => {
            menu_action(t);
            true
        }
        None => false,
    }
}

/// Register an application action (menus refer to it by name) with
/// keyboard shortcuts in GTK accelerator syntax (`<Primary>z` = ⌘Z).
pub fn action(name: &str, accels: &[&str], f: impl Fn() + 'static) {
    let tag = tag_of(name);
    ACTIONS.with(|a| a.borrow_mut()[tag as usize].1 = Some(Rc::new(f)));
    let Some(first) = accels.first() else {
        return;
    };
    for a in &accels[1..] {
        if let Some((k, m)) = parse_accel(a) {
            EXTRA.with(|x| x.borrow_mut().push((k, m, tag)));
        }
    }
    ACCELS.with(|m| m.borrow_mut().insert(name.to_string(), first.to_string()));
    ITEMS.with(|items| {
        for (t, it) in items.borrow().iter() {
            if *t == tag {
                set_key(it, first);
            }
        }
    });
}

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

/// Actions that live in the application menu, Help menu (not File).
const APP_MENU: &[&str] = &["about", "preferences", "quit"];
const HELP_MENU: &[&str] = &["shortcuts"];

/// Build and show the main window.
pub fn main_window(spec: MainWindow) -> Shell {
    let stack = super::tkview(Kind::Stack);
    for (i, (name, _, _, page)) in spec.pages.iter().enumerate() {
        super::add(stack, page.name(name));
        view(*page).setHidden(i != 0);
    }
    let toasts = super::toast_overlay(stack);
    let win = super::new_window(spec.title, spec.width as f64, spec.height as f64, toasts);
    let nw = cast::<NSWindow>(win).expect("window");
    nw.setContentMinSize(NSSize::new(720.0, 480.0));
    super::on_destroy(win, quit);

    // Page switcher.
    let labels: Vec<Retained<NSString>> = spec.pages.iter().map(|p| ns(p.1)).collect();
    let t = classes::target();
    let t: &AnyObject = &t;
    let seg = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&labels),
            NSSegmentSwitchTracking::SelectOne,
            Some(t),
            Some(sel!(fire:)),
            mtm(),
        )
    };
    for (i, p) in spec.pages.iter().enumerate() {
        if let Some(img) = super::symbol(p.2, 14.0) {
            seg.setImage_forSegment(Some(&img), i as isize);
        }
    }
    seg.setSelectedSegment(0);
    let segw = wp(&*seg);
    let names: Vec<String> = spec.pages.iter().map(|p| p.0.to_string()).collect();
    reg::with(segw, |e| {
        e.action = Some(Rc::new(move || {
            let i = cast::<NSSegmentedControl>(segw).map_or(0, |s| s.selectedSegment());
            if let Some(n) = names.get(i as usize) {
                show_page(stack, n);
            }
        }))
    });
    reg::with(stack, |e| e.parts = vec![segw.0 as usize]);

    // Toolbar: undo/redo at the start, switcher centred.
    let start = super::linked();
    for w in spec.start {
        super::add(start, *w);
    }
    let size = layout::natural_size(start, 400.0);
    view(start).setFrameSize(size);
    layout::layout_children(start);
    // `seg` stays alive through its toolbar item.
    std::mem::forget(seg);
    toolbar(
        nw,
        "main",
        &[Some(wp(view(start))), None, Some(segw), None],
        Some(1),
        NSWindowToolbarStyle::Unified,
    );

    build_menu_bar(&spec.menu);
    Shell {
        window: win,
        stack,
        toasts,
    }
}

/// Give `win` a toolbar showing `widgets` (`None` = flexible space);
/// item `centered` (index into `widgets`) sits in the middle.
pub(super) fn toolbar(
    win: &NSWindow,
    id: &str,
    widgets: &[Option<W>],
    centered: Option<usize>,
    style: NSWindowToolbarStyle,
) {
    let mut bar = Bar {
        id: id.to_string(),
        items: Vec::new(),
        order: Vec::new(),
    };
    for (i, w) in widgets.iter().enumerate() {
        let Some(w) = w else {
            bar.order.push(None);
            continue;
        };
        // Toolbar items take their size from the view's frame.
        let size = layout::natural_size(*w, 600.0);
        view(*w).setFrameSize(size);
        layout::layout_children(*w);
        let item_id = format!("{id}.{i}");
        let it = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm()), &ns(&item_id));
        it.setView(Some(view(*w)));
        bar.items.push((item_id.clone(), it));
        bar.order.push(Some(item_id));
    }
    let center = centered.and_then(|i| bar.order.get(i).cloned().flatten());
    TOOLBARS.with(|t| t.borrow_mut().push(bar));
    let tb = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm()), &ns(id));
    tb.setDelegate(Some(ProtocolObject::from_ref(&*classes::target())));
    tb.setDisplayMode(NSToolbarDisplayMode::IconOnly);
    if let Some(c) = center {
        #[allow(deprecated)] // centeredItemIdentifiers needs macOS 13 too; same thing
        tb.setCenteredItemIdentifier(Some(&ns(&c)));
    }
    tb.setAllowsUserCustomization(false);
    win.setToolbar(Some(&tb));
    win.setToolbarStyle(style);
}

pub(super) fn toolbar_item(toolbar: &str, id: &str) -> Option<Retained<NSToolbarItem>> {
    TOOLBARS.with(|t| {
        t.borrow()
            .iter()
            .find(|b| b.id == toolbar)
            .and_then(|b| b.items.iter().find(|x| x.0 == id).map(|x| x.1.clone()))
    })
}

pub(super) fn toolbar_ids(toolbar: &str) -> Retained<NSArray<NSString>> {
    let flex = unsafe { NSToolbarFlexibleSpaceItemIdentifier };
    let ids: Vec<Retained<NSString>> = TOOLBARS.with(|t| {
        t.borrow()
            .iter()
            .find(|b| b.id == toolbar)
            .map(|b| {
                b.order
                    .iter()
                    .map(|o| o.as_deref().map_or_else(|| flex.retain(), ns))
                    .collect()
            })
            .unwrap_or_default()
    });
    NSArray::from_retained_slice(&ids)
}

/// Forget the toolbar items of a closed window.
pub(super) fn drop_toolbar(id: &str) {
    TOOLBARS.with(|t| t.borrow_mut().retain(|b| b.id != id));
}

fn submenu(bar: &NSMenu, title: &str, items: Vec<Retained<NSMenuItem>>) -> Retained<NSMenu> {
    let m = NSMenu::initWithTitle(NSMenu::alloc(mtm()), &ns(title));
    for it in items {
        m.addItem(&it);
    }
    let holder = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm()),
            &ns(title),
            None,
            &ns(""),
        )
    };
    holder.setSubmenu(Some(&m));
    bar.addItem(&holder);
    m
}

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

/// The Mac menu bar: app menu, File (the app's own menu items), Edit,
/// Window, Help.
fn build_menu_bar(menu: &Menu) {
    let sep = || NSMenuItem::separatorItem(mtm());
    let cmd = NSEventModifierFlags::Command;
    let bar = NSMenu::initWithTitle(NSMenu::alloc(mtm()), &ns(""));
    let name = "Tile Boss";
    submenu(
        &bar,
        name,
        vec![
            menu_item(&format!("About {name}"), "about"),
            sep(),
            menu_item("Settings…", "preferences"),
            sep(),
            std_item(&format!("Hide {name}"), sel!(hide:), "h", cmd),
            std_item(
                "Hide Others",
                sel!(hideOtherApplications:),
                "h",
                cmd | NSEventModifierFlags::Option,
            ),
            std_item(
                "Show All",
                sel!(unhideAllApplications:),
                "",
                NSEventModifierFlags::empty(),
            ),
            sep(),
            menu_item(&format!("Quit {name}"), "quit"),
        ],
    );
    let mut entries = Vec::new();
    collect(menu, &mut entries);
    let mut file: Vec<Retained<NSMenuItem>> = Vec::new();
    for (label, action) in &entries {
        if action.is_empty() {
            if !file.is_empty() && !file.last().is_some_and(|i| i.isSeparatorItem()) {
                file.push(sep());
            }
        } else if !APP_MENU.contains(&action.as_str()) && !HELP_MENU.contains(&action.as_str()) {
            file.push(menu_item(label, action));
        }
    }
    while file.last().is_some_and(|i| i.isSeparatorItem()) {
        file.pop();
    }
    submenu(&bar, "File", file);
    submenu(
        &bar,
        "Edit",
        vec![
            menu_item("Undo", "undo"),
            menu_item("Redo", "redo"),
            sep(),
            std_item("Cut", sel!(cut:), "x", cmd),
            std_item("Copy", sel!(copy:), "c", cmd),
            std_item("Paste", sel!(paste:), "v", cmd),
            std_item("Select All", sel!(selectAll:), "a", cmd),
        ],
    );
    let window = submenu(
        &bar,
        "Window",
        vec![
            std_item("Close", sel!(performClose:), "w", cmd),
            std_item("Minimize", sel!(performMiniaturize:), "m", cmd),
            std_item(
                "Zoom",
                sel!(performZoom:),
                "",
                NSEventModifierFlags::empty(),
            ),
        ],
    );
    let help: Vec<_> = entries
        .iter()
        .filter(|(_, a)| HELP_MENU.contains(&a.as_str()))
        .map(|(l, a)| menu_item(l, a))
        .collect();
    let help = submenu(&bar, "Help", help);
    let app = app();
    app.setMainMenu(Some(&bar));
    app.setWindowsMenu(Some(&window));
    app.setHelpMenu(Some(&help));
}

pub fn show_page(stack: W, name: &str) {
    let mut index = None;
    for (i, c) in layout::children(stack, true).into_iter().enumerate() {
        let on = reg::get(c, |e| e.name == name).unwrap_or(false);
        view(c).setHidden(!on);
        if on {
            index = Some(i);
        }
    }
    if let (Some(i), Some(seg)) = (index, cast::<NSSegmentedControl>(reg::part(stack, 0))) {
        seg.setSelectedSegment(i as isize);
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

pub fn about(_parent: W, a: About) {
    let credits =
        NSAttributedString::from_nsstring(&ns(&format!("{}\n\n{}", a.comments, a.details)));
    let keys = unsafe {
        [
            NSAboutPanelOptionApplicationName,
            NSAboutPanelOptionApplicationVersion,
            NSAboutPanelOptionVersion,
            NSAboutPanelOptionCredits,
        ]
    };
    let vals: [Retained<AnyObject>; 4] = [
        ns(a.name).into(),
        ns(a.version).into(),
        ns("").into(),
        credits.into(),
    ];
    let dict = NSDictionary::from_retained_objects(&keys, &vals);
    unsafe { app().orderFrontStandardAboutPanelWithOptions(&dict) };
}

/// Save `win` (title bar and toolbar included) as PNG.
pub fn screenshot(win: W, path: &str) {
    let Some(nw) = cast::<NSWindow>(win) else {
        eprintln!("screenshot: not a window");
        return;
    };
    let Some(content) = nw.contentView() else {
        return;
    };
    let v = unsafe { content.superview() }.unwrap_or(content);
    let b = v.bounds();
    let Some(rep) = v.bitmapImageRepForCachingDisplayInRect(b) else {
        eprintln!("screenshot: no bitmap");
        return;
    };
    v.cacheDisplayInRect_toBitmapImageRep(b, &rep);
    let (w, h) = (rep.pixelsWide() as usize, rep.pixelsHigh() as usize);
    let (stride, spp) = (rep.bytesPerRow() as usize, rep.samplesPerPixel() as usize);
    let data = rep.bitmapData();
    let fmt = rep.bitmapFormat();
    if data.is_null() || rep.bitsPerSample() != 8 || !(spp == 3 || spp == 4) {
        eprintln!(
            "screenshot: unsupported bitmap ({spp} samples, {} bits)",
            rep.bitsPerSample()
        );
        return;
    }
    let alpha_first = fmt.contains(objc2_app_kit::NSBitmapFormat::AlphaFirst);
    let straight = fmt.contains(objc2_app_kit::NSBitmapFormat::AlphaNonpremultiplied);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        // SAFETY: `h` rows of `stride` bytes.
        let row = unsafe { std::slice::from_raw_parts(data.add(y * stride), w * spp) };
        let out = &mut px[y * w * 4..(y + 1) * w * 4];
        for (d, s) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(row.chunks_exact(spp))
        {
            match (spp, alpha_first) {
                (3, _) => d.copy_from_slice(&[s[0], s[1], s[2], 255]),
                (_, true) => d.copy_from_slice(&[s[1], s[2], s[3], s[0]]),
                _ => d.copy_from_slice(&s[..4]),
            }
        }
        if spp == 4 && !straight {
            let pre = out.to_vec();
            super::draw::unpremultiply(&pre, out);
        }
    }
    if let Err(e) = image::save_buffer(path, &px, w as u32, h as u32, image::ColorType::Rgba8) {
        eprintln!("screenshot: {e}");
    }
}
