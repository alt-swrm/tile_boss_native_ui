use serde::{Deserialize, Serialize};

use crate::geometry::Insets;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrintOrientation {
    Portrait,
    Landscape,
}

/// A physical print size, described by its short and long side in mm
/// (labs print "10x15" as 102×152 mm).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrintSize {
    pub label: String,
    pub short_mm: f64,
    pub long_mm: f64,
}

impl PrintSize {
    pub fn new(label: &str, short_mm: f64, long_mm: f64) -> Self {
        Self {
            label: label.to_string(),
            short_mm,
            long_mm,
        }
    }

    /// (width, height) in mm for the given orientation.
    pub fn oriented(&self, o: PrintOrientation) -> (f64, f64) {
        match o {
            PrintOrientation::Portrait => (self.short_mm, self.long_mm),
            PrintOrientation::Landscape => (self.long_mm, self.short_mm),
        }
    }

    /// Common lab sizes with their real dimensions.
    pub fn standard() -> Vec<PrintSize> {
        vec![
            Self::new("9x13", 89.0, 127.0),
            Self::new("10x15", 102.0, 152.0),
            Self::new("13x18", 127.0, 178.0),
            Self::new("15x20", 152.0, 203.0),
            Self::new("15x21", 152.0, 216.0),
            Self::new("20x30", 203.0, 305.0),
        ]
    }

    pub fn standard_10x15() -> Self {
        Self::new("10x15", 102.0, 152.0)
    }
}

/// One pocket in a column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlotSpec {
    pub print: PrintSize,
    pub orientation: PrintOrientation,
    /// Overrides the page's `pocket_inset` for this slot.
    pub inset_override: Option<Insets>,
}

impl SlotSpec {
    pub fn new(print: PrintSize, orientation: PrintOrientation) -> Self {
        Self {
            print,
            orientation,
            inset_override: None,
        }
    }

    /// The hidden edge that applies: the override, else the page's.
    pub fn inset(&self, page_inset: &Insets) -> Insets {
        self.inset_override.unwrap_or(*page_inset)
    }

    /// Visible window (width, height): the print minus the hidden edges.
    pub fn window_size(&self, page_inset: &Insets) -> (f64, f64) {
        let (w, h) = self.print.oriented(self.orientation);
        let i = self.inset(page_inset);
        (w - i.left - i.right, h - i.top - i.bottom)
    }
}

/// A pocket placed freely on a freeform page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FreePocket {
    /// Pocket id without the page prefix: the resolved id is `L-<name>` or
    /// `R-<name>`. Pockets converted from columns keep `c<col>-r<row>`, so
    /// projects using the template keep their pockets; new ones are `p<n>`.
    pub name: String,
    /// Name on a mirrored copy of this page (`RightPageMode::Mirror`), where
    /// converted pockets keep the mirrored column number. None: same name.
    pub mirror_name: Option<String>,
    /// Top-left corner of the visible window, in page mm. Only relative
    /// positions matter: the page is placed by the box around its windows.
    pub x_mm: f64,
    pub y_mm: f64,
    pub spec: SlotSpec,
}

/// A vertical stack of pockets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PocketColumn {
    pub slots: Vec<SlotSpec>,
}

impl PocketColumn {
    pub fn repeat(count: usize, slot: SlotSpec) -> Self {
        Self {
            slots: vec![slot; count],
        }
    }
}

/// One album page, built from columns left to right.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageLayout {
    pub columns: Vec<PocketColumn>,
    /// Gap between the visible windows of neighbouring columns.
    pub column_gap_mm: f64,
    /// Gap between the visible windows of stacked pockets (stitching).
    pub row_gap_mm: f64,
    /// How much of each print edge the pocket hides.
    pub pocket_inset: Insets,
    /// Freeform page: these pockets replace `columns` (kept so the page can
    /// go back to columns). The gaps are then only used for snapping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeform: Option<Vec<FreePocket>>,
}

impl PageLayout {
    /// Columns in reverse order with left/right insets swapped; freeform
    /// pockets mirrored inside the box around their windows.
    pub fn mirrored(&self) -> Self {
        let freeform = self.freeform.as_ref().map(|pockets| {
            let span = |p: &FreePocket| {
                let (w, _) = p.spec.window_size(&self.pocket_inset);
                (p.x_mm, p.x_mm + w)
            };
            let min = pockets
                .iter()
                .map(|p| span(p).0)
                .fold(f64::INFINITY, f64::min);
            let max = pockets
                .iter()
                .map(|p| span(p).1)
                .fold(f64::NEG_INFINITY, f64::max);
            pockets
                .iter()
                .map(|p| FreePocket {
                    name: p.mirror_name.clone().unwrap_or_else(|| p.name.clone()),
                    mirror_name: p.mirror_name.as_ref().map(|_| p.name.clone()),
                    x_mm: min + max - span(p).1,
                    y_mm: p.y_mm,
                    spec: SlotSpec {
                        inset_override: p.spec.inset_override.map(|i| i.mirrored()),
                        ..p.spec.clone()
                    },
                })
                .collect()
        });
        Self {
            freeform,
            columns: self
                .columns
                .iter()
                .rev()
                .map(|c| PocketColumn {
                    slots: c
                        .slots
                        .iter()
                        .map(|s| SlotSpec {
                            inset_override: s.inset_override.map(|i| i.mirrored()),
                            ..s.clone()
                        })
                        .collect(),
                })
                .collect(),
            pocket_inset: self.pocket_inset.mirrored(),
            ..self.clone()
        }
    }
}

/// How the right-hand page is derived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RightPageMode {
    /// Single-page template.
    None,
    /// Identical copy of the left page.
    Same,
    /// Left page mirrored around the spine.
    Mirror,
    /// Use `AlbumTemplate::right_custom`.
    Custom,
}

/// Vertical alignment of columns with different heights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VAlign {
    Top,
    Center,
    Bottom,
}

/// Real-world correction for one slot (moves window and print together).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlotNudge {
    pub slot_id: String,
    pub dx_mm: f64,
    pub dy_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlbumTemplate {
    pub name: String,
    pub left: PageLayout,
    pub right_mode: RightPageMode,
    pub right_custom: Option<PageLayout>,
    /// Gap between the facing visible windows of the left and right page.
    pub spine_gap_mm: f64,
    pub v_align: VAlign,
    pub nudges: Vec<SlotNudge>,
}

impl AlbumTemplate {
    /// The effective right page, if any.
    pub fn right_page(&self) -> Option<PageLayout> {
        match self.right_mode {
            RightPageMode::None => None,
            RightPageMode::Same => Some(self.left.clone()),
            RightPageMode::Mirror => Some(self.left.mirrored()),
            RightPageMode::Custom => self.right_custom.clone(),
        }
    }

    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(json: &str) -> serde_json::Result<Self> {
        serde_json::from_str(json)
    }
}
