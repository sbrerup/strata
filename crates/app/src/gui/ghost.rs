//! See-through blocks in front of the build, for what a click would do.

use glam::{Vec2, Vec3};
use std::sync::Arc;
use strata_assets::{Face, Look};
use strata_core::{Id, Pos};
use strata_edit::{Ghost, GhostCell};
use strata_render::{Loose, LooseVertex, Mode};

/// Enough for the largest preview without a noticeable wait.
const MOST_VERTICES: usize = 900_000;
/// Pushed out this far, so a preview never flickers inside the block behind it.
const LIFT: f32 = 0.003;
const SUN: Vec3 = strata_render::mesh::SUN;

/// The two triangles of a face, in the order in which its front runs clockwise.
pub fn quad(face: &Face, by: Vec3, light: [f32; 2], layer: i32) -> [LooseVertex; 6] {
    [0, 1, 2, 2, 3, 0].map(|i: usize| LooseVertex {
        position: (face.p[i] + by).to_array(),
        uv: face.uv[i].to_array(),
        light,
        layer,
    })
}
/// The faces of blocks around an anchor. `open` has a bit for each direction without a neighbor.
pub fn vertices(look: &Look, cells: impl IntoIterator<Item = GhostCell>) -> Vec<LooseVertex> {
    let mut out = Vec::new();
    let mut last: Option<(Id, &Arc<strata_assets::Model>)> = None;
    for c in cells {
        if last.as_ref().is_none_or(|(id, _)| *id != c.id) {
            last = Some((c.id, look.model(c.id)));
        }
        let Some((_, model)) = &last else { continue };
        if out.len() + model.faces.len() * 6 > MOST_VERTICES {
            break;
        }
        for face in &model.faces {
            if face.cull.is_some_and(|side| c.open >> side & 1 == 0) {
                continue;
            }
            let light = [0.72 + 0.27 * face.normal.dot(SUN).max(0.0), 0.0];
            out.extend(quad(face, c.at.as_vec3() + face.normal * LIFT, light, face.texture.into()));
        }
    }
    out
}
/// All sides of these cells that no other one of them covers.
pub fn cells(cells: impl IntoIterator<Item = (Pos, Id)>, anchor: Pos) -> Vec<GhostCell> {
    let all: strata_core::Map<Id> = cells.into_iter().collect();
    let mut out: Vec<_> = all
        .iter()
        .map(|(p, id)| {
            let covered = |i: &usize| !all.contains_key(&(*p + strata_core::DIRS[*i]));
            let open = (0..6).filter(covered).fold(0, |bits, i| bits | 1 << i);
            GhostCell { at: *p - anchor, id: *id, open }
        })
        .collect();
    out.sort_unstable_by_key(|c| (c.at.y, c.at.z, c.at.x));
    out
}

/// Keeps the geometry of the current preview until its cells change.
#[derive(Debug, Default)]
pub struct Cache {
    made: Option<(u64, u64)>,
    vertices: Arc<Vec<LooseVertex>>,
}
impl Cache {
    pub fn loose(&mut self, look: &Look, generation: u64, ghost: &Ghost, strength: f64) -> Loose {
        let key = (ghost.version, generation);
        if self.made != Some(key) {
            self.made = Some(key);
            self.vertices = Arc::new(vertices(look, ghost.cells.iter().copied()));
        }
        Loose {
            anchor: ghost.anchor,
            vertices: self.vertices.clone(),
            mode: if ghost.erase { Mode::Removing } else { Mode::Placing },
            opacity: strength as f32,
            reticle: Vec2::ZERO,
            through: ghost.through,
            held: None,
        }
    }
}
