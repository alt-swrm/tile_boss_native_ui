//! Spreads tab: lay photos over the album's spreads. Click selects pockets
//! (Shift/Ctrl adds), dragging a photo pans it, scroll / pinch zooms around
//! the pointer, Shift+scroll and two-finger twist rotate.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use tile_core::compose::{GapMode, Placement, TileMapping};
use tile_core::layout::{PageSide, ResolvedSpread};

use crate::app::{Tab, Topic, app};
use crate::canvas::{self, PlacedGroup, Scene};
use crate::model::geom::{Pt, SpreadViewport, placement};
use crate::tk::draw::{Palette, drawing};
use crate::tk::{self, Align, Segmented, W, input};

/// Groups of the current spread with photos and inspections.
fn placed_groups<'a>(st: &'a crate::app::State, spread: &ResolvedSpread) -> Vec<PlacedGroup<'a>> {
    let p = &st.hist.project;
    let i = st.sel.spread.min(p.spreads.len().saturating_sub(1));
    p.spreads[i]
        .groups
        .iter()
        .map(|g| {
            let photo = st.lib.get(&g.image_path);
            let info = photo.and_then(|ph| {
                tile_core::compose::inspect_group(
                    spread,
                    &g.slot_ids,
                    g.mode,
                    g.placement,
                    ph.width,
                    ph.height,
                )
            });
            PlacedGroup {
                group: g,
                photo,
                info,
            }
        })
        .collect()
}

fn resolved() -> Option<ResolvedSpread> {
    tile_core::layout::resolve(&app().st.borrow().hist.project.template).ok()
}

/// Put the library's selected photo on the selected pockets (tests).
pub fn assign_selected_photo() {
    let path = app().st.borrow().lib.selected.clone();
    if let Some(p) = path {
        assign(&p);
    }
}

/// Put photo `path` over the selected pockets as a new group.
fn assign(path: &str) {
    let a = app();
    let (spread, selected) = {
        let st = a.st.borrow();
        (st.sel.spread, st.sel.selected.clone())
    };
    if selected.is_empty() {
        return;
    }
    crate::photos::open_photo(path, false);
    let mut g = 0;
    a.edit(|h| g = h.assign_photo(spread, &selected, path, GapMode::Window));
    a.st.borrow_mut().sel.active_group = Some(g);
    a.notify(&[Topic::Selection]);
}

fn select(ids: BTreeSet<String>) {
    let a = app();
    a.st.borrow_mut().sel.selected = ids;
    a.notify(&[Topic::Selection]);
}

/// Ctrl+A on the Spreads tab.
pub fn select_all() {
    if let Some(s) = resolved() {
        select(s.slots.iter().map(|x| x.id.clone()).collect());
    }
}

fn show_spread(i: usize) {
    let a = app();
    a.st.borrow_mut().sel.show_spread(i);
    a.notify(&[Topic::Selection]);
}

fn current() -> (usize, usize) {
    let st = app().st.borrow();
    (st.sel.spread, st.hist.project.spreads.len())
}

// --- Page -------------------------------------------------------------------------------

pub fn page() -> W {
    let a = app();
    let heading = tk::label("")
        .class("heading")
        .xalign(0.0)
        .ellipsize()
        .hexpand(true);
    let hint = tk::label(&input::keys("Click pockets, then “Put photo here”. Drag to move a photo, scroll to zoom, Shift+scroll to rotate."))
        .class("dim-label")
        .class("caption")
        .xalign(0.0)
        .ellipsize();
    let top = tk::vbox(2).margins(12, 16, 6, 16);
    tk::add(top, heading);
    tk::add(top, hint);

    let editor = editor_canvas().expand();
    let error = tk::label("")
        .class("error")
        .wrap()
        .valign(Align::Center)
        .vexpand(true);
    let left = tk::vbox(0).expand();
    tk::add(left, top);
    tk::add(left, editor.margins(0, 12, 0, 12));
    tk::add(left, error);
    tk::add(left, tk::separator(tk::HORIZONTAL));
    tk::add(left, strip());

    a.on_any(
        &[Topic::Project, Topic::Selection, Topic::Library],
        move || {
            let st = app().st.borrow();
            let p = &st.hist.project;
            tk::set_text(
                heading,
                &format!(
                    "Spread {} of {}  ·  {}",
                    st.sel.spread + 1,
                    p.spreads.len(),
                    p.template.name
                ),
            );
            match tile_core::layout::resolve(&p.template) {
                Ok(_) => {
                    editor.visible(true);
                    error.visible(false);
                }
                Err(e) => {
                    editor.visible(false);
                    error.visible(true);
                    tk::set_text(error, &format!("The album template is invalid: {e}"));
                }
            }
            editor.redraw();
        },
    );

    let side = tk::vbox(18).margins(18, 18, 24, 18);
    tk::add(side, selection_group());
    tk::add(side, group_panel());
    tk::add(side, crate::export::panel());
    let scroller = tk::scrolled(side)
        .size(400, -1)
        .vexpand(true)
        .hexpand(false);

    let root = tk::hbox(0);
    tk::add(root, left);
    tk::add(root, tk::separator(tk::VERTICAL));
    tk::add(root, scroller);
    root
}

// --- Canvas ------------------------------------------------------------------------------

/// A pan / pinch in progress.
struct Gesture {
    group: usize,
    start: Placement,
    /// Spread mm − image-space mm for the pocket the gesture started on.
    offset: Pt,
    /// Image-space point under the pointer at the start.
    from: Pt,
    started: bool,
    /// Pinch state.
    scale: f64,
    angle: f64,
    focal: Pt,
}

thread_local! {
    static GESTURE: RefCell<Option<Gesture>> = const { RefCell::new(None) };
    static POINTER: Cell<Pt> = const { Cell::new(Pt { x: 0.0, y: 0.0 }) };
    static CANVAS: Cell<W> = const { Cell::new(W::NULL) };
}

/// The editor canvas and the centre of pocket `id` on it (scripted input).
pub fn pocket_point(id: &str) -> Option<(W, f64, f64)> {
    let area = CANVAS.get();
    let spread = resolved()?;
    let r = viewport(area, &spread).rect_px(&spread.slot(id)?.window);
    Some((area, r.l + r.w() / 2.0, r.t + r.h() / 2.0))
}

/// Placement of the photo on pocket `id` of the current spread (scripted runs).
pub fn placement_of(id: &str) -> Option<Placement> {
    let spread = resolved()?;
    let st = app().st.borrow();
    placed_groups(&st, &spread)
        .iter()
        .find(|g| g.group.slot_ids.iter().any(|s| s == id))
        .and_then(|g| g.info.as_ref().map(|i| i.placement))
}

fn offset_of(m: &TileMapping) -> Pt {
    Pt::new(
        m.window_spread.x - m.window_image.x,
        m.window_spread.y - m.window_image.y,
    )
}

fn viewport(area: W, spread: &ResolvedSpread) -> SpreadViewport {
    canvas::fit(spread, area.width() as f64, area.height() as f64)
}

/// (group index, placement, offset) of the photo under `px`.
fn group_at(area: W, px: Pt) -> Option<(usize, Placement, Pt, SpreadViewport)> {
    let spread = resolved()?;
    let vp = viewport(area, &spread);
    let slot = vp.slot_at(&spread, px)?.id.clone();
    let st = app().st.borrow();
    let groups = placed_groups(&st, &spread);
    for (i, g) in groups.iter().enumerate() {
        if let Some(info) = &g.info
            && let Some(m) = info.mappings.iter().find(|m| m.slot_id == slot)
        {
            return Some((i, info.placement, offset_of(m), vp));
        }
    }
    None
}

fn set_placement(group: usize, p: Option<Placement>, coalesce: Option<&str>) {
    let a = app();
    let spread = a.st.borrow().sel.spread;
    let g = {
        let st = a.st.borrow();
        let Some(g) = st
            .hist
            .project
            .spreads
            .get(spread)
            .and_then(|s| s.groups.get(group))
        else {
            return;
        };
        g.clone()
    };
    a.edit(|h| {
        h.update_group(
            spread,
            group,
            tile_core::compose::ImageGroup { placement: p, ..g },
            coalesce,
        )
    });
}

fn set_active(group: Option<usize>) {
    let a = app();
    if a.st.borrow().sel.active_group != group {
        a.st.borrow_mut().sel.active_group = group;
        a.notify(&[Topic::Selection]);
    }
}

fn editor_canvas() -> W {
    let area = drawing(|cr, w, h| {
        let st = app().st.borrow();
        let Ok(spread) = tile_core::layout::resolve(&st.hist.project.template) else {
            return;
        };
        let groups = placed_groups(&st, &spread);
        canvas::paint(
            cr,
            w,
            h,
            &Scene {
                spread: &spread,
                groups: &groups,
                selected: &st.sel.selected,
                active_group: st.sel.active_group,
                viewport: None,
                guides: &[],
            },
        );
    });
    input::focusable(area);
    CANVAS.set(area);
    let cell = Rc::new(Cell::new(area));

    // Click / drag.
    let c = cell.clone();
    let press = Rc::new(Cell::new((Pt::default(), 0u32)));
    let p1 = press.clone();
    let p2 = press.clone();
    input::on_drag(
        area,
        1,
        input::Drag {
            begin: Box::new(move |x, y, _b, mods| {
                p1.set((Pt::new(x, y), mods));
                let g = group_at(c.get(), Pt::new(x, y)).map(|(gi, pl, off, vp)| {
                    let mm = vp.to_mm(Pt::new(x, y));
                    Gesture {
                        group: gi,
                        start: pl,
                        offset: off,
                        from: Pt::new(mm.x - off.x, mm.y - off.y),
                        started: false,
                        scale: 1.0,
                        angle: 0.0,
                        focal: Pt::new(x, y),
                    }
                });
                GESTURE.with(|x| *x.borrow_mut() = g);
            }),
            update: {
                let c = cell.clone();
                Box::new(move |dx, dy| {
                    let (start, _) = p2.get();
                    let moved = dx.abs() > 3.0 || dy.abs() > 3.0;
                    let step = GESTURE.with(|x| {
                        let mut x = x.borrow_mut();
                        let g = x.as_mut()?;
                        if !g.started && !moved {
                            return None;
                        }
                        let first = !g.started;
                        g.started = true;
                        Some((first, g.group, g.start, g.offset, g.from))
                    });
                    let Some((first, group, start_pl, off, from)) = step else {
                        return;
                    };
                    if first {
                        set_active(Some(group));
                        app().st.borrow_mut().hist.begin_gesture();
                        input::set_cursor(c.get(), "grabbing");
                    }
                    let Some(spread) = resolved() else { return };
                    let vp = viewport(c.get(), &spread);
                    let mm = vp.to_mm(Pt::new(start.x + dx, start.y + dy));
                    let to = Pt::new(mm.x - off.x, mm.y - off.y);
                    set_placement(
                        group,
                        Some(placement::transform(&start_pl, from, to, 1.0, 0.0)),
                        None,
                    );
                })
            },
            end: {
                let c = cell.clone();
                Box::new(move |dx, dy| {
                    let g = GESTURE.with(|x| x.borrow_mut().take());
                    if g.as_ref().is_some_and(|g| g.started) {
                        app().st.borrow_mut().hist.end_gesture();
                        app().notify(&[Topic::Project]);
                        input::set_cursor(c.get(), "");
                        return;
                    }
                    if dx.abs() > 3.0 || dy.abs() > 3.0 {
                        return;
                    }
                    // A click: select pockets.
                    let (pt, mods) = press.get();
                    let Some(spread) = resolved() else { return };
                    let vp = viewport(c.get(), &spread);
                    let a = app();
                    match vp.slot_at(&spread, pt) {
                        None => {
                            a.st.borrow_mut().sel.selected.clear();
                        }
                        Some(slot) => {
                            let add = mods & (input::SHIFT | input::CTRL) != 0;
                            let mut st = a.st.borrow_mut();
                            let st = &mut *st;
                            st.sel.tap_slot(&st.hist.project, &slot.id, add);
                        }
                    }
                    a.notify(&[Topic::Selection]);
                    c.get().focus();
                })
            },
        },
    );

    // Pointer position for scroll zoom.
    input::on_motion(area, |x, y| POINTER.with(|p| p.set(Pt::new(x, y))), || {});

    // Scroll: zoom around the pointer; Shift+scroll rotates.
    let c = cell.clone();
    input::on_scroll(area, move |_dx, dy, mods| {
        let px = POINTER.with(|p| p.get());
        let Some((gi, pl, off, vp)) = group_at(c.get(), px) else {
            return false;
        };
        let mm = vp.to_mm(px);
        let focus = Pt::new(mm.x - off.x, mm.y - off.y);
        set_active(Some(gi));
        if mods & input::SHIFT != 0 {
            let deg = pl.rotation_deg + dy * 2.0;
            set_placement(
                gi,
                Some(placement::rotate_to(&pl, focus, deg)),
                Some(&format!("rotate-{gi}")),
            );
        } else {
            let factor = (-dy * 0.1).exp();
            set_placement(
                gi,
                Some(placement::zoom(&pl, focus, factor)),
                Some(&format!("zoom-{gi}")),
            );
        }
        true
    });

    // Pinch zoom + two-finger rotate (touchpads and touch screens).
    let c = cell.clone();
    let zoom_ctrl = Rc::new(Cell::new(std::ptr::null_mut()));
    let zc = zoom_ctrl.clone();
    let zc2 = zoom_ctrl.clone();
    let z = input::on_zoom(
        area,
        move || {
            let center = input::gesture_center(zc.get())
                .map(|(x, y)| Pt::new(x, y))
                .unwrap_or(POINTER.with(|p| p.get()));
            let g = group_at(c.get(), center).map(|(gi, pl, off, vp)| {
                let mm = vp.to_mm(center);
                Gesture {
                    group: gi,
                    start: pl,
                    offset: off,
                    from: Pt::new(mm.x - off.x, mm.y - off.y),
                    started: true,
                    scale: 1.0,
                    angle: 0.0,
                    focal: center,
                }
            });
            if let Some(g) = &g {
                set_active(Some(g.group));
                app().st.borrow_mut().hist.begin_gesture();
            }
            GESTURE.with(|x| *x.borrow_mut() = g);
        },
        {
            let c = cell.clone();
            move |scale| {
                if let Some(center) = input::gesture_center(zc2.get()) {
                    GESTURE.with(|x| {
                        if let Some(g) = x.borrow_mut().as_mut() {
                            g.focal = Pt::new(center.0, center.1);
                        }
                    });
                }
                pinch_update(c.get(), Some(scale), None);
            }
        },
        || {
            if GESTURE.with(|x| x.borrow_mut().take()).is_some() {
                app().st.borrow_mut().hist.end_gesture();
                app().notify(&[Topic::Project]);
            }
        },
    );
    zoom_ctrl.set(z);
    let c = cell.clone();
    input::on_rotate(area, move |delta| pinch_update(c.get(), None, Some(delta)));
    area
}

fn pinch_update(area: W, scale: Option<f64>, angle: Option<f64>) {
    let step = GESTURE.with(|x| {
        let mut x = x.borrow_mut();
        let g = x.as_mut()?;
        if let Some(s) = scale {
            g.scale = s;
        }
        if let Some(a) = angle {
            g.angle = a;
        }
        Some((
            g.group, g.start, g.offset, g.from, g.scale, g.angle, g.focal,
        ))
    });
    let Some((group, start, off, from, s, ang, focal)) = step else {
        return;
    };
    let Some(spread) = resolved() else { return };
    let vp = viewport(area, &spread);
    let mm = vp.to_mm(focal);
    let to = Pt::new(mm.x - off.x, mm.y - off.y);
    set_placement(
        group,
        Some(placement::transform(&start, from, to, s.max(0.05), ang)),
        None,
    );
}

// --- Spread strip ------------------------------------------------------------------------

fn strip() -> W {
    let chips = tk::hbox(6);
    let scroller = tk::scrolled(chips).hexpand(true);
    tk::scroll_policy(scroller, tk::POLICY_AUTOMATIC, tk::POLICY_NEVER);
    let left = tk::icon_button("go-previous-symbolic", "Move spread left", || {
        let (i, _) = current();
        if i > 0 {
            app().edit(|h| h.move_spread(i, i as isize - 1));
            show_spread(i - 1);
        }
    });
    let right = tk::icon_button("go-next-symbolic", "Move spread right", || {
        let (i, n) = current();
        if i + 1 < n {
            app().edit(|h| h.move_spread(i, i as isize + 1));
            show_spread(i + 1);
        }
    });
    let dup = tk::icon_button("edit-copy-symbolic", "Duplicate spread", || {
        let (i, _) = current();
        app().edit(|h| h.duplicate_spread(i));
        show_spread(i + 1);
    });
    let del = tk::icon_button("user-trash-symbolic", "Delete spread", || {
        let (i, n) = current();
        if n > 1 {
            app().edit(|h| h.remove_spread(i));
            show_spread(i.saturating_sub(1).min(n - 2));
        }
    });
    let add = tk::icon_text_button("list-add-symbolic", "Spread", || {
        let (i, _) = current();
        app().edit(|h| h.add_spread(Some(i)));
        show_spread(i + 1);
    });
    let row = tk::hbox(6).margins(8, 12, 8, 12);
    tk::add(row, scroller);
    tk::add(row, left);
    tk::add(row, right);
    tk::add(row, dup);
    tk::add(row, del);
    tk::add(row, add);

    let shown: Rc<RefCell<Vec<String>>> = Default::default();
    app().on_any(&[Topic::Project, Topic::Selection], move || {
        let st = app().st.borrow();
        let p = &st.hist.project;
        let cur = st.sel.spread;
        let labels: Vec<String> = p
            .spreads
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let l = if s.groups.is_empty() {
                    format!("{}", i + 1)
                } else {
                    format!(
                        "{} · {} photo{}",
                        i + 1,
                        s.groups.len(),
                        if s.groups.len() == 1 { "" } else { "s" }
                    )
                };
                format!("{l}{}", if i == cur { "*" } else { "" })
            })
            .collect();
        left.sensitive(cur > 0);
        right.sensitive(cur + 1 < p.spreads.len());
        del.sensitive(p.spreads.len() > 1);
        if *shown.borrow() == labels {
            return;
        }
        *shown.borrow_mut() = labels.clone();
        drop(st);
        let chips = chips;
        tk::sys::idle_local(move || {
            tk::clear(chips);
            for (i, l) in labels.iter().enumerate() {
                let active = l.ends_with('*');
                let t = tk::toggle(l.trim_end_matches('*'), active, move |_| show_spread(i));
                tk::add(chips, t);
            }
        });
    });
    row
}

// --- Selection panel ---------------------------------------------------------------------

fn selection_group() -> W {
    let g = tk::group(
        "Pockets",
        &input::keys("Click a pocket; Shift/Ctrl+click adds more."),
    );
    let title_row = tk::action_row("Select pockets", "");
    let all = tk::button("All", select_all).valign(Align::Center);
    let leftp = tk::button("Left", || {
        if let Some(s) = resolved() {
            select(
                s.slots
                    .iter()
                    .filter(|x| x.page == PageSide::Left)
                    .map(|x| x.id.clone())
                    .collect(),
            );
        }
    })
    .valign(Align::Center);
    let rightp = tk::button("Right", || {
        if let Some(s) = resolved() {
            select(
                s.slots
                    .iter()
                    .filter(|x| x.page == PageSide::Right)
                    .map(|x| x.id.clone())
                    .collect(),
            );
        }
    })
    .valign(Align::Center);
    let none = tk::button("None", || select(BTreeSet::new())).valign(Align::Center);
    let sel_buttons = tk::linked().valign(Align::Center);
    tk::add(sel_buttons, all);
    tk::add(sel_buttons, leftp);
    tk::add(sel_buttons, rightp);
    tk::add(sel_buttons, none);
    tk::add(title_row, sel_buttons);
    tk::add(g, title_row);

    // "Put photo here": the library's photos, or open one.
    let list = tk::vbox(2);
    let put = tk::popover_button("", "Put Photo Here", tk::scrolled(list).size(300, 360));
    tk::add_class(put, "suggested-action");
    let clear = tk::icon_button(
        "edit-clear-all-symbolic",
        "Remove photo from selected pockets (Delete)",
        crate::actions::delete_selection,
    );
    let put_row = tk::action_row("Photo", "");
    tk::add(put_row, put.valign(Align::Center));
    tk::add(put_row, clear.valign(Align::Center));
    tk::add(g, put_row);

    let put_btn = put;
    app().on(Topic::Library, move || {
        tk::clear(list);
        let st = app().st.borrow();
        for p in &st.lib.photos {
            let path = p.path.clone();
            let thumb_path = p.path.clone();
            let row = tk::hbox(10);
            let th = drawing(move |cr, w, h| {
                let st = app().st.borrow();
                if let Some(ph) = st.lib.get(&thumb_path) {
                    cr.save();
                    cr.rounded(0.0, 0.0, w, h, 4.0);
                    cr.clip();
                    cr.image_in(&ph.thumb, 0.0, 0.0, w, h, true);
                    cr.restore();
                }
            })
            .size(48, 36);
            tk::add(row, th);
            tk::add(
                row,
                tk::label(&p.name).ellipsize().xalign(0.0).hexpand(true),
            );
            let b = tk::button("", move || {
                tk::popdown(put_btn);
                assign(&path);
            });
            tk::flat(b);
            tk::set_button_child(b, row);
            tk::add(list, b);
        }
        tk::add(
            list,
            tk::menu_item("Open Photo…", move || {
                tk::popdown(put_btn);
                let built_in = app().st.borrow().settings.picker.built_in;
                let done = |paths: Vec<String>| {
                    if let Some(p) = paths.first() {
                        assign(p);
                    }
                };
                if built_in {
                    crate::browser::show(None, false, done);
                } else {
                    crate::filedlg::open(
                        crate::model::settings::DialogKind::Photos,
                        "Open Photo",
                        Some(&crate::filedlg::IMAGES),
                        false,
                        done,
                    );
                }
            }),
        );
    });

    app().on_any(&[Topic::Selection, Topic::Project], move || {
        let st = app().st.borrow();
        let n = st.sel.selected.len();
        tk::row_set_title(
            title_row,
            &if n == 0 {
                "Select pockets".to_string()
            } else {
                format!("{n} pocket{} selected", if n == 1 { "" } else { "s" })
            },
        );
        put.sensitive(n > 0);
        clear.sensitive(n > 0);
        let two_pages =
            tile_core::layout::resolve(&st.hist.project.template).is_ok_and(|s| s.spine.is_some());
        rightp.visible(two_pages);
    });
    g
}

// --- Group panel -------------------------------------------------------------------------

/// Centre of the group's windows in image space (zoom / rotate pivot).
fn windows_center(ms: &[TileMapping]) -> Pt {
    let Some(first) = ms.first() else {
        return Pt::default();
    };
    let mut r = first.window_image;
    for m in &ms[1..] {
        r = r.union(&m.window_image);
    }
    Pt::new(r.x + r.width / 2.0, r.y + r.height / 2.0)
}

/// What the group panel needs about the active group.
struct ActiveInfo {
    index: usize,
    name: String,
    loaded: bool,
    dpi: f64,
    pockets: usize,
    uncovered: Vec<String>,
    mode: GapMode,
    placement: Placement,
    auto: Placement,
    focus: Pt,
    has_placement: bool,
    path: String,
}

fn active_info() -> Option<ActiveInfo> {
    let st = app().st.borrow();
    let spread = tile_core::layout::resolve(&st.hist.project.template).ok()?;
    let gi = st.sel.active_group?;
    let groups = placed_groups(&st, &spread);
    let g = groups.get(gi)?;
    let name = crate::photos::file_name(&g.group.image_path);
    let Some((info, photo)) = g.info.as_ref().zip(g.photo) else {
        return Some(ActiveInfo {
            index: gi,
            name,
            loaded: false,
            dpi: 0.0,
            pockets: g.group.slot_ids.len(),
            uncovered: vec![],
            mode: g.group.mode,
            placement: Placement {
                center_x_mm: 0.0,
                center_y_mm: 0.0,
                mm_per_px: 1.0,
                rotation_deg: 0.0,
            },
            auto: Placement {
                center_x_mm: 0.0,
                center_y_mm: 0.0,
                mm_per_px: 1.0,
                rotation_deg: 0.0,
            },
            focus: Pt::default(),
            has_placement: false,
            path: g.group.image_path.clone(),
        });
    };
    let auto = tile_core::compose::inspect_group(
        &spread,
        &g.group.slot_ids,
        g.group.mode,
        None,
        photo.width,
        photo.height,
    )?
    .placement;
    Some(ActiveInfo {
        index: gi,
        name,
        loaded: true,
        dpi: info.effective_dpi,
        pockets: g.group.slot_ids.len(),
        uncovered: info.uncovered.clone(),
        mode: g.group.mode,
        placement: info.placement,
        auto,
        focus: windows_center(&info.mappings),
        has_placement: g.group.placement.is_some(),
        path: g.group.image_path.clone(),
    })
}

fn group_panel() -> W {
    let g = tk::group("Photo", "");
    let info_row = tk::action_row("", "");
    let dpi = tk::label("").class("pill").valign(Align::Center);
    tk::add(info_row, dpi);
    tk::add(g, info_row);
    let warn_row = tk::action_row("Not fully covered", "");
    tk::row_prefix(
        warn_row,
        tk::icon("dialog-warning-symbolic", 16).class("error"),
    );
    tk::add(g, warn_row);

    let mode = Segmented::new(&["Window", "Split"], 0, |i| {
        let Some(info) = active_info() else { return };
        let a = app();
        let spread = a.st.borrow().sel.spread;
        a.edit(|h| {
            h.set_mode(
                spread,
                info.index,
                if i == 0 {
                    GapMode::Window
                } else {
                    GapMode::Split
                },
            )
        });
    });
    let mode_row = tk::action_row(
        "Gaps",
        "Window: lines stay straight across gaps · Split: no pixels lost under gaps",
    );
    tk::add(mode_row, mode.widget.valign(Align::Center));
    tk::add(g, mode_row);

    let zoom_val = tk::label("").class("numeric").width_chars(6).xalign(1.0);
    let zoom = tk::scale(-1.0, 2.0, 0.01, 0.0, |v| {
        let Some(i) = active_info() else { return };
        let cur = i.placement.mm_per_px / i.auto.mm_per_px;
        set_placement(
            i.index,
            Some(placement::zoom(&i.placement, i.focus, 2f64.powf(v) / cur)),
            Some(&format!("zoom-slider-{}", i.index)),
        );
    })
    .size(170, -1);
    tk::scale_mark(zoom, 0.0);
    let zoom_row = tk::action_row("Zoom", "");
    tk::add(zoom_row, zoom);
    tk::add(zoom_row, zoom_val);
    tk::add(g, zoom_row);

    let rot_val = tk::label("").class("numeric").width_chars(6).xalign(1.0);
    let rot = tk::scale(-180.0, 180.0, 0.5, 0.0, |v| {
        let Some(i) = active_info() else { return };
        set_placement(
            i.index,
            Some(placement::rotate_to(&i.placement, i.focus, v)),
            Some(&format!("rot-slider-{}", i.index)),
        );
    })
    .size(170, -1);
    tk::scale_mark(rot, 0.0);
    let rot_row = tk::action_row("Rotate", "");
    tk::add(rot_row, rot);
    tk::add(rot_row, rot_val);
    tk::add(g, rot_row);

    let rl = tk::icon_button("object-rotate-left-symbolic", "Rotate 90° left", || {
        if let Some(i) = active_info() {
            set_placement(
                i.index,
                Some(placement::rotate_to(
                    &i.placement,
                    i.focus,
                    i.placement.rotation_deg - 90.0,
                )),
                None,
            );
        }
    });
    let rr = tk::icon_button("object-rotate-right-symbolic", "Rotate 90° right", || {
        if let Some(i) = active_info() {
            set_placement(
                i.index,
                Some(placement::rotate_to(
                    &i.placement,
                    i.focus,
                    i.placement.rotation_deg + 90.0,
                )),
                None,
            );
        }
    });
    let fit = tk::icon_text_button("zoom-fit-best-symbolic", "Fit", || {
        if let Some(i) = active_info() {
            set_placement(i.index, None, None);
        }
    });
    let tools_row = tk::action_row(
        "Turn & fit",
        "Drag the photo to move it; scroll or pinch to zoom.",
    );
    let tools = tk::hbox(4).valign(Align::Center);
    tk::add(tools, rl);
    tk::add(tools, rr);
    tk::add(tools, fit);
    tk::add(tools_row, tools);
    tk::add(g, tools_row);

    let missing_row = tk::action_row("Photo not loaded", "");
    tk::add(g, missing_row);

    app().on_any(
        &[Topic::Project, Topic::Selection, Topic::Library],
        move || {
            let info = active_info();
            g.visible(info.is_some());
            let Some(i) = info else { return };
            tk::row_set_title(info_row, &i.name);
            tk::row_set_subtitle(
                info_row,
                &format!(
                    "{} pocket{}",
                    i.pockets,
                    if i.pockets == 1 { "" } else { "s" }
                ),
            );
            missing_row.visible(!i.loaded);
            tk::row_set_subtitle(missing_row, &i.path);
            for r in [mode_row, zoom_row, rot_row, tools_row] {
                r.visible(i.loaded);
            }
            dpi.visible(i.loaded);
            warn_row.visible(i.loaded && !i.uncovered.is_empty());
            if !i.loaded {
                return;
            }
            let low = i.dpi < tile_core::export::LOW_DPI;
            tk::set_text(
                dpi,
                &format!("{}{} DPI", if low { "⚠ " } else { "" }, i.dpi.round()),
            );
            tk::set_class(dpi, "badge-error", low);
            tk::set_class(dpi, "badge-ok", !low);
            tk::row_set_subtitle(warn_row, &i.uncovered.join(", "));
            mode.set(if i.mode == GapMode::Window { 0 } else { 1 });
            let z = i.placement.mm_per_px / i.auto.mm_per_px;
            tk::set_scale(zoom, (z.ln() / std::f64::consts::LN_2).clamp(-1.0, 2.0));
            tk::set_text(zoom_val, &format!("{}%", (z * 100.0).round()));
            tk::set_scale(rot, i.placement.rotation_deg.clamp(-180.0, 180.0));
            tk::set_text(rot_val, &format!("{:.1}°", i.placement.rotation_deg));
            fit.sensitive(i.has_placement);
        },
    );
    let _ = Palette::current;
    let _ = Tab::Spreads;
    g
}
