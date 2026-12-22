//! What answers a click: the swing of the hand, chips of the broken block, and a preview
//! that steps back from a block that was just placed.

use super::motion::{Walker, seconds};
use crate::gui::ghost;
use glam::{DVec2, DVec3, Mat3, Mat4, Vec2, Vec3, Vec4};
use std::f32::consts::TAU;
use std::sync::Arc;
use strata_assets::Look;
use strata_core::collision::collision;
use strata_core::connect::Site;
use strata_core::{DIRS, Id, Pos};
use strata_edit::camera::View;
use strata_edit::player::Aim;
use strata_render::{Loose, LooseVertex, Mode};

/// Parts of a swing and of a refusal that pass in a second.
const SWING: f64 = 5.8;
const REFUSAL: f64 = 5.0;
/// Chips of one block, and how many earlier ones stay.
const CHIPS: usize = 7;
const EARLIER: usize = 14;

fn smoothstep(from: f64, to: f64, x: f64) -> f64 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, Debug)]
struct Chip {
    start: DVec3,
    velocity: DVec3,
    axis: Vec3,
    uv: Vec2,
    texture: u16,
    size: f32,
    /// Radians per second.
    spin: f32,
    since: u64,
    lifetime: f64,
}
impl Chip {
    fn at(&self, age: f64) -> DVec3 {
        self.start + self.velocity * age - DVec3::Y * (9.0 * age * age)
    }
}

#[derive(Default)]
pub struct Effects {
    /// When the hand began to swing, and where it was aimed.
    swung: Option<(u64, DVec3)>,
    refused: Option<u64>,
    /// The blocks that were just placed, for a flash.
    pub placed: Vec<(Pos, Id)>,
    /// The crosshair still rests here, on a block that was just placed.
    pub resting: Option<DVec3>,
    chips: Vec<Chip>,
    count: u32,
    held: Option<(Id, u64, Arc<Vec<LooseVertex>>)>,
    preview: Option<(Vec<(Pos, Id)>, u64, Loose)>,
}
impl Effects {
    pub fn clear(&mut self) {
        (self.swung, self.refused, self.resting) = (None, None, None);
        self.placed.clear();
        self.chips.clear();
    }
    /// From 1 at the click down to 0.
    pub fn swing(&self, now: u64) -> f64 {
        self.swung.map_or(0.0, |(at, _)| (1.0 - SWING * seconds(now - at)).max(0.0))
    }
    pub fn refused(&self, now: u64) -> bool {
        self.refused.is_some_and(|at| REFUSAL * seconds(now - at) < 1.0)
    }
    pub fn refuse(&mut self, now: u64) {
        self.refused = Some(now);
    }
    pub fn act(&mut self, now: u64, toward: DVec3) {
        (self.swung, self.refused) = (Some((now, toward)), None);
        self.placed.clear();
    }
    pub fn moving(&self, now: u64) -> bool {
        self.swing(now) > 0.0 || self.refused(now) || !self.chips.is_empty()
    }
    pub fn chips(&self) -> usize {
        self.chips.len()
    }
    /// How clearly the next block shows. The one just placed should be seen for a moment,
    /// and turning away brings the preview back at once.
    pub fn strength(&self, now: u64, forward: DVec3) -> f64 {
        let rest = if self.resting.is_some() { 0.36 } else { 1.0 };
        let swing = self.swing(now);
        let Some((_, toward)) = self.swung.filter(|_| swing > 0.0) else { return rest };
        let turned = smoothstep(0.0001, 0.002, 1.0 - toward.dot(forward));
        turned.max(0.1 + (rest - 0.1) * smoothstep(0.08, 0.94, 1.0 - swing))
    }

    /// Chips fly off the face that was struck.
    pub fn shatter(&mut self, look: &Look, aim: &Aim, now: u64) {
        let model = look.model(aim.id);
        let n = aim.normal.as_dvec3();
        let toward = |f: &strata_assets::Face| n.as_vec3().dot(f.normal);
        // The first of equal ones, because grass and the like lie as a second face over dirt.
        let face = model.faces.iter().rev().max_by(|a, b| toward(a).total_cmp(&toward(b)));
        let Some(face) = face.filter(|_| !collision(aim.id).is_empty()) else { return };
        let (u, v) = {
            let u = if aim.normal.y != 0 { DVec3::X } else { DVec3::Y };
            (u, n.cross(u))
        };
        self.count = self.count.wrapping_add(1);
        let mut seed = self.count.wrapping_mul(0x9e37_79b9);
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed >> 8) / 16_777_216.0
        };
        self.chips.drain(..self.chips.len().saturating_sub(EARLIER));
        for i in 0..CHIPS {
            let angle = (i as f64 + random() * 0.65) * std::f64::consts::TAU / CHIPS as f64;
            let outward = u * angle.cos() + v * angle.sin();
            let start = (aim.point + outward * (0.07 + 0.16 * random())).clamp(aim.lo, aim.hi);
            let velocity = outward * (0.65 + 1.35 * random()) + n * (0.35 + 0.75 * random());
            self.chips.push(Chip {
                start,
                velocity: velocity + DVec3::Y * 0.8,
                axis: (outward + 0.5 * n).normalize().as_vec3(),
                uv: Vec2::new((0.12 + 0.76 * random()) as f32, (0.12 + 0.76 * random()) as f32),
                texture: face.texture,
                size: (0.035 + 0.054 * random()) as f32,
                spin: (7.0 + 14.0 * random()) as f32,
                since: now,
                lifetime: 0.19 + 0.11 * random(),
            });
        }
    }
    /// Forget what is over. A chip ends in a block or below the floor.
    pub fn tidy(&mut self, now: u64, floor: Option<i32>, at: Site) {
        if self.swing(now) <= 0.0 {
            self.swung = None;
            self.placed.clear();
        }
        self.chips.retain(|chip| {
            let age = seconds(now - chip.since);
            let place = chip.at(age);
            let cell = place.floor();
            let inside = place - cell;
            let stuck = |s: &strata_core::collision::Solid| {
                inside.cmpge(s.lo.as_dvec3()).all() && inside.cmplt(s.hi.as_dvec3()).all()
            };
            age < chip.lifetime
                && floor.is_none_or(|floor| place.y >= f64::from(floor))
                && !collision(at(cell.as_ivec3())).iter().any(stuck)
        });
    }

    pub fn draw_chips(&self, now: u64, view: &View) -> Option<Loose> {
        let anchor = view.eye.floor();
        let mut vertices = Vec::with_capacity(self.chips.len() * 18);
        for chip in &self.chips {
            let age = seconds(now - chip.since);
            let (place, near) = (chip.at(age), view.depth(chip.at(age)).clamp(0.0, 1.0));
            let size = chip.size * (near * (1.0 - smoothstep(0.53, 1.0, age / chip.lifetime))) as f32;
            let turn = Mat3::from_axis_angle(chip.axis, age as f32 * chip.spin);
            let middle = (place - anchor).as_vec3();
            for (i, side) in DIRS.iter().enumerate() {
                let normal = turn * side.as_vec3();
                if normal.as_dvec3().dot(view.eye - place) <= 0.0 {
                    continue;
                }
                let (a, b) = (turn.col((i / 2 + 1) % 3), turn.col((i / 2 + 2) % 3));
                let light = [0.72 + 0.26 * normal.y - 0.1 * normal.x, 0.7];
                let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
                vertices.extend([0, 1, 2, 2, 3, 0].map(|k: usize| {
                    let (x, y) = corners[k];
                    LooseVertex {
                        position: (middle + (normal + a * x + b * y) * (size * 0.5)).to_array(),
                        uv: (chip.uv + 0.09 * Vec2::new(x, y)).to_array(),
                        light,
                        layer: chip.texture.into(),
                    }
                }));
            }
        }
        let anchor = anchor.as_ivec3();
        (!vertices.is_empty()).then(|| Loose {
            anchor,
            vertices: Arc::new(vertices),
            opacity: 1.0,
            ..Loose::default()
        })
    }
    /// The blocks of the next click, see-through where the crosshair is.
    pub fn draw_preview(
        &mut self,
        look: &Look,
        generation: u64,
        cells: &[(Pos, Id)],
        strength: f64,
        size: DVec2,
    ) -> Option<Loose> {
        let anchor = cells.first()?.0;
        if self.preview.as_ref().is_none_or(|p| p.0 != cells || p.1 != generation) {
            let shown = ghost::cells(cells.iter().copied(), anchor);
            let vertices = Arc::new(ghost::vertices(look, shown));
            let loose = Loose { anchor, vertices, mode: Mode::Playing, ..Loose::default() };
            self.preview = Some((cells.to_vec(), generation, loose));
        }
        let mut loose = self.preview.as_ref()?.2.clone();
        (loose.opacity, loose.reticle) = (0.8 * strength as f32, (size * 0.5).as_vec2());
        Some(loose)
    }
    /// The block in the hand. Walking moves it a few pixels. The view itself never sways.
    pub fn draw_hand(
        &mut self,
        look: &Look,
        generation: u64,
        id: Id,
        size: DVec2,
        now: u64,
        walker: &Walker,
        still: bool,
    ) -> Option<Loose> {
        if self.held.as_ref().is_none_or(|h| (h.0, h.1) != (id, generation)) {
            let mut vertices = Vec::new();
            for face in look.item_faces(id) {
                let light = [0.8 + 0.3 * face.normal.dot(strata_render::mesh::SUN), 0.0];
                vertices.extend(ghost::quad(&face, Vec3::splat(-0.5), light, face.texture.into()));
            }
            self.held = Some((id, generation, Arc::new(vertices)));
        }
        let vertices = self.held.as_ref()?.2.clone();
        if vertices.is_empty() {
            return None;
        }
        let swing = self.swing(now);
        let push = ((1.0 - swing) * std::f64::consts::PI).sin() * (0.7 + 0.6 * swing);
        let sway = if still { 0.0 } else { walker.sway };
        Some(Loose {
            vertices,
            opacity: 1.0,
            held: Some(hand(size.as_vec2(), push as f32, sway as f32, walker.stride as f32)),
            ..Loose::default()
        })
    }
}

/// From the block around the origin to the lower right of the picture.
fn hand(view: Vec2, push: f32, sway: f32, stride: f32) -> Mat4 {
    let size = (view.y * 0.187).min(view.x * 0.115);
    let x = 0.88 + 0.35 * push + 0.046 * sway * stride.sin();
    let y = 0.85 + 0.195 * push + 0.035 * sway * (2.0 * stride % TAU).sin();
    // Two units deep on either side, and the near end counts as 1.
    let lens = Mat4::from_cols(
        Vec4::X * (2.0 / view.x),
        Vec4::Y * (2.0 / view.y),
        Vec4::Z * 0.25,
        Vec4::new(-1.0, -1.0, 0.5, 1.0),
    );
    lens * Mat4::from_translation(Vec3::new(view.x - size * x, size * y, 0.0))
        * Mat4::from_scale(Vec3::new(size, size, 1.0))
        * Mat4::from_rotation_z(-0.11 * push)
        * Mat4::from_rotation_x(0.34 + 0.15 * push)
        * Mat4::from_rotation_y(-0.59 + 0.2 * push)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::play::motion::nanoseconds;

    #[test]
    fn the_swing_and_the_preview() {
        let mut e = Effects::default();
        let forward = DVec3::NEG_Z;
        assert_eq!((e.swing(0), e.strength(0, forward)), (0.0, 1.0));
        e.act(nanoseconds(2.0), forward);
        e.resting = Some(DVec3::ZERO);
        assert_eq!(e.swing(nanoseconds(2.0)), 1.0);
        assert!(e.strength(nanoseconds(2.0), forward) < 0.25);
        assert!((e.strength(nanoseconds(2.2), forward) - 0.36).abs() < 1e-9);
        let aside = DVec3::new(0.07, 0.0, -1.0).normalize();
        assert_eq!(e.strength(nanoseconds(2.01), aside), 1.0, "turning away brings it back at once");
        assert!(e.moving(nanoseconds(2.1)) && !e.moving(nanoseconds(2.2)));
    }
    #[test]
    fn the_hand_stays_in_the_picture_and_in_its_depth() {
        for view in [Vec2::new(2400.0, 1300.0), Vec2::new(1225.0, 838.0), Vec2::new(300.0, 1400.0)] {
            for push in [0.0, 0.5, 1.0] {
                let m = hand(view, push, 1.0, 0.7);
                for corner in 0..8 {
                    let c = |i: usize| if corner >> i & 1 == 1 { 0.5 } else { -0.5 };
                    let p = m * Vec4::new(c(0), c(1), c(2), 1.0);
                    assert!((0.0..=1.0).contains(&p.z), "{p}");
                    assert!(p.x > 0.3 && p.y < 0.1, "{p} at the lower right");
                }
            }
        }
    }
}
