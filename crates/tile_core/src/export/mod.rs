//! Rendering pockets to print files.

pub mod assemble;
mod calibration;
mod render;
mod write;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::compose::{self, Composition, ImageGroup, Placement, Project, TileMapping};
use crate::imaging::{self, ImagingError};
use crate::layout::{self, AlbumTemplate, TemplateError};

pub use assemble::{ASSEMBLY_MARGIN_MM, AssemblyTile, assemble_spread};
pub use calibration::render_calibration_tile;
pub use render::{output_size, render_tile};

/// Below this the print may look soft.
pub const LOW_DPI: f64 = 200.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputFormat {
    Jpeg,
    Png,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSettings {
    pub out_dir: String,
    pub dpi: u32,
    pub format: OutputFormat,
    /// 1..=100, JPEG only.
    pub jpeg_quality: u8,
    /// File name prefix. [`export_project`] appends the spread number
    /// (`s` → `10x15/s01_L-c1-r2.jpg`); single-spread exports use it as is.
    pub file_prefix: String,
    /// Photos decoded at full size at once during export: more is faster,
    /// each one needs about 3 bytes per pixel (150 MB for 50 MP).
    #[serde(default = "default_photos_at_once")]
    pub photos_at_once: u32,
}

/// Default for [`ExportSettings::photos_at_once`].
pub const DEFAULT_PHOTOS_AT_ONCE: u32 = 2;
/// Upper limit for [`ExportSettings::photos_at_once`].
pub const MAX_PHOTOS_AT_ONCE: u32 = 16;

fn default_photos_at_once() -> u32 {
    DEFAULT_PHOTOS_AT_ONCE
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportedFile {
    /// 1-based spread number (0 for calibration tiles).
    pub spread: u32,
    pub slot_id: String,
    pub path: String,
    pub print_label: String,
    pub width_px: u32,
    pub height_px: u32,
    /// Source pixels per inch at print size (0 for calibration tiles).
    pub effective_dpi: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportReport {
    pub files: Vec<ExportedFile>,
    pub warnings: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error(transparent)]
    Template(#[from] TemplateError),
    #[error("spread {spread}: photo {group} covers no pockets")]
    EmptyGroup { spread: u32, group: usize },
    #[error("spread {spread}: unknown pocket {slot}")]
    UnknownSlot { spread: u32, slot: String },
    #[error("spread {spread}: pocket {slot} is used by more than one photo")]
    SlotInTwoGroups { spread: u32, slot: String },
    #[error("spread {spread}: photo {group} has an invalid placement")]
    InvalidPlacement { spread: u32, group: usize },
    #[error("DPI must be between 50 and 1200, got {0}")]
    InvalidDpi(u32),
    #[error("nothing to export: no spread has photos")]
    NothingToExport,
    #[error("{path}: {source}")]
    Image { path: String, source: ImagingError },
    #[error("cannot write {path}: {source}")]
    Write {
        path: String,
        source: std::io::Error,
    },
    #[error("cannot encode {path}: {message}")]
    Encode { path: String, message: String },
}

pub type Result<T> = std::result::Result<T, ExportError>;

/// One spread to export.
struct SpreadJob<'a> {
    number: u32,
    prefix: String,
    groups: &'a [ImageGroup],
}

/// A pocket ready to render.
struct Job<'a> {
    spread: u32,
    prefix: &'a str,
    image_path: &'a str,
    mapping: TileMapping,
    placement: Placement,
    image: &'a image::DynamicImage,
}

/// Export one spread; `settings.file_prefix` is used as is.
/// `progress(done, total)` is called from worker threads.
pub fn export_composition(
    comp: &Composition,
    settings: &ExportSettings,
    progress: impl Fn(u32, u32) + Sync,
) -> Result<ExportReport> {
    let job = SpreadJob {
        number: 1,
        prefix: settings.file_prefix.clone(),
        groups: &comp.groups,
    };
    export_spreads(&comp.template, vec![job], settings, progress)
}

/// Export every spread that has photos; file names get
/// `<file_prefix><spread number, 2 digits>`. Empty spreads keep their number.
pub fn export_project(
    project: &Project,
    settings: &ExportSettings,
    progress: impl Fn(u32, u32) + Sync,
) -> Result<ExportReport> {
    let jobs: Vec<SpreadJob> = project
        .spreads
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.groups.is_empty())
        .map(|(i, s)| SpreadJob {
            number: i as u32 + 1,
            prefix: format!("{}{:02}", settings.file_prefix, i + 1),
            groups: &s.groups,
        })
        .collect();
    if jobs.is_empty() {
        return Err(ExportError::NothingToExport);
    }
    export_spreads(&project.template, jobs, settings, progress)
}

fn export_spreads(
    template: &AlbumTemplate,
    spreads: Vec<SpreadJob>,
    settings: &ExportSettings,
    progress: impl Fn(u32, u32) + Sync,
) -> Result<ExportReport> {
    check_dpi(settings.dpi)?;
    let spread = layout::resolve(template)?;
    for s in &spreads {
        validate_groups(s.number, s.groups, &spread)?;
    }

    // Plan from the header sizes, so bad placements and warnings show up
    // before anything is decoded or written.
    let mut paths: Vec<&str> = spreads
        .iter()
        .flat_map(|s| s.groups.iter().map(|g| g.image_path.as_str()))
        .collect();
    paths.sort_unstable();
    paths.dedup();
    let image_error = |p: &str, source| ExportError::Image {
        path: p.to_string(),
        source,
    };
    let sizes: HashMap<&str, (u32, u32)> = paths
        .par_iter()
        .map(|&p| {
            imaging::dimensions(Path::new(p))
                .map(|d| (p, d))
                .map_err(|e| image_error(p, e))
        })
        .collect::<Result<_>>()?;

    let many = spreads.len() > 1;
    let mut warnings = spread.warnings.clone();
    let mut total = 0;
    for s in &spreads {
        let where_ = |gi: usize| {
            if many {
                format!("Spread {}, photo {}", s.number, gi + 1)
            } else {
                format!("Photo {}", gi + 1)
            }
        };
        for (gi, g) in s.groups.iter().enumerate() {
            let (w, h) = sizes[g.image_path.as_str()];
            let info = inspect(&spread, s.number, gi, g, w, h)?;
            if info.effective_dpi < LOW_DPI {
                warnings.push(format!(
                    "{} ({}) is only {:.0} DPI at this size; prints may look soft",
                    where_(gi),
                    file_name(&g.image_path),
                    info.effective_dpi
                ));
            }
            if !info.uncovered.is_empty() {
                warnings.push(format!(
                    "{} does not fully cover pockets {}; edges are stretched there",
                    where_(gi),
                    info.uncovered.join(", ")
                ));
            }
            total += info.mappings.len() as u32;
        }
    }

    // A few photos at a time: decode at full size, cut all their tiles,
    // drop them. Peak memory is `photos_at_once` photos, not all of them.
    let at_once = settings.photos_at_once.clamp(1, MAX_PHOTOS_AT_ONCE) as usize;
    let done = AtomicU32::new(0);
    progress(0, total);
    let mut files = Vec::new();
    for chunk in paths.chunks(at_once) {
        let images: Vec<(&str, image::DynamicImage)> = chunk
            .par_iter()
            .map(|&p| {
                imaging::load(Path::new(p))
                    .map(|img| (p, img))
                    .map_err(|e| image_error(p, e))
            })
            .collect::<Result<_>>()?;
        let mut jobs = Vec::new();
        for (path, img) in &images {
            for s in &spreads {
                for (gi, g) in s.groups.iter().enumerate() {
                    if g.image_path != *path {
                        continue;
                    }
                    // The real size, in case the header said otherwise.
                    let info = inspect(&spread, s.number, gi, g, img.width(), img.height())?;
                    jobs.extend(info.mappings.into_iter().map(|mapping| Job {
                        spread: s.number,
                        prefix: &s.prefix,
                        image_path: path,
                        mapping,
                        placement: info.placement,
                        image: img,
                    }));
                }
            }
        }
        let rendered = jobs
            .par_iter()
            .map(|job| {
                let tile = render_tile(
                    job.image,
                    &job.placement,
                    job.mapping.print_image,
                    settings.dpi as f64,
                )
                .map_err(|e| image_error(job.image_path, e))?;
                let path = tile_path_with(
                    settings,
                    job.prefix,
                    &job.mapping.print_label,
                    &job.mapping.slot_id,
                );
                write::write_tile(&tile, &path, settings)?;
                progress(done.fetch_add(1, Ordering::Relaxed) + 1, total);
                Ok(ExportedFile {
                    spread: job.spread,
                    slot_id: job.mapping.slot_id.clone(),
                    path: path.to_string_lossy().into_owned(),
                    print_label: job.mapping.print_label.clone(),
                    width_px: tile.width(),
                    height_px: tile.height(),
                    effective_dpi: job.placement.effective_dpi(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        files.extend(rendered);
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(ExportReport { files, warnings })
}

fn inspect(
    spread: &layout::ResolvedSpread,
    number: u32,
    gi: usize,
    g: &ImageGroup,
    w: u32,
    h: u32,
) -> Result<compose::GroupInspection> {
    let invalid = ExportError::InvalidPlacement {
        spread: number,
        group: gi + 1,
    };
    if matches!(g.placement, Some(p) if !p.is_valid()) {
        return Err(invalid);
    }
    compose::inspect_group(spread, &g.slot_ids, g.mode, g.placement, w, h).ok_or(invalid)
}

/// Test prints for every pocket of `template`: grid, diagonals and circles
/// across the whole spread, hidden pocket edges shaded grey.
pub fn export_calibration(
    template: &layout::AlbumTemplate,
    settings: &ExportSettings,
) -> Result<ExportReport> {
    check_dpi(settings.dpi)?;
    let spread = layout::resolve(template)?;
    let mut files = spread
        .slots
        .par_iter()
        .map(|slot| {
            let tile = render_calibration_tile(&spread, slot, settings.dpi as f64);
            let path = tile_path(settings, &slot.print_label, &slot.id);
            write::write_tile(&tile, &path, settings)?;
            Ok(ExportedFile {
                spread: 0,
                slot_id: slot.id.clone(),
                path: path.to_string_lossy().into_owned(),
                print_label: slot.print_label.clone(),
                width_px: tile.width(),
                height_px: tile.height(),
                effective_dpi: 0.0,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(ExportReport {
        files,
        warnings: spread.warnings,
    })
}

fn check_dpi(dpi: u32) -> Result<()> {
    if (50..=1200).contains(&dpi) {
        Ok(())
    } else {
        Err(ExportError::InvalidDpi(dpi))
    }
}

fn validate_groups(
    spread_no: u32,
    groups: &[ImageGroup],
    spread: &layout::ResolvedSpread,
) -> Result<()> {
    let mut owner: HashMap<&str, usize> = HashMap::new();
    for (gi, g) in groups.iter().enumerate() {
        if g.slot_ids.is_empty() {
            return Err(ExportError::EmptyGroup {
                spread: spread_no,
                group: gi + 1,
            });
        }
        for id in &g.slot_ids {
            if spread.slot(id).is_none() {
                return Err(ExportError::UnknownSlot {
                    spread: spread_no,
                    slot: id.clone(),
                });
            }
            if owner.insert(id, gi).is_some() {
                return Err(ExportError::SlotInTwoGroups {
                    spread: spread_no,
                    slot: id.clone(),
                });
            }
        }
    }
    Ok(())
}

/// `<out_dir>/<print label>/<prefix>_<slot>.<ext>`
pub fn tile_path(settings: &ExportSettings, print_label: &str, slot_id: &str) -> PathBuf {
    tile_path_with(settings, &settings.file_prefix, print_label, slot_id)
}

fn tile_path_with(
    settings: &ExportSettings,
    prefix: &str,
    print_label: &str,
    slot_id: &str,
) -> PathBuf {
    let ext = match settings.format {
        OutputFormat::Jpeg => "jpg",
        OutputFormat::Png => "png",
    };
    let name = if prefix.is_empty() {
        format!("{}.{ext}", sanitize(slot_id))
    } else {
        format!("{}_{}.{ext}", sanitize(prefix), sanitize(slot_id))
    };
    Path::new(&settings.out_dir)
        .join(sanitize(print_label))
        .join(name)
}

fn sanitize(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() || out.chars().all(|c| c == '.') {
        "_".to_string()
    } else {
        out
    }
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests;
