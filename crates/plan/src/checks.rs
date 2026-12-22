//! Will the build survive in Minecraft: valid states, matching pairs, supports and leaf decay.

use crate::materials::pretty_name;
use std::borrow::Cow;
use strata_core::connect::{rigid_top, supports_face};
use strata_core::number;
use strata_core::support::{log_distances, rule, state_problem};
use strata_core::survey::{over_site, survey};
use strata_core::{Area, DIRS, Id, Pos, Result, World, coords, reading_order};

const UP: Pos = DIRS[2];
const DOWN: Pos = DIRS[3];

/// Where a check looks for supports and pairs outside the design.
#[derive(Clone, Copy)]
pub enum Around<'a> {
    /// The rest of the project.
    Project,
    /// The rest of the project, on this site.
    Site(&'a World),
    /// Nothing, as in a file exported on its own.
    Nothing,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub at: Pos,
    pub id: Id,
    pub reason: String,
    /// These leaves would decay. Making them persistent fixes it.
    pub decay: bool,
    /// The cell outside the checked area that would solve this.
    pub excluded: Option<Pos>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Blocks looked at.
    pub checked: i64,
    /// All flagged blocks.
    pub count: usize,
    /// How many of them come before `issues`.
    pub skip: usize,
    /// Up to `PAGE` flagged blocks from the lowest up, north to south, west to east.
    pub issues: Vec<Issue>,
}
pub const PAGE: usize = 500;

/// Only whether Java 26.3 knows the states, for a quick look before an export.
pub fn check_states(w: &World, area: Area, skip: usize) -> Report {
    scan(
        w,
        area,
        skip,
        |_, id| state_problem(id).is_some(),
        |at, id| state_problem(id).map(|r| Issue { at, id, reason: r.into(), decay: false, excluded: None }),
    )
}
fn scan(
    w: &World,
    area: Area,
    skip: usize,
    mut flagged: impl FnMut(Pos, Id) -> bool,
    issue: impl Fn(Pos, Id) -> Option<Issue>,
) -> Report {
    let mut checked = 0;
    let mut found = Vec::new();
    w.visit(area, |p, id| {
        checked += 1;
        if flagged(p, id) {
            found.push(p);
        }
    });
    found.sort_unstable_by_key(|p| reading_order(*p));
    let page = found.iter().skip(skip).take(PAGE);
    Report { checked, count: found.len(), skip, issues: page.filter_map(|p| issue(*p, w.get(*p))).collect() }
}
/// Check every block of an area. `skip` starts a later page.
pub fn check_build(w: &World, area: Area, around: Around, skip: usize) -> Report {
    let read = |p: Pos| match around {
        Around::Nothing if !area.has(p) => Id::AIR,
        Around::Site(site) => over_site(w, site, p),
        _ => w.get(p),
    };
    let standalone = matches!(around, Around::Nothing);
    let mut leaves = Vec::new();
    w.visit(area, |p, id| {
        if rule(id).is_some_and(|r| r.decay) {
            leaves.push(p);
        }
    });
    let distances = log_distances(&read, leaves);
    let find = |at: Pos, id: Id| -> Option<(Cow<'static, str>, Option<Pos>)> {
        let rule = rule(id)?;
        if let Some(problem) = rule.problem {
            return Some((problem.into(), None));
        }
        if rule.decay && !distances.contains_key(&at) {
            return Some(("Decay risk. No log within six steps through leaves".into(), None));
        }
        // Would the project's own block outside the area solve it?
        let outside = |p: Pos, solved: &dyn Fn(Id) -> bool| {
            (standalone && !area.has(p) && solved(w.get(p))).then_some(p)
        };
        if rule.offset != Pos::ZERO {
            let other = at + rule.offset;
            if let Some(issue) = rule.neighbor_issue(read(other)) {
                return Some((issue, outside(other, &|id| rule.neighbor_issue(id).is_none())));
            }
        }
        let sturdy = |id| supports_face(id, UP);
        if rule.floor && !sturdy(read(at + DOWN)) {
            return Some(("Door needs a sturdy top face below".into(), outside(at + DOWN, &sturdy)));
        }
        if rule.rise != Pos::ZERO && !rigid_top(read(at + rule.rise)) {
            let reason = "Ascending rail needs rigid support at the raised end";
            return Some((reason.into(), outside(at + rule.rise, &rigid_top)));
        }
        None
    };
    scan(
        w,
        area,
        skip,
        |p, id| find(p, id).is_some(),
        |at, id| {
            let (reason, excluded) = find(at, id)?;
            let mut reason = reason.into_owned();
            if let Some(p) = excluded {
                reason += &format!(" · Outside area at {}", coords(p, ", "));
            }
            Some(Issue { at, id, reason, decay: rule(id)?.decay, excluded })
        },
    )
}

/// What the "Build checks" dialog shows. Unless it is `standalone`, the survey counts as
/// support too.
pub fn check_project(w: &World, area: Area, standalone: bool, skip: usize) -> Result<Report> {
    let site = if standalone { None } else { survey(w)? };
    let around = match &site {
        _ if standalone => Around::Nothing,
        Some(site) => Around::Site(&site.terrain),
        None => Around::Project,
    };
    Ok(check_build(w, area, around, skip))
}

impl Report {
    /// "210 checked  ·  0 flagged", and which ones are shown when there are more pages.
    pub fn summary(&self) -> String {
        let mut text = format!("{} checked  ·  {} flagged", number(self.checked), number(self.count as i64));
        if self.paged() {
            let (first, last) = (self.skip + 1, self.skip + self.issues.len());
            text += &format!("  ·  Showing {}–{}", number(first as i64), number(last as i64));
        }
        text
    }
    pub fn paged(&self) -> bool {
        self.count > self.issues.len()
    }
    /// The `skip` of the page before this one.
    pub fn previous(&self) -> Option<usize> {
        (self.skip > 0).then(|| self.skip.saturating_sub(PAGE))
    }
    pub fn next(&self) -> Option<usize> {
        Some(self.skip + self.issues.len()).filter(|n| *n < self.count && !self.issues.is_empty())
    }
    /// Shown instead of an empty table.
    pub fn empty_text(&self) -> &'static str {
        if self.checked > 0 { "No issues found by these checks" } else { "No blocks in this area" }
    }
    /// The text under the table.
    pub fn note(&self, chosen: Option<&Issue>, standalone: bool, export: bool) -> String {
        let mut text = chosen.map_or(String::new(), |issue| format!("{}\n", issue.reason));
        text += if standalone {
            "Only blocks in the area count toward supports and pairs. "
        } else {
            "Supports and pairs can be outside the area. "
        };
        text += "Checks Java 26.3 states, pairs, common supports and leaf decay after neighbor updates. \
                 Other game behavior can differ.";
        if export && self.count > 0 {
            text += " Flagged blocks may break, change or prevent import.";
        }
        text
    }
    /// The button that repairs the leaves on this page, if there are any.
    pub fn leaves_label(&self) -> Option<String> {
        match self.issues.iter().filter(|i| i.decay).count() {
            0 => None,
            1 => Some("Make 1 leaf persistent".into()),
            n => Some(format!("Make {} leaves persistent", number(n as i64))),
        }
    }
    /// Keep the flagged leaves on this page from decaying. Run inside an edit named
    /// "Make leaves persistent".
    pub fn keep_leaves(&self, w: &mut World) -> Result {
        for issue in self.issues.iter().filter(|i| i.decay) {
            if w.get(issue.at) == issue.id {
                w.put(issue.at, issue.id.with("persistent", "true"))?;
            }
        }
        Ok(())
    }
    /// All findings on this page as lines of text.
    pub fn text(&self) -> String {
        let line =
            |i: &Issue| format!("{}   {}   {}\n", coords(i.at, ", "), pretty_name(i.id.base()), i.reason);
        self.issues.iter().map(line).collect()
    }
}
/// The question before a complete export, or None when nothing is wrong. The dialog
/// offers "Cancel" and "Export anyway".
pub fn review_export(w: &World, area: Area) -> Option<Report> {
    Some(check_build(w, area, Around::Nothing, 0)).filter(|r| r.count > 0)
}
/// The heading of the dialog before an export.
pub fn export_heading(area: Area) -> String {
    format!("Standalone export  ·  {}  to  {}", coords(area.lo, ", "), coords(area.hi, ", "))
}
