//! What a plan would do, ready to be shown. All of this is worked out on another thread.

use crate::gui::dialogs::alternatives::route;
use crate::gui::ghost;
use glam::{DVec3, Vec2};
use std::collections::BTreeSet;
use std::sync::Arc;
use strata_assets::Look;
use strata_assist::plan_file::findings;
use strata_assist::{Plan, Preview, preview, read};
use strata_core::{Area, Id, Pos, Result, Set, World, block, local};
use strata_core::{amount, number};
use strata_edit::{Color, Mark, Outline};
use strata_plan::routes::WalkRoute;
use strata_render::{Loose, Mode};

const ADDED: Color = [0x75, 0xba, 0xff, 255];
const REMOVED: Color = [0xff, 0x64, 0x64, 255];
/// More lines than this cost more than they explain. The tinted blocks show the rest.
const MOST_LINES: usize = 2400;
/// Outlines of more cells would take longer than anybody waits.
const MOST_CELLS: usize = 60_000;
/// A project of up to this many cells is always shown as a whole.
const SMALL: f64 = 4096.0;

pub struct Found {
    pub preview: Preview,
    pub added: i64,
    pub replaced: i64,
    pub removed: i64,
    pub details: i64,
    pub findings: String,
    /// What to look at.
    pub frame: Area,
    /// The changed cells: tinted blocks and their outlines.
    pub loose: Vec<Loose>,
    pub marks: Vec<Mark>,
    /// The way that the last step walked.
    pub route: Vec<Mark>,
}
impl Found {
    pub fn new(world: &World, plan: &Plan, look: &Look) -> Result<Self> {
        let preview = preview(world, plan)?;
        let n = |key: &str| preview.report[key].as_i64().unwrap_or(0);
        let [added, replaced, removed, details] = ["added", "replaced", "removed", "data_only"].map(n);
        let (loose, marks) = changes(&preview, look);
        let route = preview.routes.last().map_or(vec![], route::marks);
        let findings = findings(&preview);
        let frame = frame(world, &preview, details > 0 && details == added + replaced + removed);
        Ok(Self { added, replaced, removed, details, findings, frame, loose, marks, route, preview })
    }
    pub fn total(&self) -> i64 {
        self.added + self.replaced + self.removed
    }
    /// Only the contents of blocks change, such as a sign or a chest.
    pub fn details_only(&self) -> bool {
        self.total() > 0 && self.total() == self.details
    }
    pub fn impact(&self) -> String {
        match self.total() {
            _ if !self.preview.editable => "Inspection only · project unchanged".into(),
            n if self.details_only() => format!("Detail changes in {}", amount(n, "block")),
            _ => format!(
                "{} added   ·   {} replaced   ·   {} removed",
                number(self.added),
                number(self.replaced),
                number(self.removed)
            ),
        }
    }
    /// What the button does.
    pub fn action(&self) -> String {
        match self.total() {
            _ if !self.preview.editable && self.preview.routes.is_empty() => "Done".into(),
            _ if !self.preview.editable => "Show route in editor".into(),
            _ if self.details_only() => "Apply detail changes".into(),
            0 => "Apply change".into(),
            n => format!("Apply {}", amount(n, "block change")),
        }
    }
    /// The first step that can include linked copies, and how many there are.
    pub fn link(&self) -> Option<(usize, usize)> {
        self.preview.linked_copies.iter().copied().enumerate().find(|(_, copies)| *copies > 0)
    }
}

/// The change, or the whole project when that is not much more. A small change is shown with
/// what is around it, and a sign or a chest alone from near by: from afar nothing changes.
fn frame(world: &World, found: &Preview, details: bool) -> Area {
    let mut frame = found.extent;
    if let Some(way) = found.routes.last().and_then(WalkRoute::frame) {
        frame.include(way);
    }
    let all = read::visible_bounds(world).unwrap_or(Area::EMPTY);
    if !frame.valid() {
        frame = world.selection.unwrap_or(all);
    }
    let mut both = frame;
    both.include(all);
    let across = |a: Area| a.size().as_dvec3().length();
    if details {
        return frame;
    }
    if both.valid()
        && (both.volume() <= SMALL.max(10.0 * frame.volume()) || across(both) <= 2.25 * across(frame))
    {
        frame = both;
    } else if frame.valid() {
        frame = frame.grown(2).intersection(both);
    }
    if frame.valid() && frame.size().y == 1 {
        frame.hi.y += 1;
    }
    frame
}

fn changes(found: &Preview, look: &Look) -> (Vec<Loose>, Vec<Mark>) {
    let (mut kept, mut gone) = (Vec::new(), Vec::new());
    for (key, cells) in &found.sections {
        for i in (0..cells.len()).filter(|i| cells.get(*i)) {
            let p = *key * 16 + local(i);
            match found.model.get(p) {
                Id::AIR => gone.push((p, found.baseline.get(p))),
                id => kept.push((p, id)),
            }
        }
    }
    let anchor = if found.extent.valid() { found.extent.lo } else { Pos::ZERO };
    let blue = look.model(block("minecraft:light_blue_concrete")).faces.first().map(|f| f.texture);
    let glass = |cells: &[(Pos, Id)], mode, opacity, tint: Option<i32>| {
        let mut vertices = ghost::vertices(look, ghost::cells(cells.iter().copied(), anchor));
        if let Some(layer) = tint {
            vertices.iter_mut().for_each(|v| v.layer = layer);
        }
        let vertices = Arc::new(vertices);
        Loose { anchor, vertices, mode, opacity, reticle: Vec2::ZERO, through: false, held: None }
    };
    let mut loose = Vec::new();
    if !kept.is_empty() {
        loose.push(glass(&kept, Mode::Placing, 0.6, blue.map(i32::from)));
    }
    if !gone.is_empty() {
        loose.push(glass(&gone, Mode::Removing, 1.0, None));
    }
    let mut marks = Vec::new();
    for (cells, color) in [(kept, ADDED), (gone, REMOVED)] {
        if cells.len() <= MOST_CELLS {
            let edges = edges(cells.into_iter().map(|(p, _)| p));
            marks.extend(edges.into_iter().map(|(a, b)| line(a.as_dvec3(), b.as_dvec3(), color)));
        }
    }
    // The longest lines tell the most.
    marks.sort_by(|a, b| length(b).total_cmp(&length(a)));
    marks.truncate(MOST_LINES);
    (loose, marks)
}
fn line(a: DVec3, b: DVec3, color: Color) -> Mark {
    Mark { outline: Outline::Line(a, b), color, fill: 0.0, opacity: 1.0 }
}
fn length(m: &Mark) -> f64 {
    if let Outline::Line(a, b) = m.outline { a.distance_squared(b) } else { 0.0 }
}
/// The edges of a group of cells, each as one long line, without the seams in flat sides.
fn edges(cells: impl Iterator<Item = Pos>) -> Vec<(Pos, Pos)> {
    let cells: Set = cells.collect();
    let mut lines = Vec::new();
    for axis in 0..3 {
        let (u, v) = (Pos::AXES[(axis + 1) % 3], Pos::AXES[(axis + 2) % 3]);
        // Sorted, so that the pieces of a line follow each other.
        let mut pieces = BTreeSet::new();
        for p in &cells {
            for at in [*p, *p + u, *p + v, *p + u + v] {
                pieces.insert((at[(axis + 1) % 3], at[(axis + 2) % 3], at[axis]));
            }
        }
        let start = |(b, c, a): (i32, i32, i32)| {
            let mut p = Pos::ZERO;
            (p[(axis + 1) % 3], p[(axis + 2) % 3], p[axis]) = (b, c, a);
            p
        };
        let mut last: Option<(Pos, Pos)> = None;
        for piece in pieces {
            let at = start(piece);
            // The four cells around it, one after the other.
            let [a, b, c, d] = [at, at - u, at - u - v, at - v].map(|p| cells.contains(&p));
            let flat = (a == b && c == d) || (a == d && b == c);
            if flat {
                continue;
            }
            match &mut last {
                Some((_, end)) if *end == at => *end += Pos::AXES[axis],
                _ => lines.extend(last.replace((at, at + Pos::AXES[axis]))),
            }
        }
        lines.extend(last);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_have_no_seams() {
        let beam = Area::new(Pos::ZERO, Pos::new(9, 0, 0)).cells();
        assert_eq!(edges(beam).len(), 12, "a beam is one box");
        let slab = Area::new(Pos::ZERO, Pos::new(3, 0, 3)).cells().filter(|p| *p != Pos::new(3, 0, 3));
        assert_eq!(edges(slab).len(), 18, "a slab without one corner");
        // They share one edge, and four pairs of others lie in one line.
        let apart = [Pos::ZERO, Pos::new(1, 0, 1)];
        assert_eq!(edges(apart.into_iter()).len(), 24 - 1 - 4, "cells that only share an edge");
    }
}
