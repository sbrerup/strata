//! Several angles on one picture, next to the project before a draft when wanted.

use crate::draw::{Ink, blank, caption, dab};
use crate::furnish::Furnisher;
use crate::render::{BACKGROUND, Pick, Rendering, View, pick, render};
use std::collections::BTreeMap;
use strata_core::objects::delivery_bounds;
use strata_core::{Area, Pos, Result, World, fail, survey::survey};

const LABEL: Ink = [0xbd, 0xcb, 0xd9];
const DRAFT: Ink = [0x7c, 0xda, 0xbe];
const LINE: Ink = [0x36, 0x40, 0x4d];

/// What to show. One view fills a picture of 840 by 640 pixels. More views share the
/// sheet in two columns of 525 by 400.
pub struct Sheet<'a> {
    pub world: &'a World,
    /// Shown on the left of each view when comparing, with `world` as the draft.
    pub before: Option<&'a World>,
    pub area: Area,
    pub views: &'a [View],
}
/// One pixel of a sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetPick {
    pub view: View,
    /// On the left of a comparison.
    pub before: bool,
    pub pick: Pick,
}
impl<'a> Sheet<'a> {
    /// The views when none are asked for.
    pub fn usual_views(comparing: bool) -> &'static [View] {
        if comparing { &[View::Turn(0), View::Turn(2)] } else { &[View::Turn(0)] }
    }
    /// Every panel in reading order: its view, whether it shows the project before, and it.
    fn panels(&self) -> Vec<(View, bool, &'a World)> {
        let both = |v: &View| {
            let before = self.before.map(|w| (*v, true, w));
            before.into_iter().chain([(*v, false, self.world)])
        };
        self.views.iter().flat_map(both).collect()
    }
    pub fn columns(&self) -> u32 {
        if self.before.is_some() || self.views.len() > 1 { 2 } else { 1 }
    }
    fn tile(&self) -> (u32, u32) {
        if self.columns() == 1 { (840, 640) } else { (525, 400) }
    }
    /// Width and height of the whole sheet.
    pub fn size(&self) -> (u32, u32) {
        let ((w, h), columns) = (self.tile(), self.columns());
        (w * columns, h * (self.panels().len() as u32).div_ceil(columns))
    }
    pub fn render(&self, f: &Furnisher) -> Result<Rendering> {
        let ((w, h), (width, height), columns) = (self.tile(), self.size(), self.columns());
        if self.views.is_empty() {
            fail!("Unable to render this area.");
        }
        let [r, g, b] = BACKGROUND;
        let mut picture = blank(width as usize, height as usize, [r, g, b, 255]);
        let mut warnings = Vec::new();
        for (i, (view, before, world)) in self.panels().into_iter().enumerate() {
            let panel = render(f, world, self.area, view, (w, h))?;
            note(&mut warnings, panel.warnings);
            let (column, row) = (i as u32 % columns, i as u32 / columns);
            let (x, y) = (column * w, row * h);
            for (line, from) in panel.picture.rgba.chunks_exact(w as usize * 4).enumerate() {
                let at = ((y as usize + line) * width as usize + x as usize) * 4;
                picture.rgba[at..at + from.len()].copy_from_slice(from);
            }
            if columns == 1 {
                continue;
            }
            let (x, y) = (x as i32, y as i32);
            let (prefix, ink) = match (self.before, before) {
                (None, _) => ("", LABEL),
                (_, true) => ("Original  ·  ", LABEL),
                (_, false) => ("Draft  ·  ", DRAFT),
            };
            caption(&mut picture, x + 14, y + 22, &format!("{prefix}{}", view.caption()), 13.0, 600.0, ink);
            if column > 0 {
                (0..h as i32).for_each(|d| dab(&mut picture, x, y + d, LINE, 255));
            }
            if row > 0 {
                (0..w as i32).for_each(|d| dab(&mut picture, x + d, y, LINE, 255));
            }
        }
        Ok(Rendering { picture, warnings })
    }
    /// What pixels of the whole sheet show, in the order given.
    pub fn pick(&self, f: &Furnisher, pixels: &[[u32; 2]]) -> Result<(Vec<SheetPick>, Vec<&'static str>)> {
        let ((w, h), columns, panels) = (self.tile(), self.columns(), self.panels());
        let mut asked: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (i, [x, y]) in pixels.iter().enumerate() {
            let (column, panel) = (x / w, (y / h * columns + x / w) as usize);
            if column >= columns || panel >= panels.len() {
                fail!("pixels[{i}] is outside the rendered views. Use coordinates from the whole PNG.");
            }
            asked.entry(panel).or_default().push(i);
        }
        let nothing = SheetPick { view: View::Turn(0), before: false, pick: Pick::Nothing };
        let (mut out, mut warnings) = (vec![nothing; pixels.len()], Vec::new());
        for (panel, list) in asked {
            let (view, before, world) = panels[panel];
            let inside: Vec<_> = list.iter().map(|i| [pixels[*i][0] % w, pixels[*i][1] % h]).collect();
            let (found, notes) = pick(f, world, self.area, view, (w, h), &inside)?;
            note(&mut warnings, notes);
            for (i, pick) in list.into_iter().zip(found) {
                out[i] = SheetPick { view, before, pick };
            }
        }
        Ok((out, warnings))
    }
}
fn note(to: &mut Vec<&'static str>, new: Vec<&'static str>) {
    for text in new {
        if !to.contains(&text) {
            to.push(text);
        }
    }
}

/// The part of a project to show around a change: all of it when that stays readable,
/// otherwise the change and two cells around it.
pub fn review_frame(w: &World, frame: Area) -> Result<Area> {
    let mut context = delivery_bounds(w);
    if let Some(s) = survey(w)? {
        context.include(s.terrain.bounds());
    }
    if !context.valid() || !frame.valid() {
        return Ok(frame);
    }
    context.include(frame);
    // A mural or sails can span most of a building in a single layer, so compare what
    // is seen as well as the volume.
    let diagonal = |a: Area| a.size().as_dvec3().length();
    let near = context.volume() <= f64::max(4096.0, frame.volume() * 10.0)
        || diagonal(context) <= 2.25 * diagonal(frame);
    if context.volume() <= 500_000.0 && near {
        return Ok(context);
    }
    Ok(frame.grown(2).intersection(context))
}
/// Take away the layers above `y`.
pub fn cut(area: Area, y: i32) -> Result<Area> {
    let hi = Pos::new(area.hi.x, area.hi.y.min(y), area.hi.z);
    let area = Area { lo: area.lo, hi };
    if !area.valid() {
        fail!("cut_y must include at least the lowest layer of the requested area.");
    }
    Ok(area)
}
