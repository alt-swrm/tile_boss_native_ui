//! Application state, change notification and the main window.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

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
        tk::on_widget_destroy(owner, move || {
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
        tk::shell::show_page(self.stack.get(), tab.name());
    }

    pub fn current_tab(&self) -> Tab {
        match tk::shell::current_page(self.stack.get()).as_str() {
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
            tk::sys::cancel(t.get());
        }
        t.set(tk::sys::timeout_once(300, || {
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
    tile_core::imaging::tune_heap();
    tk::shell::run(APP_ID, "Tile Boss", activate)
}

/// The app icon, also used when Tile Boss is not installed.
const ICON_SVG: &[u8] = include_bytes!("../../../data/dev.tileboss.TileBoss.svg");

fn activate() {
    tk::shell::app_icon(APP_ID, ICON_SVG);
    let a = App::create();
    apply_theme(a.st.borrow().settings.theme);
    tk::load_css(crate::style::CSS);

    let photos = crate::photos::page();
    let album = crate::template::page();
    let spreads = crate::spreads::page();
    let undo = tk::icon_button(
        "edit-undo-symbolic",
        &tk::input::keys("Undo (Ctrl+Z)"),
        crate::actions::undo,
    );
    let redo = tk::icon_button(
        "edit-redo-symbolic",
        &tk::input::keys("Redo (Ctrl+Shift+Z)"),
        crate::actions::redo,
    );
    let menu = tk::Menu::new()
        .section(
            None,
            tk::Menu::new()
                .item("New Project", "new-project")
                .item("Open Photos…", "open-photos")
                .item("Open Project…", "open-project")
                .item("Save Project", "save-project")
                .item("Save Project As…", "save-project-as"),
        )
        .section(
            None,
            tk::Menu::new()
                .item("Preferences", "preferences")
                .item("Keyboard Shortcuts", "shortcuts")
                .item("About Tile Boss", "about"),
        );
    let shell = tk::shell::main_window(tk::shell::MainWindow {
        title: "Tile Boss",
        icon: APP_ID,
        width: 1360,
        height: 860,
        pages: &[
            ("photos", "Photos", "image-x-generic-symbolic", photos),
            ("album", "Album", "view-grid-symbolic", album),
            ("spreads", "Spreads", "view-paged-symbolic", spreads),
        ],
        start: &[undo, redo],
        menu,
    });
    a.window.set(shell.window);
    a.stack.set(shell.stack);
    a.toasts.set(shell.toasts);
    a.on(Topic::Project, move || {
        let st = app().st.borrow();
        undo.sensitive(st.hist.can_undo());
        redo.sensitive(st.hist.can_redo());
    });

    crate::actions::install(shell.window);
    update_title();
    a.on(Topic::Project, update_title);

    if let Ok(t) = std::env::var("TB_TAB") {
        match t.as_str() {
            "album" => a.show_tab(Tab::Album),
            "spreads" => a.show_tab(Tab::Spreads),
            _ => {}
        }
    }
    tk::present(shell.window);
    open_startup_files();
    crate::testing::startup();
}

thread_local! {
    /// Files from the command line, already opened at startup.
    static ARG_FILES: RefCell<Vec<std::path::PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// Open albums / layouts named on the command line, then take the ones
/// the system hands over later (Finder on macOS). AppKit may also pass
/// command-line files that way: those are skipped, they're already open.
fn open_startup_files() {
    let args = crate::model::doc::from_args(std::env::args().skip(1));
    let canon = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    ARG_FILES.with(|a| *a.borrow_mut() = args.iter().map(|p| canon(p)).collect());
    crate::actions::open_files(args);
    tk::shell::on_open_files(move |paths| {
        let fresh = paths
            .into_iter()
            .filter(|p| {
                let c = canon(p);
                ARG_FILES.with(|a| {
                    let mut a = a.borrow_mut();
                    let seen = a.iter().position(|x| *x == c);
                    seen.map(|i| a.remove(i)).is_none()
                })
            })
            .collect();
        crate::actions::open_files(fresh);
    });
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
