//! Application shell: toolkit start, main window with view switcher and
//! header bar, actions with shortcuts, About dialog, screenshots.

use std::cell::Cell;

use gdl::{P, adw, cs, gio, gtk, gtk3, gtk4, is_adw, is_gtk4};

use super::super::{Appearance, Menu, W};

thread_local! {
    static APPLICATION: Cell<P> = const { Cell::new(std::ptr::null_mut()) };
}

fn application() -> P {
    APPLICATION.with(|a| a.get())
}

/// Load the toolkit, then run the application; `activate` builds the UI.
/// Returns the exit code.
pub fn run(app_id: &str, name: &str, activate: impl Fn() + 'static) -> i32 {
    let force = std::env::var("TB_UI").ok().filter(|s| !s.is_empty());
    let tier = match gdl::init(force.as_deref()) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{name} needs GTK 3 or GTK 4 (with libadwaita for the best look).\n{e}");
            return 1;
        }
    };
    if std::env::var_os("TB_VERBOSE").is_some() {
        eprintln!("tile-boss: {tier:?}, GTK {:?}", gdl::gtk_version());
    }
    let id = cs(app_id);
    let n = cs(name);
    unsafe {
        gdl::glib::g_set_application_name(n.as_ptr());
        // G_APPLICATION_NON_UNIQUE: no D-Bus registration needed.
        let flags = 1 << 5;
        let application = if is_adw() {
            adw::adw_application_new(id.as_ptr(), flags)
        } else {
            gtk::gtk_application_new(id.as_ptr(), flags)
        };
        APPLICATION.with(|a| a.set(application));
        gdl::on(application, "activate", activate);
        let status = gio::g_application_run(application, 0, std::ptr::null_mut());
        gdl::gobject::g_object_unref(application);
        status
    }
}

/// Documents the system asks the app to open. On Linux they arrive on the
/// command line (`Exec=tile-boss %F`, one process per launch), which the
/// app reads itself, so nothing comes through here.
pub fn on_open_files(_f: impl Fn(Vec<String>) + 'static) {}

pub fn quit() {
    unsafe { gio::g_application_quit(application()) }
}

/// Register an application action (menus refer to it by name) with
/// keyboard shortcuts in GTK accelerator syntax (`<Primary>z`).
pub fn action(name: &str, accels: &[&str], f: impl Fn() + 'static) {
    let app = application();
    let n = cs(name);
    unsafe {
        let a = gio::g_simple_action_new(n.as_ptr(), std::ptr::null());
        gdl::on_activate(a, move |_| f());
        gio::g_action_map_add_action(app, a);
        gdl::gobject::g_object_unref(a);
    }
    if accels.is_empty() {
        return;
    }
    let full = cs(&format!("app.{name}"));
    let cstrs: Vec<_> = accels.iter().map(|k| cs(k)).collect();
    let mut ptrs: Vec<gdl::S> = cstrs.iter().map(|c| c.as_ptr()).collect();
    ptrs.push(std::ptr::null());
    unsafe { gtk::gtk_application_set_accels_for_action(app, full.as_ptr(), ptrs.as_ptr()) };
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

/// Build and show the main window.
pub fn main_window(spec: MainWindow) -> Shell {
    let app = application();
    let win = W(unsafe {
        if is_adw() {
            adw::adw_application_window_new(app)
        } else {
            gtk::gtk_application_window_new(app)
        }
    });
    let title = cs(spec.title);
    let icon = cs(spec.icon);
    unsafe {
        gtk::gtk_window_set_title(win.0, title.as_ptr());
        gtk::gtk_window_set_default_size(win.0, spec.width, spec.height);
        gtk::gtk_window_set_icon_name(win.0, icon.as_ptr());
    }
    let (stack, switcher) = view_stack(spec.pages);
    let header = super::header_bar(Some(switcher));
    if !spec.start.is_empty() {
        let b = super::linked();
        for w in spec.start {
            super::add(b, *w);
        }
        super::header_start(header, b);
    }
    super::header_end(
        header,
        super::menu_button("open-menu-symbolic", "Main menu", spec.menu),
    );
    let toasts = super::toast_overlay(stack);
    unsafe {
        if is_adw() {
            let content = super::vbox(0);
            super::add(content, header);
            super::add(content, toasts.expand());
            adw::adw_application_window_set_content(win.0, content.0);
        } else {
            gtk::gtk_window_set_titlebar(win.0, header.0);
            if is_gtk4() {
                gtk4::gtk_window_set_child(win.0, toasts.0);
            } else {
                gtk3::gtk_container_add(win.0, toasts.0);
            }
        }
    }
    Shell {
        window: win,
        stack,
        toasts,
    }
}

/// A view stack with a switcher for the header bar.
fn view_stack(pages: &[(&str, &str, &str, W)]) -> (W, W) {
    unsafe {
        if is_adw() {
            let s = adw::adw_view_stack_new();
            for (name, title, icon, w) in pages {
                let n = cs(name);
                let t = cs(title);
                let i = cs(icon);
                let page = adw::adw_view_stack_add_titled(s, w.0, n.as_ptr(), t.as_ptr());
                adw::adw_view_stack_page_set_icon_name(page, i.as_ptr());
            }
            let sw = adw::adw_view_switcher_new();
            adw::adw_view_switcher_set_stack(sw, s);
            adw::adw_view_switcher_set_policy(sw, 1); // wide: icon beside label
            (W(s), W(sw))
        } else {
            let s = gtk::gtk_stack_new();
            if !is_gtk4() {
                gtk::gtk_widget_show(s);
            }
            gtk::gtk_stack_set_transition_type(s, 1); // crossfade
            for (name, title, _icon, w) in pages {
                let n = cs(name);
                let t = cs(title);
                gtk::gtk_stack_add_titled(s, w.0, n.as_ptr(), t.as_ptr());
            }
            let sw = gtk::gtk_stack_switcher_new();
            gtk::gtk_stack_switcher_set_stack(sw, s);
            if !is_gtk4() {
                gtk::gtk_widget_show(sw);
            }
            (W(s), W(sw))
        }
    }
}

pub fn show_page(stack: W, name: &str) {
    let n = cs(name);
    unsafe {
        if is_adw() {
            adw::adw_view_stack_set_visible_child_name(stack.0, n.as_ptr());
        } else {
            gtk::gtk_stack_set_visible_child_name(stack.0, n.as_ptr());
        }
    }
}

pub fn current_page(stack: W) -> String {
    unsafe {
        gdl::from_cstr(if is_adw() {
            adw::adw_view_stack_get_visible_child_name(stack.0)
        } else {
            gtk::gtk_stack_get_visible_child_name(stack.0)
        })
    }
}

/// Make the app icon `name` (SVG) available by name, also when the app is
/// not installed (run from the tarball or `target/`): it is written to the
/// user cache as an hicolor icon and that folder added to the icon theme.
/// Call once the display is open (in `activate`).
pub fn app_icon(name: &str, svg: &[u8]) {
    let Some(base) = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".cache")))
    else {
        return;
    };
    let root = base.join("tile-boss").join("icons");
    let dir = root.join("hicolor/scalable/apps");
    let file = dir.join(format!("{name}.svg"));
    if std::fs::read(&file).ok().as_deref() != Some(svg)
        && (std::fs::create_dir_all(&dir).is_err() || std::fs::write(&file, svg).is_err())
    {
        return;
    }
    let path = cs(&root.to_string_lossy());
    unsafe {
        if is_gtk4() {
            let display = gtk4::gdk_display_get_default();
            if !display.is_null() {
                let theme = gtk4::gtk_icon_theme_get_for_display(display);
                gtk4::gtk_icon_theme_add_search_path(theme, path.as_ptr());
            }
        } else {
            let theme = gtk3::gtk_icon_theme_get_default();
            if !theme.is_null() {
                gtk3::gtk_icon_theme_append_search_path(theme, path.as_ptr());
            }
        }
    }
}

/// About information.
pub struct About<'a> {
    pub name: &'a str,
    pub icon: &'a str,
    pub version: &'a str,
    pub comments: &'a str,
    pub details: &'a str,
}

pub fn about(parent: W, a: About) {
    let version = cs(a.version);
    let name = cs(a.name);
    let icon = cs(a.icon);
    let comments = cs(a.comments);
    let debug = cs(a.details);
    unsafe {
        if gdl::adw_at_least(5) {
            let d = adw::adw_about_dialog_new();
            adw::adw_about_dialog_set_application_name(d, name.as_ptr());
            adw::adw_about_dialog_set_application_icon(d, icon.as_ptr());
            adw::adw_about_dialog_set_version(d, version.as_ptr());
            adw::adw_about_dialog_set_comments(d, comments.as_ptr());
            adw::adw_about_dialog_set_debug_info(d, debug.as_ptr());
            adw::adw_dialog_present(d, parent.0);
            return;
        }
        if gdl::adw_at_least(2) {
            let d = adw::adw_about_window_new();
            adw::adw_about_window_set_application_name(d, name.as_ptr());
            adw::adw_about_window_set_application_icon(d, icon.as_ptr());
            adw::adw_about_window_set_version(d, version.as_ptr());
            adw::adw_about_window_set_comments(d, comments.as_ptr());
            adw::adw_about_window_set_debug_info(d, debug.as_ptr());
            gtk::gtk_window_set_transient_for(d, parent.0);
            gtk::gtk_window_present(d);
            return;
        }
    }
    let info = super::vbox(12);
    super::add(info, super::icon(a.icon, 96).halign(super::Align::Center));
    super::add(info, super::label(a.details).xalign(0.0).class("dim-label"));
    super::alert(
        parent,
        &format!("{} {}", a.name, a.version),
        a.comments,
        &[("close", "Close", Appearance::Default)],
        Some(info),
        |_| {},
    );
}

/// Save `win` (dialogs included) as PNG.
pub fn screenshot(win: W, path: &str) {
    let p = cs(path);
    unsafe {
        let (w, h) = (
            gtk::gtk_widget_get_allocated_width(win.0),
            gtk::gtk_widget_get_allocated_height(win.0),
        );
        if is_gtk4() {
            let paintable = gtk4::gtk_widget_paintable_new(win.0);
            let snap = gtk4::gtk_snapshot_new();
            gtk4::gdk_paintable_snapshot(paintable, snap, w as f64, h as f64);
            let node = gtk4::gtk_snapshot_free_to_node(snap);
            if node.is_null() {
                eprintln!("screenshot: nothing to render");
                return;
            }
            let renderer = gtk4::gtk_native_get_renderer(win.0);
            let tex = gtk4::gsk_renderer_render_texture(renderer, node, std::ptr::null_mut());
            gtk4::gdk_texture_save_to_png(tex, p.as_ptr());
            gdl::gobject::g_object_unref(tex);
            gtk4::gsk_render_node_unref(node);
            gdl::gobject::g_object_unref(paintable);
        } else {
            let s = gdl::cairo::cairo_image_surface_create(0, w, h);
            let cr = gdl::cairo::cairo_create(s);
            gtk3::gtk_widget_draw(win.0, cr);
            gdl::cairo::cairo_destroy(cr);
            gdl::cairo::cairo_surface_write_to_png(s, p.as_ptr());
            gdl::cairo::cairo_surface_destroy(s);
        }
    }
}
