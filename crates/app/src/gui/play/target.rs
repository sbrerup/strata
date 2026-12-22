//! What the crosshair rests on, and what a click would do there.

use super::effects::Effects;
use glam::DVec3;
use strata_assets::Look;
use strata_core::connect::{Site, partner};
use strata_core::objects::compatible_tile;
use strata_core::survey::{Survey, site_block};
use strata_core::{Id, Pos, Result, World, block, fail};
use strata_edit::mirror::Mirror;
use strata_edit::orient::{Rules, is_stair, plan_placement, update_stairs};
use strata_edit::player::{Aim, Player, REACH, aim_at_block, aim_in_reach};
use strata_edit::stamp::{Ground, Ink, Writer};

pub const IN_THE_WAY: &str = "Step out of the way first";
const PROTECTED: &str = "This cell is protected";

#[derive(Clone, Debug, Default)]
pub struct Target {
    pub aim: Option<Aim>,
    /// The right button opens or closes a door, trapdoor or gate.
    pub uses: bool,
    /// Where a block would go, and as which state.
    pub place: Option<(Pos, Id)>,
    /// Everything that the right button would write.
    pub cells: Vec<(Pos, Id)>,
    /// Why it would write nothing.
    pub issue: Option<&'static str>,
}
/// What is around the player.
#[derive(Clone, Copy)]
pub struct Around<'a> {
    pub visible: Site<'a>,
    pub survey: Option<&'a Survey>,
}

fn can_be_used(id: Id) -> bool {
    ["_door", "_trapdoor", "_fence_gate"].iter().any(|end| id.base().ends_with(end))
        && id.options().is_some_and(|o| o.contains_key("open"))
}
/// The other half of a door or bed, where it belongs.
fn half(cell: Pos, id: Id, visible: Site) -> Option<(Pos, Option<Id>)> {
    let pair = partner(id)?;
    let other = visible(cell + pair.offset);
    Some((cell + pair.offset, (other.resolved() == pair.other).then_some(other)))
}

impl Target {
    /// The block under the crosshair, or none on the bare floor and in the air.
    pub fn block(&self) -> Option<Aim> {
        self.aim.filter(|a| !a.id.is_air())
    }
    pub fn merges(&self) -> bool {
        self.place.zip(self.aim).is_some_and(|((p, _), aim)| p == aim.cell)
    }
    pub fn find(eye: DVec3, forward: DVec3, floor: Option<i32>, look: &Look, around: Around) -> Option<Aim> {
        aim_in_reach(eye, forward, REACH, floor, &mut |p, reach| {
            let id = (around.visible)(p);
            aim_at_block(eye, forward, p, id, &look.model(id).pick, reach)
        })
    }
    pub fn plan(
        aim: Option<Aim>,
        forward: DVec3,
        player: &Player,
        material: Id,
        sneaks: bool,
        around: Around,
        effects: &mut Effects,
    ) -> Self {
        if effects.resting.is_some_and(|at| aim.is_none_or(|a| a.point.distance(at) > 0.025)) {
            effects.resting = None;
        }
        let Some(hit) = aim else { return Self::default() };
        let uses = can_be_used(hit.id) && !sneaks;
        let mut place = None;
        let planned = if uses {
            Self::toggled(&hit, around.visible)
        } else {
            let on_floor = |p: Pos| {
                if player.floor.is_some_and(|floor| p.y == floor - 1) {
                    block("stone")
                } else {
                    (around.visible)(p)
                }
            };
            let rules = Rules::Play;
            plan_placement(hit.cell, hit.normal, hit.point, forward, material, &on_floor, rules).and_then(
                |found| {
                    place = Some((found.cell, found.id));
                    Self::stamp(found.cell, found.id, around)
                },
            )
        };
        let planned = planned.and_then(|cells| {
            let blocks = |(p, id): &(Pos, Id)| player.overlaps(*p, *id);
            let shut = |(p, _): &(Pos, Id)| around.survey.is_some_and(|s| s.protects(*p));
            match () {
                _ if cells.iter().any(shut) => Err(PROTECTED),
                _ if cells.iter().any(blocks) => Err(IN_THE_WAY),
                _ => Ok(cells),
            }
        });
        let (cells, issue) = match planned {
            Ok(cells) => (cells, None),
            Err(issue) => (Vec::new(), Some(issue)),
        };
        Self { aim, uses, place: place.filter(|_| issue.is_none()), cells, issue }
    }
    fn toggled(hit: &Aim, visible: Site) -> std::result::Result<Vec<(Pos, Id)>, &'static str> {
        let swing =
            |id: Id| id.resolved().with("open", if id.prop("open") == "true" { "false" } else { "true" });
        let mut cells = vec![(hit.cell, swing(hit.id))];
        match half(hit.cell, hit.id, visible) {
            Some((p, Some(id))) => cells.push((p, swing(id))),
            Some((_, None)) => return Err("Repair the other half of this door first"),
            None => {}
        }
        Ok(cells)
    }
    /// One block with its other half and joined to its neighbors. The brush, mirrors and
    /// options of the editor do not count here.
    fn stamp(p: Pos, id: Id, around: Around) -> std::result::Result<Vec<(Pos, Id)>, &'static str> {
        let ink =
            Ink { id, mirror: Mirror::default(), ceiling: i32::MAX, paint: false, keep: false, pair: true };
        let ground = Ground {
            visible: around.visible,
            before: around.visible,
            protected: &|p| around.survey.is_some_and(|s| s.protects(p)),
            vacant: None,
            connect: true,
        };
        let plan = ink.plan(p, &ground);
        plan.issue.map_or(Ok(plan.cells), Err)
    }

    /// What the left button would do, or why it cannot.
    pub fn removal(aim: &Aim, around: Around) -> std::result::Result<Change, &'static str> {
        let cells = Self::stamp(aim.cell, Id::AIR, around)?;
        Ok(Change { cells, uses: false, turns: is_stair(aim.id).then_some(aim.cell) })
    }
    /// The same for the right button.
    pub fn change(&self) -> Change {
        let stair = self.place.filter(|(_, id)| is_stair(*id)).map(|(p, _)| p);
        Change { cells: self.cells.clone(), uses: self.uses, turns: stair }
    }
}

pub struct Change {
    cells: Vec<(Pos, Id)>,
    uses: bool,
    /// Stairs beside this cell may form other corners now.
    turns: Option<Pos>,
}
impl Change {
    /// Write it into the edit in progress. It fails when `player` would end up in a block.
    pub fn write(&self, w: &mut World, survey: Option<&Survey>, player: &Player) -> Result {
        let site = |p: Pos| survey.map_or(Id::AIR, |s| s.terrain.get(p));
        if self.uses {
            for (p, id) in &self.cells {
                let tile = compatible_tile(site_block(w, survey, *p), *id, w.tile(*p).map(|t| &**t));
                w.put_with(*p, *id, tile.map(Into::into))?;
            }
        } else {
            let plan = strata_edit::stamp::Plan { cells: self.cells.clone(), issue: None };
            Writer::new(w, survey).write(&plan, true)?;
        }
        if let Some(p) = self.turns {
            update_stairs(w, p, &site)?;
        }
        // The whole result counts, also the head of a bed and new arms of a fence.
        let mut after = *player;
        if !after.recover(&|p| site_block(w, survey, p)) || after.feet != player.feet {
            fail!("{IN_THE_WAY}");
        }
        Ok(())
    }
}
