use super::model::*;
use crate::geometry::Insets;

/// Default measurements; users should calibrate against their album.
const COLUMN_GAP: f64 = 8.0;
const ROW_GAP: f64 = 5.0;
const SPINE_GAP: f64 = 30.0;
const INSET: f64 = 2.0;

fn page(columns: Vec<PocketColumn>) -> PageLayout {
    PageLayout {
        columns,
        column_gap_mm: COLUMN_GAP,
        row_gap_mm: ROW_GAP,
        pocket_inset: Insets::all(INSET),
        freeform: None,
    }
}

fn template(name: &str, left: PageLayout, right_mode: RightPageMode) -> AlbumTemplate {
    AlbumTemplate {
        name: name.to_string(),
        left,
        right_mode,
        right_custom: None,
        spine_gap_mm: SPINE_GAP,
        v_align: VAlign::Center,
        nudges: vec![],
    }
}

fn p10x15(o: PrintOrientation) -> SlotSpec {
    SlotSpec::new(PrintSize::standard_10x15(), o)
}

/// Built-in starting points.
pub fn album_presets() -> Vec<AlbumTemplate> {
    use PrintOrientation::*;
    vec![
        template(
            "10x15 · 2 portrait + 3 landscape, mirrored",
            page(vec![
                PocketColumn::repeat(2, p10x15(Portrait)),
                PocketColumn::repeat(3, p10x15(Landscape)),
            ]),
            RightPageMode::Mirror,
        ),
        template(
            "10x15 · 2 landscape per page",
            page(vec![PocketColumn::repeat(2, p10x15(Landscape))]),
            RightPageMode::Same,
        ),
        template(
            "10x15 · 3 landscape per page",
            page(vec![PocketColumn::repeat(3, p10x15(Landscape))]),
            RightPageMode::Same,
        ),
        template(
            "10x15 · 4 portrait per page (2×2)",
            page(vec![
                PocketColumn::repeat(2, p10x15(Portrait)),
                PocketColumn::repeat(2, p10x15(Portrait)),
            ]),
            RightPageMode::Same,
        ),
    ]
}
