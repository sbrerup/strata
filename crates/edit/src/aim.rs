//! What the tool in hand would do at the pointer, worked out without changing anything.

use crate::input::{Button, Tool};
use crate::mirror::Mirror;
use crate::orient::{Rules, is_stair, plan_placement};
use crate::pick::{Boxes, Hit, Scene, Sheet, aim_at_object};
use crate::stamp::{Ground, Ink, Plan, Vacant};
use crate::stroke::Land;
use crate::tool::{Anchor, Settings, ToolState};
use crate::{camera::Camera, camera::View, input::Mods, plane::Planes};
use glam::{DVec2, DVec3};
use std::collections::BTreeMap;
use std::sync::Arc;
use strata_core::intent::Regions;
use strata_core::survey::{Survey, survey};
use strata_core::{Area, Clip, Id, Pos, Tag, World, legal};
use strata_details::furniture::Footprints;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Aim {
    /// The block or plane under the pointer. None over nothing, and then all else is unset.
    pub hit: Option<Hit>,
    /// The cell that the tool acts on.
    pub focus: Pos,
    pub sampling: bool,
    pub erasing: bool,
    /// Ctrl acts on the work plane through the blocks in front of it.
    pub through: bool,
    /// The block to place, turned to fit the surface.
    pub id: Id,
    /// The block at `focus` that the new one joins, such as a second slab. Else air.
    pub merge: Id,
    /// The rest of a stroke keeps this direction of view.
    pub heading: Option<DVec3>,
    /// The cells of a single-block brush.
    pub plan: Plan,
    /// Why a click would do nothing.
    pub issue: Option<&'static str>,
    /// The axis of the view gizmo under the pointer.
    pub gizmo: Option<usize>,
    /// The object under the pointer, with the Detail tool.
    pub object: Option<usize>,
}
impl Aim {
    pub fn on_block(&self) -> bool {
        self.hit.is_some_and(|h| h.on_block())
    }
}

/// Equal only when it is the very same value. Holding on to it makes every later change
/// create a new one.
#[derive(Clone, Debug)]
pub(crate) struct Same<T>(pub Arc<T>);
impl<T> PartialEq for Same<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
/// Tells whether anything in the project may have changed, at the same cost for any size.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stage {
    edits: (i64, i64),
    size: (i64, usize),
    selection: Option<Area>,
    entities: Same<Vec<Tag>>,
    regions: Same<Regions>,
    extensions: Same<BTreeMap<String, Tag>>,
}
impl Stage {
    pub fn of(w: &World) -> Self {
        Self {
            edits: (w.serial, w.revision),
            size: (w.count, w.chunks.len()),
            selection: w.selection,
            entities: Same(w.entities.clone()),
            regions: Same(w.intent.regions.clone()),
            extensions: Same(w.extensions.clone()),
        }
    }
}
/// Everything that an aim depends on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cause {
    pub stage: Stage,
    pub camera: Camera,
    pub planes: Planes,
    pub settings: Settings,
    pub tool: Tool,
    pub anchor: Option<Anchor>,
    pub mods: Mods,
    pub alternate: bool,
    pub pan_key: bool,
    pub pointer: Option<DVec2>,
    pub clipboard: Same<Clip>,
}

/// Facts about the project that take longer than a frame to work out for a large one.
#[derive(Debug, Default)]
pub(crate) struct Known {
    extensions: Option<Same<BTreeMap<String, Tag>>>,
    pub survey: Option<Arc<Survey>>,
    site_bounds: Area,
    blocks: Option<((i64, i64), (i64, usize))>,
    bounds: Area,
    pub footprints: Footprints,
}
impl Known {
    pub fn update(&mut self, w: &World) {
        if self.extensions.as_ref().is_none_or(|e| !Arc::ptr_eq(&e.0, &w.extensions)) {
            self.extensions = Some(Same(w.extensions.clone()));
            self.survey = survey(w).unwrap_or_default();
            self.site_bounds = self.survey.as_ref().map_or(Area::EMPTY, |s| s.terrain.bounds());
        }
        let blocks = Some(((w.serial, w.revision), (w.count, w.chunks.len())));
        if self.blocks != blocks {
            self.blocks = blocks;
            self.bounds = w.bounds();
        }
        self.footprints.refresh(w);
    }
}

impl ToolState {
    pub(crate) fn land(&self) -> Land<'_> {
        Land { survey: self.known.survey.as_deref(), shown: self.settings.show_site }
    }
    pub(crate) fn scene<'a>(&'a self, w: &'a World, boxes: Boxes<'a>) -> Scene<'a> {
        Scene { world: w, site: self.land().site(), boxes }
    }
    /// The first block under a pixel, or else the work plane. `through` skips the blocks.
    pub(crate) fn trace(
        &self,
        w: &World,
        boxes: Boxes,
        view: &View,
        pixel: DVec2,
        through: bool,
    ) -> Option<Hit> {
        let ray = view.ray(pixel);
        let reach = view.reach(&ray);
        let ceiling = self.planes.ceiling();
        let mut bounds = self.known.bounds;
        if self.settings.show_site {
            bounds.include(self.known.site_bounds);
        }
        let block = if through { None } else { self.scene(w, boxes).trace(&ray, reach, bounds, ceiling) };
        let depth = self.planes.depth();
        let plane = Sheet { normal: self.planes.normal(), height: f64::from(depth), layer: depth };
        block.or_else(|| plane.trace(&ray, reach, ceiling))
    }
    /// The alternate action erases with Paint, Fill and shapes, and lifts furniture.
    pub(crate) fn alternates(&self) -> bool {
        if self.camera.free() { self.alternate } else { self.mods.shift }
    }
    /// The mirror planes, for tools that use them.
    pub fn mirror(&self) -> Mirror {
        if self.tool.mirrors() { self.settings.mirror } else { Mirror::default() }
    }
    /// The brush of the tool. Tools without one act on a single cell.
    pub fn single(&self) -> bool {
        self.tool.is_brush() && self.settings.brush.radius == 0
    }
    pub(crate) fn ink(&self, aim: &Aim) -> Ink {
        let s = &self.settings;
        Ink {
            id: if aim.erasing { Id::AIR } else { aim.id },
            mirror: self.mirror(),
            ceiling: self.planes.ceiling(),
            paint: self.tool == Tool::Paint,
            keep: s.preserve_paint,
            pair: s.pair && self.single() && self.tool != Tool::Paint,
        }
    }
    pub(crate) fn vacant(&self, aim: &Aim, retrace: bool) -> Option<Vacant> {
        let builds = self.tool == Tool::Build && !aim.erasing && !aim.through;
        builds.then_some(Vacant { merge: aim.merge, retrace })
    }
    pub(crate) fn inside(&self, at: DVec2) -> bool {
        at.cmpge(DVec2::ZERO).all() && at.cmplt(self.camera.size).all()
    }

    /// Aim with the current pointer. `press` is the button that is going down: a left
    /// press in Build breaks the block itself, while hovering shows what would be placed.
    pub(crate) fn aim_now(&self, w: &World, boxes: Boxes, press: Option<Button>) -> Aim {
        let s = &self.settings;
        let tool = self.tool;
        let mut aim = Aim { id: s.selected, ..Aim::default() };
        aim.sampling = tool == Tool::Pick || self.mods.alt;
        let breaks = tool == Tool::Erase || (tool == Tool::Build && press == Some(Button::Left));
        let began = tool.is_shape() && self.anchor.is_some_and(|a| a.erase);
        let swapped = (tool.is_shape() || matches!(tool, Tool::Paint | Tool::Fill)) && self.alternates();
        aim.erasing = !aim.sampling && (breaks || began || swapped);
        aim.through = !aim.sampling && tool != Tool::Fill && self.mods.ctrl;
        let Some(at) = self.pointer.filter(|p| self.inside(*p)) else { return aim };
        aim.gizmo = self.gizmo_at(at);
        if aim.gizmo.is_some() {
            return aim;
        }
        let view = self.camera.view(&self.planes);
        aim.hit = self.trace(w, boxes, &view, at, aim.through);
        let ceiling = self.planes.ceiling();
        if tool == Tool::Detail && !aim.sampling {
            let block = aim.hit.filter(Hit::on_block).map(|h| h.cell);
            aim.object = aim_at_object(&view.ray(at), self.known.footprints.areas(), block, ceiling);
        }
        let Some(hit) = aim.hit else { return aim };
        aim.focus = hit.cell;
        if aim.sampling {
            return aim;
        }
        let land = self.land();
        let scene = self.scene(w, boxes);
        let visible = |q| scene.block(q);
        let beside = tool == Tool::Build || tool == Tool::Paste || tool.is_shape();
        if hit.on_block() && !aim.erasing && beside {
            aim.focus += hit.normal;
            // A typed, turned or sampled state always wins over automatic alignment.
            if self.single() && tool == Tool::Build && s.auto_orient && !s.selected.name().contains('[') {
                let (cell, normal) = (hit.cell, hit.normal);
                let fit = plan_placement(
                    cell,
                    normal,
                    hit.point,
                    view.forward,
                    s.selected,
                    &visible,
                    Rules::Editor,
                );
                match fit {
                    Err(issue) => aim.issue = Some(issue),
                    Ok(placement) => {
                        (aim.focus, aim.id) = (placement.cell, placement.id);
                        let base = s.selected.base();
                        if aim.focus == cell {
                            aim.merge = visible(cell);
                        } else if is_stair(aim.id) || base.ends_with("_door") || base.ends_with("lantern") {
                            aim.heading = Some(view.forward);
                        }
                    }
                }
            }
        }
        aim.issue = aim.issue.or_else(|| self.warning(w, &aim, hit));
        if aim.issue.is_none() && self.single() {
            let ground = Ground {
                visible: &visible,
                before: &visible,
                protected: &|q| land.protects(q),
                vacant: self.vacant(&aim, false),
                connect: s.connect,
            };
            aim.plan = self.ink(&aim).plan(aim.focus, &ground);
            aim.issue = aim.plan.issue;
            if aim.issue.is_some() {
                aim.plan.cells.clear();
            }
        }
        aim
    }
    fn warning(&self, w: &World, aim: &Aim, hit: Hit) -> Option<&'static str> {
        let ceiling = self.planes.ceiling();
        if self.planes.hides(aim.focus) {
            return Some("Above Clip Y. Press Y to show all layers.");
        }
        if !legal(aim.focus) {
            return Some("Outside project limits");
        }
        if self.tool == Tool::Paste && self.planes.cut && self.area(aim).hi.y > ceiling {
            return Some("Paste extends above Clip Y. Press Y to show all layers.");
        }
        if self.tool == Tool::Fill {
            let outside = w.selection.is_some_and(|s| !s.has(hit.cell));
            if !hit.on_block() || w.get(hit.cell).is_air() || outside {
                return Some(match w.selection {
                    Some(_) => "Choose a design block inside the selection",
                    None => "Choose a design block to fill",
                });
            }
        }
        None
    }
    /// The cells that the tool covers at `aim.focus`.
    pub(crate) fn area(&self, aim: &Aim) -> Area {
        if self.tool == Tool::Paste {
            return Area::sized(aim.focus, self.clipboard.size);
        }
        if let Some(anchor) = self.anchor {
            let mut area = Area::new(anchor.cell, aim.focus);
            let axis = self.planes.axis;
            let solid = matches!(self.tool, Tool::Box | Tool::Cylinder | Tool::Sphere);
            if solid && area.size()[axis] == 1 {
                area.hi[axis] += self.settings.height - 1;
            }
            return area;
        }
        Area::at(aim.focus).grown(if self.tool.is_brush() { self.settings.brush.radius } else { 0 })
    }
    pub(crate) fn cause(&self, w: &World) -> Cause {
        Cause {
            stage: Stage::of(w),
            camera: self.camera,
            planes: self.planes,
            settings: self.settings,
            tool: self.tool,
            anchor: self.anchor,
            mods: self.mods,
            alternate: self.alternate,
            pan_key: self.pan_key,
            pointer: self.pointer,
            clipboard: Same(self.clipboard.clone()),
        }
    }
}
