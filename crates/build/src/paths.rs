//! Editable paths: a cross-section swept or graded along a line of points. The
//! project remembers what each path placed, so it can be reopened and revised.

use crate::managed::{self, Cell, EditCell, Owned, Scene, Writes, keep_first};
use glam::DVec3;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use strata_core::block::{Transform, transform_state};
use strata_core::connect::supports_face;
use strata_core::meta::{new_uid, point, read_point};
use strata_core::{Area, DIRS, Id, Map, Pos, Result, Set, Survey, Tag, World};
use strata_core::{amount, block, coords, dims, fail, legal, number, reading_order, try_block};

const KEY: &str = "Modeling";
const ENDS: [(&str, &str); 2] = [("StartJoint", "StartAbutment"), ("EndJoint", "EndAbutment")];
const MAX_CELLS: usize = 250_000;
const MAX_WORK: i64 = 12_000_000;
pub const MAX_SIDE: i32 = 63;
pub const MAX_POINTS: usize = 128;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Route {
    #[default]
    Free,
    Road,
    Railway,
    Bridge,
    Tunnel,
    Canal,
    Aqueduct,
}
impl Route {
    pub const ALL: [Self; 7] =
        [Self::Free, Self::Road, Self::Railway, Self::Bridge, Self::Tunnel, Self::Canal, Self::Aqueduct];
    pub fn label(self) -> &'static str {
        ["Free profile", "Road", "Railway", "Bridge", "Tunnel", "Canal", "Aqueduct"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Strip,
    Wall,
    Arch,
    Gable,
    Slice,
    Road,
    Railway,
    Bridge,
    Tunnel,
    Canal,
    Aqueduct,
}
impl Preset {
    pub const ALL: [Self; 11] = [
        Self::Strip,
        Self::Wall,
        Self::Arch,
        Self::Gable,
        Self::Slice,
        Self::Road,
        Self::Railway,
        Self::Bridge,
        Self::Tunnel,
        Self::Canal,
        Self::Aqueduct,
    ];
    pub fn label(self) -> &'static str {
        let route = self.route();
        if route != Route::Free {
            return route.label();
        }
        ["Strip", "Wall", "Arch", "Gable", "Selection slice"][self as usize]
    }
    pub fn route(self) -> Route {
        (self as usize).checked_sub(4).map_or(Route::Free, |i| Route::ALL[i])
    }
}

/// An end that follows another path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joint {
    /// The other path's uid.
    pub path: String,
    /// Which of its points. None is its far end, also after points are added.
    pub point: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub uid: String,
    pub name: String,
    pub points: Vec<Pos>,
    pub width: i32,
    pub height: i32,
    /// Lifts the whole path above its points.
    pub raise: i32,
    /// Fill below a graded path, or the longest pier.
    pub depth: i32,
    /// Cells cleared above a graded path.
    pub cut: i32,
    pub smooth: bool,
    /// Shape terrain along the path instead of sweeping the whole profile.
    pub grade: bool,
    /// Turn directional blocks with the path.
    pub turn: bool,
    /// Stone brick stairs where a road climbs.
    pub stairs: bool,
    pub route: Route,
    pub headroom: i32,
    /// Zero places a pier every eight steps.
    pub bays: i32,
    /// World positions of both ends that stay put while the deck changes.
    pub abutments: Option<[Pos; 2]>,
    pub joints: [Option<Joint>; 2],
    pub fill: Id,
    /// The cross-section seen along +Z, bottom row first.
    pub profile: Vec<Id>,
    /// What the saved version placed.
    pub owned: Arc<Owned>,
}
/// Saved paths by uid.
pub type Paths = BTreeMap<String, Path>;

/// One entry of the list for a path's start or end.
#[derive(Clone, Debug, PartialEq)]
pub struct EndChoice {
    pub label: String,
    /// Where the end moves to. None leaves it where it is.
    pub target: Option<Pos>,
    pub joint: Option<Joint>,
    pub selected: bool,
}

/// The paths of a project.
pub fn saved(w: &World) -> Result<Paths> {
    let records = w.extensions.get(KEY).and_then(Tag::fields);
    records.into_iter().flatten().map(|(uid, t)| Ok((uid.clone(), Path::load(uid, t)?))).collect()
}

impl Path {
    /// A new path from the selection, or from the work plane without one.
    pub fn draft(w: &World, plane: Pos, brush: Id) -> Self {
        let count = w.extensions.get(KEY).and_then(Tag::fields).map_or(0, |f| f.len());
        let start = w.selection.map_or(plane, |s| s.lo);
        let end = w.selection.map(|s| s.hi).filter(|p| p.x != start.x || p.z != start.z);
        let points = vec![start, end.unwrap_or(start + Pos::new(0, 0, 12))];
        Self::new(format!("Path {}", count + 1), points, brush)
    }
    /// A strip five blocks wide.
    pub fn new(name: impl Into<String>, points: Vec<Pos>, brush: Id) -> Self {
        Self {
            uid: new_uid(),
            name: name.into(),
            points,
            width: 5,
            height: 1,
            raise: 0,
            depth: 4,
            cut: 2,
            smooth: false,
            grade: false,
            turn: true,
            stairs: false,
            route: Route::Free,
            headroom: 3,
            bays: 0,
            abutments: None,
            joints: [None, None],
            fill: block("dirt"),
            profile: vec![brush; 5],
            owned: Arc::default(),
        }
    }
    fn valid(&self) -> bool {
        let within = |n: i32, lo, hi| (lo..=hi).contains(&n);
        within(self.width, 1, MAX_SIDE)
            && within(self.height, 1, MAX_SIDE)
            && self.profile.len() == (self.width * self.height) as usize
            && within(self.depth, 0, 64)
            && within(self.cut, 0, 64)
            && within(self.raise, -512, 512)
            && within(self.headroom, 2, 12)
            && within(self.bays, 0, 4096)
            && self.points.len() <= MAX_POINTS
            && self.points.iter().all(|p| legal(*p))
            && self
                .joints
                .iter()
                .flatten()
                .all(|j| !j.path.is_empty() && j.point.is_none_or(|n| n < MAX_POINTS))
    }
    pub fn load(uid: &str, t: &Tag) -> Result<Self> {
        const BAD: &str = "Invalid or newer path record. Its blocks are still editable.";
        if t.int("Version", 0) != 1 {
            fail!("{BAD}");
        }
        let flag = |key| t.int(key, 0) != 0;
        let Some(route) = usize::try_from(t.int("Route", 0)).ok().and_then(|i| Route::ALL.get(i)) else {
            fail!("{BAD}")
        };
        let mut joints = [None, None];
        let mut abutments = None;
        for (i, (joint, abutment)) in ENDS.iter().enumerate() {
            if let Some(j) = t.get(joint) {
                let n = j.int("Point", 0);
                if n < -1 {
                    fail!("{BAD}");
                }
                joints[i] = Some(Joint { path: j.text("Path").into(), point: usize::try_from(n).ok() });
            }
            if t.has(ENDS[0].1) {
                abutments.get_or_insert([Pos::ZERO; 2])[i] = read_point(t.get(abutment))?;
            }
        }
        let mut path = Self {
            uid: uid.into(),
            name: t.text("Name").into(),
            points: t.list_of("Path").iter().map(|p| read_point(Some(p))).collect::<Result<_>>()?,
            width: t.int("Width", 0),
            height: t.int("Height", 0),
            raise: t.int("Raise", 0),
            depth: t.int("Depth", 0),
            cut: t.int("Cut", 0),
            smooth: flag("Smooth"),
            grade: flag("Grade"),
            turn: flag("Follow"),
            stairs: flag("Steps"),
            route: *route,
            headroom: t.int("Clearance", 3),
            bays: t.int("Bays", 0),
            abutments,
            joints,
            fill: match t.text("Fill") {
                "" => block("dirt"),
                name => try_block(name)?,
            },
            profile: Vec::new(),
            owned: Arc::default(),
        };
        let side = 1..=MAX_SIDE;
        if !side.contains(&path.width) || !side.contains(&path.height) {
            fail!("{BAD}");
        }
        let (profile, owned) = managed::restore(t, (path.width * path.height) as usize)?;
        (path.profile, path.owned) = (profile, Arc::new(owned));
        if !path.valid() {
            fail!("{BAD}");
        }
        Ok(path)
    }
    pub fn save(&self) -> Result<Tag> {
        let mut t = Tag::map([
            ("Version", 1.into()),
            ("Name", self.name.as_str().into()),
            ("Width", self.width.into()),
            ("Height", self.height.into()),
            ("Raise", self.raise.into()),
            ("Depth", self.depth.into()),
            ("Cut", self.cut.into()),
            ("Smooth", i32::from(self.smooth).into()),
            ("Grade", i32::from(self.grade).into()),
            ("Follow", i32::from(self.turn).into()),
            ("Route", (self.route as i32).into()),
            ("Clearance", self.headroom.into()),
            ("Fill", self.fill.name().into()),
            ("Path", Tag::list(self.points.iter().map(|p| point(*p)).collect())),
        ]);
        if self.stairs {
            t.set("Steps", 1);
        }
        if self.bays != 0 {
            t.set("Bays", self.bays);
        }
        for (i, (joint, abutment)) in ENDS.iter().enumerate() {
            if let Some(ends) = self.abutments {
                t.set(abutment, point(ends[i]));
            }
            if let Some(j) = &self.joints[i] {
                let n = j.point.map_or(-1, |n| n as i32);
                t.set(joint, Tag::map([("Path", j.path.as_str().into()), ("Point", n.into())]));
            }
        }
        managed::store(&mut t, &self.owned, &self.profile)?;
        Ok(t)
    }

    /// Whether piers, bays and fixed abutments apply.
    pub fn supported(&self) -> bool {
        !self.grade && matches!(self.route, Route::Bridge | Route::Aqueduct)
    }
    /// The path without settings that its route or mode does not use.
    fn normalized(&self) -> Self {
        let mut path = self.clone();
        path.name = self.name.trim().into();
        path.stairs &= path.route == Route::Road;
        if !path.supported() {
            path.bays = 0;
            path.abutments = None;
        }
        path
    }
    /// What the builder should know about the chosen route.
    pub fn route_note(&self) -> &'static str {
        match self.route {
            Route::Free => "",
            Route::Canal | Route::Aqueduct => "Open ends and gaps can spill. Verify water flow in game.",
            Route::Railway => "Rail turns and slopes follow the centerline. Verify junctions in game.",
            Route::Tunnel => "Sweeping a tunnel clears its interior. Headroom checks follow the centerline.",
            Route::Bridge if !self.grade => {
                "Set a bay count for evenly spaced piers between the abutments. Zero uses eight-block spacing."
            }
            _ => "Headroom and steps are checked along the centerline.",
        }
    }
    /// Pin both ends where they are now, or let them follow the deck again.
    pub fn fix_abutments(&mut self, on: bool) {
        let lift = Pos::Y * self.raise;
        self.abutments = match (on, self.abutments, self.points.as_slice()) {
            (true, None, [first, .., last]) => Some([*first + lift, *last + lift]),
            (true, fixed, _) => fixed,
            _ => None,
        };
    }
    /// The preset that the list shows for this path.
    pub fn preset(&self) -> Preset {
        if self.route == Route::Free { Preset::Strip } else { Preset::ALL[self.route as usize + 4] }
    }
    /// Replace the profile. A slice reads the project's selection.
    pub fn use_preset(&mut self, preset: Preset, brush: Id, w: &World) -> Result {
        let (width, height) = match preset {
            Preset::Strip | Preset::Road => (5, 1),
            Preset::Wall => (1, 5),
            Preset::Arch => (9, 7),
            Preset::Gable => (9, 5),
            Preset::Railway => (3, 2),
            Preset::Bridge => (7, 2),
            Preset::Tunnel => (7, 5),
            Preset::Canal | Preset::Aqueduct => (5, 2),
            Preset::Slice => {
                let Some(area) = w.selection else {
                    fail!("Select a cross-section before opening this dialog.")
                };
                let size = area.size();
                let along = if size.x >= size.z { Pos::X } else { Pos::Z };
                let width = size.x.max(size.z);
                if width > MAX_SIDE || size.y > MAX_SIDE || !area.valid() {
                    fail!("Use a selection no wider or taller than 63 cells.");
                }
                let cells = (0..size.y).flat_map(|y| (0..width).map(move |x| (x, y)));
                self.profile = cells.map(|(x, y)| w.get(area.lo + along * x + Pos::Y * y)).collect();
                (self.width, self.height, self.route) = (width, size.y, Route::Free);
                return Ok(());
            }
        };
        let paint = |x: i32, y: i32| {
            let edge = x == 0 || x == width - 1;
            let on = match preset {
                Preset::Arch if edge => y <= 4,
                Preset::Arch => y == (2.0 + f64::from(16 - (x - 4) * (x - 4)).sqrt()).round() as i32,
                Preset::Gable => y == 4 - (x - 4).abs(),
                Preset::Railway if y == 1 => return if x == 1 { block("rail") } else { Id::AIR },
                Preset::Canal | Preset::Aqueduct if y == 1 && !edge => return block("water"),
                Preset::Bridge => y == 0 || edge,
                Preset::Tunnel => y == 0 || edge || y == height - 1,
                _ => true,
            };
            if on { brush } else { Id::AIR }
        };
        self.profile =
            (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| paint(x, y)).collect();
        (self.width, self.height, self.route) = (width, height, preset.route());
        self.grade &= self.route == Route::Free;
        Ok(())
    }
    /// Change the size of the profile and keep the center column in place.
    pub fn resize(&mut self, width: i32, height: i32) {
        let (width, height) = (width.clamp(1, MAX_SIDE), height.clamp(1, MAX_SIDE));
        let old =
            |x: i32, y: i32| self.profile.get((y * self.width + x) as usize).copied().unwrap_or(Id::AIR);
        let shift = (width - 1) / 2 - (self.width - 1) / 2;
        let banks = self.route != Route::Free && self.width >= 3 && width >= 3;
        let cell = |x: i32, y: i32| {
            if y >= self.height {
                return Id::AIR;
            }
            let source = x - shift;
            if banks {
                // The edges stay at the edges, and a single rail stays in the middle.
                return match x {
                    _ if self.route == Route::Railway && y == 1 && x != (width - 1) / 2 => Id::AIR,
                    0 => old(0, y),
                    _ if x == width - 1 => old(self.width - 1, y),
                    _ => old(source.clamp(1, self.width - 2), y),
                };
            }
            if (0..self.width).contains(&source) {
                old(source, y)
            } else if self.height == 1 && height == 1 {
                old(if x < width / 2 { 0 } else { self.width - 1 }, 0)
            } else {
                Id::AIR
            }
        };
        let profile =
            (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| cell(x, y)).collect();
        (self.profile, self.width, self.height) = (profile, width, height);
    }

    fn end(&self, end: usize) -> Option<Pos> {
        if end == 0 { self.points.first() } else { self.points.last() }.copied()
    }
    /// What the start (0) or end (1) can follow. Only "Free" when there is no other path.
    pub fn end_choices(&self, end: usize, saved: &Paths) -> Vec<EndChoice> {
        let side = ["Start", "End"][end];
        let joint = &self.joints[end];
        let free = EndChoice {
            label: format!("{side}  ·  Free"),
            target: None,
            joint: None,
            selected: joint.is_none(),
        };
        let mut choices = vec![free];
        for link in [false, true] {
            for other in saved.values().filter(|p| p.uid != self.uid) {
                for (i, p) in other.points.iter().enumerate() {
                    let at = *p + Pos::Y * other.raise;
                    let point = Some(i).filter(|i| i + 1 < other.points.len());
                    let joint = link.then(|| Joint { path: other.uid.clone(), point });
                    let verb = if link { "Link" } else { "Snap once to" };
                    choices.push(EndChoice {
                        label: format!(
                            "{side}  ·  {verb} {}  ·  {}  ·  {}",
                            other.name,
                            i + 1,
                            coords(at, ", ")
                        ),
                        target: Some(at),
                        selected: link && joint == self.joints[end],
                        joint,
                    });
                }
            }
        }
        if !choices.iter().any(|c| c.selected) {
            choices.push(EndChoice {
                label: format!("{side}  ·  Missing joint"),
                target: None,
                joint: joint.clone(),
                selected: true,
            });
        }
        choices
    }
    pub fn choose_end(&mut self, end: usize, choice: &EndChoice) {
        self.joints[end] = choice.joint.clone();
        let Some(target) = choice.target else { return };
        let p = target - Pos::Y * self.raise;
        match if end == 0 { self.points.first_mut() } else { self.points.last_mut() } {
            Some(point) => *point = p,
            None => self.points.push(p),
        }
    }
}

/// One point on each line as "x, y, z". Commas and spaces both separate.
pub fn parse_points(text: &str) -> Result<Vec<Pos>> {
    let mut points = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let values: Vec<_> =
            line.split(|c: char| c == ',' || c.is_whitespace()).filter(|v| !v.is_empty()).collect();
        let [x, y, z] = values[..] else { fail!("Enter X, Y, Z as whole numbers on each line.") };
        let (Ok(x), Ok(y), Ok(z)) = (x.parse(), y.parse(), z.parse()) else {
            fail!("Path coordinates must be whole numbers.")
        };
        let p = Pos::new(x, y, z);
        if !legal(p) || points.len() >= MAX_POINTS {
            fail!("Use up to 128 points within ±30 million.");
        }
        points.push(p);
    }
    Ok(points)
}
pub fn points_text(points: &[Pos]) -> String {
    points.iter().map(|p| coords(*p, ", ")).collect::<Vec<_>>().join("\n")
}

struct Column {
    distance: f64,
    index: i32,
    y: i32,
    turns: usize,
}
#[derive(Default)]
struct Ribbon {
    /// By X and Z, with Y zero.
    columns: Map<Column>,
    /// Connected cells along the middle of a route, for supports, rails and checks.
    centerline: Vec<Pos>,
    work: i64,
}
impl Ribbon {
    /// Project cell centers onto the nearest segment. That leaves no holes in
    /// diagonal roads and rounds the outside of a bend.
    fn new(m: &Path) -> Result<Self> {
        if m.points.len() < 2 {
            fail!("Enter at least two path points.");
        }
        let mut ribbon = Self::default();
        let points: Vec<_> = m.points.iter().map(|p| p.as_dvec3()).collect();
        for (i, pair) in points.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            if a.x == b.x && a.z == b.z {
                fail!("Adjacent points need distinct X or Z coordinates.");
            }
            let first = i == 0;
            let prev = if first { 2.0 * a - b } else { points[i - 1] };
            let next = points.get(i + 2).copied();
            let end = next.is_none();
            let next = next.unwrap_or(2.0 * b - a);
            let run = (b.x - a.x).hypot(b.z - a.z);
            let steps = if m.smooth { ((run / 2.0).ceil() as i32).max(1) } else { 1 };
            let mut from = a;
            for j in 1..=steps {
                let t = f64::from(j) / f64::from(steps);
                let mut p = a + 0.5
                    * t
                    * ((b - prev)
                        + t * ((2.0 * prev - 5.0 * a + 4.0 * b - next) + t * (3.0 * (a - b) + next - prev)));
                p.y = a.y + (b.y - a.y) * t;
                ribbon.segment(m, from, p, first && j == 1, end && j == steps)?;
                from = p;
            }
        }
        Ok(ribbon)
    }
    fn segment(&mut self, m: &Path, a: DVec3, b: DVec3, start: bool, end: bool) -> Result {
        let mut delta = b - a;
        delta.y = 0.0;
        let length = delta.length();
        if length < 0.000001 {
            return Ok(());
        }
        let tangent = delta / length;
        let normal = DVec3::new(tangent.z, 0.0, -tangent.x);
        let turns = match (tangent.z.abs() >= tangent.x.abs(), tangent.z > 0.0, tangent.x > 0.0) {
            (true, true, _) => 0,
            (true, false, _) => 2,
            (false, _, true) => 3,
            (false, _, false) => 1,
        };
        if m.route != Route::Free {
            self.trace(m, a, b, length)?;
        }
        let radius = m.width / 2 + 1;
        // Short boxes stay narrow on long diagonals.
        let steps = (length / f64::from(m.width.max(8))).ceil() as i32;
        for j in 0..steps {
            let u = a + delta * (f64::from(j) / f64::from(steps));
            let v = a + delta * (f64::from(j + 1) / f64::from(steps));
            let lo = u.min(v).floor().as_ivec3() - radius;
            let hi = u.max(v).ceil().as_ivec3() + radius;
            self.work += i64::from(hi.x - lo.x + 1) * i64::from(hi.z - lo.z + 1);
            if self.work > MAX_WORK {
                fail!("Shorten the path or reduce its width to preview the sweep.");
            }
            for (x, z) in (lo.z..=hi.z).flat_map(|z| (lo.x..=hi.x).map(move |x| (x, z))) {
                let d = DVec3::new(f64::from(x) - a.x, 0.0, f64::from(z) - a.z);
                let along = d.dot(tangent);
                if (start && along < -0.5) || (end && along > length + 0.5) {
                    continue;
                }
                let t = (along / length).clamp(0.0, 1.0);
                let distance = (d - t * delta).length();
                let side = distance.copysign(d.dot(normal));
                let index = (side + 0.5).floor() as i32 + (m.width - 1) / 2;
                if !(0..m.width).contains(&index) {
                    continue;
                }
                let y = (a.y + t * (b.y - a.y)).round() as i32 + m.raise;
                let next = Column { distance, index, y, turns };
                self.columns
                    .entry(Pos::new(x, 0, z))
                    .and_modify(|c| {
                        if distance < c.distance {
                            *c = Column { ..next }
                        }
                    })
                    .or_insert(next);
            }
            if self.columns.len() * m.height as usize > MAX_CELLS {
                fail!("Reduce the path or profile to 250,000 cells.");
            }
        }
        Ok(())
    }
    /// Cells that touch by their faces, so rail corners and piers line up with
    /// the cross-sections on diagonals too.
    fn trace(&mut self, m: &Path, a: DVec3, b: DVec3, length: f64) -> Result {
        if length > MAX_CELLS as f64 {
            fail!("Shorten the route.");
        }
        let samples = (length * 2.0).ceil() as i32;
        for i in 0..=samples {
            let at = a + (b - a) * (f64::from(i) / f64::from(samples));
            let p = at.round().as_ivec3() + Pos::Y * m.raise;
            if let Some(last) = self.centerline.last_mut() {
                if p.x == last.x && p.z == last.z {
                    *last = p;
                    continue;
                }
                if p.x != last.x && p.z != last.z {
                    let corner = Pos::new(p.x, last.y, last.z);
                    self.centerline.push(corner);
                }
            }
            self.centerline.push(p);
            if self.centerline.len() > MAX_CELLS {
                fail!("Shorten the route.");
            }
        }
        Ok(())
    }
}

/// What a plan does to a column on the map. The strongest one shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    Match,
    Added,
    Revised,
    Conflict,
    Skipped,
}
impl Mark {
    /// Red, green and blue on the map.
    pub fn color(self) -> [u8; 3] {
        [[0x81, 0x91, 0x9e], [0x6f, 0xc9, 0xa1], [0x83, 0xb0, 0xe8], [0xea, 0xae, 0x57], [0xef, 0x80, 0x78]]
            [self as usize]
    }
}

#[derive(Clone, Debug)]
pub struct Plan {
    /// The path as it will be saved: ends moved to their links and abutments.
    pub path: Path,
    /// Paths that follow this one and change in the same step.
    pub linked: Paths,
    pub writes: Writes,
    /// Marks by X and Z, with Y zero.
    pub footprint: Map<Mark>,
    pub extent: Area,
    /// Existing blocks to replace or cut, and the lowest one.
    pub conflicts: usize,
    pub first: Option<Pos>,
    /// Cells left alone: protected, holding data or changed by hand.
    pub skipped: usize,
    pub cleared: usize,
    pub blocked: usize,
    /// Steps, slopes and rails that do not work.
    pub issues: usize,
    pub spills: usize,
    /// Where the first of these warnings is.
    pub caution: Option<Pos>,
}
impl Plan {
    pub fn warning(&self) -> bool {
        self.blocked + self.issues + self.spills > 0
    }
    /// The builder must agree before this plan is applied.
    pub fn needs_consent(&self) -> bool {
        self.conflicts > 0 || self.warning()
    }
    pub fn consent_label(&self) -> &'static str {
        if self.warning() {
            "Accept conflicts and route warnings"
        } else {
            "Allow replacements and excavation"
        }
    }
    pub fn summary(&self) -> String {
        let mut text = format!(
            "{}  ·  {} cleared  ·  {} replaced or cut  ·  {} untouched  ·  {}",
            amount(self.writes.len() as i64, "edit"),
            number(self.cleared as i64),
            number(self.conflicts as i64),
            number(self.skipped as i64),
            dims(self.extent.size())
        );
        if self.path.bays > 0 {
            text += &format!("  ·  {}", amount(self.path.bays as i64, "bay"));
        }
        if let Some([a, b]) = self.path.abutments {
            text += &format!("\nFixed abutments at {} and {}.", coords(a, ", "), coords(b, ", "));
        }
        if !self.linked.is_empty() {
            let names: Vec<_> = self.linked.values().map(|p| p.name.as_str()).collect();
            text += &format!("\nAlso revises {}.", names.join(", "));
        }
        if let Some(p) = self.first {
            text += &format!("\nFirst conflict at {}.", coords(p, ", "));
        }
        if self.skipped > 0 {
            text += " Protected cells, block entities and hand edits stay in place.";
        }
        if let Some(p) = self.caution {
            text += &format!(
                "\n{} blocked  ·  {}  ·  {}  ·  First at {}",
                number(self.blocked as i64),
                amount(self.issues as i64, "grade or rail issue"),
                amount(self.spills as i64, "spill risk"),
                coords(p, ", ")
            );
        }
        text
    }
    fn mark(&mut self, p: Pos, mark: Mark) {
        let shown = self.footprint.entry(Pos::new(p.x, 0, p.z)).or_insert(mark);
        *shown = mark.max(*shown);
        match mark {
            Mark::Conflict => {
                self.conflicts += 1;
                keep_first(&mut self.first, p);
            }
            Mark::Skipped => self.skipped += 1,
            _ => {}
        }
    }
    fn warn(&mut self, p: Pos) {
        self.caution.get_or_insert(p);
        self.footprint.insert(Pos::new(p.x, 0, p.z), Mark::Skipped);
    }
    /// Count a path that follows this one into the same step.
    fn include(&mut self, part: Self) {
        self.caution = self.caution.or(part.caution);
        self.first = self.first.or(part.first);
        self.conflicts += part.conflicts;
        self.skipped += part.skipped;
        self.blocked += part.blocked;
        self.issues += part.issues;
        self.spills += part.spills;
        self.extent.include(part.extent);
        for (p, mark) in part.footprint {
            let shown = self.footprint.entry(p).or_insert(mark);
            *shown = mark.max(*shown);
        }
        self.writes.extend(part.writes);
        self.linked.insert(part.path.uid.clone(), part.path);
    }
}

fn is(id: Id, name: &str) -> bool {
    id.short() == name
}
/// The compass word for a step sideways.
fn heading(d: Pos) -> &'static str {
    match (d.x.signum(), d.z.signum()) {
        (1, _) => "east",
        (-1, _) => "west",
        (_, 1) => "south",
        _ => "north",
    }
}

struct Sweep<'a> {
    scene: Scene<'a>,
    m: &'a Path,
    /// Cells of other paths where the two meet.
    joins: &'a Owned,
    /// Owned cells that somebody changed or protected since.
    kept: Set,
    owned: Owned,
    plan: Plan,
}
/// Place one path on a scene, first taking back its saved version.
fn sweep(w: &World, survey: Option<&Survey>, m: &Path, joins: &Owned) -> Result<Plan> {
    if m.name.is_empty() {
        fail!("Name this path.");
    }
    if !m.valid() {
        fail!("Check the profile and the limits of this path.");
    }
    if m.profile.iter().all(|id| id.is_air()) {
        fail!("Draw a profile or choose a preset.");
    }
    let mut ribbon = Ribbon::new(m)?;
    if m.grade && ribbon.columns.len() * (m.depth + m.cut + m.height) as usize > MAX_CELLS {
        fail!("Reduce the grade area, depth or cut to 250,000 cells.");
    }
    if m.route != Route::Free && m.width < 3 {
        fail!("Use a route at least three blocks wide.");
    }
    let plan = Plan {
        path: m.clone(),
        linked: Paths::new(),
        writes: Writes::default(),
        footprint: Map::default(),
        extent: Area::EMPTY,
        conflicts: 0,
        first: None,
        skipped: 0,
        cleared: 0,
        blocked: 0,
        issues: 0,
        spills: 0,
        caution: None,
    };
    let scene = Scene::new(w, survey);
    let mut s = Sweep { scene, m, joins, kept: Set::default(), owned: Owned::default(), plan };
    s.take_back();
    let steps = s.stairs(&mut ribbon);
    let water = s.columns(&ribbon, &steps)?;
    if m.supported() {
        s.piers(&ribbon.centerline)?;
    }
    if s.track() {
        s.rails(&ribbon.centerline)?;
    }
    s.check_route(&ribbon.centerline, &steps);
    s.check_water(water);
    if !s.plan.extent.valid() || s.owned.len() > MAX_CELLS {
        fail!("Choose a non-empty profile and a smaller path.");
    }
    let Sweep { scene, owned, mut plan, .. } = s;
    plan.cleared = plan.writes.iter().filter(|(p, c)| scene.effective(**p, **c).is_air()).count();
    let returned: Vec<_> = plan.writes.keys().filter(|p| !owned.contains_key(*p)).copied().collect();
    returned.into_iter().for_each(|p| plan.mark(p, Mark::Revised));
    plan.path.owned = Arc::new(owned);
    Ok(plan)
}
impl Sweep<'_> {
    fn take_back(&mut self) {
        for (p, record) in self.m.owned.iter() {
            if self.scene.blocked(*p) || self.scene.current(*p) != record.after {
                self.kept.insert(*p);
                self.owned.insert(*p, *record);
                self.plan.mark(*p, Mark::Skipped);
            } else if !self.joins.contains_key(p) {
                self.plan.writes.insert(*p, record.baseline(self.scene.site(*p)));
            }
        }
    }
    fn cell(&self, p: Pos) -> Cell {
        self.plan.writes.get(&p).copied().unwrap_or_else(|| self.scene.current(p))
    }
    /// The block at a cell once the plan so far is applied.
    fn result(&self, p: Pos) -> Id {
        self.scene.effective(p, self.cell(p))
    }
    fn place(&mut self, p: Pos, id: Id) -> Result {
        if !legal(p) {
            fail!("This path exceeds the project limits.");
        }
        self.plan.extent.add(p);
        if self.kept.contains(&p) {
            return Ok(());
        }
        let current = self.scene.current(p);
        let peer = self.joins.get(&p);
        // A crossing belongs to both paths. Removing one of them must leave the
        // other whole, down to the ground that was there before either.
        if let Some(peer) = peer.filter(|peer| current == peer.after && id == peer.after.block) {
            self.owned.insert(p, *peer);
            self.plan.mark(p, Mark::Match);
            return Ok(());
        }
        let before = self.cell(p);
        let visible = self.scene.effective(p, before);
        if visible == id {
            self.plan.mark(p, Mark::Match);
            return Ok(());
        }
        if self.scene.blocked(p) {
            self.plan.mark(p, Mark::Skipped);
            return Ok(());
        }
        let after = self.scene.placed(p, before, id);
        self.owned.insert(p, EditCell { before, after });
        if current == after {
            self.plan.writes.remove(&p);
            self.plan.mark(p, Mark::Match);
        } else {
            self.plan.writes.insert(p, after);
            self.plan.mark(
                p,
                if self.m.owned.contains_key(&p) && peer.is_none() {
                    Mark::Revised
                } else if visible.is_air() {
                    Mark::Added
                } else {
                    Mark::Conflict
                },
            );
        }
        Ok(())
    }
    fn issue(&mut self, p: Pos) {
        self.plan.warn(p);
        self.plan.issues += 1;
    }

    fn center(&self) -> i32 {
        (self.m.width - 1) / 2
    }
    /// Whether the middle of the profile is a rail to lay along the centerline.
    fn track(&self) -> bool {
        let m = self.m;
        m.route == Route::Railway
            && !m.grade
            && m.height > 1
            && is(m.profile[(m.width + self.center()) as usize], "rail")
    }
    /// Stairs where a road climbs, on the rounded surface and facing uphill.
    fn stairs(&mut self, ribbon: &mut Ribbon) -> Map<Id> {
        let mut steps = Map::default();
        if self.m.route != Route::Road || !self.m.stairs {
            return steps;
        }
        for p in &mut ribbon.centerline {
            if let Some(c) = ribbon.columns.get(&Pos::new(p.x, 0, p.z)) {
                p.y = c.y;
            }
        }
        for pair in ribbon.centerline.windows(2) {
            let (a, b) = if pair[0].y > pair[1].y { (pair[1], pair[0]) } else { (pair[0], pair[1]) };
            if b.y - a.y != 1 {
                continue;
            }
            let step = block(&format!("stone_brick_stairs[facing={}]", heading(b - a)));
            // One cell cannot climb from two directions.
            if *steps.entry(b).or_insert(step) != step {
                self.issue(b);
            }
        }
        steps
    }
    /// Lay the cross-section and return the cells that hold water.
    fn columns(&mut self, ribbon: &Ribbon, steps: &Map<Id>) -> Result<BTreeSet<(i32, i32, i32)>> {
        let m = self.m;
        let turned: Vec<Vec<Id>> = (0..4)
            .map(|turns| {
                let turns = if m.turn { turns } else { 0 };
                let turn = |id: &Id| (0..turns).fold(*id, |id, _| transform_state(id, Transform::Rotate));
                m.profile.iter().map(turn).collect()
            })
            .collect();
        let (track, center) = (self.track(), self.center());
        let mut water = BTreeSet::new();
        let mut columns: Vec<_> = ribbon.columns.iter().collect();
        columns.sort_unstable_by_key(|(p, _)| (p.z, p.x));
        for (xz, c) in columns {
            for h in 0..m.height {
                if track && h == 1 && c.index == center {
                    continue;
                }
                let mut id = turned[c.turns][(h * m.width + c.index) as usize];
                let p = Pos::new(xz.x, c.y + h, xz.z);
                if id.is_air() {
                    let inside = m.route == Route::Tunnel && !m.grade && h > 0 && h < m.height - 1;
                    if inside && !self.result(p).is_air() {
                        self.place(p, Id::AIR)?;
                    }
                    continue;
                }
                if let Some(step) = steps.get(&p) {
                    id = *step;
                }
                self.place(p, id)?;
                if is(id, "water") {
                    water.insert(reading_order(p));
                }
                if m.grade {
                    // Only the lowest painted cell shapes the ground.
                    self.support(p)?;
                    for q in (1..=m.cut).map(|i| p + Pos::Y * i) {
                        if !self.result(q).is_air() {
                            self.place(q, Id::AIR)?;
                        }
                    }
                    break;
                }
            }
        }
        Ok(water)
    }
    /// Fill below a cell down to the first block.
    fn support(&mut self, top: Pos) -> Result {
        for p in (1..=self.m.depth).map(|i| top - Pos::Y * i) {
            if !self.result(p).is_air() {
                break;
            }
            self.place(p, self.m.fill)?;
        }
        Ok(())
    }
    fn piers(&mut self, centerline: &[Pos]) -> Result {
        let run = centerline.len().saturating_sub(1);
        let bays = self.m.bays as usize;
        if bays > run {
            fail!("Choose at most one bay per centerline step.");
        }
        let spans = if bays > 0 { bays } else { run / 8 };
        for i in 0..=spans {
            let at = if bays > 0 { (run as f64 * i as f64 / spans as f64).round() as usize } else { i * 8 };
            if let Some(p) = centerline.get(at) {
                self.support(*p)?;
            }
        }
        Ok(())
    }
    /// Join consecutive cells of a track. A plain rail turns or climbs, never both.
    fn rails(&mut self, centerline: &[Pos]) -> Result {
        let mut laid = Set::default();
        for (i, deck) in centerline.iter().enumerate() {
            let p = *deck + Pos::Y;
            if !laid.insert(p) {
                self.issue(p);
                continue;
            }
            let mut faces = Vec::new();
            let mut uphill = None;
            for next in
                [i.checked_sub(1), Some(i + 1)].into_iter().flatten().filter_map(|j| centerline.get(j))
            {
                let d = *next - *deck;
                faces.push(heading(d));
                if d.y > 0 {
                    uphill = Some(heading(d));
                }
            }
            let has = |face| faces.contains(&face);
            let ns = has("north") || has("south");
            let ew = has("east") || has("west");
            let shape = match uphill {
                _ if ns && ew => {
                    if uphill.is_some() {
                        self.issue(p);
                    }
                    let (a, b) = (
                        if has("north") { "north" } else { "south" },
                        if has("east") { "east" } else { "west" },
                    );
                    format!("{a}_{b}")
                }
                Some(dir) => format!("ascending_{dir}"),
                None if ew => "east_west".into(),
                None => "north_south".into(),
            };
            let rail = block(&format!("rail[shape={shape}]"));
            self.place(p, rail)?;
            if !supports_face(self.result(*deck), Pos::Y) || self.result(p) != rail {
                self.issue(p);
            }
        }
        Ok(())
    }
    /// Height, floor and headroom along the middle.
    fn check_route(&mut self, centerline: &[Pos], steps: &Map<Id>) {
        let track = self.track();
        for (i, p) in centerline.iter().enumerate() {
            if i > 0 && (p.y - centerline[i - 1].y).abs() > 1 {
                self.issue(*p);
            }
            if self.m.route >= Route::Canal {
                continue;
            }
            let deck = self.result(*p);
            if !steps.get(p).map_or_else(|| supports_face(deck, Pos::Y), |step| deck == *step) {
                self.issue(*p);
            }
            for h in 1..=self.m.headroom {
                let q = *p + Pos::Y * h;
                let id = self.result(q);
                if !id.is_air() && !(h == 1 && track && is(id, "rail")) {
                    self.plan.warn(q);
                    self.plan.blocked += 1;
                    break;
                }
            }
        }
    }
    fn check_water(&mut self, water: BTreeSet<(i32, i32, i32)>) {
        for (y, z, x) in water {
            let p = Pos::new(x, y, z);
            let open = |i: usize| {
                let id = self.result(p + DIRS[i]);
                !is(id, "water") && !supports_face(id, -DIRS[i])
            };
            if [0, 1, 3, 4, 5].into_iter().any(open) {
                self.plan.warn(p);
                self.plan.spills += 1;
            }
        }
    }
}

/// Move the ends of a path to what they follow.
fn resolve_ends(m: &mut Path, saved: &Paths, updated: &Paths) -> Result {
    if m.points.len() < 2 {
        fail!("Enter at least two path points.");
    }
    let lift = Pos::Y * m.raise;
    for end in 0..2 {
        let i = if end == 0 { 0 } else { m.points.len() - 1 };
        let mut target = m.points[i] + lift;
        if let Some(joint) = &mut m.joints[end] {
            let Some(p) = follow(joint, saved, updated) else {
                fail!(
                    "Disconnected joint on {} at {}. Relink or free the endpoint before editing.",
                    m.name,
                    coords(target, ", ")
                )
            };
            target = p;
        }
        if let Some(fixed) = m.abutments {
            if m.joints[end].is_some() && target != fixed[end] {
                fail!(
                    "Disconnected joint on {}. Moving to {} would break the fixed abutment at {}.",
                    m.name,
                    coords(target, ", "),
                    coords(fixed[end], ", ")
                );
            }
            target = fixed[end];
        }
        m.points[i] = target - lift;
        if !legal(target) || !legal(target - lift) {
            fail!("A path endpoint exceeds the project limits.");
        }
    }
    Ok(())
}
fn follow(joint: &mut Joint, saved: &Paths, updated: &Paths) -> Option<Pos> {
    let old = saved.get(&joint.path)?;
    let peer = updated.get(&joint.path).unwrap_or(old);
    if let Some(n) = joint.point.filter(|n| *n > 0 && old.points.len() != peer.points.len()) {
        // Adding or removing a point must not move the link to another crossing.
        let original = old.points.get(n)?;
        let mut same = peer.points.iter().enumerate().filter(|(_, p)| *p == original);
        let found = same.next().map(|(i, _)| i).filter(|i| *i > 0)?;
        if same.next().is_some() {
            return None;
        }
        joint.point = Some(found);
    }
    let last = peer.points.len().checked_sub(1).filter(|n| *n > 0)?;
    let i = joint.point.map_or(Some(last), |n| (n < last).then_some(n))?;
    Some(peer.points[i] + Pos::Y * peer.raise)
}
/// A linked end needs something to stand on.
fn check_landings(path: &Path, read: impl Fn(Pos) -> Id) -> Result {
    for (end, _) in path.joints.iter().enumerate().filter(|(_, j)| j.is_some()) {
        let p = path.end(end).unwrap_or_default() + Pos::Y * path.raise;
        if read(p).is_air() {
            fail!(
                "Disconnected joint on {} at {}. Restore the landing or free the endpoint.",
                path.name,
                coords(p, ", ")
            );
        }
    }
    Ok(())
}

/// Preview a new or changed path, together with every path linked to it.
pub fn plan(w: &World, survey: Option<&Survey>, saved: &Paths, path: &Path) -> Result<Plan> {
    let path = path.normalized();
    let follows = |p: &Path, uid: &str| p.joints.iter().flatten().any(|j| j.path == uid);
    let mut pending = vec![path.uid.clone()];
    let mut i = 0;
    while i < pending.len() {
        for (uid, other) in saved {
            if !pending.contains(uid) && follows(other, &pending[i]) {
                pending.push(uid.clone());
            }
        }
        i += 1;
    }
    let affected = pending.clone();
    // Rebuild followers in order on a copy of the project. A retired joint then
    // leaves no stray crossing, and blocks changed by hand on any arm survive.
    let mut scene = w.snapshot();
    let mut updated = Paths::new();
    let mut result: Option<Plan> = None;
    while !pending.is_empty() {
        let before = |uid: &String| if *uid == path.uid { &path } else { &saved[uid] };
        let ready = pending.iter().position(|uid| {
            let mut joints = before(uid).joints.iter().flatten();
            joints.all(|j| !affected.contains(&j.path) || updated.contains_key(&j.path))
        });
        let Some(ready) = ready else {
            fail!("These endpoints form a cycle. Free one joint before linking the paths.")
        };
        let uid = pending.remove(ready);
        let mut m = before(&uid).clone();
        resolve_ends(&mut m, saved, &updated)?;
        let mut joins = Owned::default();
        for (peer_uid, previous) in saved.iter().filter(|(peer, _)| **peer != uid) {
            let peer = updated.get(peer_uid).unwrap_or(previous);
            if peer.route == Route::Free && !follows(peer, &uid) && !follows(&m, peer_uid) {
                continue;
            }
            for (p, record) in peer.owned.iter() {
                if !record.after.block.is_air() && scene.get(*p) == record.after.block {
                    joins.entry(*p).or_insert(*record);
                }
            }
        }
        let part = sweep(&scene, survey, &m, &joins)?;
        if affected.len() == 1 {
            let scene = Scene::new(w, survey);
            check_landings(&part.path, |p| {
                part.writes.get(&p).map_or_else(|| scene.read(p), |c| scene.effective(p, *c))
            })?;
            return Ok(part);
        }
        managed::write(&mut scene, &part.writes)?;
        updated.insert(uid, part.path.clone());
        let result = match &mut result {
            Some(all) => {
                all.include(part);
                all
            }
            None => result.insert(part),
        };
        if result.writes.len() > 500_000 {
            fail!("Reduce the linked revision to 500,000 cells.");
        }
    }
    let Some(mut result) = result else { fail!("Enter at least two path points.") };
    let scene = Scene::new(&scene, survey);
    result.cleared = result.writes.keys().filter(|p| scene.read(**p).is_air()).count();
    affected.iter().try_for_each(|uid| check_landings(&updated[uid], |p| scene.read(p)))?;
    Ok(result)
}
/// Place the blocks, save the records and select the result.
pub fn apply(w: &mut World, plan: &Plan) -> Result {
    let mut records = Vec::with_capacity(1 + plan.linked.len());
    for path in std::iter::once(&plan.path).chain(plan.linked.values()) {
        records.push((path.uid.clone(), path.save()?));
    }
    managed::write(w, &plan.writes)?;
    w.extensions_mut().entry(KEY.into()).or_default().fields_mut().extend(records);
    w.selection = Some(plan.extent);
    Ok(())
}
/// Keep the blocks, and free every end that followed this path.
pub fn detach(w: &mut World, uid: &str) {
    let extensions = w.extensions_mut();
    let Some(records) = extensions.get_mut(KEY) else { return };
    records.remove(uid);
    for record in records.fields_mut().values_mut() {
        for (joint, _) in ENDS {
            if record.get(joint).is_some_and(|j| j.text("Path") == uid) {
                record.remove(joint);
            }
        }
    }
    if records.fields_mut().is_empty() {
        extensions.remove(KEY);
    }
}
pub fn detach_label(saved: &Paths, uid: &str) -> String {
    match saved.values().flat_map(|p| p.joints.iter().flatten()).filter(|j| j.path == uid).count() {
        0 => "Detach".into(),
        n => format!("Detach and free {n} joints"),
    }
}

/// How the map from above fits the points and the footprint in its panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapView {
    pub zoom: f64,
    /// Where the block at X and Z zero is, in panel coordinates.
    pub origin: [f64; 2],
}
impl MapView {
    pub fn fit(points: &[Pos], footprint: Option<&Map<Mark>>, size: [f64; 2]) -> Self {
        let mut area = Area::EMPTY;
        points.iter().chain(footprint.into_iter().flat_map(|f| f.keys())).for_each(|p| area.add(*p));
        if !area.valid() {
            area = Area::at(Pos::ZERO);
        }
        let blocks = area.size().max(Pos::splat(8));
        let zoom =
            ((size[0] - 50.0) / f64::from(blocks.x)).min((size[1] - 50.0) / f64::from(blocks.z)).max(1e-6);
        let origin = |extent: f64, sum: i32| 0.5 * extent - 0.5 * zoom * f64::from(sum);
        Self {
            zoom,
            origin: [origin(size[0], area.lo.x + area.hi.x), origin(size[1], area.lo.z + area.hi.z)],
        }
    }
    /// The middle of a cell in the panel.
    pub fn place(&self, p: Pos) -> [f64; 2] {
        [self.origin[0] + self.zoom * f64::from(p.x), self.origin[1] + self.zoom * f64::from(p.z)]
    }
    /// The cell under a point of the panel, at the given height.
    pub fn cell(&self, at: [f64; 2], y: i32) -> Pos {
        let limit = f64::from(strata_core::LIMIT);
        let axis = |i: usize| ((at[i] - self.origin[i]) / self.zoom).clamp(-limit, limit).round() as i32;
        Pos::new(axis(0), y, axis(1))
    }
}
