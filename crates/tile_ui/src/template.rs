//! Album tab: the template schematic (click to select a pocket, drag freeform
//! pockets with snapping) and the editor panels.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use tile_core::geometry::Insets;
use tile_core::layout::{
    AlbumTemplate, PageLayout, PageSide, PrintOrientation, PrintSize, ResolvedSpread,
    RightPageMode, SlotSpec, VAlign,
};

use crate::app::{Tab, Topic, app};
use crate::canvas::{self, Scene};
use crate::filedlg;
use crate::model::doc;
use crate::model::edit::{self, EditPage, SlotSource};
use crate::model::geom::{Guide, Pt, Rect, SpreadViewport, snap};
use crate::model::settings::DialogKind;
use crate::tk::draw::drawing;
use crate::tk::{self, Align, Segmented, W, input};

/// Editor selection (not undoable).
#[derive(Debug, Clone)]
pub struct TemplateSel {
    pub selected: Option<String>,
    pub edit_page: EditPage,
    /// Show four per-side fields even while all sides are equal.
    pub per_side: bool,
    pub message: Option<String>,
}

impl Default for TemplateSel {
    fn default() -> Self {
        TemplateSel {
            selected: None,
            edit_page: EditPage::Left,
            per_side: false,
            message: None,
        }
    }
}

pub fn clamp_sel(s: &mut TemplateSel, t: &AlbumTemplate) {
    if let Some(id) = &s.selected
        && !edit::slot_ids(t).contains(id)
    {
        s.selected = None;
    }
    if t.right_mode != RightPageMode::Custom {
        s.edit_page = EditPage::Left;
    }
}

fn template() -> AlbumTemplate {
    app().st.borrow().hist.project.template.clone()
}

fn apply(t: AlbumTemplate, coalesce: Option<&str>) {
    app().edit(|h| h.set_template(t, coalesce));
}

fn apply_page(page: EditPage, layout: PageLayout, coalesce: Option<&str>) {
    apply(edit::with_page(&template(), page, layout), coalesce);
}

fn sel() -> TemplateSel {
    app().st.borrow().tmpl.clone()
}

fn set_sel(f: impl FnOnce(&mut TemplateSel)) {
    f(&mut app().st.borrow_mut().tmpl);
    app().notify(&[Topic::TemplateSel]);
}

pub fn select_pocket(id: &str) {
    set_sel(|s| s.selected = (!id.is_empty()).then(|| id.to_string()));
}

fn any_freeform(t: &AlbumTemplate) -> bool {
    t.left.freeform.is_some()
        || (t.right_mode == RightPageMode::Custom
            && t.right_custom
                .as_ref()
                .is_some_and(|r| r.freeform.is_some()))
}

/// Delete key on the Album tab: remove the selected freeform pocket.
pub fn delete_selected() {
    let t = template();
    let Some(id) = sel().selected else { return };
    let Some(src) = edit::source_of(&t, &id) else {
        return;
    };
    let Some(i) = src.free else { return };
    let page = edit::page_of(&t, src.page);
    if page.freeform.as_ref().is_some_and(|f| f.len() > 1) {
        apply_page(src.page, edit::remove_free(page, i), None);
        select_pocket("");
    }
}

pub fn make_freeform(page: EditPage) {
    let side = if page == EditPage::Right {
        PageSide::Right
    } else {
        PageSide::Left
    };
    match tile_core::layout::to_freeform(&template(), side) {
        Ok(t) => apply(t, None),
        Err(e) => app().toast(&format!("Fix the template first: {e}")),
    }
}

/// Rebuild `container` with `build` whenever `key()` changes (deferred to
/// idle, so the widget that triggered the change isn't destroyed mid-signal).
fn section(
    topics: &[Topic],
    container: W,
    key: impl Fn() -> String + 'static,
    build: impl Fn(W) + 'static,
) {
    let last = Rc::new(RefCell::new(None::<String>));
    let build = Rc::new(build);
    let scheduled = Rc::new(Cell::new(false));
    app().on_any(topics, move || {
        let k = key();
        if last.borrow().as_ref() == Some(&k) {
            return;
        }
        *last.borrow_mut() = Some(k);
        if scheduled.replace(true) {
            return;
        }
        let build = build.clone();
        let scheduled = scheduled.clone();
        tk::sys::idle_local(move || {
            scheduled.set(false);
            tk::clear(container);
            tk::quietly(|| build(container));
        });
    });
}

// --- Page ---------------------------------------------------------------------------

pub fn page() -> W {
    let a = app();
    let title = tk::label("").class("title-3").xalign(0.0).ellipsize();
    let summary = tk::label("").class("dim-label").xalign(0.0).wrap();
    let canvas = schematic().expand();
    let error = tk::label("")
        .class("error")
        .wrap()
        .valign(Align::Center)
        .vexpand(true);
    let warnings = tk::vbox(4);
    let left = tk::vbox(6).expand().margins(16, 12, 16, 16);
    tk::add(left, title);
    tk::add(left, summary);
    tk::add(left, canvas);
    tk::add(left, error);
    tk::add(left, warnings);

    a.on_any(&[Topic::Project, Topic::TemplateSel], move || {
        let st = app().st.borrow();
        let t = &st.hist.project.template;
        tk::set_text(title, &t.name);
        match tile_core::layout::resolve(t) {
            Ok(spread) => {
                tk::set_text(
                    summary,
                    &format!(
                        "{} pockets  ·  {:.1} × {:.1} mm visible  ·  click a pocket to edit it{}",
                        spread.slots.len(),
                        spread.width_mm,
                        spread.height_mm,
                        if any_freeform(t) {
                            ", drag to move it"
                        } else {
                            ""
                        }
                    ),
                );
                canvas.visible(true);
                error.visible(false);
                tk::clear(warnings);
                for w in &spread.warnings {
                    let row = tk::hbox(6);
                    tk::add(
                        row,
                        tk::icon("dialog-warning-symbolic", 16).class("warning"),
                    );
                    tk::add(row, tk::label(w).wrap().xalign(0.0).class("caption"));
                    tk::add(warnings, row);
                }
            }
            Err(e) => {
                tk::set_text(summary, "Invalid template");
                tk::set_text(error, &e.to_string());
                canvas.visible(false);
                error.visible(true);
                tk::clear(warnings);
            }
        }
        canvas.redraw();
    });

    let side = tk::vbox(18).margins(18, 18, 24, 18);
    tk::add(side, library_group());
    tk::add(side, pages_group());
    tk::add(side, measurements_group());
    tk::add(side, pocket_group());
    let scroller = tk::scrolled(side)
        .size(430, -1)
        .vexpand(true)
        .hexpand(false);

    let root = tk::hbox(0);
    tk::add(root, left);
    tk::add(root, tk::separator(tk::VERTICAL));
    tk::add(root, scroller);
    root
}

// --- Schematic canvas ------------------------------------------------------------------

struct Drag {
    id: String,
    viewport: SpreadViewport,
    start: Rect,
    template: AlbumTemplate,
    source: SlotSource,
    origin: (f64, f64),
    others: Vec<Rect>,
    gap_x: f64,
    gap_y: f64,
    applied: Pt,
    guides: Vec<Guide>,
    count: u32,
}

thread_local! {
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
    static DRAG_COUNT: Cell<u32> = const { Cell::new(0) };
    static CANVAS: Cell<W> = const { Cell::new(W::NULL) };
}

/// The schematic and the centre of pocket `id` on it (scripted input).
pub fn pocket_point(id: &str) -> Option<(W, f64, f64)> {
    let area = CANVAS.get();
    let spread = current_spread()?;
    let vp = canvas::fit(&spread, area.width() as f64, area.height() as f64);
    let r = vp.rect_px(&spread.slot(id)?.window);
    Some((area, r.l + r.w() / 2.0, r.t + r.h() / 2.0))
}

/// Pocket `id`'s window in spread mm (scripted runs).
pub fn pocket_rect(id: &str) -> Option<(f64, f64, f64, f64)> {
    let w = current_spread()?.slot(id)?.window;
    Some((w.x, w.y, w.width, w.height))
}

/// Source of pocket `id` if it can be dragged (on a freeform page).
fn movable(t: &AlbumTemplate, id: &str) -> Option<SlotSource> {
    edit::source_of(t, id).filter(|s| s.free.is_some())
}

fn current_spread() -> Option<ResolvedSpread> {
    tile_core::layout::resolve(&app().st.borrow().hist.project.template).ok()
}

fn schematic() -> W {
    let area_cell = Rc::new(Cell::new(W::NULL));
    let area = drawing(|cr, w, h| {
        let st = app().st.borrow();
        let Ok(spread) = tile_core::layout::resolve(&st.hist.project.template) else {
            return;
        };
        let selected: BTreeSet<String> = st.tmpl.selected.iter().cloned().collect();
        let (viewport, guides) = DRAG.with(|d| {
            let d = d.borrow();
            let Some(d) = d.as_ref() else {
                return (None, Vec::new());
            };
            let Some(now) = spread.slot(&d.id) else {
                return (None, Vec::new());
            };
            // The resolver re-normalises the spread; shift the view so the
            // dragged pocket stays under the pointer and the rest stays still.
            let shift = Pt::new(
                now.window.x - (d.start.l + d.applied.x),
                now.window.y - (d.start.t + d.applied.y),
            );
            let vp = d
                .viewport
                .follow(&spread, shift, crate::model::geom::ALBUM_MARGIN_MM);
            let g = d
                .guides
                .iter()
                .map(|g| Guide {
                    a: Pt::new(g.a.x + shift.x, g.a.y + shift.y),
                    b: Pt::new(g.b.x + shift.x, g.b.y + shift.y),
                })
                .collect();
            (Some(vp), g)
        });
        canvas::paint(
            cr,
            w,
            h,
            &Scene {
                spread: &spread,
                groups: &[],
                selected: &selected,
                active_group: None,
                viewport,
                guides: &guides,
            },
        );
    });
    area_cell.set(area);
    CANVAS.set(area);

    let ac = area_cell.clone();
    let drag_ctrl = Rc::new(Cell::new(std::ptr::null_mut()));
    let dc = drag_ctrl.clone();
    let start_pt = Rc::new(Cell::new(Pt::default()));
    let sp = start_pt.clone();
    let sp2 = start_pt.clone();
    let ctrl = input::on_drag(
        area,
        1,
        input::Drag {
            begin: Box::new(move |x, y, _b, _m| {
                sp.set(Pt::new(x, y));
                let a = ac.get();
                let Some(spread) = current_spread() else {
                    return;
                };
                let vp = canvas::fit(&spread, a.width() as f64, a.height() as f64);
                let slot = vp.slot_at(&spread, Pt::new(x, y)).map(|s| s.id.clone());
                select_pocket(slot.as_deref().unwrap_or(""));
                let Some(id) = slot else { return };
                let t = template();
                let Some(src) = movable(&t, &id) else { return };
                let linked = |other: &str| {
                    edit::source_of(&t, other)
                        .is_some_and(|o| o.page == src.page && o.free == src.free)
                };
                let page = edit::page_of(&t, src.page);
                let start = Rect::from_mm(&spread.slot(&id).unwrap().window);
                let count = DRAG_COUNT.with(|c| {
                    c.set(c.get() + 1);
                    c.get()
                });
                let d = Drag {
                    id: id.clone(),
                    viewport: vp,
                    start,
                    origin: edit::free_position(&t, &src),
                    others: spread
                        .slots
                        .iter()
                        .filter(|s| !linked(&s.id))
                        .map(|s| Rect::from_mm(&s.window))
                        .collect(),
                    gap_x: page.column_gap_mm,
                    gap_y: page.row_gap_mm,
                    template: t.clone(),
                    source: src,
                    applied: Pt::default(),
                    guides: Vec::new(),
                    count,
                };
                DRAG.with(|x| *x.borrow_mut() = Some(d));
                input::set_cursor(a, "grabbing");
            }),
            update: Box::new(move |ox, oy| {
                let alt = input::mods(dc.get()) & input::ALT != 0;
                let next = DRAG.with(|x| {
                    let mut x = x.borrow_mut();
                    let d = x.as_mut()?;
                    let mut mv = Pt::new(ox / d.viewport.scale, oy / d.viewport.scale);
                    let mut guides = Vec::new();
                    if !alt {
                        let (corr, g) = snap(
                            d.start.shift(mv.x, mv.y),
                            &d.others,
                            d.gap_x,
                            d.gap_y,
                            8.0 / d.viewport.scale,
                        );
                        mv.x += corr.x;
                        mv.y += corr.y;
                        guides = g;
                    }
                    // A mirrored copy moves its source the other way round.
                    let sx = if d.source.mirrored { -1.0 } else { 1.0 };
                    // Where the full move would overlap, slide along one axis.
                    for m in [mv, Pt::new(mv.x, d.applied.y), Pt::new(d.applied.x, mv.y)] {
                        let next = edit::move_free(
                            &d.template,
                            &d.source,
                            d.origin.0 + sx * m.x,
                            d.origin.1 + m.y,
                        );
                        if tile_core::layout::resolve(&next).is_err() {
                            continue;
                        }
                        if m == d.applied {
                            return None;
                        }
                        d.applied = m;
                        d.guides = if m == mv { guides } else { Vec::new() };
                        return Some((next, d.count));
                    }
                    None
                });
                if let Some((t, count)) = next {
                    apply(t, Some(&format!("free-drag-{count}")));
                }
            }),
            end: Box::new(move |_, _| {
                let _ = sp2.get();
                let was = DRAG.with(|x| x.borrow_mut().take()).is_some();
                if was {
                    app().notify(&[Topic::TemplateSel]);
                }
            }),
        },
    );
    drag_ctrl.set(ctrl);
    let _ = start_pt;

    // Grab cursor over movable pockets.
    let ac = area_cell.clone();
    input::on_motion(
        area,
        move |x, y| {
            if DRAG.with(|d| d.borrow().is_some()) {
                return;
            }
            let a = ac.get();
            let Some(spread) = current_spread() else {
                return;
            };
            let vp = canvas::fit(&spread, a.width() as f64, a.height() as f64);
            let t = template();
            let m = vp
                .slot_at(&spread, Pt::new(x, y))
                .is_some_and(|s| movable(&t, &s.id).is_some());
            input::set_cursor(a, if m { "grab" } else { "" });
        },
        || {},
    );
    area
}

// --- Library ------------------------------------------------------------------------

fn library_group() -> W {
    let g = tk::group("Album", "");
    let name = tk::entry("", "Template name", |_| {});
    tk::on_activate(name, move || {
        let v = tk::entry_text(name).trim().to_string();
        if !v.is_empty() {
            let mut t = template();
            t.name = v;
            apply(t, None);
        }
    });
    let name_row = tk::action_row("Name", "Press Enter to rename");
    tk::add(name_row, name.size(200, -1));
    tk::add(g, name_row);

    // Presets and saved templates.
    let list = tk::vbox(0);
    let pick = tk::popover_button("", "Templates", tk::scrolled(list).size(260, 320));
    let menu_btn = pick;
    let presets = tile_core::layout::album_presets();
    app().on(Topic::Templates, move || {
        tk::clear(list);
        tk::add(
            list,
            tk::label("Built-in")
                .class("dim-label")
                .xalign(0.0)
                .margins(4, 8, 4, 8),
        );
        for p in &presets {
            let t = p.clone();
            tk::add(
                list,
                tk::menu_item(&p.name, move || {
                    tk::popdown(menu_btn);
                    load(t.clone());
                }),
            );
        }
        let saved = app().st.borrow().templates.clone();
        if !saved.is_empty() {
            tk::add(
                list,
                tk::label("Saved")
                    .class("dim-label")
                    .xalign(0.0)
                    .margins(10, 8, 4, 8),
            );
        }
        for t in saved {
            let name = t.name.clone();
            tk::add(
                list,
                tk::menu_item(&name, move || {
                    tk::popdown(menu_btn);
                    load(t.clone());
                }),
            );
        }
    });
    let pick_row = tk::action_row("Start from", "Built-in presets and your saved templates");
    tk::add(pick_row, pick);
    tk::add(g, pick_row);

    let save = tk::icon_text_button("document-save-symbolic", "Save", save_template)
        .class("suggested-action");
    let delete = tk::icon_button(
        "user-trash-symbolic",
        "Delete from library",
        delete_template,
    );
    let import = tk::icon_button(
        "document-open-symbolic",
        "Import template…",
        import_template,
    );
    let export = tk::icon_button(
        "document-send-symbolic",
        "Export template…",
        export_template,
    );
    let buttons = tk::hbox(6);
    tk::add(buttons, save);
    tk::add(buttons, tk::spacer());
    tk::add(buttons, delete);
    tk::add(buttons, import);
    tk::add(buttons, export);
    let message = tk::label("").class("dim-label").wrap().xalign(0.0);
    let inner = tk::vbox(6).margins(10, 12, 10, 12);
    tk::add(inner, buttons);
    tk::add(inner, message);
    tk::add(g, tk::list_row(inner));

    app().on_any(
        &[Topic::Project, Topic::Templates, Topic::TemplateSel],
        move || {
            let st = app().st.borrow();
            let t = &st.hist.project.template;
            if !tk::has_focus(name) {
                tk::set_entry(name, &t.name);
            }
            delete.sensitive(st.templates.iter().any(|x| x.name == t.name));
            tk::set_text(message, st.tmpl.message.as_deref().unwrap_or(""));
            message.visible(st.tmpl.message.is_some());
        },
    );
    g
}

/// A layout file opened from the system: becomes the album template.
pub fn open_layout_file(path: &str) {
    match std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|s| AlbumTemplate::from_json(&s).map_err(|e| e.to_string()))
    {
        Ok(t) => {
            load(t);
            app().show_tab(Tab::Album);
        }
        Err(e) => crate::errors::show("Cannot open layout", &format!("{path}: {e}")),
    }
}

fn load(t: AlbumTemplate) {
    apply(t, None);
    set_sel(|s| s.message = None);
}

fn save_template() {
    let t = template();
    let name = t.name.trim().to_string();
    if name.is_empty() {
        return;
    }
    let a = app();
    let result = {
        let mut st = a.st.borrow_mut();
        st.templates.retain(|x| x.name != name);
        st.templates.push(t);
        let mut list = std::mem::take(&mut st.templates);
        let r = st.settings.save_templates(&mut list);
        st.templates = list;
        r
    };
    a.notify(&[Topic::Templates]);
    set_sel(|s| {
        s.message = Some(match result {
            Ok(()) => format!("Saved “{name}”"),
            Err(e) => format!("Cannot save: {e}"),
        })
    });
}

fn delete_template() {
    let name = template().name;
    let a = app();
    {
        let mut st = a.st.borrow_mut();
        st.templates.retain(|x| x.name != name);
        let mut list = std::mem::take(&mut st.templates);
        let _ = st.settings.save_templates(&mut list);
        st.templates = list;
    }
    a.notify(&[Topic::Templates]);
    set_sel(|s| s.message = Some(format!("Deleted “{name}”")));
}

fn import_template() {
    filedlg::open(
        DialogKind::Template,
        "Import Template",
        &[filedlg::LAYOUTS, filedlg::OLD_JSON],
        false,
        |paths| {
            let Some(p) = paths.first() else { return };
            match std::fs::read_to_string(p)
                .map_err(|e| e.to_string())
                .and_then(|s| AlbumTemplate::from_json(&s).map_err(|e| e.to_string()))
            {
                Ok(t) => load(t),
                Err(e) => set_sel(|s| s.message = Some(format!("Not a template: {e}"))),
            }
        },
    );
}

fn export_template() {
    let t = template();
    let safe: String = t
        .name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_ ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    filedlg::save(
        DialogKind::Template,
        "Export Template",
        &[filedlg::LAYOUTS],
        &doc::suggest_name(None, &safe, doc::LAYOUT_EXT),
        move |p| {
            let p = doc::ensure_ext(&p, doc::LAYOUT_EXT);
            let r = t
                .to_json()
                .map_err(|e| e.to_string())
                .and_then(|j| std::fs::write(&p, j).map_err(|e| e.to_string()));
            set_sel(|s| {
                s.message = Some(match r {
                    Ok(()) => format!("Exported to {p}"),
                    Err(e) => format!("Cannot export: {e}"),
                })
            });
        },
    );
}

// --- Pages & columns ------------------------------------------------------------------

const RIGHT_MODES: [RightPageMode; 4] = [
    RightPageMode::None,
    RightPageMode::Same,
    RightPageMode::Mirror,
    RightPageMode::Custom,
];

fn pages_group() -> W {
    let g = tk::group("Pages", "");
    let right = Segmented::new(&["None", "Same", "Mirror", "Custom"], 2, |i| {
        let t = template();
        apply(edit::set_right_mode(&t, RIGHT_MODES[i]), None);
    });
    let right_row = tk::action_row("Right page", "");
    tk::add(right_row, right.widget);
    tk::add(g, right_row);

    let which = Segmented::new(&["Left", "Right"], 0, |i| {
        set_sel(|s| {
            s.edit_page = if i == 0 {
                EditPage::Left
            } else {
                EditPage::Right
            }
        });
    });
    let which_row = tk::action_row("Edit page", "The right page is edited separately");
    tk::add(which_row, which.widget);
    tk::add(g, which_row);

    let body = tk::vbox(6).margins(10, 12, 12, 12);
    tk::add(g, tk::list_row(body));

    app().on_any(&[Topic::Project, Topic::TemplateSel], move || {
        let st = app().st.borrow();
        let t = &st.hist.project.template;
        right.set(
            RIGHT_MODES
                .iter()
                .position(|m| *m == t.right_mode)
                .unwrap_or(0),
        );
        which_row.visible(t.right_mode == RightPageMode::Custom);
        which.set(if st.tmpl.edit_page == EditPage::Right {
            1
        } else {
            0
        });
    });

    section(
        &[Topic::Project, Topic::TemplateSel],
        body,
        || {
            let st = app().st.borrow();
            let t = &st.hist.project.template;
            let page = edit::page_of(t, st.tmpl.edit_page);
            format!(
                "{:?}|{:?}|{:?}|{:?}|{:?}",
                st.tmpl.edit_page,
                t.right_mode,
                st.tmpl.selected,
                page.columns
                    .iter()
                    .map(|c| c
                        .slots
                        .iter()
                        .map(|s| (s.print.label.clone(), s.orientation))
                        .collect::<Vec<_>>())
                    .collect::<Vec<_>>(),
                page.freeform.as_ref().map(|f| f
                    .iter()
                    .map(|p| (
                        p.name.clone(),
                        p.spec.print.label.clone(),
                        p.spec.orientation
                    ))
                    .collect::<Vec<_>>())
            )
        },
        build_pages_body,
    );
    g
}

fn page_name(page: EditPage, mode: RightPageMode) -> &'static str {
    match (page, mode) {
        (EditPage::Right, _) => "Right page",
        (_, RightPageMode::None) => "Page",
        (_, RightPageMode::Custom) => "Left page",
        _ => "Left page (right page follows)",
    }
}

fn orientation_icon(o: PrintOrientation) -> W {
    tk::icon(
        match o {
            PrintOrientation::Portrait => tk::ICON_PORTRAIT,
            PrintOrientation::Landscape => tk::ICON_LANDSCAPE,
        },
        16,
    )
}

/// A pocket chip: select toggle + remove button.
fn chip(
    id: &str,
    orientation: PrintOrientation,
    text: &str,
    selected: bool,
    on_remove: Option<Box<dyn Fn()>>,
) -> W {
    let c = tk::linked();
    let idc = id.to_string();
    let t = tk::toggle(text, selected, move |_| {
        let cur = sel().selected;
        select_pocket(if cur.as_deref() == Some(idc.as_str()) {
            ""
        } else {
            &idc
        });
    })
    .tooltip(&format!("Pocket {id}"));
    let row = tk::hbox(6).halign(Align::Center);
    tk::add(row, orientation_icon(orientation));
    tk::add(row, tk::label(text));
    tk::set_button_child(t, row);
    tk::add(c, t);
    if let Some(f) = on_remove {
        let x = tk::icon_button("window-close-symbolic", "Remove pocket", f);
        tk::unflat(x);
        tk::add(c, x);
    }
    c
}

fn build_pages_body(body: W) {
    let st = app().st.borrow();
    let t = st.hist.project.template.clone();
    let edit_page = st.tmpl.edit_page;
    let selected = st.tmpl.selected.clone();
    drop(st);
    let page = edit::page_of(&t, edit_page).clone();
    let prefix = if edit_page == EditPage::Right {
        "R"
    } else {
        "L"
    };
    let name = page_name(edit_page, t.right_mode);

    if let Some(pockets) = &page.freeform {
        tk::add(
            body,
            tk::label(&format!("{name}: freeform pockets"))
                .class("heading")
                .xalign(0.0),
        );
        tk::add(
            body,
            tk::label("Drag pockets on the album; they snap to other pockets, spaced by the snap gaps below (hold Alt to place freely). Changing a snap gap doesn't move pockets already placed.")
                .class("dim-label")
                .class("caption")
                .wrap()
                .xalign(0.0),
        );
        let chips = tk::wrap_box();
        for (i, f) in pockets.iter().enumerate() {
            let id = format!("{prefix}-{}", f.name);
            let remove: Option<Box<dyn Fn()>> = (pockets.len() > 1).then(|| {
                let p = page.clone();
                Box::new(move || apply_page(edit_page, edit::remove_free(&p, i), None))
                    as Box<dyn Fn()>
            });
            tk::add(
                chips,
                chip(
                    &id,
                    f.spec.orientation,
                    &format!("{} · {}", f.name, f.spec.print.label),
                    selected.as_deref() == Some(id.as_str()),
                    remove,
                ),
            );
        }
        tk::add(body, chips);
        let like = selected
            .as_deref()
            .and_then(|s| edit::source_of(&t, s))
            .filter(|src| src.page == edit_page)
            .and_then(|src| edit::spec_at(&t, &edit::source_id(&t, &src)));
        let buttons = tk::hbox(8);
        let p = page.clone();
        let has_like = like.is_some();
        tk::add(
            buttons,
            tk::icon_text_button(
                "list-add-symbolic",
                if has_like {
                    "Add Pocket Like It"
                } else {
                    "Add Pocket"
                },
                move || {
                    let next = edit::add_free(&p, like.clone());
                    let new_id = format!(
                        "{prefix}-{}",
                        next.freeform.as_ref().unwrap().last().unwrap().name
                    );
                    apply_page(edit_page, next, None);
                    select_pocket(&new_id);
                },
            ),
        );
        let p = page.clone();
        tk::add(
            buttons,
            tk::button("Back to Columns", move || apply_page(edit_page, edit::back_to_columns(&p), None))
                .tooltip("Go back to the columns this page had before it became freeform (freeform changes are dropped; Undo restores them)."),
        );
        tk::add(body, buttons);
        return;
    }

    tk::add(
        body,
        tk::label(&format!("{name}: columns"))
            .class("heading")
            .xalign(0.0),
    );
    let n = page.columns.len();
    for (c, col) in page.columns.iter().enumerate() {
        let row = tk::hbox(6);
        tk::add(
            row,
            tk::label(&format!("C{}", c + 1))
                .class("heading")
                .width_chars(3)
                .valign(Align::Start)
                .margins(6, 0, 0, 0),
        );
        let chips = tk::wrap_box().hexpand(true);
        for (r, s) in col.slots.iter().enumerate() {
            let id = format!("{prefix}-c{}-r{}", c + 1, r + 1);
            let p = page.clone();
            tk::add(
                chips,
                chip(
                    &id,
                    s.orientation,
                    &s.print.label,
                    selected.as_deref() == Some(id.as_str()),
                    Some(Box::new(move || {
                        apply_page(edit_page, edit::remove_pocket(&p, c, r), None)
                    })),
                ),
            );
        }
        let p = page.clone();
        tk::add(
            chips,
            tk::icon_button(
                "list-add-symbolic",
                &format!("Add pocket to column {}", c + 1),
                move || apply_page(edit_page, edit::add_pocket(&p, c), None),
            ),
        );
        tk::add(row, chips);

        let menu = tk::vbox(0);
        let mb = tk::popover_button("view-more-symbolic", "", menu)
            .valign(Align::Start)
            .tooltip(&format!("Column {}", c + 1));
        tk::flat(mb);
        let item = |label: &str, f: Box<dyn Fn(&PageLayout) -> PageLayout>| {
            let p = page.clone();
            tk::menu_item(label, move || {
                tk::popdown(mb);
                apply_page(edit_page, f(&p), None);
            })
        };
        if c > 0 {
            tk::add(
                menu,
                item(
                    "Move Left",
                    Box::new(move |p| edit::move_column(p, c, c as isize - 1)),
                ),
            );
        }
        if c + 1 < n {
            tk::add(
                menu,
                item(
                    "Move Right",
                    Box::new(move |p| edit::move_column(p, c, c as isize + 1)),
                ),
            );
        }
        tk::add(
            menu,
            item(
                "All Portrait",
                Box::new(move |p| edit::set_column_orientation(p, c, PrintOrientation::Portrait)),
            ),
        );
        tk::add(
            menu,
            item(
                "All Landscape",
                Box::new(move |p| edit::set_column_orientation(p, c, PrintOrientation::Landscape)),
            ),
        );
        tk::add(
            menu,
            item(
                "Delete Column",
                Box::new(move |p| edit::remove_column(p, c)),
            ),
        );
        tk::add(row, mb);
        tk::add(body, row);
    }
    let buttons = tk::hbox(8).margins(6, 0, 0, 0);
    let p = page.clone();
    tk::add(
        buttons,
        tk::icon_text_button("list-add-symbolic", "Add Column", move || {
            apply_page(edit_page, edit::add_column(&p), None)
        }),
    );
    tk::add(
        buttons,
        tk::button("Convert to Freeform", move || make_freeform(edit_page))
            .tooltip("Place pockets freely: drag them on the album, add or remove any pocket. Everything stays where it is now."),
    );
    tk::add(body, buttons);
}

// --- Measurements ------------------------------------------------------------------------

/// Slider plus exact mm field in an action row.
fn mm_slider_row(title: &str, max: f64, f: impl Fn(f64) + 'static) -> (W, W, W) {
    let f = Rc::new(f);
    let row = tk::action_row(title, "");
    let f1 = f.clone();
    let scale = tk::scale(0.0, max, 0.5, 0.0, move |v| f1(v)).size(130, -1);
    let f2 = f.clone();
    let spin = tk::spin(0.0, 200.0, 0.5, 1, 0.0, move |v| f2(v)).valign(Align::Center);
    tk::add(row, scale);
    tk::add(row, spin);
    tk::add(row, tk::label("mm").class("dim-label"));
    (row, scale, spin)
}

fn set_mm(scale: W, spin: W, v: f64) {
    tk::set_scale(scale, v);
    tk::set_spin(spin, v);
}

fn edit_layout() -> (AlbumTemplate, EditPage, PageLayout) {
    let st = app().st.borrow();
    let t = st.hist.project.template.clone();
    let p = st.tmpl.edit_page;
    let layout = edit::page_of(&t, p).clone();
    (t, p, layout)
}

fn measurements_group() -> W {
    let g = tk::group(
        "Measurements",
        "Gaps are measured between the visible photo areas.",
    );
    let (col_row, col_s, col_n) = mm_slider_row("Column gap", 40.0, |v| {
        let (_, p, mut l) = edit_layout();
        l.column_gap_mm = v;
        apply_page(p, l, Some("colgap"));
    });
    let (row_row, row_s, row_n) = mm_slider_row("Row gap", 20.0, |v| {
        let (_, p, mut l) = edit_layout();
        l.row_gap_mm = v;
        apply_page(p, l, Some("rowgap"));
    });
    let (spine_row, spine_s, spine_n) = mm_slider_row("Spine gap", 100.0, |v| {
        let mut t = template();
        t.spine_gap_mm = v;
        apply(t, Some("spine"));
    });
    tk::add(g, col_row);
    tk::add(g, row_row);
    tk::add(g, spine_row);

    let (uni_row, uni_switch) = tk::switch_row(
        "Same hidden edge on all sides",
        "How much of each print the pocket hides",
        true,
        |same| {
            set_sel(|s| s.per_side = !same);
            let (_, p, mut l) = edit_layout();
            let i = l.pocket_inset;
            if same && !(i.top == i.right && i.right == i.bottom && i.bottom == i.left) {
                l.pocket_inset = Insets::all(i.top);
                apply_page(p, l, Some("inset"));
            }
        },
    );
    tk::add(g, uni_row);
    let (all_row, all_s, all_n) = mm_slider_row("Hidden edge", 10.0, |v| {
        let (_, p, mut l) = edit_layout();
        l.pocket_inset = Insets::all(v);
        apply_page(p, l, Some("inset"));
    });
    tk::add(g, all_row);
    let sides = ["Top", "Right", "Bottom", "Left"];
    let mut side_rows = Vec::new();
    let mut side_spins = Vec::new();
    for (k, name) in sides.iter().enumerate() {
        let (row, spin) = tk::spin_row(
            &format!("Hidden edge — {}", name.to_lowercase()),
            "",
            (0.0, 50.0, 0.5),
            1,
            0.0,
            "mm",
            move |v| {
                let (_, p, mut l) = edit_layout();
                l.pocket_inset = edit::with_side(l.pocket_inset, k, v);
                apply_page(p, l, Some("inset"));
            },
        );
        tk::add(g, row);
        side_rows.push(row);
        side_spins.push(spin);
    }
    let align = Segmented::new(&["Top", "Center", "Bottom"], 1, |i| {
        let mut t = template();
        t.v_align = [VAlign::Top, VAlign::Center, VAlign::Bottom][i];
        apply(t, None);
    });
    let align_row = tk::action_row("Column alignment", "Columns with different heights");
    tk::add(align_row, align.widget);
    tk::add(g, align_row);

    app().on_any(&[Topic::Project, Topic::TemplateSel], move || {
        let st = app().st.borrow();
        let t = &st.hist.project.template;
        let l = edit::page_of(t, st.tmpl.edit_page);
        let free = l.freeform.is_some();
        // Freeform pockets sit where they were dragged: the gaps only set
        // the spacing that dragging snaps to (explained above the pockets).
        let (col_title, row_title) = if free {
            ("Snap gap side by side", "Snap gap stacked")
        } else {
            ("Column gap", "Row gap")
        };
        tk::row_set_title(col_row, col_title);
        tk::row_set_title(row_row, row_title);
        tk::row_set_title(
            align_row,
            if free {
                "Page alignment"
            } else {
                "Column alignment"
            },
        );
        set_mm(col_s, col_n, l.column_gap_mm);
        set_mm(row_s, row_n, l.row_gap_mm);
        set_mm(spine_s, spine_n, t.spine_gap_mm);
        spine_row.visible(t.right_mode != RightPageMode::None);
        let i = l.pocket_inset;
        let uniform = i.top == i.right && i.right == i.bottom && i.bottom == i.left;
        let per_side = st.tmpl.per_side || !uniform;
        tk::set_switch(uni_switch, !per_side);
        all_row.visible(!per_side);
        set_mm(all_s, all_n, i.top);
        for (k, (r, s)) in side_rows.iter().zip(&side_spins).enumerate() {
            r.visible(per_side);
            tk::set_spin(*s, [i.top, i.right, i.bottom, i.left][k]);
        }
        align.set(match t.v_align {
            VAlign::Top => 0,
            VAlign::Center => 1,
            VAlign::Bottom => 2,
        });
    });
    g
}

// --- Single pocket ------------------------------------------------------------------------

const NUDGE_STEP: f64 = 0.5;

fn pocket_group() -> W {
    let holder = tk::vbox(0);
    section(
        &[Topic::Project, Topic::TemplateSel],
        holder,
        || {
            let st = app().st.borrow();
            let t = &st.hist.project.template;
            let Some(id) = &st.tmpl.selected else {
                return String::new();
            };
            let spec = edit::spec_at(t, id);
            let src = edit::source_of(t, id);
            format!(
                "{id}|{:?}|{:?}|{:?}|{:?}",
                spec.as_ref()
                    .map(|s| (&s.print, s.orientation, s.inset_override.is_some())),
                src,
                t.right_mode,
                src.map(|s| edit::page_of(t, s.page).freeform.as_ref().map(|f| f.len()))
            )
        },
        build_pocket,
    );
    holder
}

fn build_pocket(holder: W) {
    let st = app().st.borrow();
    let t = st.hist.project.template.clone();
    let Some(id) = st.tmpl.selected.clone() else {
        return;
    };
    drop(st);
    let (Some(spec), Some(src)) = (edit::spec_at(&t, &id), edit::source_of(&t, &id)) else {
        return;
    };
    let page = edit::page_of(&t, src.page).clone();
    let page_inset = if src.mirrored {
        page.pocket_inset.mirrored()
    } else {
        page.pocket_inset
    };
    let linked = id.starts_with('R') && t.right_mode != RightPageMode::Custom;
    let linked_to = edit::source_id(&t, &src);

    let g = tk::group(
        &format!("Pocket {id}"),
        &if linked {
            format!(
                "{} {linked_to}: size and hidden edge change both. The nudge is only for this pocket.",
                if src.mirrored { "Mirrors" } else { "Same as" }
            )
        } else {
            String::new()
        },
    );
    let close = tk::icon_button("window-close-symbolic", "Close", || select_pocket(""));

    // Print size.
    let standard = PrintSize::standard();
    let mut sizes = standard.clone();
    if !standard.iter().any(|s| s.label == spec.print.label) {
        sizes.push(spec.print.clone());
    }
    let mut names: Vec<String> = sizes.iter().map(describe).collect();
    names.push("Custom…".into());
    let names_ref: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    let cur = sizes
        .iter()
        .position(|s| s.label == spec.print.label)
        .unwrap_or(0);
    let idc = id.clone();
    let sizes_c = sizes.clone();
    let (size_row, size_dd) = tk::combo_row("Print", "", &names_ref, cur, move |i| {
        let t = template();
        let Some(spec) = edit::spec_at(&t, &idc) else {
            return;
        };
        if i < sizes_c.len() {
            apply(
                edit::set_spec_at(
                    &t,
                    &idc,
                    SlotSpec {
                        print: sizes_c[i].clone(),
                        ..spec
                    },
                ),
                None,
            );
        } else {
            custom_size(&idc, spec);
        }
    });
    let _ = size_dd;
    tk::add(size_row, close);
    tk::add(g, size_row);

    // Orientation.
    let idc = id.clone();
    let orient = Segmented::with_icons(
        &[
            (tk::ICON_PORTRAIT, "Portrait"),
            (tk::ICON_LANDSCAPE, "Landscape"),
        ],
        if spec.orientation == PrintOrientation::Portrait {
            0
        } else {
            1
        },
        move |i| {
            let t = template();
            if let Some(spec) = edit::spec_at(&t, &idc) {
                let o = if i == 0 {
                    PrintOrientation::Portrait
                } else {
                    PrintOrientation::Landscape
                };
                apply(
                    edit::set_spec_at(
                        &t,
                        &idc,
                        SlotSpec {
                            orientation: o,
                            ..spec
                        },
                    ),
                    None,
                );
            }
        },
    );
    let orow = tk::action_row("Orientation", "");
    tk::add(orow, orient.widget);
    tk::add(g, orow);

    // Own hidden edge.
    let idc = id.clone();
    let (own_row, _own) = tk::switch_row(
        "Own hidden edge",
        "Override the page's hidden edge for this pocket",
        spec.inset_override.is_some(),
        move |on| {
            let t = template();
            if let Some(spec) = edit::spec_at(&t, &idc) {
                apply(
                    edit::set_spec_at(
                        &t,
                        &idc,
                        SlotSpec {
                            inset_override: on.then_some(page_inset),
                            ..spec
                        },
                    ),
                    None,
                );
            }
        },
    );
    tk::add(g, own_row);
    let mut inset_spins = Vec::new();
    if spec.inset_override.is_some() {
        for (k, name) in ["Top", "Right", "Bottom", "Left"].iter().enumerate() {
            let idc = id.clone();
            let (row, spin) = tk::spin_row(
                &format!("    {name}"),
                "",
                (0.0, 50.0, 0.5),
                1,
                0.0,
                "mm",
                move |v| {
                    let t = template();
                    if let Some(spec) = edit::spec_at(&t, &idc)
                        && let Some(i) = spec.inset_override
                    {
                        apply(
                            edit::set_spec_at(
                                &t,
                                &idc,
                                SlotSpec {
                                    inset_override: Some(edit::with_side(i, k, v)),
                                    ..spec
                                },
                            ),
                            Some(&format!("own-inset-{idc}")),
                        );
                    }
                },
            );
            tk::add(g, row);
            inset_spins.push(spin);
        }
    }

    // Freeform position.
    let mut pos_spins = Vec::new();
    if src.free.is_some() && !linked {
        let pr = tk::action_row(
            "Position",
            "Top-left of the visible area. Only the distances between pockets matter.",
        );
        for axis in 0..2 {
            let idc = id.clone();
            let s = tk::spin(-2000.0, 2000.0, 0.5, 1, 0.0, move |v| {
                let t = template();
                let Some(src) = edit::source_of(&t, &idc) else {
                    return;
                };
                let (x, y) = edit::free_position(&t, &src);
                let (x, y) = if axis == 0 { (v, y) } else { (x, v) };
                apply(
                    edit::move_free(&t, &src, x, y),
                    Some(&format!("position-{idc}")),
                );
            })
            .valign(Align::Center)
            .tooltip(if axis == 0 {
                "→ x (mm)"
            } else {
                "↓ y (mm)"
            });
            tk::add(
                pr,
                tk::label(if axis == 0 { "x" } else { "y" }).class("dim-label"),
            );
            tk::add(pr, s);
            pos_spins.push(s);
        }
        tk::add(g, pr);
        let can_delete = page.freeform.as_ref().is_some_and(|f| f.len() > 1);
        let del_row = tk::action_row("Delete pocket", "");
        let del = tk::button("Delete", delete_selected)
            .class("destructive-action")
            .valign(Align::Center)
            .sensitive(can_delete);
        tk::add(del_row, del);
        tk::add(g, del_row);
    }

    // Nudge.
    let nudge_row = tk::action_row("Nudge", "Fine position correction for this pocket");
    let pad = tk::hbox(0).class("linked").valign(Align::Center);
    for (icon, dx, dy, tip) in [
        ("go-previous-symbolic", -NUDGE_STEP, 0.0, "Left"),
        ("go-up-symbolic", 0.0, -NUDGE_STEP, "Up"),
        ("go-down-symbolic", 0.0, NUDGE_STEP, "Down"),
        ("go-next-symbolic", NUDGE_STEP, 0.0, "Right"),
    ] {
        let idc = id.clone();
        let b = tk::icon_button(icon, tip, move || {
            let t = template();
            let (x, y) = edit::nudge_of(&t, &idc)
                .map(|n| (n.dx_mm, n.dy_mm))
                .unwrap_or((0.0, 0.0));
            apply(
                edit::set_nudge(&t, &idc, x + dx, y + dy),
                Some(&format!("nudge-{idc}")),
            );
        });
        tk::unflat(b);
        tk::add(pad, b);
    }
    tk::add(nudge_row, pad);
    let idc = id.clone();
    let reset = tk::button("Reset", move || {
        let t = template();
        apply(edit::set_nudge(&t, &idc, 0.0, 0.0), None);
    })
    .valign(Align::Center);
    tk::add(nudge_row, reset);
    tk::add(g, nudge_row);
    // A plain row, not an action row: next to two spin buttons an action
    // row's title gets squeezed to one letter per line in a narrow panel.
    let nv = tk::hbox(6).margins(8, 12, 8, 12);
    tk::add(nv, tk::label("Offset (mm)").xalign(0.0).hexpand(true));
    let mut nudge_spins = Vec::new();
    for axis in 0..2 {
        let idc = id.clone();
        let s = tk::spin(-50.0, 50.0, 0.5, 1, 0.0, move |v| {
            let t = template();
            let (x, y) = edit::nudge_of(&t, &idc)
                .map(|n| (n.dx_mm, n.dy_mm))
                .unwrap_or((0.0, 0.0));
            let (x, y) = if axis == 0 { (v, y) } else { (x, v) };
            apply(
                edit::set_nudge(&t, &idc, x, y),
                Some(&format!("nudge-{idc}")),
            );
        })
        .valign(Align::Center);
        tk::add(
            nv,
            tk::label(if axis == 0 { "x" } else { "y" }).class("dim-label"),
        );
        tk::add(nv, s);
        nudge_spins.push(s);
    }
    tk::add(g, tk::list_row(nv));
    tk::add(holder, g);

    // Live values.
    let idc = id.clone();
    app().on_scoped(g, &[Topic::Project], move || {
        let st = app().st.borrow();
        let t = &st.hist.project.template;
        if let Some(spec) = edit::spec_at(t, &idc)
            && let Some(i) = spec.inset_override
        {
            for (k, s) in inset_spins.iter().enumerate() {
                tk::set_spin(*s, [i.top, i.right, i.bottom, i.left][k]);
            }
        }
        if let Some(src) = edit::source_of(t, &idc)
            && src.free.is_some()
            && !pos_spins.is_empty()
        {
            let (x, y) = edit::free_position(t, &src);
            tk::set_spin(pos_spins[0], x);
            tk::set_spin(pos_spins[1], y);
        }
        let (x, y) = edit::nudge_of(t, &idc)
            .map(|n| (n.dx_mm, n.dy_mm))
            .unwrap_or((0.0, 0.0));
        tk::set_spin(nudge_spins[0], x);
        tk::set_spin(nudge_spins[1], y);
        reset.sensitive(x != 0.0 || y != 0.0);
    });
}

fn describe(p: &PrintSize) -> String {
    let mm = |v: f64| {
        if v.fract() == 0.0 {
            format!("{v:.0}")
        } else {
            format!("{v}")
        }
    };
    format!("{} ({}×{})", p.label, mm(p.short_mm), mm(p.long_mm))
}

/// Scripted runs: the custom print size dialog of pocket `id`.
pub fn ask_custom_size(id: &str) {
    if let Some(spec) = edit::spec_at(&template(), id) {
        custom_size(id, spec);
    }
}

/// Ask for a custom print size for pocket `id`.
fn custom_size(id: &str, spec: SlotSpec) {
    let label = tk::entry(&spec.print.label, "Label (folder name)", |_| {});
    let short = tk::spin(10.0, 1000.0, 1.0, 1, spec.print.short_mm, |_| {});
    let long = tk::spin(10.0, 1000.0, 1.0, 1, spec.print.long_mm, |_| {});
    let form = tk::vbox(8);
    tk::add(form, label);
    let sizes = tk::hbox(8);
    tk::add(sizes, tk::label("Short side"));
    tk::add(sizes, short);
    tk::add(sizes, tk::label("Long side"));
    tk::add(sizes, long);
    tk::add(sizes, tk::label("mm").class("dim-label"));
    tk::add(form, sizes);
    let id = id.to_string();
    let print = spec.print.clone();
    tk::alert(
        app().window.get(),
        "Custom print size",
        "",
        &[
            ("cancel", "Cancel", tk::Appearance::Default),
            ("ok", "OK", tk::Appearance::Suggested),
        ],
        Some(form),
        move |r| {
            if r != "ok" {
                // Show the previous size again in the drop-down.
                app().notify(&[Topic::Project]);
                return;
            }
            let name = tk::entry_text(label).trim().to_string();
            let (a, b) = (tk::spin_value(short), tk::spin_value(long));
            if name.is_empty() {
                return;
            }
            let t = template();
            if let Some(spec) = edit::spec_at(&t, &id) {
                let p = PrintSize {
                    label: name,
                    short_mm: a.min(b),
                    long_mm: a.max(b),
                };
                let _ = &print;
                apply(
                    edit::set_spec_at(&t, &id, SlotSpec { print: p, ..spec }),
                    None,
                );
            }
        },
    );
}
