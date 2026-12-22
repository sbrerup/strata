//! Undo, and what is done to the selection, the clipboard and the block in hand.

use crate::input::Tool;
use crate::orient::placement_hint;
use crate::tool::{Action, Context, Done, ToolState};
use std::sync::Arc;
use strata_core::amount;
use strata_core::block::{Transform, transform_state};
use strata_core::objects::{check_tile_move, remove_entities, stamp_entities};
use strata_core::parts::{move_parts, selection_bounds, source_part, transform_offset, transform_parts};
use strata_core::pattern::{Shape, Stamp, shape};
use strata_core::world::Chunk;
use strata_core::{Area, Clip, Id, Pos, Result, World, offset};

const NO_SELECTION: &str = "Select a region first  ·  V";
/// Original objects come back in another place, not as copies.
const MOVED: Stamp = Stamp { include_air: false, duplicate: false, include_parts: false };

/// Copying this much at once would run out of memory.
fn too_large(w: &World, area: Area) -> bool {
    area.volume() > 32_000_000.0 && w.count > 8_000_000
}
fn lift(w: &mut World, area: Area) -> Result {
    if let Some(edit) = &mut w.active {
        edit.transferred = Some(area);
    }
    w.intent.mark(area, false, "")?;
    empty(w, area)
}
/// Remove all blocks and objects of an area, by whole sections.
fn empty(w: &mut World, area: Area) -> Result {
    remove_entities(w, area);
    let sections: Vec<_> = w.sections_in(area).into_iter().map(|(key, c)| (key, c.clone())).collect();
    for (key, old) in sections {
        let all = old.extent().moved(key * 16);
        let gone = all.intersection(area);
        if gone == all {
            w.put_section(key, None)?;
        } else if gone.valid() {
            let mut cells = old.cells();
            gone.cells().for_each(|p| cells[offset(p)] = Id::AIR);
            let mut chunk = Chunk::from_cells(&cells);
            if chunk.count() < old.count() {
                let stays = |(i, _): &(&u16, &Arc<_>)| !cells[**i as usize].is_air();
                chunk.tiles = old.tiles.iter().filter(stays).map(|(i, t)| (*i, t.clone())).collect();
                w.put_section(key, Some(Arc::new(chunk)))?;
            }
        }
    }
    Ok(())
}

impl ToolState {
    pub fn undo(&mut self, w: &mut World, redo: bool) {
        if self.asks() {
            return;
        }
        let steps = if redo { &w.future } else { &w.history };
        if steps.is_empty() {
            return self.toast(if redo { "Nothing to redo" } else { "Nothing to undo" });
        }
        self.cancel(w);
        let name = if redo { w.redo() } else { w.undo() }.unwrap_or_default();
        self.toast(format!("{}   ·   {name}", if redo { "Redid" } else { "Undid" }));
    }
    /// Make any other change as one undo step, with joined fences and the usual review.
    pub fn apply(&mut self, cx: &mut Context, name: &str, change: impl FnOnce(&mut World) -> Result) {
        self.apply_then(cx, name, Done::default(), change);
    }
    fn apply_then(
        &mut self,
        cx: &mut Context,
        name: &str,
        done: Done,
        change: impl FnOnce(&mut World) -> Result,
    ) {
        if self.asks() {
            return;
        }
        self.cancel(cx.world);
        self.known.update(cx.world);
        cx.world.begin(name);
        match change(cx.world) {
            Ok(()) => self.finish(cx, done),
            Err(e) => {
                cx.world.cancel();
                self.actions.push(Action::Warning(e.0));
            }
        }
    }
    /// Select an area and take the Select tool, or select nothing.
    pub fn select(&mut self, w: &mut World, area: Option<Area>) {
        w.selection = area.filter(Area::valid);
        if w.selection.is_some() {
            self.choose_tool(w, Tool::Select);
        }
    }
    pub fn select_all(&mut self, w: &mut World) {
        let all = selection_bounds(w);
        self.select(w, Some(all));
    }
    fn selected_area(&mut self, w: &World) -> Option<Area> {
        if w.selection.is_none() {
            self.toast(NO_SELECTION);
        }
        w.selection
    }
    pub(crate) fn take_clipboard(&mut self, clip: Clip) {
        self.clipboard = Arc::new(clip);
        (self.settings.include_air, self.settings.include_parts) = (false, true);
    }
    fn lifted(&mut self, w: &World) -> Option<Clip> {
        let area = self.selected_area(w)?;
        if too_large(w, area) {
            self.toast("Copy a smaller region");
            return None;
        }
        let copied = Clip::copy(w, area, true);
        copied.map_err(|e| self.actions.push(Action::Warning(e.0))).ok()
    }
    pub fn copy(&mut self, w: &World) {
        let Some(clip) = self.lifted(w) else { return };
        let count = clip.world.count;
        self.take_clipboard(clip);
        self.toast(format!("{} copied", amount(count, "block")));
    }
    /// The clipboard changes only when the edit is kept.
    pub fn cut(&mut self, cx: &mut Context) {
        let Some(area) = cx.world.selection else { return self.toast(NO_SELECTION) };
        let Some(clip) = self.lifted(cx.world) else { return };
        if clip.is_empty() {
            return self.toast("Nothing to cut");
        }
        // Something that cannot be put down again must not be picked up.
        let mut tiles = clip.world.chunks.values().flat_map(|c| c.tiles.values());
        let movable = tiles
            .try_for_each(|t| check_tile_move(t))
            .and_then(|()| stamp_entities(&mut World::default(), &clip.world.entities, area.lo, false));
        if let Err(e) = movable {
            return self.actions.push(Action::Warning(e.0));
        }
        let toast = Some(format!("{} cut", amount(clip.world.count, "block")));
        let parts = clip.world.parts.clone();
        let done = Done { toast, clipboard: Some(clip), ..Done::default() };
        self.apply_then(cx, "Cut", done, |w| {
            lift(w, area)?;
            if !parts.is_empty() {
                w.parts_mut().retain(|p| parts.iter().all(|cut| cut.uid != p.uid));
            }
            Ok(())
        });
    }
    /// Remove the blocks and objects in the selection.
    pub fn delete(&mut self, cx: &mut Context) {
        let Some(area) = self.selected_area(cx.world) else { return };
        self.apply(cx, "Delete", |w| empty(w, area));
    }
    /// Fill the selection with the block in hand, or only its walls, floor and roof.
    pub fn fill_selection(&mut self, cx: &mut Context, shell: bool) {
        let Some(area) = self.selected_area(cx.world) else { return };
        let id = self.settings.selected;
        self.apply(cx, "Fill", |w| {
            let mut cells = shape(area, Shape::Box, shell, 1)?;
            if shell { cells.try_for_each(|p| w.put(p, id)) } else { w.fill(area, id) }
        });
    }
    /// Move the contents of the selection, and the selection with them.
    pub fn move_selection(&mut self, cx: &mut Context, by: Pos) {
        let Some(area) = cx.world.selection else { return };
        // An offset from a dialog may lie far beyond the limits.
        let far = |p: Pos| p.as_i64vec3() + by.as_i64vec3();
        let limit = i64::from(strata_core::LIMIT);
        if far(area.lo).abs().max(far(area.hi).abs()).max_element() > limit {
            return self.toast("Destination is outside the coordinate limits");
        }
        if too_large(cx.world, area) {
            return self.toast("Move a smaller region");
        }
        self.apply(cx, "Move", |w| {
            let blocks = Clip::copy(w, area, false)?;
            move_parts(w, area, by)?;
            lift(w, area)?;
            blocks.stamp(w, area.lo + by, MOVED)?;
            w.selection = Some(area.moved(by));
            Ok(())
        });
    }
    /// Turn or mirror the clipboard while pasting, else the selection, else the block in hand.
    pub fn transform(&mut self, cx: &mut Context, t: Transform) {
        if self.tool() == Tool::Paste {
            // What they remember of the clipboard would make it a copy first.
            (self.cause, self.ghost_cause, self.conflict_cause) = Default::default();
            if let Err(e) = Arc::make_mut(&mut self.clipboard).transform(t) {
                self.actions.push(Action::Warning(e.0));
            }
            return;
        }
        let Some(area) = cx.world.selection else { return self.turn_block(cx, t) };
        if too_large(cx.world, area) {
            return self.toast("Transform a smaller region");
        }
        self.apply(cx, "Transform", |w| {
            let mut blocks = Clip::copy(w, area, false)?;
            let to = area.lo + transform_offset(w, area, t, source_part(w, area))?;
            transform_parts(w, area, t, to - area.lo)?;
            lift(w, area)?;
            blocks.transform(t)?;
            blocks.stamp(w, to, MOVED)?;
            w.selection = Some(Area::sized(to, blocks.size));
            Ok(())
        });
    }
    fn turn_block(&mut self, cx: &mut Context, t: Transform) {
        // Start from the block as it is shown, with a half or side that was chosen for it.
        // One that merges in place is not a block of its own.
        self.refresh(cx.world, cx.boxes);
        let aim = self.aim();
        let shown = aim.hit.is_some()
            && self.tool() == Tool::Build
            && self.single()
            && aim.merge.is_air()
            && !aim.sampling
            && !aim.erasing;
        let id = if shown { aim.id } else { self.settings.selected }.resolved();
        let next = transform_state(id, t);
        if next == id {
            let why =
                if t == Transform::Rotate { "has no other rotation" } else { "is symmetric on this axis" };
            return self.toast(format!("{} {why}", id.title()));
        }
        self.equip(next);
        let hint = placement_hint(next);
        let gap = if hint.is_empty() { "" } else { "   ·   " };
        self.toast(format!("{}{gap}{hint}", next.title()));
    }
}

/// Cells above a height that the edit in progress changes, with their data.
pub fn hidden_changes(w: &World, ceiling: i32) -> usize {
    let Some(edit) = &w.active else { return 0 };
    let mut hidden = 0;
    for (key, before) in edit.changes.iter().filter(|(key, _)| key.y * 16 + 15 > ceiling) {
        let now = w.chunks.get(key);
        let first = (ceiling + 1 - key.y * 16).max(0) as usize * 256;
        for i in first..4096 {
            let id = |c: Option<&Arc<strata_core::world::Chunk>>| c.map_or(Id::AIR, |c| c.at(i));
            let tile = |c: Option<&Arc<strata_core::world::Chunk>>| c?.tiles.get(&(i as u16)).cloned();
            let before = before.as_ref();
            hidden += usize::from(id(before) != id(now) || tile(before) != tile(now));
        }
    }
    hidden
}
