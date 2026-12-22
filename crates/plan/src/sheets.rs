//! Printed instructions: one level of one phase on each page, then the furnishings.
//! Text stays text, so a sheet can be searched.

use crate::layers::layer_label;
use crate::manifest::Furnishing;
use crate::phases::{Audit, Phase, Phases, assign, revision_label};
use damascene_fonts_inter::INTER_VARIABLE;
use krilla::color::rgb;
use krilla::geom::{Path, PathBuilder, Point, Rect, Transform};
use krilla::metadata::Metadata;
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph, Tag as Axis};
use krilla::{Data, Document};
use rustc_hash::FxHashMap;
use skrifa::instance::{Location, Size};
use skrifa::{FontRef, MetadataProvider};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use strata_core::fonts::faces;
use strata_core::{Area, Error, Id, Pos, Result, World, amount, coords, fail};

const MAX_SHEETS: usize = 8192;
/// Cells on one page, east and south.
const GRID: Pos = Pos::new(32, 1, 24);
/// A page is drawn 1440 by 1000 and stretched to A4 landscape within 9 mm margins.
const PAGE: (f32, f32) = (1440.0, 1000.0);
const POINTS_PER_MM: f32 = 72.0 / 25.4;
const PAPER: (f32, f32) = (297.0 * POINTS_PER_MM, 210.0 * POINTS_PER_MM);
const MARGIN: f32 = 9.0 * POINTS_PER_MM;

type Color = (u8, u8, u8);
const INK: Color = (0x16, 0x27, 0x2f);
const MUTED: Color = (0x47, 0x63, 0x72);
const ACCENT: Color = (0x14, 0x68, 0x5e);
const LIGHT: Color = (0xb7, 0xc8, 0xce);

#[derive(Clone, Debug)]
pub struct Sheets {
    /// The whole PDF file.
    pub bytes: Vec<u8>,
    pub pages: usize,
}

struct Face {
    pdf: Font,
    shapes: FontRef<'static>,
    location: Location,
    /// Of one em.
    ascent: f32,
    line: f32,
    glyphs: RefCell<FxHashMap<char, Option<(GlyphId, f32)>>>,
}
impl Face {
    fn new(bytes: &'static [u8], index: u32, weight: Option<f32>) -> Option<Self> {
        let shapes = FontRef::from_index(bytes, index).ok()?;
        let axes: Vec<_> = weight.iter().map(|w| (Axis::new(b"wght"), *w)).collect();
        let location = shapes.axes().location(weight.map(|w| ("wght", w)));
        let metrics = shapes.metrics(Size::new(1.0), &location);
        Some(Self {
            pdf: Font::new_variable(Data::from(bytes), index, &axes)?,
            ascent: metrics.ascent,
            line: metrics.ascent - metrics.descent + metrics.leading,
            shapes,
            location,
            glyphs: RefCell::default(),
        })
    }
    fn glyph(&self, c: char) -> Option<(GlyphId, f32)> {
        *self.glyphs.borrow_mut().entry(c).or_insert_with(|| {
            let id = self.shapes.charmap().map(c)?;
            let width = self.shapes.glyph_metrics(Size::new(1.0), &self.location).advance_width(id)?;
            Some((GlyphId::new(id.to_u32()), width))
        })
    }
}
/// Inter in two weights, and the computer's own fonts for other scripts.
struct Fonts {
    regular: Face,
    bold: Face,
    others: std::cell::OnceCell<Vec<Face>>,
}
#[derive(Clone, Copy, PartialEq)]
struct Style {
    size: f32,
    bold: bool,
}
const fn style(size: u8, bold: bool) -> Style {
    Style { size: size as f32, bold }
}
impl Fonts {
    fn new() -> Result<Self> {
        let face = |weight| Face::new(INTER_VARIABLE, 0, Some(weight));
        let (Some(regular), Some(bold)) = (face(400.0), face(700.0)) else {
            fail!("Could not start the PDF.")
        };
        Ok(Self { regular, bold, others: Default::default() })
    }
    fn face(&self, s: Style) -> &Face {
        if s.bold { &self.bold } else { &self.regular }
    }
    /// Read only when a name holds letters that Inter does not have.
    fn others(&self) -> &[Face] {
        self.others.get_or_init(|| faces().filter_map(|f| Face::new(f.data, f.index, None)).collect())
    }
    /// The face that has this letter, and its glyph.
    fn find(&self, c: char, s: Style) -> (&Face, GlyphId, f32) {
        // A line break or tab inside a name takes the room of a space.
        let c = if c.is_control() { ' ' } else { c };
        let own = self.face(s);
        if let Some((id, width)) = own.glyph(c) {
            return (own, id, width);
        }
        let other = self.others().iter().find_map(|f| f.glyph(c).map(|(id, width)| (f, id, width)));
        other.unwrap_or((own, GlyphId::new(0), 0.6))
    }
    fn width(&self, text: &str, s: Style) -> f32 {
        text.chars().map(|c| self.find(c, s).2 * s.size).sum()
    }
    fn elide(&self, text: &str, s: Style, width: f32) -> String {
        if self.width(text, s) <= width {
            return text.to_owned();
        }
        let mut room = width - self.width("…", s);
        let fits = |c: &char| {
            room -= self.find(*c, s).2 * s.size;
            room >= 0.0
        };
        let kept: String = text.chars().take_while(fits).collect();
        format!("{}…", kept.trim_end())
    }
    /// Lines that fit the width, broken after a space where there is one.
    fn wrap(&self, text: &str, s: Style, width: f32) -> Vec<Range<usize>> {
        let mut lines = Vec::new();
        let (mut start, mut space, mut used) = (0, None, 0.0);
        for (i, c) in text.char_indices() {
            let end = i + c.len_utf8();
            if c == '\n' {
                lines.push(start..i);
                (start, space, used) = (end, None, 0.0);
                continue;
            }
            used += self.find(c, s).2 * s.size;
            if c == ' ' {
                space = Some(end); // It may hang over the edge.
            } else if used > width && i > start {
                let next = space.unwrap_or(i);
                lines.push(start..next);
                (start, space) = (next, None);
                used = self.width(&text[start..end], s);
            }
        }
        lines.push(start..text.len());
        lines
    }
    fn height(&self, text: &str, s: Style, width: f32) -> f32 {
        self.wrap(text, s, width).len() as f32 * self.line(s)
    }
    fn line(&self, s: Style) -> f32 {
        self.face(s).line * s.size
    }
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}
fn fill(color: Color) -> Option<Fill> {
    Some(Fill { paint: rgb::Color::new(color.0, color.1, color.2).into(), ..Fill::default() })
}
fn path(build: impl FnOnce(&mut PathBuilder)) -> Option<Path> {
    let mut b = PathBuilder::new();
    build(&mut b);
    b.finish()
}
struct Canvas<'a, 'b> {
    surface: &'a mut Surface<'b>,
    fonts: &'a Fonts,
}
impl Canvas<'_, '_> {
    fn text(&mut self, x: f32, baseline: f32, text: &str, s: Style, color: Color) {
        self.surface.set_stroke(None);
        self.surface.set_fill(fill(color));
        let (mut pen, mut from) = (x, x);
        let mut run: Vec<KrillaGlyph> = Vec::new();
        let mut face: Option<&Face> = None;
        for (i, c) in text.char_indices() {
            let (needed, id, width) = self.fonts.find(c, s);
            if let Some(current) = face.filter(|f| !std::ptr::eq(*f, needed)) {
                let at = Point::from_xy(from, baseline);
                self.surface.draw_glyphs(at, &run, current.pdf.clone(), text, s.size, false);
                run.clear();
                from = pen;
            }
            face = Some(needed);
            run.push(KrillaGlyph::new(id, width, 0.0, 0.0, 0.0, i..i + c.len_utf8(), None));
            pen += width * s.size;
        }
        if let Some(face) = face {
            let at = Point::from_xy(from, baseline);
            self.surface.draw_glyphs(at, &run, face.pdf.clone(), text, s.size, false);
        }
    }
    /// One line in the middle of a box.
    fn label(&mut self, at: [f32; 4], align: Align, text: &str, s: Style, color: Color) {
        let [x, y, w, h] = at;
        let shift = match align {
            Align::Left => 0.0,
            Align::Center => (w - self.fonts.width(text, s)) / 2.0,
            Align::Right => w - self.fonts.width(text, s),
        };
        let baseline = y + (h - self.fonts.line(s)) / 2.0 + self.fonts.face(s).ascent * s.size;
        self.text(x + shift, baseline, text, s, color);
    }
    fn title(&mut self, at: [f32; 4], text: &str, size: u8, color: Color) {
        let s = style(size, true);
        let text = self.fonts.elide(text, s, at[2]);
        self.label(at, Align::Left, &text, s, color);
    }
    /// Lines below each other from the top of a box.
    fn paragraph(&mut self, x: f32, y: f32, width: f32, text: &str, s: Style, color: Color) {
        let top = y + self.fonts.face(s).ascent * s.size;
        for (i, line) in self.fonts.wrap(text, s, width).into_iter().enumerate() {
            self.text(x, top + i as f32 * self.fonts.line(s), &text[line], s, color);
        }
    }
    fn block(&mut self, at: [f32; 4], color: Color) {
        self.surface.set_stroke(None);
        self.surface.set_fill(fill(color));
        let rect = Rect::from_xywh(at[0], at[1], at[2], at[3]);
        if let Some(p) = rect.and_then(|r| path(|b| b.push_rect(r))) {
            self.surface.draw_path(&p);
        }
    }
    fn rule(&mut self, from: (f32, f32), to: (f32, f32), color: Color, width: f32) {
        self.surface.set_fill(None);
        let paint = rgb::Color::new(color.0, color.1, color.2).into();
        self.surface.set_stroke(Some(Stroke { paint, width, ..Stroke::default() }));
        let line = path(|b| {
            b.move_to(from.0, from.1);
            b.line_to(to.0, to.1);
        });
        if let Some(p) = line {
            self.surface.draw_path(&p);
        }
    }
}

/// Letters for states over the whole project, the most frequent first.
struct Legend(FxHashMap<Id, usize>);
impl Legend {
    fn new(w: &World) -> Self {
        let mut counts: BTreeMap<Id, i64> = BTreeMap::new();
        for (_, id) in w.chunks.values().flat_map(|c| c.blocks()) {
            *counts.entry(id).or_default() += 1;
        }
        // States with and without their defaults written out share a letter.
        let mut full: BTreeMap<&str, (Id, i64)> = BTreeMap::new();
        for (id, n) in counts {
            full.entry(id.resolved().name()).or_insert((id.resolved(), 0)).1 += n;
        }
        let mut ranked: Vec<_> = full.into_values().collect();
        ranked.sort_by_key(|(_, n)| -n);
        Self(ranked.into_iter().enumerate().map(|(i, (id, _))| (id, i)).collect())
    }
    fn rank(&self, id: Id) -> usize {
        self.0.get(&id).copied().unwrap_or(0)
    }
}
/// 0 is A, 25 is Z, 26 is AA.
fn letters(mut i: usize) -> String {
    let mut text = Vec::new();
    loop {
        text.push(char::from(b'A' + (i % 26) as u8));
        if i < 26 {
            return text.iter().rev().collect();
        }
        i = i / 26 - 1;
    }
}
fn tint(rank: usize) -> Color {
    let hue = (rank * 137 % 360) as f32 / 60.0;
    let (value, saturation) = (247.0, 62.0 / 255.0);
    let part = |offset: f32| {
        let k = (offset + hue) % 6.0;
        (value * (1.0 - saturation * k.min(4.0 - k).clamp(0.0, 1.0))).round() as u8
    };
    (part(5.0), part(3.0), part(1.0))
}

struct Page {
    phase: usize,
    area: Area,
    cells: Vec<(Pos, Id)>,
}
/// Halve a crowded page until every one has a short key.
fn divide(out: &mut Vec<Page>, page: Page, fonts: &Fonts) -> Result {
    if page.cells.is_empty() {
        return Ok(());
    }
    let states: BTreeSet<Id> = page.cells.iter().map(|(_, id)| *id).collect();
    let high: f32 = states.iter().map(|id| key_height(fonts, &layer_label(*id))).sum();
    if states.len() > 1 && (states.len() > 10 || high > KEY_END - KEY_TOP) {
        let size = page.area.size();
        let axis = if size.x >= size.z { 0 } else { 2 };
        let (mut left, mut right) = (page.area, page.area);
        right.lo[axis] += size[axis] / 2;
        left.hi[axis] = right.lo[axis] - 1;
        let (a, b) = page.cells.into_iter().partition(|(p, _)| left.has(*p));
        divide(out, Page { phase: page.phase, area: left, cells: a }, fonts)?;
        return divide(out, Page { phase: page.phase, area: right, cells: b }, fonts);
    }
    if out.len() >= MAX_SHEETS {
        fail!("The plan exceeds 8,192 sheets. Divide it into smaller projects.");
    }
    out.push(page);
    Ok(())
}

const LEFT: f32 = 109.0;
const TOP: f32 = 220.0;
const STEP: f32 = 27.0;
const SIDE: f32 = 1002.0;
const KEY_TOP: f32 = 146.0;
const KEY_END: f32 = 932.0;
const KEY_WIDTH: f32 = 296.0;
const KEY: Style = style(15, false);

/// The room that a state takes in the key of a sheet.
fn key_height(fonts: &Fonts, label: &str) -> f32 {
    (fonts.height(label, KEY, KEY_WIDTH) + 15.0).max(40.0)
}

fn block_sheet(
    c: &mut Canvas,
    title: &str,
    phase: &Phase,
    page: &Page,
    legend: &Legend,
    count: &str,
) -> Result {
    let (b, size) = (page.area, page.area.size());
    c.title([18.0, 8.0, 1140.0, 28.0], title, 16, ACCENT);
    c.title([1170.0, 8.0, 250.0, 28.0], count, 18, ACCENT);
    c.title([18.0, 42.0, 970.0, 38.0], &format!("{}    ·    {}", page.phase + 1, phase.name), 28, INK);
    c.title([SIDE, 42.0, 423.0, 38.0], &phase.crew, 23, INK);
    let extent = format!(
        "Y = {}       X  {} to {}       Z  {} to {}       {}",
        b.lo.y,
        b.lo.x,
        b.hi.x,
        b.lo.z,
        b.hi.z,
        amount(page.cells.len() as i64, "block")
    );
    c.title([18.0, 86.0, 965.0, 29.0], &extent, 18, MUTED);
    c.title([SIDE, 86.0, 423.0, 29.0], "State and quantity", 18, MUTED);
    c.rule((18.0, 122.0), (1422.0, 122.0), ACCENT, 2.0);

    let mut key: BTreeMap<usize, (Id, usize)> = BTreeMap::new();
    for (p, id) in &page.cells {
        let rank = legend.rank(*id);
        key.entry(rank).or_insert((*id, 0)).1 += 1;
        let at = [LEFT + (p.x - b.lo.x) as f32 * STEP, TOP + (p.z - b.lo.z) as f32 * STEP, STEP, STEP];
        c.block(at, tint(rank));
        let code = letters(rank);
        let size = [14, 14, 14, 11].get(code.len()).copied().unwrap_or(9);
        c.label(at, Align::Center, &code, style(size, true), INK);
    }
    let (width, height) = (size.x as f32 * STEP, size.z as f32 * STEP);
    for axis in [0, 2] {
        for i in 0..=size[axis] {
            let value = b.lo[axis] + i;
            let edge = i == 0 || i == size[axis];
            let offset = i as f32 * STEP;
            let (x, y) = if axis == 0 { (LEFT + offset, TOP) } else { (LEFT, TOP + offset) };
            let to = if axis == 0 { (x, y + height) } else { (x + width, y) };
            let major = value % 5 == 0 || edge;
            c.rule((x, y), to, if major { MUTED } else { LIGHT }, if major { 1.4 } else { 0.65 });
            if i == size[axis] {
                continue;
            }
            let (text, s) = (value.to_string(), style(14, false));
            if axis == 0 {
                // A quarter turn, reading upward from the grid.
                c.surface.push_transform(&Transform::from_row(0.0, -1.0, 1.0, 0.0, x, y));
                c.label([5.0, 0.0, 90.0, STEP], Align::Left, &text, s, INK);
                c.surface.pop();
            } else {
                c.label([x - 99.0, y, 92.0, STEP], Align::Right, &text, s, INK);
            }
        }
    }
    let mut y = KEY_TOP;
    for (rank, (id, count)) in key {
        let text = layer_label(id);
        let chip = [SIDE, y, 55.0, 26.0];
        c.block(chip, tint(rank));
        c.label(chip, Align::Center, &letters(rank), style(14, true), INK);
        c.label([1372.0, y, 48.0, 26.0], Align::Right, &count.to_string(), style(14, true), INK);
        let next = y + key_height(c.fonts, &text);
        if next > KEY_END {
            fail!("A block-state label exceeds the printable key. Shorten custom state names.");
        }
        c.paragraph(SIDE + 66.0, y + 3.0, KEY_WIDTH, &text, KEY, INK);
        y = next;
    }
    c.rule((18.0, 934.0), (1422.0, 934.0), ACCENT, 2.0);
    let legend =
        "North is up    ·    X increases right    ·    Z increases down    ·    One block per square";
    c.title([18.0, 943.0, 940.0, 34.0], legend, 16, INK);
    c.title([SIDE, 943.0, 425.0, 34.0], "Leave blank cells unchanged.", 16, INK);
    Ok(())
}

struct TaskPage<'a> {
    phase: usize,
    rows: Vec<(&'a Furnishing, f32)>,
}
const BODY: Style = style(17, false);

fn task_pages<'a>(audit: &'a Audit, fonts: &Fonts) -> Result<Vec<TaskPage<'a>>> {
    let mut phases: BTreeMap<usize, Vec<&Furnishing>> = BTreeMap::new();
    for t in &audit.tasks {
        phases.entry(t.phase.unwrap_or(0)).or_default().push(t);
    }
    let mut out: Vec<TaskPage> = Vec::new();
    for (phase, tasks) in phases {
        let mut room = 0.0;
        for t in tasks {
            let label = fonts.height(&t.label(), BODY, 415.0);
            let height = 22.0 + label.max(fonts.height(&t.instruction, BODY, 725.0)).max(36.0);
            if height > 800.0 {
                fail!("A furnishing instruction exceeds one page. Use the crew CSV for the complete text.");
            }
            if height > room {
                if out.len() >= MAX_SHEETS {
                    fail!("Too many furnishing pages. Divide the project into smaller sections.");
                }
                out.push(TaskPage { phase, rows: Vec::new() });
                room = 800.0;
            }
            if let Some(page) = out.last_mut() {
                page.rows.push((t, height));
            }
            room -= height;
        }
    }
    Ok(out)
}
fn task_sheet(c: &mut Canvas, revision: &str, phase: &Phase, page: &TaskPage, count: &str) {
    let heading = style(22, true);
    c.text(20.0, 36.0, "FURNISHINGS", heading, ACCENT);
    c.text(1170.0, 36.0, count, heading, ACCENT);
    let name = c.fonts.elide(&format!("{}    ·    {}", phase.name, phase.crew), heading, 1390.0);
    c.text(20.0, 78.0, &name, heading, INK);
    for (x, title) in [(20.0, "X, Y, Z"), (240.0, "Task and quantity"), (685.0, "Instructions")] {
        c.text(x, 122.0, title, BODY, INK);
    }
    let mut y = 140.0;
    for (t, height) in &page.rows {
        c.rule((18.0, y), (1422.0, y), ACCENT, 1.0);
        c.paragraph(20.0, y + 10.0, 200.0, &coords(t.at, ", "), BODY, INK);
        c.paragraph(240.0, y + 10.0, 415.0, &t.label(), BODY, INK);
        c.paragraph(685.0, y + 10.0, 725.0, &t.instruction, BODY, INK);
        y += height;
    }
    let revision = c.fonts.elide(revision, BODY, 1390.0);
    c.text(20.0, 975.0, &revision, BODY, ACCENT);
}

/// `sheets.pdf` for a plan whose work is all handed out.
pub fn print_phases(w: &World, plan: &Phases) -> Result<Sheets> {
    // One grid for all phases and levels, so their sheets line up. Empty tiles cost no page.
    let bounds = w.bounds();
    let mut tiles: BTreeMap<(usize, i32, i32, i32), Page> = BTreeMap::new();
    let audit = assign(w, plan, revision_label(w)?, |phase, p, id| {
        let tile = (p - bounds.lo) / GRID;
        let place = (phase, p.y, tile.z, tile.x);
        if !tiles.contains_key(&place) && tiles.len() >= MAX_SHEETS {
            fail!("The plan exceeds 8,192 sheets. Divide it into smaller projects.");
        }
        let page = tiles.entry(place).or_insert_with(|| {
            let lo = Pos::new(bounds.lo.x + tile.x * GRID.x, p.y, bounds.lo.z + tile.z * GRID.z);
            Page { phase, area: Area { lo, hi: bounds.hi.min(lo + GRID - 1) }, cells: Vec::new() }
        });
        page.cells.push((p, id.resolved()));
        Ok(())
    })?;
    if !audit.ready() || (tiles.is_empty() && audit.tasks.is_empty()) {
        fail!("Assign each block and furnishing task once before exporting sheets.");
    }
    let fonts = Fonts::new()?;
    let mut blocks = Vec::new();
    tiles.into_values().try_for_each(|page| divide(&mut blocks, page, &fonts))?;
    let tasks = task_pages(&audit, &fonts)?;
    let legend = Legend::new(w);
    let title = format!("{}    ·    {}", audit.revision, w.title);
    let pages = blocks.len() + tasks.len();

    let mut pdf = Document::new();
    pdf.set_metadata(Metadata::new().title(w.title.clone()).creator("Strata".into()));
    let mut draw = |sheet: usize, paint: &mut dyn FnMut(&mut Canvas, &str) -> Result| {
        let Some(paper) = PageSettings::from_wh(PAPER.0, PAPER.1) else { fail!("Could not start the PDF.") };
        let mut page = pdf.start_page_with(paper);
        let mut surface = page.surface();
        let scale = |paper: f32, page: f32| (paper - 2.0 * MARGIN) / page;
        let (x, y) = (scale(PAPER.0, PAGE.0), scale(PAPER.1, PAGE.1));
        surface.push_transform(&Transform::from_row(x, 0.0, 0.0, y, MARGIN, MARGIN));
        let count = format!("SHEET   {} / {pages}", sheet + 1);
        let result = paint(&mut Canvas { surface: &mut surface, fonts: &fonts }, &count);
        surface.pop();
        surface.finish();
        page.finish();
        result
    };
    for (i, page) in blocks.iter().enumerate() {
        draw(i, &mut |c, count| block_sheet(c, &title, &plan.rows[page.phase], page, &legend, count))?;
    }
    for (i, page) in tasks.iter().enumerate() {
        draw(blocks.len() + i, &mut |c, count| {
            task_sheet(c, &audit.revision, &plan.rows[page.phase], page, count);
            Ok(())
        })?;
    }
    let bytes = pdf.finish().map_err(|_| Error::new("Could not complete the PDF."))?;
    Ok(Sheets { bytes, pages })
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::{Tag, block};

    #[test]
    fn letters_and_tints() {
        assert_eq!([0, 25, 26, 701, 702].map(letters), ["A", "Z", "AA", "ZZ", "AAA"]);
        assert_eq!(tint(0), (247, 187, 187));
        assert_eq!(tint(3), (247, 238, 187)); // Hue 51 of 360.
    }
    #[test]
    fn text_fits_its_box() {
        let fonts = Fonts::new().unwrap();
        let s = style(15, false);
        let text = "oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false] on a wall\nnext";
        let lines: Vec<_> = fonts.wrap(text, s, 200.0).into_iter().map(|r| &text[r]).collect();
        assert!(lines.len() > 3 && lines.iter().all(|l| fonts.width(l.trim_end(), s) <= 200.0));
        assert_eq!(lines.concat(), text.replace('\n', ""));
        assert_eq!(*lines.last().unwrap(), "next");
        let short = fonts.elide(text, s, 120.0);
        assert!(short.ends_with('…') && fonts.width(&short, s) <= 120.0);
        assert_eq!(fonts.elide("oak", s, 120.0), "oak");
    }
    #[test]
    fn a_long_span_and_its_furnishings() {
        let mut span = World { title: "North crossing".into(), ..World::default() };
        for x in -128..128 {
            span.put(Pos::new(x, 65, -3), block("stone")).unwrap();
        }
        let plan = Phases::split(span.bounds(), 0).unwrap();
        let sheets = print_phases(&span, &plan).unwrap();
        assert_eq!(sheets.pages, 8);
        assert!(sheets.bytes.starts_with(b"%PDF") && sheets.bytes.ends_with(b"%%EOF"));
        let again = print_phases(&span, &plan).unwrap();
        assert!(again.bytes == sheets.bytes, "the same plan prints the same file");

        let refused = print_phases(&span, &Phases::default()).unwrap_err().0;
        assert_eq!(refused, "Assign each block and furnishing task once before exporting sheets.");
        assert!(print_phases(&World::default(), &Phases::default()).is_err());

        let mut stand = Tag::map([("id", "minecraft:armor_stand".into())]);
        stand.set("Pos", Tag::list([0.5, 66.0, -2.5].map(Tag::Double).to_vec()));
        span.entities_mut().push(stand);
        let mut plan = plan;
        plan.assign_remaining();
        assert_eq!(print_phases(&span, &plan).unwrap().pages, 9);
    }
    #[test]
    fn crowded_pages_are_halved() {
        let mut w = World::default();
        for (x, name) in strata_core::block::registry().keys().filter(|n| n.ends_with("_wool")).enumerate() {
            w.put(Pos::new(x as i32, 0, 0), block(name)).unwrap();
        }
        let plan = Phases { rows: vec![Phase::new("All", "Crew", Vec::new())], prioritize: false };
        assert_eq!((w.count, print_phases(&w, &plan).unwrap().pages), (16, 2));
        // Ten shelves with long states fill more than one key.
        let mut w = World::default();
        for x in 0..10 {
            let books =
                format!("chiseled_bookshelf[slot_{}_occupied=true,slot_{}_occupied=true]", x % 6, x % 5);
            let facing = ["north", "east"][x / 5];
            w.put(Pos::new(x as i32, 0, 0), block(&books).with("facing", facing)).unwrap();
        }
        assert_eq!((w.count, print_phases(&w, &plan).unwrap().pages), (10, 2));
    }
}
