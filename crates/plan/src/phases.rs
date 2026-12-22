//! Who builds what, and in which order. Regions are fixed project coordinates, so
//! parts stay free to move.

use crate::manifest::{Furnishing, furnishing_tasks};
use crate::materials::{Materials, amount};
use crate::revisions::{approved_design, approved_id, compare};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use strata_core::meta::{area as area_tag, read_area};
use strata_core::objects::delivery_bounds;
use strata_core::parts::utf16_len;
use strata_core::{Area, Id, Pos, Result, Tag, World, fail, local};

const KEY: &str = "ConstructionPhases";
pub const MAX_PHASES: usize = 1024;
pub const MAX_REGIONS: usize = 8192;

/// The work a phase takes from its regions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Work {
    #[default]
    All,
    Blocks,
    Furnishings,
}
impl Work {
    pub const ALL: [Self; 3] = [Self::All, Self::Blocks, Self::Furnishings];

    pub fn label(self) -> &'static str {
        ["Blocks and furnishings", "Blocks only", "Furnishings only"][self as usize]
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phase {
    pub name: String,
    pub crew: String,
    /// None at all takes everything that is left. Only the last phase can do that.
    pub areas: Vec<Area>,
    pub scope: Work,
}
impl Phase {
    pub fn new(name: &str, crew: &str, areas: Vec<Area>) -> Self {
        Self { name: name.into(), crew: crew.into(), areas, scope: Work::All }
    }
    pub fn takes_the_rest(&self) -> bool {
        self.areas.is_empty()
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phases {
    pub rows: Vec<Phase>,
    /// The builder agreed that the earliest phase gets work claimed twice.
    pub prioritize: bool,
}

impl Phases {
    pub fn read(w: &World) -> Result<Self> {
        let Some(saved) = w.extensions.get(KEY) else { return Ok(Self::default()) };
        let (1 | 2, Some(Tag::List(rows))) = (saved.int("Version", 0), saved.get("Rows")) else {
            fail!("Unknown construction plan format.")
        };
        let mut plan = Self { rows: Vec::new(), prioritize: saved.int("Prioritize", 0) != 0 };
        for row in &rows.items {
            let Some(Tag::List(areas)) = row.get("Areas") else { fail!("Missing phase regions.") };
            let scope = usize::try_from(row.int("Scope", 0)).ok().and_then(|i| Work::ALL.get(i));
            let Some(scope) = scope else { fail!("Unknown phase work type.") };
            plan.rows.push(Phase {
                name: row.text("Name").into(),
                crew: row.text("Crew").into(),
                areas: areas.items.iter().map(|b| read_area(Some(b))).collect::<Result<_>>()?,
                scope: *scope,
            });
        }
        plan.validate()?;
        Ok(plan)
    }
    /// Store the plan in the project. Run inside an edit named "Construction phases".
    pub fn save(&self, w: &mut World) -> Result {
        self.validate()?;
        if self.rows.is_empty() {
            if w.extensions.contains_key(KEY) {
                w.extensions_mut().remove(KEY);
            }
            return Ok(());
        }
        let row = |phase: &Phase| {
            let mut t = Tag::map([
                ("Name", phase.name.as_str().into()),
                ("Crew", phase.crew.as_str().into()),
                ("Areas", Tag::list(phase.areas.iter().copied().map(area_tag).collect())),
            ]);
            if phase.scope != Work::All {
                t.set("Scope", phase.scope as i32);
            }
            t
        };
        let scoped = self.rows.iter().any(|r| r.scope != Work::All);
        let saved = Tag::map([
            ("Version", if scoped { 2 } else { 1 }.into()),
            ("Prioritize", i32::from(self.prioritize).into()),
            ("Rows", Tag::list(self.rows.iter().map(row).collect())),
        ]);
        w.extensions_mut().insert(KEY.into(), saved);
        Ok(())
    }
    pub fn validate(&self) -> Result {
        if self.rows.len() > MAX_PHASES {
            fail!("Use up to 1,024 phases.");
        }
        let mut regions = 0;
        for (i, row) in self.rows.iter().enumerate() {
            if [&row.name, &row.crew].iter().any(|s| s.trim().is_empty() || utf16_len(s) > 80) {
                fail!("Use 1–80 characters for each phase and crew name.");
            }
            if row.takes_the_rest() && i + 1 < self.rows.len() {
                fail!("Only the last phase can take the remaining blocks.");
            }
            regions += row.areas.len();
            if regions > MAX_REGIONS || row.areas.iter().any(|b| !b.valid() || !b.legal()) {
                fail!("Use up to 8,192 phase regions inside the project limits.");
            }
        }
        Ok(())
    }
    /// The last phase, if it takes everything that is left.
    pub fn remainder(&self) -> Option<usize> {
        self.rows.last().filter(|p| p.takes_the_rest()).map(|_| self.rows.len() - 1)
    }

    /// One phase for every part, with a region for each of its copies.
    pub fn from_parts(w: &World) -> Self {
        let row = |part: &strata_core::Part| Phase::new(&part.name, "Crew A", part.occurrences().collect());
        Self { rows: w.parts.iter().map(row).collect(), prioritize: false }
    }
    /// Two halves along an axis, 0 to 2 for X, Y and Z.
    pub fn split(area: Area, axis: usize) -> Result<Self> {
        if axis > 2 || area.size()[axis] < 2 {
            fail!("Choose a longer axis to split.");
        }
        let (mut a, mut b) = (area, area);
        b.lo[axis] += area.size()[axis] / 2;
        a.hi[axis] = b.lo[axis] - 1;
        let (first, second) = [("West", "East"), ("Lower", "Upper"), ("North", "South")][axis];
        let rows = vec![Phase::new(first, "Crew A", vec![a]), Phase::new(second, "Crew B", vec![b])];
        Ok(Self { rows, prioritize: false })
    }
    /// The longest axis, X before Z before Y.
    pub fn split_axis(area: Area) -> usize {
        let s = area.size();
        if s.x >= s.z && s.x >= s.y {
            0
        } else if s.z >= s.y {
            2
        } else {
            1
        }
    }
    /// Blocks for one crew, everything placed by hand for another.
    pub fn separate_furnishings(w: &World) -> Self {
        let mut rows = vec![
            Phase::new("Construction", "Crew A", vec![delivery_bounds(w)]),
            Phase::new("Furnishings", "Crew B", Vec::new()),
        ];
        (rows[0].scope, rows[1].scope) = (Work::Blocks, Work::Furnishings);
        Self { rows, prioritize: false }
    }
    /// Whether there is anything to separate.
    pub fn has_furnishings(w: &World) -> bool {
        !w.entities.is_empty() || w.chunks.values().any(|c| !c.tiles.is_empty())
    }
    /// Add a phase for a region, before the one that takes the rest. Returns its row.
    pub fn add_region(&mut self, area: Area) -> usize {
        let i = self.remainder().unwrap_or(self.rows.len());
        self.rows.insert(i, Phase::new(&format!("Phase {}", i + 1), "Crew A", vec![area]));
        i
    }
    pub fn assign_remaining(&mut self) -> usize {
        self.rows.push(Phase::new("Remaining blocks", "Crew B", Vec::new()));
        self.rows.len() - 1
    }
    /// Move a phase up or down. The one that takes the rest stays last.
    pub fn shift(&mut self, row: usize, down: bool) -> Option<usize> {
        let other = if down { row + 1 } else { row.checked_sub(1)? };
        if self.rows.get(row)?.takes_the_rest() || self.rows.get(other)?.takes_the_rest() {
            return None;
        }
        self.rows.swap(row, other);
        Some(other)
    }
}

/// Where a project comes from, printed on every sheet and inventory.
pub fn revision_label(w: &World) -> Result<String> {
    if let Some(id) = approved_id(w) {
        let approved = approved_design(w)?;
        let same = approved.map(|design| compare(&design, w)).transpose()?.is_some_and(|c| c.is_same());
        return Ok(format!("{} {id}", if same { "Approved design" } else { "Draft based on" }));
    }
    Ok(match w.extensions.get("WorkPackage") {
        Some(p) => format!("Approval {}   ·   Survey {}", p.text("Approval"), p.text("Survey")),
        None => "Working draft".into(),
    })
}

/// The outcome of handing out all work.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Audit {
    pub revision: String,
    /// Blocks without a phase, and claims after the first one.
    pub gaps: i64,
    pub duplicates: i64,
    /// Blocks, extra claims and tasks of each phase.
    pub assigned: Vec<i64>,
    pub overlaps: Vec<i64>,
    pub assigned_tasks: Vec<i64>,
    pub missing_tasks: i64,
    pub repeated_tasks: i64,
    /// The lowest place without a phase and the lowest claimed twice, blocks before tasks.
    pub gap: Option<Pos>,
    pub conflict: Option<Pos>,
    /// Materials for each crew.
    pub crews: BTreeMap<String, Materials>,
    pub tasks: Vec<Furnishing>,
    pub prioritized: bool,
}
impl Audit {
    pub fn claims(&self) -> i64 {
        self.duplicates + self.repeated_tasks
    }
    /// "13,344 blocks   ·   0 furnishing tasks   ·   …" for the project's number of blocks.
    pub fn summary(&self, blocks: i64) -> String {
        format!(
            "{}   ·   {}   ·   Unassigned {} and {}   ·   {}{}",
            amount(blocks, "block"),
            amount(self.tasks.len() as i64, "furnishing task"),
            amount(self.gaps, "block"),
            amount(self.missing_tasks, "task"),
            amount(self.claims(), "extra claim"),
            if self.claims() > 0 && self.prioritized { " resolved" } else { "" }
        )
    }
    /// What to do next.
    pub fn advice(&self, blocks: i64) -> &'static str {
        if blocks == 0 && self.tasks.is_empty() {
            "Add blocks or furnishings to prepare a construction plan."
        } else if self.claims() > 0 && !self.prioritized {
            "Counts preview the earliest phase winning each overlap. Approve this order or change the regions \
             before export."
        } else if self.gaps > 0 || self.missing_tasks > 0 {
            "Locate a gap, change the selected phase’s scope or assign the remaining work."
        } else {
            "Each block and task is assigned once. Hover over a furnishing for instructions. Both exports \
             include the schedule."
        }
    }
    /// Every block and task has exactly one phase.
    pub fn ready(&self) -> bool {
        self.gaps == 0 && self.missing_tasks == 0 && (self.claims() == 0 || self.prioritized)
    }
}

/// Hand out all blocks and tasks.
pub fn audit_phases(w: &World, plan: &Phases) -> Result<Audit> {
    audit_as(w, plan, revision_label(w)?)
}
/// The same with a label that is already known. The label reads the approved design,
/// so keep it while only the plan changes.
pub fn audit_as(w: &World, plan: &Phases, revision: String) -> Result<Audit> {
    assign(w, plan, revision, |_, _, _| Ok(()))
}
fn lowest(found: &mut Option<Pos>, p: Pos) {
    let order = |p: Pos| (p.y, p.z, p.x);
    if found.is_none_or(|q| order(p) < order(q)) {
        *found = Some(p);
    }
}
/// One owner for each block, however many regions of that phase hold it. A later
/// phase that also claims it only adds an extra claim, never a second delivery.
pub(crate) fn assign(
    w: &World,
    plan: &Phases,
    revision: String,
    mut visit: impl FnMut(usize, Pos, Id) -> Result,
) -> Result<Audit> {
    plan.validate()?;
    let n = plan.rows.len();
    let mut result = Audit {
        revision,
        assigned: vec![0; n],
        overlaps: vec![0; n],
        assigned_tasks: vec![0; n],
        prioritized: plan.prioritize,
        tasks: furnishing_tasks(w, None, 0)?,
        ..Audit::default()
    };
    let fallback = plan.remainder().filter(|i| plan.rows[*i].scope != Work::Furnishings);
    let mut totals: Vec<FxHashMap<Id, i64>> = vec![FxHashMap::default(); n];
    let builders = || plan.rows.iter().enumerate().filter(|(_, r)| r.scope != Work::Furnishings);
    for key in w.sorted_sections() {
        let section = Area::of_section(key);
        let regions = builders().flat_map(|(i, r)| r.areas.iter().map(move |b| (i, *b)));
        let candidates: Vec<_> = regions.filter(|(_, b)| b.intersects(section)).collect();
        for (cell, id) in w.chunks[&key].blocks() {
            let p = section.lo + local(cell);
            let (mut owner, mut last) = (None, None);
            for &(i, b) in &candidates {
                if last == Some(i) || !b.has(p) {
                    continue;
                }
                last = Some(i);
                if owner.is_none() {
                    owner = last;
                } else {
                    result.overlaps[i] += 1;
                    result.duplicates += 1;
                    lowest(&mut result.conflict, p);
                }
            }
            let Some(owner) = owner.or(fallback) else {
                result.gaps += 1;
                lowest(&mut result.gap, p);
                continue;
            };
            result.assigned[owner] += 1;
            *totals[owner].entry(id).or_default() += 1;
            visit(owner, p, id)?;
        }
    }
    let mut crews: BTreeMap<&str, BTreeMap<Id, i64>> = BTreeMap::new();
    for (row, counts) in plan.rows.iter().zip(totals).filter(|(_, counts)| !counts.is_empty()) {
        let crew = crews.entry(&row.crew).or_default();
        counts.into_iter().for_each(|(id, n)| *crew.entry(id).or_default() += n);
    }
    result.crews = crews.into_iter().map(|(crew, c)| (crew.to_owned(), Materials::of_states(c))).collect();

    let (mut gap, mut conflict) = (None, None);
    for task in &mut result.tasks {
        for (i, phase) in plan.rows.iter().enumerate().filter(|(_, r)| r.scope != Work::Blocks) {
            let claims = match phase.takes_the_rest() {
                true => task.phase.is_none(),
                false => phase.areas.iter().any(|b| b.has(task.at)),
            };
            if !claims {
                continue;
            }
            if task.phase.is_some() {
                result.repeated_tasks += 1;
                result.overlaps[i] += 1;
                lowest(&mut conflict, task.at);
                continue;
            }
            (task.phase, task.crew, task.phase_name) = (Some(i), phase.crew.clone(), phase.name.clone());
            result.assigned_tasks[i] += 1;
            result.crews.entry(phase.crew.clone()).or_default();
        }
        if task.phase.is_none() {
            result.missing_tasks += 1;
            lowest(&mut gap, task.at);
        }
    }
    result.gap = result.gap.or(gap);
    result.conflict = result.conflict.or(conflict);
    Ok(result)
}
