//! Edits of album templates for the template editor (pure, unit-tested).
//!
//! Slot ids follow the resolver: `L-c<col>-r<row>` / `R-c<col>-r<row>`,
//! 1-based, columns counted left to right as seen on the open album.
//! Freeform pockets are `L-<name>` / `R-<name>` (see `FreePocket::name`).

use tile_core::geometry::Insets;
use tile_core::layout::{
    AlbumTemplate, FreePocket, PageLayout, PocketColumn, PrintOrientation, PrintSize,
    RightPageMode, SlotNudge, SlotSpec,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditPage {
    Left,
    Right,
}

/// Where a pocket's structure (size, orientation, hidden edge) is defined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotSource {
    /// Page whose layout holds the pocket (left, or the custom right page).
    pub page: EditPage,
    pub column: usize,
    pub row: usize,
    /// Index in the page's `freeform` list (None on a column page).
    pub free: Option<usize>,
    /// The pocket is the mirror image of a left-page pocket, so left/right
    /// hidden edges are swapped.
    pub mirrored: bool,
}

pub fn standard_10x15() -> PrintSize {
    PrintSize::standard_10x15()
}

fn mirror_spec(s: &SlotSpec) -> SlotSpec {
    SlotSpec {
        inset_override: s.inset_override.map(|i| i.mirrored()),
        ..s.clone()
    }
}

/// All pocket ids of the template.
pub fn slot_ids(t: &AlbumTemplate) -> Vec<String> {
    let mut out = ids("L", &t.left);
    if let Some(r) = t.right_page() {
        out.extend(ids("R", &r));
    }
    out
}

fn ids(p: &str, page: &PageLayout) -> Vec<String> {
    if let Some(pockets) = &page.freeform {
        return pockets.iter().map(|f| format!("{p}-{}", f.name)).collect();
    }
    let mut out = Vec::new();
    for (c, col) in page.columns.iter().enumerate() {
        for r in 0..col.slots.len() {
            out.push(format!("{p}-c{}-r{}", c + 1, r + 1));
        }
    }
    out
}

/// `L-c2-r3` → ('L', 1, 2).
pub fn parse_id(id: &str) -> Option<(char, usize, usize)> {
    let mut chars = id.chars();
    let p = chars.next()?;
    if p != 'L' && p != 'R' {
        return None;
    }
    let rest = id.get(1..)?.strip_prefix("-c")?;
    let (c, r) = rest.split_once("-r")?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(c) || !digits(r) {
        return None;
    }
    let c: usize = c.parse().ok()?;
    let r: usize = r.parse().ok()?;
    if c == 0 || r == 0 {
        return None;
    }
    Some((p, c - 1, r - 1))
}

/// Which page layout entry defines pocket `id`.
pub fn source_of(t: &AlbumTemplate, id: &str) -> Option<SlotSource> {
    if let Some(free) = free_source(t, id) {
        return free.filter(|f| f.free.is_some());
    }
    let (p, c, r) = parse_id(id)?;
    let check = |page: EditPage, layout: &PageLayout, col: isize, mirrored: bool| {
        if col < 0 {
            return None;
        }
        let col = col as usize;
        if col >= layout.columns.len() || r >= layout.columns[col].slots.len() {
            return None;
        }
        Some(SlotSource {
            page,
            column: col,
            row: r,
            free: None,
            mirrored,
        })
    };
    if p == 'L' {
        return check(EditPage::Left, &t.left, c as isize, false);
    }
    match t.right_mode {
        RightPageMode::None => None,
        RightPageMode::Same => check(EditPage::Left, &t.left, c as isize, false),
        RightPageMode::Mirror => check(
            EditPage::Left,
            &t.left,
            t.left.columns.len() as isize - 1 - c as isize,
            true,
        ),
        RightPageMode::Custom => t
            .right_custom
            .as_ref()
            .and_then(|rc| check(EditPage::Right, rc, c as isize, false)),
    }
}

/// Source of a pocket on a freeform page: `Some(Some(src))` when found,
/// `Some(None-like)` (free: None) when the page is freeform but has no such
/// pocket, `None` for column pages.
fn free_source(t: &AlbumTemplate, id: &str) -> Option<Option<SlotSource>> {
    let b = id.as_bytes();
    if b.len() < 3 || b[1] != b'-' {
        return None;
    }
    let name = &id[2..];
    let find = |page: EditPage, layout: Option<&PageLayout>, mirrored: bool| {
        let pockets = layout?.freeform.as_ref()?;
        let i = pockets.iter().position(|f| {
            let n = if mirrored {
                f.mirror_name.as_deref().unwrap_or(&f.name)
            } else {
                &f.name
            };
            n == name
        });
        Some(Some(SlotSource {
            page,
            column: 0,
            row: 0,
            free: i,
            mirrored,
        }))
    };
    match b[0] {
        b'L' => find(EditPage::Left, Some(&t.left), false),
        b'R' => match t.right_mode {
            RightPageMode::None => None,
            RightPageMode::Same => find(EditPage::Left, Some(&t.left), false),
            RightPageMode::Mirror => find(EditPage::Left, Some(&t.left), true),
            RightPageMode::Custom => find(EditPage::Right, t.right_custom.as_ref(), false),
        },
        _ => None,
    }
}

/// Id of the pocket that defines `src`, as shown on its own page.
pub fn source_id(t: &AlbumTemplate, src: &SlotSource) -> String {
    let prefix = if src.page == EditPage::Right {
        "R"
    } else {
        "L"
    };
    if let Some(i) = src.free {
        return format!(
            "{prefix}-{}",
            page_of(t, src.page).freeform.as_ref().unwrap()[i].name
        );
    }
    format!("{prefix}-c{}-r{}", src.column + 1, src.row + 1)
}

/// The layout of `page` that the editor changes (right only when custom).
pub fn page_of(t: &AlbumTemplate, page: EditPage) -> &PageLayout {
    match (&t.right_custom, page, t.right_mode) {
        (Some(rc), EditPage::Right, RightPageMode::Custom) => rc,
        _ => &t.left,
    }
}

/// Replace the layout of `page`; nudges of pockets that disappeared are dropped.
pub fn with_page(t: &AlbumTemplate, page: EditPage, layout: PageLayout) -> AlbumTemplate {
    let mut next = t.clone();
    if page == EditPage::Right && t.right_mode == RightPageMode::Custom {
        next.right_custom = Some(layout);
    } else {
        next.left = layout;
    }
    prune_nudges(next)
}

pub fn prune_nudges(mut t: AlbumTemplate) -> AlbumTemplate {
    let ids = slot_ids(&t);
    t.nudges.retain(|n| ids.contains(&n.slot_id));
    t
}

pub fn set_right_mode(t: &AlbumTemplate, mode: RightPageMode) -> AlbumTemplate {
    if mode == t.right_mode {
        return t.clone();
    }
    let mut next = t.clone();
    // Start a custom right page from what was shown there before.
    if mode == RightPageMode::Custom && next.right_custom.is_none() {
        next.right_custom = Some(t.right_page().unwrap_or_else(|| t.left.mirrored()));
    }
    next.right_mode = mode;
    prune_nudges(next)
}

/// Append a column (a copy of the last one, or one 10x15 portrait pocket).
pub fn add_column(p: &PageLayout) -> PageLayout {
    let mut next = p.clone();
    let col = p.columns.last().cloned().unwrap_or(PocketColumn {
        slots: vec![SlotSpec::new(standard_10x15(), PrintOrientation::Portrait)],
    });
    next.columns.push(col);
    next
}

pub fn remove_column(p: &PageLayout, c: usize) -> PageLayout {
    let mut next = p.clone();
    next.columns.remove(c);
    next
}

pub fn move_column(p: &PageLayout, from: usize, to: isize) -> PageLayout {
    if to < 0 || to as usize >= p.columns.len() {
        return p.clone();
    }
    let mut next = p.clone();
    let col = next.columns.remove(from);
    next.columns.insert(to as usize, col);
    next
}

/// Add a pocket at the bottom of column `c` (copy of its last pocket).
pub fn add_pocket(p: &PageLayout, c: usize) -> PageLayout {
    let mut next = p.clone();
    let col = &mut next.columns[c];
    let spec = col
        .slots
        .last()
        .cloned()
        .unwrap_or_else(|| SlotSpec::new(standard_10x15(), PrintOrientation::Landscape));
    col.slots.push(spec);
    next
}

/// Remove a pocket; an emptied column is removed too.
pub fn remove_pocket(p: &PageLayout, c: usize, r: usize) -> PageLayout {
    let mut next = p.clone();
    next.columns[c].slots.remove(r);
    if next.columns[c].slots.is_empty() {
        next.columns.remove(c);
    }
    next
}

pub fn set_pocket(p: &PageLayout, c: usize, r: usize, spec: SlotSpec) -> PageLayout {
    let mut next = p.clone();
    next.columns[c].slots[r] = spec;
    next
}

/// Set every pocket of column `c` to `orientation`.
pub fn set_column_orientation(
    p: &PageLayout,
    c: usize,
    orientation: PrintOrientation,
) -> PageLayout {
    let mut next = p.clone();
    for s in &mut next.columns[c].slots {
        s.orientation = orientation;
    }
    next
}

/// The pocket spec as seen at `id` (mirrored insets for mirrored pockets).
pub fn spec_at(t: &AlbumTemplate, id: &str) -> Option<SlotSpec> {
    let src = source_of(t, id)?;
    let page = page_of(t, src.page);
    let spec = match src.free {
        Some(i) => page.freeform.as_ref()?[i].spec.clone(),
        None => page.columns[src.column].slots[src.row].clone(),
    };
    Some(if src.mirrored {
        mirror_spec(&spec)
    } else {
        spec
    })
}

/// Change the pocket at `id`; `spec` is given as seen at `id`.
pub fn set_spec_at(t: &AlbumTemplate, id: &str, spec: SlotSpec) -> AlbumTemplate {
    let Some(src) = source_of(t, id) else {
        return t.clone();
    };
    let stored = if src.mirrored {
        mirror_spec(&spec)
    } else {
        spec
    };
    let page = page_of(t, src.page);
    let layout = match src.free {
        Some(i) => {
            let mut f = page.freeform.as_ref().unwrap()[i].clone();
            f.spec = stored;
            set_free(page, i, f)
        }
        None => set_pocket(page, src.column, src.row, stored),
    };
    with_page(t, src.page, layout)
}

// --- Freeform pages ----------------------------------------------------------

/// Back to the columns the page had before it became freeform.
pub fn back_to_columns(p: &PageLayout) -> PageLayout {
    PageLayout {
        freeform: None,
        ..p.clone()
    }
}

pub fn set_free(p: &PageLayout, i: usize, pocket: FreePocket) -> PageLayout {
    let mut next = p.clone();
    next.freeform.as_mut().unwrap()[i] = pocket;
    next
}

/// Remove freeform pocket `i`; the last pocket stays (a page needs one).
pub fn remove_free(p: &PageLayout, i: usize) -> PageLayout {
    let mut next = p.clone();
    let pockets = next.freeform.as_mut().unwrap();
    if pockets.len() > 1 {
        pockets.remove(i);
    }
    next
}

/// Add a pocket (a copy of `like`, or a 10x15 landscape) below the others,
/// one row gap away, named `p<n>`.
pub fn add_free(p: &PageLayout, like: Option<SlotSpec>) -> PageLayout {
    let mut next = p.clone();
    let pockets = next.freeform.get_or_insert_with(Vec::new);
    let taken = |n: &str| {
        pockets
            .iter()
            .any(|f| f.name == n || f.mirror_name.as_deref() == Some(n))
    };
    let mut n = 1;
    while taken(&format!("p{n}")) {
        n += 1;
    }
    let min_x = pockets.iter().map(|f| f.x_mm).fold(f64::INFINITY, f64::min);
    let max_y = pockets
        .iter()
        .map(|f| f.y_mm + f.spec.window_size(&p.pocket_inset).1)
        .fold(f64::NEG_INFINITY, f64::max);
    let empty = pockets.is_empty();
    pockets.push(FreePocket {
        name: format!("p{n}"),
        mirror_name: None,
        x_mm: if empty { 0.0 } else { min_x },
        y_mm: if empty { 0.0 } else { max_y + p.row_gap_mm },
        spec: like.unwrap_or_else(|| SlotSpec::new(standard_10x15(), PrintOrientation::Landscape)),
    });
    next
}

/// Freeform position of the pocket that defines `src` (as stored).
pub fn free_position(t: &AlbumTemplate, src: &SlotSource) -> (f64, f64) {
    let f = &page_of(t, src.page).freeform.as_ref().unwrap()[src.free.unwrap()];
    (f.x_mm, f.y_mm)
}

/// Move the freeform pocket that defines `src` to stored position `x`, `y`.
pub fn move_free(t: &AlbumTemplate, src: &SlotSource, x: f64, y: f64) -> AlbumTemplate {
    let page = page_of(t, src.page);
    let i = src.free.unwrap();
    let mut f = page.freeform.as_ref().unwrap()[i].clone();
    f.x_mm = x;
    f.y_mm = y;
    with_page(t, src.page, set_free(page, i, f))
}

pub fn nudge_of<'a>(t: &'a AlbumTemplate, id: &str) -> Option<&'a SlotNudge> {
    t.nudges.iter().find(|n| n.slot_id == id)
}

/// Set the nudge of `id` (removed when zero).
pub fn set_nudge(t: &AlbumTemplate, id: &str, dx: f64, dy: f64) -> AlbumTemplate {
    let mut next = t.clone();
    next.nudges.retain(|n| n.slot_id != id);
    if dx.abs() >= 1e-9 || dy.abs() >= 1e-9 {
        next.nudges.push(SlotNudge {
            slot_id: id.to_string(),
            dx_mm: dx,
            dy_mm: dy,
        });
    }
    next
}

/// Hidden edges (as seen at a pocket) with one side changed.
pub fn with_side(i: Insets, side: usize, v: f64) -> Insets {
    let mut i = i;
    match side {
        0 => i.top = v,
        1 => i.right = v,
        2 => i.bottom = v,
        _ => i.left = v,
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;
    use tile_core::layout::VAlign;

    fn portrait(o: Option<Insets>) -> SlotSpec {
        SlotSpec {
            inset_override: o,
            ..SlotSpec::new(standard_10x15(), PrintOrientation::Portrait)
        }
    }

    fn landscape() -> SlotSpec {
        SlotSpec::new(standard_10x15(), PrintOrientation::Landscape)
    }

    fn ins(top: f64, right: f64, bottom: f64, left: f64) -> Insets {
        Insets {
            top,
            right,
            bottom,
            left,
        }
    }

    /// The reference album: 2 portrait + 3 landscape, mirrored.
    fn reference() -> AlbumTemplate {
        AlbumTemplate {
            name: "ref".into(),
            left: PageLayout {
                columns: vec![
                    PocketColumn {
                        slots: vec![portrait(None), portrait(None)],
                    },
                    PocketColumn {
                        slots: vec![landscape(), landscape(), landscape()],
                    },
                ],
                column_gap_mm: 8.0,
                row_gap_mm: 5.0,
                pocket_inset: ins(2.0, 3.0, 2.0, 1.0),
                freeform: None,
            },
            right_mode: RightPageMode::Mirror,
            right_custom: None,
            spine_gap_mm: 30.0,
            v_align: VAlign::Center,
            nudges: vec![],
        }
    }

    #[test]
    fn slot_ids_follow_the_resolver() {
        assert_eq!(
            slot_ids(&reference()),
            [
                "L-c1-r1", "L-c1-r2", "L-c2-r1", "L-c2-r2", "L-c2-r3", "R-c1-r1", "R-c1-r2",
                "R-c1-r3", "R-c2-r1", "R-c2-r2"
            ]
        );
        let mut single = reference();
        single.right_mode = RightPageMode::None;
        assert_eq!(slot_ids(&single).len(), 5);
        // Same ids as the resolver.
        let resolved: Vec<String> = tile_core::layout::resolve(&reference())
            .unwrap()
            .slots
            .into_iter()
            .map(|s| s.id)
            .collect();
        let mut mine = slot_ids(&reference());
        mine.sort();
        let mut theirs = resolved;
        theirs.sort();
        assert_eq!(mine, theirs);
    }

    #[test]
    fn mirrored_pockets_map_back_to_the_left_page() {
        let t = reference();
        let src = source_of(&t, "R-c1-r3").unwrap();
        assert_eq!(
            (src.page, src.column, src.row, src.mirrored),
            (EditPage::Left, 1, 2, true)
        );
        let mut same = reference();
        same.right_mode = RightPageMode::Same;
        let s = source_of(&same, "R-c1-r2").unwrap();
        assert_eq!((s.column, s.mirrored), (0, false));
        assert!(source_of(&t, "R-c3-r1").is_none());
        assert!(source_of(&t, "bogus").is_none());
    }

    #[test]
    fn editing_a_mirrored_pocket_stores_mirrored_insets_on_the_left() {
        let t = reference();
        let seen = ins(0.0, 5.0, 0.0, 1.0);
        let next = set_spec_at(&t, "R-c2-r1", portrait(Some(seen)));
        assert_eq!(
            next.left.columns[0].slots[0].inset_override,
            Some(seen.mirrored())
        );
        assert_eq!(
            spec_at(&next, "R-c2-r1").unwrap().inset_override,
            Some(seen)
        );
        assert_eq!(
            spec_at(&next, "L-c1-r1").unwrap().inset_override,
            Some(seen.mirrored())
        );
    }

    #[test]
    fn custom_right_page_starts_as_the_mirrored_left_and_edits_separately() {
        let t = set_right_mode(&reference(), RightPageMode::Custom);
        let right = t.right_custom.clone().unwrap();
        assert_eq!(
            right.columns[0].slots[0].orientation,
            PrintOrientation::Landscape
        );
        assert_eq!(right.pocket_inset.left, 3.0);
        let edited = with_page(&t, EditPage::Right, add_column(&right));
        assert_eq!(edited.right_custom.as_ref().unwrap().columns.len(), 3);
        assert_eq!(edited.left.columns.len(), 2);
        assert!(slot_ids(&edited).contains(&"R-c3-r2".to_string()));
    }

    #[test]
    fn structure_edits() {
        let mut p = reference().left;
        p = add_column(&p);
        assert_eq!(p.columns.len(), 3);
        assert_eq!(p.columns[2].slots.len(), 3);
        p = add_pocket(&p, 0);
        assert_eq!(p.columns[0].slots.len(), 3);
        p = move_column(&p, 0, 2);
        assert_eq!(
            p.columns[2].slots[0].orientation,
            PrintOrientation::Portrait
        );
        p = set_column_orientation(&p, 2, PrintOrientation::Landscape);
        assert!(
            p.columns[2]
                .slots
                .iter()
                .all(|s| s.orientation == PrintOrientation::Landscape)
        );
        p = remove_pocket(&remove_pocket(&p, 2, 0), 2, 0);
        p = remove_pocket(&p, 2, 0);
        assert_eq!(p.columns.len(), 2);
    }

    #[test]
    fn nudges_are_set_cleared_at_zero_and_pruned_with_their_pocket() {
        let mut t = set_nudge(&reference(), "L-c2-r3", 1.5, -0.5);
        assert_eq!(nudge_of(&t, "L-c2-r3").unwrap().dx_mm, 1.5);
        t = set_nudge(&t, "L-c2-r3", 2.0, 0.0);
        assert_eq!(t.nudges.len(), 1);
        assert!(set_nudge(&t, "L-c2-r3", 0.0, 0.0).nudges.is_empty());
        let left = remove_pocket(&t.left, 1, 2);
        assert!(with_page(&t, EditPage::Left, left).nudges.is_empty());
        let r = set_nudge(&reference(), "R-c1-r1", 1.0, 1.0);
        assert!(set_right_mode(&r, RightPageMode::None).nudges.is_empty());
    }

    fn freeform(mode: RightPageMode) -> AlbumTemplate {
        let mut r = reference();
        r.right_mode = mode;
        r.left.pocket_inset = Insets::all(2.0);
        r.left.freeform = Some(vec![
            FreePocket {
                name: "c1-r1".into(),
                mirror_name: Some("c2-r1".into()),
                x_mm: 0.0,
                y_mm: 0.0,
                spec: portrait(Some(ins(2.0, 5.0, 2.0, 1.0))),
            },
            FreePocket {
                name: "c2-r1".into(),
                mirror_name: Some("c1-r1".into()),
                x_mm: 106.0,
                y_mm: 0.0,
                spec: landscape(),
            },
            FreePocket {
                name: "p1".into(),
                mirror_name: None,
                x_mm: 10.0,
                y_mm: 160.0,
                spec: landscape(),
            },
        ]);
        r
    }

    #[test]
    fn freeform_ids_use_pocket_names() {
        assert_eq!(
            slot_ids(&freeform(RightPageMode::Mirror)),
            ["L-c1-r1", "L-c2-r1", "L-p1", "R-c2-r1", "R-c1-r1", "R-p1"]
        );
        assert_eq!(
            slot_ids(&freeform(RightPageMode::Same)),
            ["L-c1-r1", "L-c2-r1", "L-p1", "R-c1-r1", "R-c2-r1", "R-p1"]
        );
    }

    #[test]
    fn freeform_sources() {
        let t = freeform(RightPageMode::Mirror);
        let own = source_of(&t, "L-p1").unwrap();
        assert_eq!(
            (own.page, own.free, own.mirrored),
            (EditPage::Left, Some(2), false)
        );
        let m = source_of(&t, "R-c1-r1").unwrap();
        assert_eq!((m.free, m.mirrored), (Some(1), true));
        assert_eq!(source_id(&t, &m), "L-c2-r1");
        let same = source_of(&freeform(RightPageMode::Same), "R-c1-r1").unwrap();
        assert_eq!((same.free, same.mirrored), (Some(0), false));
        assert!(source_of(&t, "L-c1-r2").is_none());
        assert!(source_of(&t, "L-p9").is_none());
        let spec = spec_at(&t, "R-c2-r1").unwrap();
        assert_eq!(spec.inset_override.unwrap().right, 1.0);
        let t2 = set_spec_at(
            &t,
            "R-c2-r1",
            SlotSpec {
                orientation: PrintOrientation::Landscape,
                ..spec
            },
        );
        let f0 = &t2.left.freeform.as_ref().unwrap()[0];
        assert_eq!(f0.spec.orientation, PrintOrientation::Landscape);
        assert_eq!(f0.spec.inset_override.unwrap().right, 5.0);
    }

    #[test]
    fn freeform_add_move_remove_back() {
        let mut t = freeform(RightPageMode::Mirror);
        let mut page = add_free(&t.left, Some(portrait(None)));
        let added = page.freeform.as_ref().unwrap().last().unwrap().clone();
        assert_eq!(
            (added.name.as_str(), added.x_mm, added.y_mm),
            ("p2", 0.0, 263.0)
        );
        assert_eq!(
            add_free(&page, None).freeform.unwrap().last().unwrap().name,
            "p3"
        );

        t = with_page(&t, EditPage::Left, page);
        let src = source_of(&t, "L-p2").unwrap();
        t = move_free(&t, &src, 300.0, 12.0);
        assert_eq!(free_position(&t, &src), (300.0, 12.0));

        page = remove_free(&t.left, 3);
        let names: Vec<_> = page
            .freeform
            .as_ref()
            .unwrap()
            .iter()
            .map(|f| f.name.clone())
            .collect();
        assert_eq!(names, ["c1-r1", "c2-r1", "p1"]);
        t = set_nudge(&t, "L-p2", 1.0, 1.0);
        assert!(
            with_page(&t, EditPage::Left, page.clone())
                .nudges
                .is_empty()
        );
        let one = remove_free(&remove_free(&page, 0), 0);
        assert_eq!(remove_free(&one, 0).freeform.unwrap().len(), 1);

        let back = back_to_columns(&page);
        assert!(back.freeform.is_none());
        assert_eq!(
            back.columns
                .iter()
                .map(|c| c.slots.len())
                .collect::<Vec<_>>(),
            [2, 3]
        );
    }

    #[test]
    fn parse_ids() {
        assert_eq!(parse_id("L-c2-r3"), Some(('L', 1, 2)));
        assert_eq!(parse_id("R-c10-r1"), Some(('R', 9, 0)));
        assert_eq!(parse_id("L-p1"), None);
        assert_eq!(parse_id("X-c1-r1"), None);
        assert_eq!(parse_id("L-c0-r1"), None);
    }
}
