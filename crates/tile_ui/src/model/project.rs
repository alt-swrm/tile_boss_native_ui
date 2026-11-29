//! The project with undo/redo history, and the spread-editor selection.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use tile_core::compose::{GapMode, ImageGroup, Project, SpreadPlan};
use tile_core::layout::{AlbumTemplate, ResolvedSpread};

const HISTORY_LIMIT: usize = 100;
const COALESCE: Duration = Duration::from_millis(700);

/// Project plus undo/redo history.
pub struct History {
    pub project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    /// Snapshot taken when a continuous edit (drag, slider) started.
    gesture_start: Option<Project>,
    last_key: Option<String>,
    last_at: Instant,
    /// True until anything changes or loads the project.
    pristine: bool,
    /// Bumped on every change (cheap "did it change" checks).
    pub revision: u64,
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

impl History {
    pub fn new() -> Self {
        History {
            project: Project {
                template: tile_core::layout::album_presets().remove(0),
                spreads: vec![SpreadPlan::default()],
            },
            undo: Vec::new(),
            redo: Vec::new(),
            gesture_start: None,
            last_key: None,
            last_at: Instant::now() - COALESCE * 2,
            pristine: true,
            revision: 0,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Replace the project. With `coalesce`, repeated edits with the same key
    /// within a short time form one undo step (e.g. scroll-wheel zoom).
    pub fn apply(&mut self, next: Project, coalesce: Option<&str>) {
        if next == self.project {
            return;
        }
        self.pristine = false;
        self.revision += 1;
        if self.gesture_start.is_some() {
            self.project = next;
            return;
        }
        let now = Instant::now();
        let merge = coalesce.is_some()
            && coalesce == self.last_key.as_deref()
            && now.duration_since(self.last_at) < COALESCE;
        self.last_key = coalesce.map(str::to_string);
        self.last_at = now;
        let prev = std::mem::replace(&mut self.project, next);
        if !merge {
            push(&mut self.undo, prev);
        }
        self.redo.clear();
    }

    /// Start a continuous edit: intermediate `apply` calls are not recorded.
    pub fn begin_gesture(&mut self) {
        if self.gesture_start.is_none() {
            self.gesture_start = Some(self.project.clone());
        }
    }

    /// Finish a continuous edit as a single undo step.
    pub fn end_gesture(&mut self) {
        let Some(start) = self.gesture_start.take() else {
            return;
        };
        if start == self.project {
            return;
        }
        push(&mut self.undo, start);
        self.redo.clear();
    }

    pub fn in_gesture(&self) -> bool {
        self.gesture_start.is_some()
    }

    pub fn undo(&mut self) {
        let Some(prev) = self.undo.pop() else { return };
        self.gesture_start = None;
        self.revision += 1;
        let cur = std::mem::replace(&mut self.project, prev);
        self.redo.push(cur);
    }

    pub fn redo(&mut self) {
        let Some(next) = self.redo.pop() else { return };
        self.gesture_start = None;
        self.revision += 1;
        let cur = std::mem::replace(&mut self.project, next);
        push(&mut self.undo, cur);
    }

    /// Load a project (clears history).
    pub fn load(&mut self, p: Project) {
        self.project = p;
        self.undo.clear();
        self.redo.clear();
        self.gesture_start = None;
        self.pristine = false;
        self.revision += 1;
    }

    /// Start over: one empty spread on album `t`, no undo history.
    pub fn reset(&mut self, t: AlbumTemplate) {
        self.load(Project {
            template: t,
            spreads: vec![SpreadPlan::default()],
        });
    }

    /// Start with `t` instead of the default preset (no undo step), unless
    /// the project was already edited or loaded.
    pub fn restore_template(&mut self, t: AlbumTemplate) {
        if !self.pristine {
            return;
        }
        self.project.template = t;
        self.revision += 1;
    }

    // --- Edits ---------------------------------------------------------------

    /// Change the album; pockets that no longer exist are dropped from groups.
    pub fn set_template(&mut self, t: AlbumTemplate, coalesce: Option<&str>) {
        let mut next = self.project.clone();
        if let Ok(resolved) = tile_core::layout::resolve(&t) {
            let ids: BTreeSet<&str> = resolved.slots.iter().map(|s| s.id.as_str()).collect();
            for s in &mut next.spreads {
                s.groups.retain_mut(|g| {
                    g.slot_ids.retain(|id| ids.contains(id.as_str()));
                    !g.slot_ids.is_empty()
                });
            }
        } // invalid while editing: keep groups untouched
        next.template = t;
        self.apply(next, coalesce);
    }

    pub fn add_spread(&mut self, after: Option<usize>) {
        let mut next = self.project.clone();
        let i = after
            .map(|a| a + 1)
            .unwrap_or(next.spreads.len())
            .min(next.spreads.len());
        next.spreads.insert(i, SpreadPlan::default());
        self.apply(next, None);
    }

    pub fn duplicate_spread(&mut self, i: usize) {
        let mut next = self.project.clone();
        let s = next.spreads[i].clone();
        next.spreads.insert(i + 1, s);
        self.apply(next, None);
    }

    pub fn remove_spread(&mut self, i: usize) {
        let mut next = self.project.clone();
        next.spreads.remove(i);
        if next.spreads.is_empty() {
            next.spreads.push(SpreadPlan::default());
        }
        self.apply(next, None);
    }

    pub fn move_spread(&mut self, from: usize, to: isize) {
        let n = self.project.spreads.len() as isize;
        if to < 0 || to >= n || from as isize == to {
            return;
        }
        let mut next = self.project.clone();
        let s = next.spreads.remove(from);
        next.spreads.insert(to as usize, s);
        self.apply(next, None);
    }

    /// Put photo `path` over `slot_ids` of spread `spread` as a new group
    /// (the pockets leave any group they were in). Returns the group index.
    pub fn assign_photo(
        &mut self,
        spread: usize,
        slot_ids: &BTreeSet<String>,
        path: &str,
        mode: GapMode,
    ) -> usize {
        let mut groups = without_slots(&self.project.spreads[spread].groups, slot_ids);
        groups.push(ImageGroup {
            image_path: path.to_string(),
            slot_ids: slot_ids.iter().cloned().collect(),
            placement: None,
            mode,
        });
        let i = groups.len() - 1;
        self.set_groups(spread, groups, None);
        i
    }

    /// 1-based numbers of the spreads that use photo `path`.
    pub fn spreads_using(&self, path: &str) -> Vec<usize> {
        self.project
            .spreads
            .iter()
            .enumerate()
            .filter(|(_, s)| s.groups.iter().any(|g| g.image_path == path))
            .map(|(i, _)| i + 1)
            .collect()
    }

    /// Take photo `path` off every spread (one undo step).
    pub fn remove_photo_everywhere(&mut self, path: &str) {
        if self.spreads_using(path).is_empty() {
            return;
        }
        let mut next = self.project.clone();
        for s in &mut next.spreads {
            s.groups.retain(|g| g.image_path != path);
        }
        self.apply(next, None);
    }

    pub fn clear_slots(&mut self, spread: usize, slot_ids: &BTreeSet<String>) {
        let groups = without_slots(&self.project.spreads[spread].groups, slot_ids);
        self.set_groups(spread, groups, None);
    }

    pub fn update_group(
        &mut self,
        spread: usize,
        group: usize,
        g: ImageGroup,
        coalesce: Option<&str>,
    ) {
        let mut groups = self.project.spreads[spread].groups.clone();
        groups[group] = g;
        self.set_groups(spread, groups, coalesce);
    }

    /// Window and Split mode place the photo in different image spaces; the
    /// placement is converted so zoom, rotation and the spot shown in the
    /// middle of the pockets stay (an auto fit stays an auto fit).
    pub fn set_mode(&mut self, spread: usize, group: usize, mode: GapMode) {
        let g = &self.project.spreads[spread].groups[group];
        if g.mode == mode {
            return;
        }
        let mut ng = g.clone();
        ng.mode = mode;
        if let (Some(p), Ok(resolved)) = (
            g.placement,
            tile_core::layout::resolve(&self.project.template),
        ) {
            ng.placement = Some(tile_core::compose::convert_placement(
                &resolved,
                &g.slot_ids,
                p,
                g.mode,
                mode,
            ));
        }
        self.update_group(spread, group, ng, None);
    }

    fn set_groups(&mut self, spread: usize, groups: Vec<ImageGroup>, coalesce: Option<&str>) {
        let mut next = self.project.clone();
        next.spreads[spread] = SpreadPlan { groups };
        self.apply(next, coalesce);
    }
}

fn push(list: &mut Vec<Project>, p: Project) {
    list.push(p);
    if list.len() > HISTORY_LIMIT {
        list.remove(0);
    }
}

fn without_slots(groups: &[ImageGroup], slot_ids: &BTreeSet<String>) -> Vec<ImageGroup> {
    groups
        .iter()
        .filter(|g| g.slot_ids.iter().any(|id| !slot_ids.contains(id)))
        .map(|g| ImageGroup {
            slot_ids: g
                .slot_ids
                .iter()
                .filter(|id| !slot_ids.contains(*id))
                .cloned()
                .collect(),
            ..g.clone()
        })
        .collect()
}

/// Spread-editor selection (not part of undo history).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EditorSel {
    pub spread: usize,
    pub selected: BTreeSet<String>,
    pub active_group: Option<usize>,
}

impl EditorSel {
    /// Keep indices valid after the project changed (undo, delete...).
    pub fn clamp(&mut self, p: &Project) {
        let n = p.spreads.len().max(1);
        if self.spread >= n {
            self.spread = n - 1;
            self.selected.clear();
        }
        let groups = p
            .spreads
            .get(self.spread)
            .map(|s| s.groups.len())
            .unwrap_or(0);
        if self.active_group.is_some_and(|g| g >= groups) {
            self.active_group = None;
        }
    }

    pub fn show_spread(&mut self, i: usize) {
        *self = EditorSel {
            spread: i,
            ..Default::default()
        };
    }

    /// Plain click selects one pocket (and its group); `add` toggles it.
    pub fn tap_slot(&mut self, p: &Project, id: &str, add: bool) {
        let group = p.spreads[self.spread]
            .groups
            .iter()
            .position(|g| g.slot_ids.iter().any(|s| s == id));
        if add {
            if !self.selected.remove(id) {
                self.selected.insert(id.to_string());
            }
        } else {
            self.selected = BTreeSet::from([id.to_string()]);
        }
        if group.is_some() {
            self.active_group = group;
        }
    }
}

/// The current template resolved, or the error explaining why it's invalid.
pub fn resolve(t: &AlbumTemplate) -> Result<ResolvedSpread, String> {
    tile_core::layout::resolve(t).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> BTreeSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reset_keeps_album_and_drops_spreads_and_history() {
        let mut h = History::new();
        let mut t = h.project.template.clone();
        t.name = "Mine".into();
        h.set_template(t.clone(), None);
        h.add_spread(None);
        let rev = h.revision;
        h.reset(t.clone());
        assert_eq!(h.project.template, t);
        assert_eq!(h.project.spreads, vec![SpreadPlan::default()]);
        assert!(!h.can_undo() && !h.can_redo());
        assert!(h.revision > rev);
    }

    #[test]
    fn undo_redo_and_gestures() {
        let mut h = History::new();
        assert!(!h.can_undo());
        h.add_spread(None);
        assert_eq!(h.project.spreads.len(), 2);
        h.undo();
        assert_eq!(h.project.spreads.len(), 1);
        h.redo();
        assert_eq!(h.project.spreads.len(), 2);

        h.begin_gesture();
        h.add_spread(None);
        h.add_spread(None);
        h.end_gesture();
        assert_eq!(h.project.spreads.len(), 4);
        h.undo();
        assert_eq!(h.project.spreads.len(), 2);
    }

    #[test]
    fn coalesced_edits_form_one_step() {
        let mut h = History::new();
        let mut t = h.project.template.clone();
        t.spine_gap_mm += 1.0;
        h.set_template(t.clone(), Some("spine"));
        t.spine_gap_mm += 1.0;
        h.set_template(t, Some("spine"));
        h.undo();
        assert!(!h.can_undo());
    }

    #[test]
    fn assign_moves_pockets_between_groups_and_removal_cleans_up() {
        let mut h = History::new();
        let g0 = h.assign_photo(0, &ids(&["L-c1-r1", "L-c1-r2"]), "/a.jpg", GapMode::Window);
        assert_eq!(g0, 0);
        h.assign_photo(0, &ids(&["L-c1-r2"]), "/b.jpg", GapMode::Window);
        let groups = &h.project.spreads[0].groups;
        assert_eq!(groups[0].slot_ids, ["L-c1-r1"]);
        assert_eq!(groups[1].slot_ids, ["L-c1-r2"]);
        assert_eq!(h.spreads_using("/a.jpg"), [1]);
        h.remove_photo_everywhere("/a.jpg");
        assert_eq!(h.project.spreads[0].groups.len(), 1);
        h.clear_slots(0, &ids(&["L-c1-r2"]));
        assert!(h.project.spreads[0].groups.is_empty());
    }

    #[test]
    fn template_change_drops_missing_pockets() {
        let mut h = History::new();
        h.assign_photo(0, &ids(&["L-c1-r1", "R-c1-r1"]), "/a.jpg", GapMode::Window);
        let t = crate::model::edit::set_right_mode(
            &h.project.template,
            tile_core::layout::RightPageMode::None,
        );
        h.set_template(t, None);
        assert_eq!(h.project.spreads[0].groups[0].slot_ids, ["L-c1-r1"]);
    }

    #[test]
    fn restore_template_only_when_pristine() {
        let mut h = History::new();
        let mut t = h.project.template.clone();
        t.name = "mine".into();
        h.restore_template(t.clone());
        assert_eq!(h.project.template.name, "mine");
        assert!(!h.can_undo());
        h.add_spread(None);
        t.name = "other".into();
        h.restore_template(t);
        assert_eq!(h.project.template.name, "mine");
    }
}
