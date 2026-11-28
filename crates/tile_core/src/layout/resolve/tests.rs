use super::*;
use crate::layout::album_presets;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn assert_rect(r: RectMm, x: f64, y: f64, w: f64, h: f64) {
    assert!(
        close(r.x, x) && close(r.y, y) && close(r.width, w) && close(r.height, h),
        "got {r:?}, expected ({x}, {y}, {w}, {h})"
    );
}

/// The reference album: 2 portrait + 3 landscape per page, mirrored.
fn reference() -> AlbumTemplate {
    album_presets().remove(0)
}

#[test]
fn reference_album_positions() {
    // inset 2 → portrait window 98×148, landscape 148×98
    // col1 height 2*148+5 = 301, col2 3*98+2*5 = 304 → col1 centred at y=1.5
    let s = resolve(&reference()).unwrap();
    assert_eq!(s.slots.len(), 10);
    assert!(s.warnings.is_empty(), "{:?}", s.warnings);

    assert_rect(s.slot("L-c1-r1").unwrap().window, 0.0, 1.5, 98.0, 148.0);
    assert_rect(s.slot("L-c1-r2").unwrap().window, 0.0, 154.5, 98.0, 148.0);
    assert_rect(s.slot("L-c2-r1").unwrap().window, 106.0, 0.0, 148.0, 98.0);
    assert_rect(s.slot("L-c2-r3").unwrap().window, 106.0, 206.0, 148.0, 98.0);
    // right page starts after left width 254 + spine 30, landscape column first
    assert_rect(s.slot("R-c1-r1").unwrap().window, 284.0, 0.0, 148.0, 98.0);
    assert_rect(s.slot("R-c2-r2").unwrap().window, 440.0, 154.5, 98.0, 148.0);

    assert!(close(s.width_mm, 538.0));
    assert!(close(s.height_mm, 304.0));
    assert_rect(s.spine.unwrap(), 254.0, 0.0, 30.0, 304.0);
}

#[test]
fn print_is_window_plus_insets() {
    let s = resolve(&reference()).unwrap();
    let slot = s.slot("L-c2-r1").unwrap();
    assert_rect(slot.print, 104.0, -2.0, 152.0, 102.0);
    assert_eq!(slot.print_label, "10x15");
    assert_eq!(slot.orientation, PrintOrientation::Landscape);
}

#[test]
fn gaps_are_measured_between_windows() {
    let mut t = reference();
    t.left.column_gap_mm = 11.0;
    t.left.row_gap_mm = 4.5;
    t.spine_gap_mm = 42.0;
    let s = resolve(&t).unwrap();
    let w = |id: &str| s.slot(id).unwrap().window;

    assert!(close(w("L-c2-r1").x - w("L-c1-r1").right(), 11.0));
    assert!(close(w("L-c2-r2").y - w("L-c2-r1").bottom(), 4.5));
    assert!(close(w("R-c1-r1").x - w("L-c2-r1").right(), 42.0));
    // mirrored page inherits the gaps
    assert!(close(w("R-c2-r1").x - w("R-c1-r1").right(), 11.0));
}

#[test]
fn mirror_is_symmetric_about_spine() {
    let mut t = reference();
    t.left.pocket_inset = Insets {
        top: 1.0,
        right: 4.0,
        bottom: 2.0,
        left: 6.0,
    };
    let s = resolve(&t).unwrap();
    let axis = s.spine.unwrap().x + s.spine.unwrap().width / 2.0;

    let lefts: Vec<_> = s
        .slots
        .iter()
        .filter(|x| x.page == PageSide::Left)
        .collect();
    let rights: Vec<_> = s
        .slots
        .iter()
        .filter(|x| x.page == PageSide::Right)
        .collect();
    assert_eq!(lefts.len(), rights.len());

    for l in lefts {
        let mirrored_x = 2.0 * axis - l.window.right();
        let r = rights
            .iter()
            .find(|r| close(r.window.x, mirrored_x) && close(r.window.y, l.window.y))
            .unwrap_or_else(|| panic!("no mirror for {}", l.id));
        assert!(close(r.window.width, l.window.width) && close(r.window.height, l.window.height));
        // insets swap sides, so whole prints are mirror images too
        assert!(
            close(r.print.x, 2.0 * axis - l.print.right()),
            "{} vs {}",
            l.id,
            r.id
        );
        assert!(close(r.print.width, l.print.width));
    }
}

#[test]
fn same_mode_copies_without_mirroring() {
    let mut t = reference();
    t.right_mode = RightPageMode::Same;
    let s = resolve(&t).unwrap();
    assert_eq!(
        s.slot("R-c1-r1").unwrap().orientation,
        PrintOrientation::Portrait
    );
    assert_eq!(
        s.slot("R-c2-r3").unwrap().orientation,
        PrintOrientation::Landscape
    );
}

#[test]
fn single_page_has_no_spine() {
    let mut t = reference();
    t.right_mode = RightPageMode::None;
    let s = resolve(&t).unwrap();
    assert_eq!(s.slots.len(), 5);
    assert!(s.spine.is_none());
    assert!(close(s.width_mm, 254.0));
}

#[test]
fn custom_right_page() {
    let mut t = reference();
    t.right_mode = RightPageMode::Custom;
    assert_eq!(resolve(&t), Err(TemplateError::MissingCustomRight));

    t.right_custom = Some(PageLayout {
        columns: vec![PocketColumn::repeat(
            1,
            SlotSpec::new(
                PrintSize::new("13x18", 127.0, 178.0),
                PrintOrientation::Portrait,
            ),
        )],
        ..t.left.clone()
    });
    let s = resolve(&t).unwrap();
    let r = s.slot("R-c1-r1").unwrap();
    assert_eq!(r.print_label, "13x18");
    assert!(close(r.window.height, 174.0));
    assert!(s.slot("R-c1-r2").is_none());
}

#[test]
fn v_align_positions_shorter_column() {
    // col1 is 3 mm shorter than col2
    let y_of = |a: VAlign| {
        let mut t = reference();
        t.v_align = a;
        resolve(&t).unwrap().slot("L-c1-r1").unwrap().window.y
    };
    assert!(close(y_of(VAlign::Top), 0.0));
    assert!(close(y_of(VAlign::Center), 1.5));
    assert!(close(y_of(VAlign::Bottom), 3.0));
}

#[test]
fn slots_of_different_width_are_centred_in_column() {
    let mut t = reference();
    t.right_mode = RightPageMode::None;
    t.left.columns = vec![PocketColumn {
        slots: vec![
            SlotSpec::new(PrintSize::standard_10x15(), PrintOrientation::Landscape),
            SlotSpec::new(PrintSize::standard_10x15(), PrintOrientation::Portrait),
        ],
    }];
    let s = resolve(&t).unwrap();
    assert!(close(s.slot("L-c1-r2").unwrap().window.x, 25.0)); // (148-98)/2
}

#[test]
fn per_slot_inset_override() {
    let mut t = reference();
    t.left.columns[0].slots[0].inset_override = Some(Insets::all(5.0));
    let s = resolve(&t).unwrap();
    let slot = s.slot("L-c1-r1").unwrap();
    assert!(close(slot.window.width, 92.0));
    assert!(close(slot.print.width, 102.0));
}

#[test]
fn nudges_move_window_and_print() {
    let mut t = reference();
    let before = resolve(&t).unwrap();
    t.nudges.push(SlotNudge {
        slot_id: "R-c1-r2".into(),
        dx_mm: 1.5,
        dy_mm: -0.5,
    });
    let after = resolve(&t).unwrap();

    let b = before.slot("R-c1-r2").unwrap();
    let a = after.slot("R-c1-r2").unwrap();
    assert!(close(a.window.x - b.window.x, 1.5));
    assert!(close(a.window.y - b.window.y, -0.5));
    assert!(close(a.print.x - b.print.x, 1.5));
}

#[test]
fn nudge_outside_bounds_renormalises_origin() {
    let mut t = reference();
    t.nudges.push(SlotNudge {
        slot_id: "L-c2-r1".into(),
        dx_mm: 0.0,
        dy_mm: -3.0,
    });
    let s = resolve(&t).unwrap();
    assert!(close(s.slot("L-c2-r1").unwrap().window.y, 0.0));
    assert!(close(s.height_mm, 307.0));
}

#[test]
fn unknown_nudge_is_an_error() {
    let mut t = reference();
    t.nudges.push(SlotNudge {
        slot_id: "L-c9-r9".into(),
        dx_mm: 1.0,
        dy_mm: 0.0,
    });
    assert_eq!(
        resolve(&t),
        Err(TemplateError::UnknownNudge {
            slot: "L-c9-r9".into()
        })
    );
}

#[test]
fn overlapping_prints_warn_but_resolve() {
    let mut t = reference();
    t.left.row_gap_mm = 1.0; // insets 2+2 > 1 mm gap
    let s = resolve(&t).unwrap();
    assert!(
        s.warnings
            .iter()
            .any(|w| w.contains("L-c1-r1") && w.contains("L-c1-r2"))
    );
}

#[test]
fn overlapping_windows_are_an_error() {
    let mut t = reference();
    t.nudges.push(SlotNudge {
        slot_id: "L-c1-r1".into(),
        dx_mm: 20.0,
        dy_mm: 0.0,
    });
    assert!(matches!(
        resolve(&t),
        Err(TemplateError::WindowOverlap { .. })
    ));
}

#[test]
fn validation_errors() {
    let mut t = reference();
    t.left.columns.clear();
    assert_eq!(resolve(&t), Err(TemplateError::NoColumns { page: "left" }));

    let mut t = reference();
    t.left.columns[1].slots.clear();
    assert_eq!(
        resolve(&t),
        Err(TemplateError::EmptyColumn {
            page: "left",
            column: 2
        })
    );

    let mut t = reference();
    t.left.row_gap_mm = -1.0;
    assert!(matches!(
        resolve(&t),
        Err(TemplateError::InvalidMeasure { .. })
    ));

    let mut t = reference();
    t.spine_gap_mm = f64::NAN;
    assert!(matches!(
        resolve(&t),
        Err(TemplateError::InvalidMeasure { .. })
    ));

    let mut t = reference();
    t.left.pocket_inset = Insets::all(60.0);
    assert!(matches!(
        resolve(&t),
        Err(TemplateError::InsetTooLarge { .. })
    ));

    let mut t = reference();
    t.left.columns[0].slots[0].print.short_mm = 0.0;
    assert!(matches!(
        resolve(&t),
        Err(TemplateError::InvalidPrint { .. })
    ));
}

#[test]
fn json_roundtrip() {
    for t in album_presets() {
        let json = t.to_json().unwrap();
        assert_eq!(AlbumTemplate::from_json(&json).unwrap(), t);
    }
}

#[test]
fn all_presets_resolve_cleanly() {
    for t in album_presets() {
        let s = resolve(&t).unwrap_or_else(|e| panic!("{}: {e}", t.name));
        assert!(s.warnings.is_empty(), "{}: {:?}", t.name, s.warnings);
    }
}

// --- Freeform pages ---------------------------------------------------------

fn same_spread(a: &ResolvedSpread, b: &ResolvedSpread) {
    assert_eq!(a.slots.len(), b.slots.len());
    for s in &a.slots {
        let o = b.slot(&s.id).unwrap_or_else(|| panic!("{} missing", s.id));
        let (w, p) = (o.window, o.print);
        assert_rect(s.window, w.x, w.y, w.width, w.height);
        assert_rect(s.print, p.x, p.y, p.width, p.height);
        assert_eq!(
            (&s.print_label, s.orientation),
            (&o.print_label, o.orientation)
        );
    }
    assert!(close(a.width_mm, b.width_mm) && close(a.height_mm, b.height_mm));
    assert_eq!(a.spine.is_some(), b.spine.is_some());
    assert_eq!(a.warnings.len(), b.warnings.len());
}

/// Every preset in every right-page mode, alignment and with nudges and an
/// inset override: the freeform version resolves to the same pockets/ids.
#[test]
fn converting_to_freeform_keeps_every_pocket() {
    for base in album_presets() {
        for mode in [
            RightPageMode::None,
            RightPageMode::Same,
            RightPageMode::Mirror,
            RightPageMode::Custom,
        ] {
            for v_align in [VAlign::Top, VAlign::Center, VAlign::Bottom] {
                let mut t = base.clone();
                t.v_align = v_align;
                t.left.columns[0].slots[0].inset_override = Some(Insets {
                    top: 1.0,
                    right: 4.0,
                    bottom: 2.0,
                    left: 0.5,
                });
                t.right_mode = mode;
                if mode == RightPageMode::Custom {
                    let mut right = t.left.mirrored();
                    right.columns[0].slots.pop();
                    if right.columns[0].slots.is_empty() {
                        right.columns.remove(0);
                    }
                    t.right_custom = Some(right);
                }
                let before = resolve(&t).unwrap();
                t.nudges = before
                    .slots
                    .iter()
                    .take(3)
                    .enumerate()
                    .map(|(i, s)| SlotNudge {
                        slot_id: s.id.clone(),
                        dx_mm: i as f64 - 1.0,
                        dy_mm: 0.5,
                    })
                    .collect();
                let before = resolve(&t).unwrap();

                let left = to_freeform(&t, PageSide::Left).unwrap();
                assert!(left.left.freeform.is_some());
                same_spread(&resolve(&left).unwrap(), &before);
                if mode == RightPageMode::Custom {
                    let both = to_freeform(&left, PageSide::Right).unwrap();
                    same_spread(&resolve(&both).unwrap(), &before);
                } else if mode != RightPageMode::None {
                    assert_eq!(
                        to_freeform(&t, PageSide::Right),
                        Err(TemplateError::NotEditable)
                    );
                }
            }
        }
    }
}

#[test]
fn freeform_pockets_sit_where_placed() {
    let mut t = to_freeform(&reference(), PageSide::Left).unwrap();
    let before = resolve(&t).unwrap();
    // Move the bottom landscape pocket 20 mm down and 7 mm right: only it and
    // its mirror image move, the page box grows downwards.
    let pockets = t.left.freeform.as_mut().unwrap();
    let p = pockets.iter_mut().find(|p| p.name == "c2-r3").unwrap();
    assert_eq!(p.mirror_name.as_deref(), Some("c1-r3"));
    p.x_mm += 7.0;
    p.y_mm += 20.0;
    let s = resolve(&t).unwrap();
    let w = |sp: &ResolvedSpread, id: &str| sp.slot(id).unwrap().window;
    assert!(close(w(&s, "L-c2-r3").x - w(&s, "L-c2-r2").x, 7.0));
    let gap = |sp: &ResolvedSpread| w(sp, "L-c2-r3").y - w(sp, "L-c2-r2").bottom();
    assert!(close(gap(&s), gap(&before) + 20.0));
    // Mirror: same vertical position, moved 7 mm towards the outer edge.
    assert!(close(w(&s, "R-c1-r3").y, w(&s, "L-c2-r3").y));
    assert!(close(
        w(&s, "R-c1-r2").right() - w(&s, "R-c1-r3").right(),
        7.0
    ));
    // Both pages grew 7 mm wider on their spine side: the right page starts
    // 7 mm later and its outer column sits another 7 mm further out.
    assert!(close(w(&s, "R-c1-r3").x - w(&before, "R-c1-r3").x, 7.0));
    assert!(close(w(&s, "R-c2-r1").x - w(&before, "R-c2-r1").x, 14.0));
    assert_eq!(s.slots.iter().filter(|s| s.column == 0).count(), 10);
}

#[test]
fn freeform_same_page_keeps_names_and_new_pockets() {
    let mut t = reference();
    t.right_mode = RightPageMode::Same;
    let mut t = to_freeform(&t, PageSide::Left).unwrap();
    t.left.freeform.as_mut().unwrap().push(FreePocket {
        name: "p1".into(),
        mirror_name: None,
        x_mm: 0.0,
        y_mm: 320.0,
        spec: SlotSpec::new(PrintSize::standard_10x15(), PrintOrientation::Landscape),
    });
    let s = resolve(&t).unwrap();
    assert!(s.slot("L-p1").is_some() && s.slot("R-p1").is_some());
    assert!(s.slot("R-c1-r1").unwrap().orientation == PrintOrientation::Portrait);
    t.right_mode = RightPageMode::Mirror;
    let s = resolve(&t).unwrap();
    assert!(s.slot("R-p1").is_some());
    // Mirrored: c1 (portrait) is now the outer column on the right, R-c2.
    assert!(s.slot("R-c2-r1").unwrap().orientation == PrintOrientation::Portrait);
}

#[test]
fn freeform_errors() {
    let mut t = to_freeform(&reference(), PageSide::Left).unwrap();
    let pockets = t.left.freeform.as_mut().unwrap();
    pockets[1].name = pockets[0].name.clone();
    assert_eq!(
        resolve(&t),
        Err(TemplateError::DuplicatePocket {
            slot: "L-c1-r1".into()
        })
    );

    let mut t = to_freeform(&reference(), PageSide::Left).unwrap();
    let pockets = t.left.freeform.as_mut().unwrap();
    pockets[1].y_mm = pockets[0].y_mm + 10.0;
    assert!(matches!(
        resolve(&t),
        Err(TemplateError::WindowOverlap { .. })
    ));

    let mut t = to_freeform(&reference(), PageSide::Left).unwrap();
    t.left.freeform = Some(vec![]);
    assert_eq!(resolve(&t), Err(TemplateError::NoPockets { page: "left" }));

    let mut t = to_freeform(&reference(), PageSide::Left).unwrap();
    t.left.freeform.as_mut().unwrap()[0].x_mm = f64::NAN;
    assert!(matches!(
        resolve(&t),
        Err(TemplateError::InvalidMeasure { .. })
    ));
}

#[test]
fn freeform_json_and_old_templates() {
    let t = to_freeform(&reference(), PageSide::Left).unwrap();
    let json = t.to_json().unwrap();
    assert_eq!(AlbumTemplate::from_json(&json).unwrap(), t);
    // Templates saved before freeform existed have no `freeform` key.
    let old = reference().to_json().unwrap();
    assert!(!old.contains("freeform"));
    assert_eq!(AlbumTemplate::from_json(&old).unwrap(), reference());
}

#[test]
fn mirrored_freeform_page_round_trips() {
    let t = to_freeform(&reference(), PageSide::Left).unwrap();
    assert_eq!(t.left.mirrored().mirrored(), t.left);
}
