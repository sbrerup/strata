//! Signs, banners, chests, frames and displays in the 3D view. They are kept by section, so
//! an edit costs only what stands near it.

use super::editor::Editor;
use super::ghost::quad;
use super::jobs::{Task, Workers};
use glam::Vec2;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use strata_core::objects::entity_cell;
use strata_core::survey::Survey;
use strata_core::{Area, Pos, Set, Tag, World, section};
use strata_details::furniture::moved as moved_object;
use strata_edit::tool::{Gesture, Move};
use strata_picture::Furnisher;
use strata_picture::furnish::{Placed, Scene as Pieces, TOO_MANY};
use strata_render::{Gpu, LooseVertex, Scene};

/// So many sections are done at once. More arrive a little later.
const AT_ONCE: usize = 8;
/// So much of a frame may go into what arrives.
const A_WHILE: Duration = Duration::from_millis(4);

#[derive(Default)]
struct Group {
    key: u64,
    pieces: Vec<Placed>,
    decals: Vec<u32>,
    warnings: Vec<&'static str>,
}
/// What the furnishings were made from.
#[derive(Clone, Default)]
struct Cause {
    entities: Arc<Vec<Tag>>,
    survey: Option<Arc<Survey>>,
}
#[derive(Default)]
pub struct Fixtures {
    groups: FxHashMap<Pos, Group>,
    /// The layer of each picture on the card, the part of it that the picture takes, and how
    /// many groups show it.
    decals: FxHashMap<u32, (i32, Vec2, usize)>,
    cause: Cause,
    ceiling: Option<i32>,
    /// The object that is being dragged, and how far.
    dragged: Option<(usize, Pos)>,
    /// Sections to do again.
    waiting: Set,
    job: Option<(Set, Task<Pieces>)>,
    /// Sections that are done, but not on the card yet.
    arrived: Vec<(Pos, Vec<Placed>)>,
    next_key: u64,
    /// What cannot be shown exactly.
    pub warnings: Vec<&'static str>,
}

/// The sections of objects that are in only one of two lists.
fn moved(old: &[Tag], new: &[Tag], out: &mut Set) {
    let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let (old, new) = (&old[same..], &new[same..]);
    let end = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| a == b).count();
    let changed = old[..old.len() - end].iter().chain(&new[..new.len() - end]);
    out.extend(changed.filter_map(entity_cell).map(section));
}
/// The build with one object at another place, and without objects outside these sections.
fn with_moved(w: &World, (object, by): (usize, Pos), sections: &Set) -> World {
    let mut shown = w.snapshot();
    let here = |e: &Tag| entity_cell(e).is_some_and(|p| sections.contains(&section(p)));
    let place = |(i, e): (usize, &Tag)| {
        let e = if i == object { moved_object(e, by).ok()? } else { e.clone() };
        here(&e).then_some(e)
    };
    shown.entities = Arc::new(w.entities.iter().enumerate().filter_map(place).collect());
    shown
}
impl Editor {
    /// The object that follows the pointer, and how far it was moved.
    pub(super) fn dragged(&self) -> Option<(usize, Pos)> {
        match self.tools.gesture() {
            Gesture::Move(Move { object, by, .. }) if *by != Pos::ZERO => Some((*object, *by)),
            _ => None,
        }
    }
}
fn has_data(w: &World, key: Pos) -> bool {
    w.chunks.get(&key).is_some_and(|c| !c.tiles.is_empty())
}
fn everything(w: &World, survey: Option<&Survey>) -> Set {
    let mut out = Set::default();
    for w in survey.map(|s| &s.terrain).into_iter().chain([w]) {
        out.extend(w.chunks.iter().filter(|(_, c)| !c.tiles.is_empty()).map(|(k, _)| *k));
        out.extend(w.entities.iter().filter_map(entity_cell).map(section));
    }
    out
}

impl Fixtures {
    /// Forget all of it. The scene was cleared as well.
    pub fn clear(&mut self) {
        *self = Self { next_key: self.next_key, ..Self::default() };
    }
    pub fn busy(&self) -> bool {
        self.job.is_some() || !self.waiting.is_empty() || !self.arrived.is_empty()
    }
    #[expect(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        gpu: &Gpu,
        scene: &mut Scene,
        furnisher: &Arc<Furnisher>,
        workers: &Workers,
        w: &World,
        survey: Option<&Arc<Survey>>,
        dirty: &Set,
        ceiling: Option<i32>,
        dragged: Option<(usize, Pos)>,
    ) {
        let same_survey = match (&self.cause.survey, survey) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same_survey {
            let old = self.cause.survey.take();
            self.waiting.extend(everything(&World::default(), old.as_deref()));
            self.waiting.extend(everything(&World::default(), survey.map(|s| &**s)));
            self.cause.survey = survey.cloned();
        }
        if !Arc::ptr_eq(&self.cause.entities, &w.entities) {
            moved(&self.cause.entities, &w.entities, &mut self.waiting);
            self.cause.entities = w.entities.clone();
        }
        if self.dragged != dragged {
            for (object, by) in [self.dragged, dragged].into_iter().flatten() {
                let at = w.entities.get(object).and_then(entity_cell);
                self.waiting.extend(at.into_iter().flat_map(|at| [section(at), section(at + by)]));
            }
            self.dragged = dragged;
        }
        let terrain = survey.map(|s| &s.terrain);
        let concerned = |key: &&Pos| {
            has_data(w, **key)
                || terrain.is_some_and(|t| has_data(t, **key))
                || self.groups.contains_key(*key)
        };
        let near: Vec<_> = dirty.iter().filter(concerned).copied().collect();
        self.waiting.extend(near);

        if self.ceiling != ceiling {
            let between = |y: i32, limit: Option<i32>| limit.is_some_and(|l| y > l);
            let differs = |g: &Group| {
                g.pieces.iter().any(|p| between(p.at.y, self.ceiling) != between(p.at.y, ceiling))
            };
            let keys: Vec<_> = self.groups.iter().filter(|(_, g)| differs(g)).map(|(k, _)| *k).collect();
            self.ceiling = ceiling;
            for key in keys {
                self.send(gpu, scene, key);
            }
        }
        if let Some((sections, mut task)) = self.job.take() {
            match task.poll() {
                None => self.job = Some((sections, task)),
                Some(pieces) => {
                    let mut by: FxHashMap<Pos, Vec<Placed>> = FxHashMap::default();
                    for p in pieces.map(|p| p.pieces).unwrap_or_default() {
                        by.entry(section(p.at)).or_default().push(p);
                    }
                    self.arrived.extend(sections.into_iter().map(|k| (k, by.remove(&k).unwrap_or_default())));
                }
            }
        }
        if !self.arrived.is_empty() {
            // Thousands of written signs take longer than a frame.
            let start = Instant::now();
            while start.elapsed() < A_WHILE
                && let Some((key, pieces)) = self.arrived.pop()
            {
                // Unless it changed again in the meantime.
                if !self.waiting.contains(&key) {
                    self.set(gpu, scene, key, pieces);
                }
            }
            self.tell();
            if !self.arrived.is_empty() {
                (workers.wake)();
                return;
            }
        }
        if self.waiting.is_empty() || self.job.is_some() {
            return;
        }
        let sections = std::mem::take(&mut self.waiting);
        let shown = dragged.map(|dragged| with_moved(w, dragged, &sections));
        let w = shown.as_ref().unwrap_or(w);
        if sections.len() <= AT_ONCE {
            for key in sections {
                let pieces = furnisher.scene(w, survey.map(|s| &**s), Area::of_section(key)).pieces;
                self.set(gpu, scene, key, pieces);
            }
            self.tell();
            return;
        }
        let mut area = Area::EMPTY;
        sections.iter().for_each(|k| area.include(Area::of_section(*k)));
        let (design, survey, furnisher) = (w.snapshot(), survey.cloned(), furnisher.clone());
        let work = move || Ok(furnisher.scene(&design, survey.as_deref(), area));
        self.job = Some((sections, workers.start(work)));
    }
    fn tell(&mut self) {
        let mut all: Vec<_> = self.groups.values().flat_map(|g| &g.warnings).copied().collect();
        all.sort_unstable();
        all.dedup();
        self.warnings = all;
    }
    /// Show these pieces in a section instead of what was there.
    fn set(&mut self, gpu: &Gpu, scene: &mut Scene, key: Pos, pieces: Vec<Placed>) {
        let old = self.groups.remove(&key);
        if let Some(old) = &old {
            scene.remove_fixture(old.key);
        }
        if !pieces.is_empty() {
            self.next_key += 1;
            let mut group = Group { key: self.next_key, pieces, ..Group::default() };
            group.warnings.extend(group.pieces.iter().flat_map(|p| &p.piece.warnings));
            let decals = group.pieces.iter().flat_map(|p| &p.piece.surfaces).filter_map(|s| s.decal.as_ref());
            let shown: FxHashMap<_, _> = decals.map(|d| (d.id, d)).collect();
            let new: Vec<_> = shown.values().filter(|d| !self.decals.contains_key(&d.id)).collect();
            if !new.is_empty() {
                let pictures: Vec<_> = new.iter().map(|d| &d.picture).collect();
                for (decal, added) in new.iter().zip(scene.add_decals(gpu, &pictures)) {
                    match added {
                        Some((layer, part)) => drop(self.decals.insert(decal.id, (layer, part, 0))),
                        None => group.warnings.push(TOO_MANY),
                    }
                }
            }
            for id in shown.into_keys() {
                if let Some(known) = self.decals.get_mut(&id) {
                    known.2 += 1;
                    group.decals.push(id);
                }
            }
            self.groups.insert(key, group);
            self.send(gpu, scene, key);
        }
        // Only now, so that pictures in both the old and the new pieces stay on the card.
        for id in old.into_iter().flat_map(|g| g.decals) {
            if let Some(entry) = self.decals.get_mut(&id) {
                entry.2 -= 1;
                if entry.2 == 0 {
                    scene.remove_decal(entry.0);
                    self.decals.remove(&id);
                }
            }
        }
    }
    fn send(&self, gpu: &Gpu, scene: &mut Scene, key: Pos) {
        let Some(group) = self.groups.get(&key) else { return };
        let (mut solid, mut glass) = (Vec::new(), Vec::new());
        let shown = |p: &&Placed| self.ceiling.is_none_or(|y| p.at.y <= y);
        for p in group.pieces.iter().filter(shown) {
            let by = (p.at - key * 16).as_vec3();
            for s in &p.piece.surfaces {
                let (layer, part) = match &s.decal {
                    None => (s.face.texture.into(), Vec2::ONE),
                    Some(d) => match self.decals.get(&d.id) {
                        Some((layer, part, _)) => (*layer, *part),
                        None => continue,
                    },
                };
                let to = if s.blend { &mut glass } else { &mut solid };
                let corners = quad(&s.face, by, [s.light(), s.shadow()], layer);
                to.extend(corners.map(|v| LooseVertex { uv: (Vec2::from(v.uv) * part).to_array(), ..v }));
            }
        }
        scene.set_fixture(gpu, group.key, key * 16, &solid, &glass);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_objects_count() {
        let object = |x: f64| {
            let pos = Tag::list([x, 0.0, 0.0].map(Tag::Double).to_vec());
            Tag::map([("id", Tag::from("minecraft:item_frame")), ("Pos", pos)])
        };
        let old: Vec<_> = [1.0, 20.0, 40.0, 60.0].map(object).to_vec();
        let mut new = old.clone();
        new[2] = object(90.0);
        let mut out = Set::default();
        moved(&old, &new, &mut out);
        let mut keys: Vec<_> = out.into_iter().map(|k| k.x).collect();
        keys.sort_unstable();
        assert_eq!(keys, [2, 5]);
        let mut out = Set::default();
        moved(&old, &old[1..], &mut out);
        assert_eq!(out.len(), 1);
    }
}
