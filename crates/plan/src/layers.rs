//! The layer guide: one level at a time, with a letter for every block state.

mod picture;

pub use picture::layer_png;

use crate::materials::{amount, number};
use rustc_hash::FxHashMap;
use std::collections::BTreeSet;
use strata_core::{Area, Id, Pos, Result, World, coords, fail};

/// Cells on each side of a map.
pub const MAP_LIMIT: i32 = 512;
/// States shown in the key of the dialog.
pub const KEY_LIMIT: usize = 512;
pub const TOO_LARGE: &str = "Use a smaller selection. The map supports up to 512 × 512 cells.";
/// Room around the cells for the axes: left, top, right and bottom.
pub const MARGIN: [i32; 4] = [72, 52, 42, 32];

pub type Rgb = [u8; 3];
pub const BACKGROUND: Rgb = [0x15, 0x19, 0x1f];
pub const GRID: Rgb = [0x23, 0x2a, 0x33];
/// Cells of the layer below.
pub const REFERENCE: Rgb = [0x48, 0x53, 0x63];
/// Letters on cells.
pub const LETTER: Rgb = [0x16, 0x22, 0x2b];

/// The occupied levels of an area, and symbols that stay the same on all of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayerIndex {
    pub levels: Vec<i32>,
    symbols: FxHashMap<Id, usize>,
}
impl LayerIndex {
    pub fn new(w: &World, area: Area) -> Result<Self> {
        let mut levels = BTreeSet::new();
        let mut counts: FxHashMap<Id, i64> = FxHashMap::default();
        let mut last = (None, Id::AIR, 0);
        w.visit(area, |p, id| {
            if last.0 != Some(p.y) && levels.len() <= 8192 {
                levels.insert(p.y);
                last.0 = Some(p.y);
            }
            if last.1 != id {
                *counts.entry(last.1).or_default() += last.2;
                (last.1, last.2) = (id, 0);
            }
            last.2 += 1;
        });
        if levels.len() > 8192 {
            fail!("Choose a region with at most 8,192 occupied levels.");
        }
        *counts.entry(last.1).or_default() += last.2;
        counts.remove(&Id::AIR);
        // States with and without their defaults written out share a letter.
        let mut totals: FxHashMap<Id, i64> = FxHashMap::default();
        counts.into_iter().for_each(|(id, n)| *totals.entry(id.resolved()).or_default() += n);
        // Frequent blocks get the shortest symbols.
        let mut ranked: Vec<_> = totals.into_iter().collect();
        ranked.sort_unstable_by_key(|(id, n)| (-n, id.name()));
        let symbols = ranked.into_iter().enumerate().map(|(i, (id, _))| (id, i)).collect();
        Ok(Self { levels: levels.into_iter().collect(), symbols })
    }
    /// 0 for the most frequent state. See `letters` and `color`.
    pub fn symbol(&self, id: Id) -> usize {
        self.symbols.get(&id.resolved()).copied().unwrap_or(0)
    }
    /// The level to open: the given one if it has blocks, else the lowest.
    pub fn start(&self, y: i32) -> Option<i32> {
        if self.levels.binary_search(&y).is_ok() { Some(y) } else { self.levels.first().copied() }
    }
    /// "2 of 5    ·    18 blocks"
    pub fn heading(&self, sheet: &LayerSheet) -> String {
        let i = self.levels.binary_search(&sheet.area.lo.y).map_or(0, |i| i + 1);
        format!("{i} of {}    ·    {}", self.levels.len(), amount(sheet.count, "block"))
    }
}
/// 0 is A, 25 is Z, 26 is AA.
pub fn letters(mut i: usize) -> String {
    let mut text = Vec::new();
    loop {
        text.push(char::from(b'A' + (i % 26) as u8));
        if i < 26 {
            return text.iter().rev().collect();
        }
        i = i / 26 - 1;
    }
}
pub fn color(symbol: usize) -> Rgb {
    const BASE: [Rgb; 12] = [
        [0x87, 0xd9, 0xbf],
        [0xcc, 0xac, 0x8f],
        [0xac, 0xc7, 0xed],
        [0xff, 0xd8, 0x81],
        [0xdc, 0x9a, 0xab],
        [0xa9, 0xce, 0x80],
        [0xac, 0x9c, 0xe6],
        [0x7a, 0xcb, 0xdc],
        [0xe7, 0x9a, 0x6f],
        [0xc5, 0xd0, 0xda],
        [0xd9, 0xad, 0xcf],
        [0xa5, 0xbb, 0xb2],
    ];
    let (base, group) = (BASE[symbol % 12], symbol / 12);
    if group == 0 {
        return base;
    }
    let hue = (hue(base) + group * 7) % 360;
    let saturation = (65 + group % 3 * 35) as f32 / 255.0;
    // Sixteen bits for each part, of which a picture keeps the upper eight.
    let value = ((170 + group % 4 * 22) * 257) as f32;
    let part = |offset: f32| {
        let k = (offset + hue as f32 / 60.0) % 6.0;
        ((value * (1.0 - saturation * k.min(4.0 - k).clamp(0.0, 1.0))).round() as u32 >> 8) as u8
    };
    [part(5.0), part(3.0), part(1.0)]
}
fn hue(c: Rgb) -> usize {
    let [r, g, b] = c.map(f32::from);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let turn = match high {
        _ if high == low => 0.0,
        _ if high == r => (g - b) / (high - low),
        _ if high == g => 2.0 + (b - r) / (high - low),
        _ => 4.0 + (r - g) / (high - low),
    };
    (turn * 60.0).rem_euclid(360.0) as usize
}
/// Cells that are not highlighted while another state is.
pub fn dimmed(c: Rgb) -> Rgb {
    c.map(|v| (f32::from(v) / 2.9).round() as u8)
}
/// "minecraft:oak_stairs[facing=north,half=top,…]" with every default written out.
pub fn layer_state(id: Id) -> &'static str {
    id.resolved().name()
}
/// Stands on paper in every cell to clear, and what the key says about it.
pub const REMOVE: [&str; 2] = ["strata:remove_block", "Remove existing block"];
/// The same for a table: "oak_stairs[facing=north, half=top, …]".
pub fn layer_label(id: Id) -> String {
    let name = layer_state(id);
    if name == REMOVE[0] {
        return REMOVE[1].into();
    }
    name.strip_prefix("minecraft:").unwrap_or(name).replace(',', ", ")
}
/// Coordinates to write along an axis, as cell offsets. `space` is the room for one in
/// pixels and `cell` the size of a cell.
pub fn axis_labels(lo: i32, size: i32, space: i32, cell: i32) -> impl Iterator<Item = i32> {
    let step = [1, 2, 5, 10, 20, 50, 100].into_iter().find(|n| n * cell >= space).unwrap_or(200);
    (0..size).filter(move |i| if size <= step { *i == 0 } else { (lo + i) % step == 0 })
}
/// The room for a coordinate along X. Along Z it is 15.
pub fn label_space(area: Area) -> i32 {
    let digits = area.lo.x.to_string().len().max(area.hi.x.to_string().len());
    7 * digits as i32 + 5
}

/// One level.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerSheet {
    /// One block high.
    pub area: Area,
    /// Blocks on this level of the chosen area.
    pub count: i64,
    /// The states here with their counts, in the order of their symbols.
    pub types: Vec<(Id, i64)>,
    /// By Z, then X. Empty when the level is empty or too large for a map.
    pub cells: Vec<Id>,
    /// Blocks under the empty cells, when asked for.
    pub below: Vec<Id>,
    /// The chosen area was too large, so the map shows only what this level occupies.
    pub cropped: bool,
}
impl Default for LayerSheet {
    fn default() -> Self {
        Self { area: Area::EMPTY, count: 0, types: vec![], cells: vec![], below: vec![], cropped: false }
    }
}
fn fits(area: Area) -> bool {
    area.valid() && area.size().x <= MAP_LIMIT && area.size().z <= MAP_LIMIT
}
impl LayerSheet {
    pub fn new(w: &World, area: Area, y: i32, index: &LayerIndex) -> Self {
        let mut sheet = Self::default();
        if !area.valid() || !(area.lo.y..=area.hi.y).contains(&y) {
            return sheet;
        }
        sheet.area = area;
        (sheet.area.lo.y, sheet.area.hi.y) = (y, y);
        sheet.cropped = !fits(sheet.area);
        let mut footprint = Area::EMPTY;
        let mut counts: FxHashMap<Id, i64> = FxHashMap::default();
        w.visit(sheet.area, |p, id| {
            footprint.add(p);
            *counts.entry(id).or_default() += 1;
        });
        let mut totals: FxHashMap<Id, i64> = FxHashMap::default();
        counts.into_iter().for_each(|(id, n)| *totals.entry(id.resolved()).or_default() += n);
        sheet.count = totals.values().sum();
        if sheet.count == 0 {
            return sheet;
        }
        if sheet.cropped {
            sheet.area = footprint;
        }
        sheet.types = totals.into_iter().collect();
        sheet.types.sort_unstable_by_key(|(id, _)| (index.symbol(*id), id.name()));
        if fits(sheet.area) {
            let mut cells = vec![Id::AIR; sheet.area.volume() as usize];
            w.visit(sheet.area, |p, id| cells[sheet.area.index(p)] = id.resolved());
            sheet.cells = cells;
        }
        sheet
    }
    /// The block at a cell of the map, with all defaults, or air.
    pub fn at(&self, x: i32, z: i32) -> Id {
        self.read(&self.cells, x, z)
    }
    pub fn below_at(&self, x: i32, z: i32) -> Id {
        self.read(&self.below, x, z)
    }
    fn read(&self, cells: &[Id], x: i32, z: i32) -> Id {
        let p = Pos::new(x, self.area.lo.y, z);
        if self.area.has(p) { cells.get(self.area.index(p)).copied().unwrap_or(Id::AIR) } else { Id::AIR }
    }
    /// Show what is exactly one block down, also when that level is empty.
    pub fn show_below(&mut self, w: &World, visible: bool) {
        self.below = Vec::new();
        if !visible || self.cells.is_empty() {
            return;
        }
        let area = self.area.moved(-Pos::Y);
        let mut below = vec![Id::AIR; self.cells.len()];
        w.visit(area, |p, id| {
            let i = area.index(p);
            if self.cells[i].is_air() {
                below[i] = id.resolved();
            }
        });
        self.below = below;
    }
    /// Pixels for a cell so that the whole map fits a view.
    pub fn fit(&self, width: i32, height: i32) -> i32 {
        if self.cells.is_empty() {
            return 1;
        }
        let size = self.area.size();
        let [left, top, right, bottom] = MARGIN;
        ((width - left - right) / size.x).min((height - top - bottom) / size.z).clamp(1, 48)
    }
    pub fn tooltip(&self, x: i32, z: i32) -> Option<String> {
        let p = Pos::new(x, self.area.lo.y, z);
        let line = |p, id| format!("{}\n{}", coords(p, ", "), layer_state(id));
        match (self.at(x, z), self.below_at(x, z)) {
            (Id::AIR, Id::AIR) => None,
            (Id::AIR, id) => Some(format!("Below  ·  {}", line(p - Pos::Y, id))),
            (id, _) => Some(line(p, id)),
        }
    }
    /// The line under the map. `focus` is the highlighted state.
    pub fn note(&self, focus: Option<Id>) -> String {
        if self.count == 0 {
            return "No blocks in this area".into();
        }
        if self.cells.is_empty() {
            return TOO_LARGE.into();
        }
        let hint = match focus {
            _ if self.types.len() > KEY_LIMIT => {
                "Showing the first 512 states. Select a smaller area for the full key.".into()
            }
            Some(id) => format!("{}    ·    Click an empty cell to clear.", layer_state(id)),
            None => format!(
                "{}Click a cell or key to highlight its state. Hover for coordinates. Zoom in for labels.",
                if self.cropped { "Layer bounds only. " } else { "" }
            ),
        };
        let Area { lo, hi } = self.area;
        format!("X  {} to {}    ·    Z  {} to {}   {hint}", lo.x, hi.x, lo.z, hi.z)
    }
    /// The rows of the key: symbol, state and count.
    pub fn key(&self, index: &LayerIndex) -> Vec<(String, String, String)> {
        let row = |(id, n): &(Id, i64)| (letters(index.symbol(*id)), layer_label(*id), number(*n));
        self.types.iter().take(KEY_LIMIT).map(row).collect()
    }
    pub fn file_name(&self) -> String {
        format!("layer-Y{}.png", self.area.lo.y)
    }
}
