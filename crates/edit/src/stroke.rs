//! A brush stroke, from pressing a button to letting it go.

use crate::brush::Brush;
use crate::input::Button;
use crate::orient::{Rules, plan_placement};
use crate::pick::{Hit, Ray, Sheet};
use crate::stamp::{Ground, Ink, Vacant, Writer, before_edit};
use glam::DVec3;
use strata_core::pattern::line;
use strata_core::survey::{Survey, site_block};
use strata_core::{Area, Id, LIMIT, Pos, Result, World};

/// Steps at least this long do not draw a line.
const LONG_JUMP: f64 = 512.0;
const TOO_LONG: &str = "Long jump skipped. Use Line for spans of 512 blocks or more.";
/// A fast stroke does not rattle.
const BETWEEN_SOUNDS: u64 = 72_000_000;
/// So far past the edge of a block, a stroke along a side leaves its row.
const SLIP: f64 = 0.35;

/// The site under the design. Protection counts even while the site is hidden.
#[derive(Clone, Copy, Default)]
pub struct Land<'a> {
    pub survey: Option<&'a Survey>,
    pub shown: bool,
}
impl<'a> Land<'a> {
    pub fn site(self) -> Option<&'a Survey> {
        self.survey.filter(|_| self.shown)
    }
    pub fn protects(self, p: Pos) -> bool {
        self.survey.is_some_and(|s| s.protects(p))
    }
}

/// What an unsteady hand cannot change during a stroke.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Hold {
    /// The stroke goes wherever the pointer is on the surface.
    #[default]
    Nothing,
    /// It began at the side of a wall, and changes its height only when clearly meant to.
    Wall,
    /// It began at the side of a single layer, such as the edge of a floor. It keeps that
    /// height and goes only this way from there.
    Level {
        way: Pos,
        /// The height that the pointer moves over, seen from above and from below.
        faces: [f64; 2],
    },
    /// The same, seen from so low that the next row is only a few pixels away.
    Row,
}
/// Where a stroke goes when the pointer moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track {
    /// The surface that the stroke began on. The pointer slides along it.
    pub sheet: Sheet,
    /// The exact spot of the press on it.
    pub contact: DVec3,
    pub hold: Hold,
}
impl Track {
    /// The cell under the pointer. `start` is the first cell of the stroke, `at` the last.
    pub fn trace(&self, ray: &Ray, reach: f64, ceiling: i32, start: Pos, at: Pos) -> Option<Hit> {
        let stay = |hit: &mut Hit, axis: usize| {
            let row = f64::from(at[axis]);
            if (row - SLIP..row + 1.0 + SLIP).contains(&hit.point[axis]) {
                hit.cell[axis] = at[axis];
            }
        };
        let side = || self.sheet.trace(ray, reach, LIMIT);
        let mut hit = match self.hold {
            Hold::Nothing => return self.sheet.trace(ray, reach, ceiling),
            Hold::Wall => {
                let mut hit = side()?;
                stay(&mut hit, 1);
                hit
            }
            Hold::Level { way, faces: [top, bottom] } => {
                let height = if ray.dir.y < 0.0 { top } else { bottom };
                let level = Sheet { normal: Pos::Y, height, layer: start.y };
                let axis = self.sheet.axis();
                // Past the pressed side, which lies inside the cell of a fence.
                let past = |p: DVec3| (p[axis] - self.sheet.height) * f64::from(way[axis]) >= 0.0;
                let beyond = |hit: &Hit| (hit.cell - start).dot(way) >= 0 && past(hit.point);
                let over = level.trace(ray, reach, LIMIT);
                // Beyond the horizon behind the layer there is nothing to follow.
                let sees_a_face = !(bottom..=top).contains(&ray.origin.y);
                if over.is_none() && sees_a_face && way != self.sheet.normal {
                    return None;
                }
                let mut hit = match over.filter(beyond) {
                    Some(mut hit) => {
                        stay(&mut hit, axis);
                        hit
                    }
                    // Over the layer itself and above it, the pointer slides along the side.
                    None => side()?,
                };
                hit.cell.y = start.y;
                hit
            }
            Hold::Row => {
                let mut hit = side()?;
                hit.cell.y = start.y;
                hit
            }
        };
        hit.normal = self.sheet.normal;
        (hit.cell.y <= ceiling).then_some(hit)
    }
}

#[derive(Clone, Debug)]
pub struct Stroke {
    pub button: Button,
    pub ink: Ink,
    pub brush: Brush,
    pub track: Track,
    /// Stairs, doors and lanterns keep the direction of the press and look at the
    /// neighbors of every new cell. Holds the direction of view and the chosen block.
    pub heading: Option<(DVec3, Id)>,
    pub vacant: Option<Vacant>,
    pub connect: bool,
    pub start: Pos,
    /// The last cell that was reached.
    pub at: Pos,
    /// The pointer left the surface. The next cell starts afresh.
    pub gap: bool,
    /// Why the last stamp was left out, and why any was.
    pub issue: Option<&'static str>,
    pub skipped: Option<&'static str>,
    /// The blocks of the last single stamp, or those it took away.
    pub last: Vec<(Pos, Id)>,
    pub material: Id,
    pub sounded: Option<u64>,
}
impl Stroke {
    pub fn single(&self) -> bool {
        self.brush.radius == 0
    }
    pub fn erases(&self) -> bool {
        self.ink.id.is_air()
    }
    /// Draw to a cell, without gaps in between. Returns a block that should be heard.
    pub fn reach(&mut self, w: &mut World, land: Land, to: Pos, now: u64) -> Result<Option<Id>> {
        let mut heard = None;
        let from = self.at;
        if self.gap {
            self.stamp(w, land, to, None, now, &mut heard)?;
        } else if (to - from).as_dvec3().length() >= LONG_JUMP {
            self.stamp(w, land, to, None, now, &mut heard)?;
            self.skipped = Some(TOO_LONG);
        } else {
            let mut previous = from;
            for p in line(from, to)? {
                if p != previous {
                    self.stamp(w, land, p, Some(previous), now, &mut heard)?;
                    previous = p;
                }
            }
        }
        self.gap = false;
        self.at = to;
        Ok(heard)
    }
    /// The first stamp, where the button went down.
    pub fn begin(&mut self, w: &mut World, land: Land, now: u64) -> Result<Option<Id>> {
        let mut heard = None;
        self.stamp(w, land, self.start, None, now, &mut heard)?;
        Ok(heard)
    }
    fn stamp(
        &mut self,
        w: &mut World,
        land: Land,
        p: Pos,
        previous: Option<Pos>,
        now: u64,
        heard: &mut Option<Id>,
    ) -> Result {
        if !self.single() {
            let mut writer = Writer::new(w, land.site());
            // Where images of a turned block meet, the last one wins, so all are drawn again.
            let (ink, radius) = (&self.ink, self.brush.radius);
            let tangled = |q| ink.mirror.tangles(ink.id, Area::at(q).grown(radius));
            return match previous.filter(|q| !tangled(*q) && !tangled(p)) {
                Some(q) => writer.fill(&self.ink, self.brush.new_cells(p, q)),
                None => writer.fill(&self.ink, self.brush.cells(p)),
            };
        }
        let plan = {
            let visible = |q| site_block(w, land.site(), q);
            let mut ink = self.ink;
            if let Some((look, material)) = self.heading.filter(|_| p != self.start) {
                // Slide the contact along with the pointer. The pressed half and direction
                // stay, while corners, hinges and hangers follow the new neighbors.
                let contact = self.track.contact + (p - self.start).as_dvec3();
                let normal = self.track.sheet.normal;
                let around = |q| if q == p { Id::AIR } else { visible(q) };
                let next =
                    plan_placement(p - normal, normal, contact, look, material, &around, Rules::Editor);
                if let Ok(next) = next
                    && next.cell == p
                {
                    ink.id = next.id;
                }
            }
            ink.plan(
                p,
                &Ground {
                    visible: &visible,
                    before: &|q| before_edit(w, land.site(), q),
                    protected: &|q| land.protects(q),
                    vacant: self.vacant,
                    connect: self.connect,
                },
            )
        };
        self.issue = plan.issue;
        if plan.issue.is_some() {
            self.skipped = plan.issue;
            return Ok(());
        }
        self.last.clear();
        let mut contact = None;
        // Changes that need a question first are heard once they are kept.
        let mut quiet = false;
        for (q, id) in &plan.cells {
            let old = site_block(w, land.site(), *q);
            let shown = if id.is_air() { old } else { *id };
            if !shown.is_air() {
                self.last.push((*q, shown));
            }
            if old != *id {
                contact = Some(shown);
                let ground = land.survey.is_some_and(|s| !s.terrain.get(*q).is_air());
                quiet |= w.tile(*q).is_some() || ground;
            }
        }
        Writer::new(w, land.site()).write(&plan, self.connect)?;
        if let Some(material) = contact {
            self.material = material;
            if !quiet && self.sounded.is_none_or(|t| now >= t + BETWEEN_SOUNDS) {
                self.sounded = Some(now);
                *heard = Some(material);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mirror::Mirror;
    use strata_core::block;

    /// Drawing only what is new gives the same as drawing the whole brush at every step.
    #[test]
    fn mirrored_strokes() {
        for (i, name) in ["stone", "oak_stairs[facing=east]"].into_iter().enumerate() {
            for twice in [Pos::ZERO, Pos::new(9, 0, -6), Pos::new(41, 0, 13)] {
                let mirror = Mirror { x: true, z: true, twice };
                let ink =
                    Ink { id: block(name), mirror, ceiling: LIMIT, paint: false, keep: false, pair: false };
                let brush = Brush { radius: 2, round: i == 1 };
                let mut stroke = Stroke {
                    button: Button::Left,
                    ink,
                    brush,
                    track: Track {
                        sheet: Sheet { normal: Pos::Y, height: 0.0, layer: 0 },
                        contact: DVec3::ZERO,
                        hold: Hold::Nothing,
                    },
                    heading: None,
                    vacant: None,
                    connect: false,
                    start: Pos::ZERO,
                    at: Pos::ZERO,
                    gap: false,
                    issue: None,
                    skipped: None,
                    last: Vec::new(),
                    material: Id::AIR,
                    sounded: None,
                };
                let (mut w, mut all) = (World::default(), World::default());
                stroke.begin(&mut w, Land::default(), 0).unwrap();
                Writer::new(&mut all, None).fill(&ink, brush.cells(Pos::ZERO)).unwrap();
                let mut from = Pos::ZERO;
                for to in [[14, 0, 3], [2, 1, -9], [-12, 0, -4], [25, 0, 8]].map(Pos::from) {
                    stroke.reach(&mut w, Land::default(), to, 0).unwrap();
                    for p in line(from, to).unwrap() {
                        Writer::new(&mut all, None).fill(&ink, brush.cells(p)).unwrap();
                    }
                    from = to;
                    assert!(w.chunks == all.chunks, "{name} {twice} to {to}");
                }
            }
        }
    }
}
