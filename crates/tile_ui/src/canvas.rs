//! Paints a spread: album, spine, hidden print edges, pocket windows with the
//! part of the photo each print will carry, selection and coverage warnings.
//! Shared by the album schematic and the spread editor.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::PI;

use tile_core::compose::{GroupInspection, ImageGroup, TileMapping};
use tile_core::layout::{PageSide, ResolvedSpread};

use crate::model::geom::{ALBUM_MARGIN_MM, Guide, Rect, SpreadViewport};
use crate::photos::Photo;
use crate::tk::draw::{Cr, Palette, Rgba};

/// A photo group of the current spread with its photo (if loaded) and live info.
pub struct PlacedGroup<'a> {
    pub group: &'a ImageGroup,
    pub photo: Option<&'a Photo>,
    pub info: Option<GroupInspection>,
}

pub struct Scene<'a> {
    pub spread: &'a ResolvedSpread,
    pub groups: &'a [PlacedGroup<'a>],
    pub selected: &'a BTreeSet<String>,
    pub active_group: Option<usize>,
    /// Fixed mapping (kept still during a drag); default: fit the canvas.
    pub viewport: Option<SpreadViewport>,
    /// Snap guide lines in spread mm.
    pub guides: &'a [Guide],
}

const ALBUM: Rgba = Rgba::hex(0x3a3b3f);
const SPINE: Rgba = Rgba::hex(0x26272a);
const PRINT_EDGE: Rgba = Rgba(1.0, 1.0, 1.0, 0.35);

fn window_colors(pal: &Palette) -> (Rgba, Rgba, Rgba) {
    if pal.dark {
        (
            Rgba::hex(0x284b73),
            Rgba::hex(0x4b3a6b),
            Rgba::hex(0xe8eefc),
        )
    } else {
        (
            Rgba::hex(0xc7dcf7),
            Rgba::hex(0xe1d3f5),
            Rgba::hex(0x15304f),
        )
    }
}

pub fn fit(spread: &ResolvedSpread, w: f64, h: f64) -> SpreadViewport {
    SpreadViewport::fit(w, h, spread, ALBUM_MARGIN_MM)
}

fn rect_px(vp: &SpreadViewport, r: &tile_core::geometry::RectMm) -> Rect {
    vp.rect_px(r)
}

pub fn paint(cr: &Cr, w: f64, h: f64, s: &Scene) {
    let spread = s.spread;
    if spread.slots.is_empty() {
        return;
    }
    let pal = Palette::current();
    let (win_l, win_r, label) = window_colors(&pal);
    let vp = s.viewport.clone().unwrap_or_else(|| fit(spread, w, h));
    let album = vp.album_px();
    cr.color(ALBUM);
    cr.rounded(album.l, album.t, album.w(), album.h(), 4.0 * vp.scale);
    cr.fill();
    if let Some(sp) = &spread.spine {
        let r = rect_px(&vp, sp);
        cr.color(SPINE);
        cr.rect(r.l, album.t, r.w(), album.h());
        cr.fill();
    }

    let mut by_slot: HashMap<&str, (usize, Option<&TileMapping>)> = HashMap::new();
    for (gi, g) in s.groups.iter().enumerate() {
        for id in &g.group.slot_ids {
            let m = g
                .info
                .as_ref()
                .and_then(|i| i.mappings.iter().find(|m| &m.slot_id == id));
            by_slot.insert(id.as_str(), (gi, m));
        }
    }

    let font_px = (9.0 * vp.scale).clamp(8.0, 14.0);
    let font = format!("Sans {font_px:.0}px");
    for slot in &spread.slots {
        let p = rect_px(&vp, &slot.print);
        cr.color(PRINT_EDGE);
        cr.line_width(1.0);
        cr.rect(p.l + 0.5, p.t + 0.5, p.w() - 1.0, p.h() - 1.0);
        cr.stroke();
        let wr = rect_px(&vp, &slot.window);
        let placed = by_slot.get(slot.id.as_str());
        let group = placed.map(|(gi, _)| &s.groups[*gi]);
        match (group, placed.and_then(|(_, m)| *m)) {
            (Some(g), Some(m)) if g.photo.is_some() && g.info.is_some() => {
                draw_photo(cr, &vp, g, m, &wr);
                if g.info.as_ref().unwrap().uncovered.contains(&slot.id) {
                    hatch(cr, &wr, pal.error);
                }
            }
            _ => {
                cr.color(if slot.page == PageSide::Left {
                    win_l
                } else {
                    win_r
                });
                cr.rounded(wr.l, wr.t, wr.w(), wr.h(), 2.0);
                cr.fill();
                let text = if group.is_none() {
                    format!("{}\n{}", slot.id, slot.print_label)
                } else {
                    format!("{}\nphoto missing", slot.id)
                };
                centered_label(cr, &wr, &text, &font, label);
            }
        }
    }

    // Outlines last so they sit above neighbouring photos.
    if let Some(ag) = s.active_group.filter(|g| *g < s.groups.len()) {
        cr.color(pal.accent.alpha(0.75));
        cr.line_width(2.0);
        cr.dash(6.0, 4.0);
        for id in &s.groups[ag].group.slot_ids {
            if let Some(slot) = spread.slot(id) {
                let r = rect_px(&vp, &slot.window);
                cr.rect(r.l + 1.0, r.t + 1.0, r.w() - 2.0, r.h() - 2.0);
                cr.stroke();
            }
        }
        cr.no_dash();
    }
    cr.color(pal.accent);
    cr.line_width(3.0);
    for slot in spread.slots.iter().filter(|x| s.selected.contains(&x.id)) {
        let r = rect_px(&vp, &slot.window);
        cr.rect(r.l + 2.5, r.t + 2.5, r.w() - 5.0, r.h() - 5.0);
        cr.stroke();
    }
    cr.color(Rgba::hex(0xf6d32d));
    cr.line_width(1.5);
    for g in s.guides {
        let a = vp.to_px(g.a.x, g.a.y);
        let b = vp.to_px(g.b.x, g.b.y);
        cr.move_to(a.x, a.y);
        cr.line_to(b.x, b.y);
        cr.stroke();
    }
}

/// Image space is shifted so the mapping's image-space window lands on its
/// spread window, then the preview is drawn with the group's placement.
fn draw_photo(cr: &Cr, vp: &SpreadViewport, g: &PlacedGroup, m: &TileMapping, window_px: &Rect) {
    let p = g.info.as_ref().unwrap().placement;
    let photo = g.photo.unwrap();
    let img = &photo.preview;
    let (iw, ih) = (img.width() as f64, img.height() as f64);
    let ox = m.window_spread.x - m.window_image.x;
    let oy = m.window_spread.y - m.window_image.y;
    cr.save();
    cr.rect(window_px.l, window_px.t, window_px.w(), window_px.h());
    cr.clip();
    cr.translate(
        vp.dx + (p.center_x_mm + ox) * vp.scale,
        vp.dy + (p.center_y_mm + oy) * vp.scale,
    );
    cr.rotate(p.rotation_deg * PI / 180.0);
    let kx = p.mm_per_px * vp.scale * photo.width as f64 / iw;
    let ky = p.mm_per_px * vp.scale * photo.height as f64 / ih;
    cr.scale(kx, ky);
    cr.surface(img, -iw / 2.0, -ih / 2.0, kx < 0.5);
    cr.paint();
    cr.restore();
}

fn hatch(cr: &Cr, r: &Rect, color: Rgba) {
    cr.save();
    cr.rect(r.l, r.t, r.w(), r.h());
    cr.clip();
    cr.color(color.alpha(0.55));
    cr.line_width(2.0);
    let mut x = r.l - r.h();
    while x < r.r {
        cr.move_to(x, r.b);
        cr.line_to(x + r.h(), r.t);
        x += 10.0;
    }
    cr.stroke();
    cr.restore();
}

/// Centred multi-line text, skipped when it doesn't fit.
fn centered_label(cr: &Cr, r: &Rect, text: &str, font: &str, color: Rgba) {
    let lines: Vec<&str> = text.lines().collect();
    let sizes: Vec<(f64, f64)> = lines.iter().map(|l| cr.text_size(l, font)).collect();
    let total_h: f64 = sizes.iter().map(|s| s.1).sum();
    let max_w = sizes.iter().map(|s| s.0).fold(0.0, f64::max);
    if total_h > r.h() || max_w > r.w() {
        return;
    }
    cr.color(color);
    let mut y = r.t + (r.h() - total_h) / 2.0;
    for (l, (tw, th)) in lines.iter().zip(sizes) {
        cr.text(r.l + (r.w() - tw) / 2.0, y, l, font);
        y += th;
    }
}
