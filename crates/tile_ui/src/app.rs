//! Application state, change notification and the main window.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gdl::{P, adw, cs, gio, gtk, is_adw, is_gtk4};

use crate::model::project::{EditorSel, History};
use crate::model::settings::{Settings, ThemeMode};
use crate::photos::Library;
use crate::tk::{self, W};

/// What changed (pages refresh the parts that depend on it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    /// Template or spreads (anything in the undo history).
    Project,
    /// Spread-editor selection / current spread.
    Selection,
    /// Photos opened, loading state, selected photo.
    Library,
    Settings,
    /// Saved template library.
    Templates,
    Export,
    /// Template editor: selected pocket / page.
    TemplateSel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Photos,
    Album,
    Spreads,
}

impl Tab {
    pub fn name(self) -> &'static str {
        match self {
            Tab::Photos => "photos",
            Tab::Album => "album",
            Tab::Spreads => "spreads",
        }
    }
}

/// Everything the UI shows.
pub struct State {
    pub hist: History,
    pub sel: EditorSel,
    pub lib: Library,
    pub settings: Settings,
    pub templates: Vec<tile_core::layout::AlbumTemplate>,
    /// Where the project was last saved / loaded.
    pub project_path: Option<String>,
    /// Revision of `hist` at the last save (unsaved-changes check).
    pub saved_revision: u64,
    pub tmpl: crate::template::TemplateSel,
}

type Refresher = Rc<dyn Fn()>;

pub struct App {
    pub st: RefCell<State>,
    refreshers: RefCell<Vec<(Topic, Refresher)>>,
    pub window: Cell<W>,
    pub toasts: Cell<W>,
    pub stack: Cell<W>,
    pub application: Cell<P>,
    notifying: Cell<bool>,
    pending: RefCell<Vec<Topic>>,
}

thread_local! {
    static APP: Cell<Option<&'static App>> = const { Cell::new(None) };
}

/// The application (main thread only).
pub fn app() -> &'static App {
    APP.with(|a| a.get()).expect("app not created")
}

impl App {
    fn create() -> &'static App {
        let settings = Settings::load();
        let templates = settings.load_templates();
        let mut hist = History::new();
        if std::env::var_os("TB_NO_RESTORE").is_none()
            && let Some(t) = settings
                .last_template
                .as_deref()
                .and_then(|j| tile_core::layout::AlbumTemplate::from_json(j).ok())
        {
            hist.restore_template(t);
        }
        let a: &'static App = Box::leak(Box::new(App {
            st: RefCell::new(State {
                hist,
                sel: EditorSel::default(),
                lib: Library::default(),
                settings,
                templates,
                project_path: None,
                saved_revision: 0,
                tmpl: Default::default(),
            }),
            refreshers: RefCell::new(Vec::new()),
            window: Cell::new(W::NULL),
            toasts: Cell::new(W::NULL),
            stack: Cell::new(W::NULL),
            application: Cell::new(std::ptr::null_mut()),
            notifying: Cell::new(false),
            pending: RefCell::new(Vec::new()),
        }));
        let rev = a.st.borrow().hist.revision;
        a.st.borrow_mut().saved_revision = rev;
        APP.with(|c| c.set(Some(a)));
        a
    }

    /// Run `f` whenever `topic` changes (and once now).
    pub fn on(&self, topic: Topic, f: impl Fn() + 'static) {
        let f: Rc<dyn Fn()> = Rc::new(f);
        self.refreshers.borrow_mut().push((topic, f.clone()));
        tk::quietly(|| f());
    }

    /// Run `f` whenever any of `topics` changes (and once now).
    pub fn on_any(&self, topics: &[Topic], f: impl Fn() + 'static) {
        let f: Rc<dyn Fn()> = Rc::new(f);
        for t in topics {
            self.refreshers.borrow_mut().push((*t, f.clone()));
        }
        tk::quietly(|| f());
    }

    /// Like [`Self::on_any`], but only while `owner` exists (for widgets
    /// that get rebuilt).
    pub fn on_scoped(&self, owner: W, topics: &[Topic], f: impl Fn() + 'static) {
        let alive = Rc::new(Cell::new(true));
        let a2 = alive.clone();
        let f: Rc<dyn Fn()> = Rc::new(move || {
            if a2.get() {
                f()
            }
        });
        let ptrs: Vec<*const ()> = topics.iter().map(|_| Rc::as_ptr(&f) as *const ()).collect();
        for t in topics {
            self.refreshers.borrow_mut().push((*t, f.clone()));
        }
        let key = Rc::as_ptr(&f) as *const ();
        let _ = ptrs;
        gdl::on(owner.0, "destroy", move || {
            alive.set(false);
            app()
                .refreshers
                .borrow_mut()
                .retain(|(_, g)| Rc::as_ptr(g) as *const () != key);
        });
        tk::quietly(|| f());
    }

    /// Tell every page that `topics` changed. Must not be called while
    /// `st` is borrowed.
    pub fn notify(&self, topics: &[Topic]) {
        if self.notifying.get() {
            self.pending.borrow_mut().extend_from_slice(topics);
            return;
        }
        self.notifying.set(true);
        let mut topics = topics.to_vec();
        loop {
            if topics.contains(&Topic::Project) {
                let mut st = self.st.borrow_mut();
                let st = &mut *st;
                st.sel.clamp(&st.hist.project);
                crate::template::clamp_sel(&mut st.tmpl, &st.hist.project.template);
                remember_template(st);
                topics.push(Topic::Selection);
            }
            let list: Vec<Rc<dyn Fn()>> = self
                .refreshers
                .borrow()
                .iter()
                .filter(|(t, _)| topics.contains(t))
                .map(|(_, f)| f.clone())
                .collect();
            let mut seen: Vec<*const ()> = Vec::new();
            tk::quietly(|| {
                for f in list {
                    let p = Rc::as_ptr(&f) as *const ();
                    if !seen.contains(&p) {
                        seen.push(p);
                        f();
                    }
                }
            });
            let more = std::mem::take(&mut *self.pending.borrow_mut());
            if more.is_empty() {
                break;
            }
            topics = more;
        }
        self.notifying.set(false);
    }

    /// Change the project (an undoable edit) and refresh.
    pub fn edit(&self, f: impl FnOnce(&mut History)) {
        f(&mut self.st.borrow_mut().hist);
        self.notify(&[Topic::Project]);
    }

    pub fn toast(&self, text: &str) {
        let t = self.toasts.get();
        if !t.is_null() {
            tk::toast(t, text);
        }
    }

    pub fn show_tab(&self, tab: Tab) {
        let s = self.stack.get();
        let n = cs(tab.name());
        unsafe {
            if is_adw() {
                adw::adw_view_stack_set_visible_child_name(s.0, n.as_ptr());
            } else {
                gtk::gtk_stack_set_visible_child_name(s.0, n.as_ptr());
            }
        }
    }

    pub fn current_tab(&self) -> Tab {
        let s = self.stack.get();
        let name = unsafe {
            gdl::from_cstr(if is_adw() {
                adw::adw_view_stack_get_visible_child_name(s.0)
            } else {
                gtk::gtk_stack_get_visible_child_name(s.0)
            })
        };
        match name.as_str() {
            "album" => Tab::Album,
            "spreads" => Tab::Spreads,
            _ => Tab::Photos,
        }
    }
}

thread_local! {
    static TEMPLATE_TIMER: Cell<u32> = const { Cell::new(0) };
    static LAST_TEMPLATE: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Remember the template in use (debounced: a drag changes it many times a
/// second) so the next launch starts with it.
fn remember_template(st: &State) {
    let Ok(json) = st.hist.project.template.to_json() else {
        return;
    };
    if LAST_TEMPLATE.with(|l| *l.borrow() == json) {
        return;
    }
    LAST_TEMPLATE.with(|l| *l.borrow_mut() = json);
    TEMPLATE_TIMER.with(|t| {
        if t.get() != 0 {
            gdl::source_remove(t.get());
        }
        t.set(gdl::timeout_once(300, || {
            TEMPLATE_TIMER.with(|t| t.set(0));
            let a = app();
            let mut st = a.st.borrow_mut();
            st.settings.last_template = LAST_TEMPLATE.with(|l| Some(l.borrow().clone()));
            st.settings.save();
        }));
    });
}

pub fn apply_theme(t: ThemeMode) {
    tk::set_scheme(match t {
        ThemeMode::System => tk::Scheme::System,
        ThemeMode::Light => tk::Scheme::Light,
        ThemeMode::Dark => tk::Scheme::Dark,
    });
}

// --- Startup -------------------------------------------------------------------------

pub const APP_ID: &str = "dev.tileboss.TileBoss";

/// Load the toolkit and run the application; returns the exit code.
pub fn run() -> i32 {
    let force = std::env::var("TB_UI").ok().filter(|s| !s.is_empty());
    let tier = match gdl::init(force.as_deref()) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Tile Boss needs GTK 3 or GTK 4 (with libadwaita for the best look).\n{e}");
            return 1;
        }
    };
    if std::env::var_os("TB_VERBOSE").is_some() {
        eprintln!("tile-boss: {tier:?}, GTK {:?}", gdl::gtk_version());
    }
    let id = cs(APP_ID);
    let name = cs("Tile Boss");
    unsafe {
        gdl::glib::g_set_application_name(name.as_ptr());
        // G_APPLICATION_NON_UNIQUE: no D-Bus registration needed.
        let flags = 1 << 5;
        let application = if is_adw() {
            adw::adw_application_new(id.as_ptr(), flags)
        } else {
            gtk::gtk_application_new(id.as_ptr(), flags)
        };
        gdl::on(application, "activate", move || activate(application));
        let status = gio::g_application_run(application, 0, std::ptr::null_mut());
        gdl::gobject::g_object_unref(application);
        status
    }
}

fn activate(application: P) {
    let a = App::create();
    a.application.set(application);
    apply_theme(a.st.borrow().settings.theme);
    tk::load_css(crate::style::CSS);
    let win = W(unsafe {
        if is_adw() {
            adw::adw_application_window_new(application)
        } else {
            gtk::gtk_application_window_new(application)
        }
    });
    a.window.set(win);
    let title = cs("Tile Boss");
    unsafe {
        gtk::gtk_window_set_title(win.0, title.as_ptr());
        gtk::gtk_window_set_default_size(win.0, 1360, 860);
        let icon = cs(APP_ID);
        gtk::gtk_window_set_icon_name(win.0, icon.as_ptr());
    }

    // Pages.
    let photos = crate::photos::page();
    let album = crate::template::page();
    let spreads = crate::spreads::page();

    let (stack, switcher) = view_stack(&[
        ("photos", "Photos", "image-x-generic-symbolic", photos),
        ("album", "Album", "view-grid-symbolic", album),
        ("spreads", "Spreads", "view-paged-symbolic", spreads),
    ]);
    a.stack.set(stack);

    let header = tk::header_bar(Some(switcher));
    let undo = tk::icon_button("edit-undo-symbolic", "Undo (Ctrl+Z)", || {
        crate::actions::undo()
    });
    let redo = tk::icon_button("edit-redo-symbolic", "Redo (Ctrl+Shift+Z)", || {
        crate::actions::redo()
    });
    let hist = tk::linked();
    tk::add(hist, undo);
    tk::add(hist, redo);
    tk::header_start(header, hist);
    let menu = tk::Menu::new()
        .section(
            None,
            tk::Menu::new()
                .item("Open Photos…", "app.open-photos")
                .item("Open Project…", "app.open-project")
                .item("Save Project", "app.save-project")
                .item("Save Project As…", "app.save-project-as"),
        )
        .section(
            None,
            tk::Menu::new()
                .item("Preferences", "app.preferences")
                .item("Keyboard Shortcuts", "app.shortcuts")
                .item("About Tile Boss", "app.about"),
        );
    tk::header_end(
        header,
        tk::menu_button("open-menu-symbolic", "Main menu", menu),
    );
    a.on(Topic::Project, move || {
        let st = app().st.borrow();
        undo.sensitive(st.hist.can_undo());
        redo.sensitive(st.hist.can_redo());
    });

    let toasts = tk::toast_overlay(stack);
    a.toasts.set(toasts);

    unsafe {
        if is_adw() {
            let content = tk::vbox(0);
            tk::add(content, header);
            tk::add(content, toasts.expand());
            adw::adw_application_window_set_content(win.0, content.0);
        } else {
            gtk::gtk_window_set_titlebar(win.0, header.0);
            if is_gtk4() {
                gdl::gtk4::gtk_window_set_child(win.0, toasts.0);
            } else {
                gdl::gtk3::gtk_container_add(win.0, toasts.0);
            }
        }
    }

    crate::actions::install(application, win);
    update_title();
    a.on(Topic::Project, update_title);

    if let Ok(t) = std::env::var("TB_TAB") {
        match t.as_str() {
            "album" => a.show_tab(Tab::Album),
            "spreads" => a.show_tab(Tab::Spreads),
            _ => {}
        }
    }
    tk::present(win);
    crate::testing::startup();
}

/// "Tile Boss — project.json •" in the window title.
fn update_title() {
    let a = app();
    let st = a.st.borrow();
    let dirty = st.hist.revision != st.saved_revision;
    let name = st
        .project_path
        .as_deref()
        .and_then(|p| std::path::Path::new(p).file_name())
        .map(|n| n.to_string_lossy().into_owned());
    let title = match (name, dirty) {
        (Some(n), true) => format!("{n} • — Tile Boss"),
        (Some(n), false) => format!("{n} — Tile Boss"),
        (None, _) => "Tile Boss".to_string(),
    };
    tk::set_title(a.window.get(), &title);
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
