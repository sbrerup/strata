//! A design on a surveyed site: a file with only what it changes, and the questions
//! before a file is written. The rules themselves are in `strata_core::site`.

use crate::checks::{Around, Report, check_build};
use crate::materials::{Materials, amount, number};
use crate::reconcile::archive;
use std::collections::BTreeMap;
use std::sync::Arc;
use strata_core::format::digest;
use strata_core::intent::{Bits, Region, clear_count};
use strata_core::objects::{delivery_bounds, entity_cell};
use strata_core::parts::take_utf16;
use strata_core::site::check_supports;
use strata_core::survey::{attached_survey, survey};
use strata_core::{Area, Pos, Result, Set, Survey, Tag, World, coords, fail, reading_order, section};

pub use strata_core::site::{
    Change, Changes, Operation, Refusal, SiteReview, describe_cell, describe_proposal, site_changes,
    validate_site, validate_site_edit as review_edit,
};

/// "0, 16, 0 to 15, 31, 15   ·   200"
pub fn section_label(key: Pos, count: usize) -> String {
    let cells = Area::of_section(key);
    format!("{} to {}   ·   {}", coords(cells.lo, ", "), coords(cells.hi, ", "), number(count as i64))
}
/// The heading of the "Survey and proposal" dialog.
pub fn survey_title(s: &Survey) -> String {
    format!(
        "{}   ·   {}   ·   anchor {}   ·   {}{}°",
        s.name,
        amount(s.terrain.count, "block"),
        coords(s.anchor, ", "),
        if s.orientation & 4 != 0 { "Mirror X + " } else { "" },
        90 * i32::from(s.orientation & 3)
    )
}

/// What the design changes on its site, with a project that holds only those changes.
pub fn change_package(w: &World, area: Area) -> Result<(Changes, World)> {
    let changes = site_changes(w, area)?;
    let site = attached_survey(w)?;
    let mut package = World {
        title: w.title.clone(),
        author: w.author.clone(),
        data_version: w.data_version,
        description: format!("Changes against {} at {}", site.name, coords(site.anchor, ", ")),
        ..World::default()
    };
    let mut removed = BTreeMap::new();
    let mut placed = Set::default();
    for change in &changes.list {
        let p = change.at;
        match change.operation {
            Operation::Blocked => {}
            Operation::Object => _ = placed.insert(p),
            Operation::Excavate => {
                let key = section(p);
                let clip = area.intersection(Area::of_section(key));
                let new = || (clip, Bits::new(clip.volume() as usize));
                removed.entry(reading_order(key)).or_insert_with(new).1.set(clip.index(p), true);
            }
            _ => package.put_with(p, w.get(p), w.tile(p).cloned())?,
        }
    }
    let region = |(area, bits)| Region { name: String::new(), area, mask: Some(Arc::new(bits)) };
    removed.into_values().map(region).for_each(|r| package.intent.add(r));
    let cell = |object: &Tag| entity_cell(object).filter(|p| placed.contains(p));
    let mut objects: Vec<_> = w.entities.iter().filter_map(|o| Some((cell(o)?, o))).collect();
    objects.sort_by_key(|(p, _)| reading_order(*p));
    package.entities_mut().extend(objects.into_iter().map(|(_, o)| o.clone()));
    Ok((changes, package))
}
/// The material list of an area: only what is left to place when there is a survey.
pub fn materials(w: &World, area: Area) -> Result<Materials> {
    if survey(w)?.is_none() {
        return Ok(Materials::of(w, area));
    }
    Ok(Materials::of(&change_package(w, area)?.1, area))
}

/// Shown below a refusal that names a detail.
pub const REFUSAL_LEGEND: &str = "Blue marks the affected detail. Red marks the proposed edit.";

/// Whether objects that Strata installed are on the agreed survey. A paste can add
/// objects but not change them, so such a site needs Construction progress.
pub fn has_installed_objects(w: &World) -> bool {
    let agreed = || {
        let archive = w.extensions.get("Reconciliation")?;
        let survey = archive.get("Surveys")?.get(archive.text("Agreed"))?;
        let Some(Tag::Bytes(terrain)) = w.extensions.get("Survey")?.get("Terrain") else { return None };
        let Some(Tag::Bytes(site)) = survey.get("Site") else { return None };
        Some(!survey.list_of("Installed").is_empty() && digest(terrain) == site.as_slice())
    };
    agreed().unwrap_or(false)
}
/// A yes-or-no question. "Cancel" is the default answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: &'static str,
    pub text: String,
    pub details: String,
    /// The button that goes ahead.
    pub confirm: &'static str,
}
/// Asked before any export that removes blocks where it is pasted.
pub fn clear_question(cells: i64) -> Option<Question> {
    (cells > 0).then(|| Question {
        title: "Review clear cells",
        text: format!("Placement can remove existing blocks in {} empty cells.", number(cells)),
        details: "Check the placement origin and use a disposable target copy. To keep existing blocks, \
                  change Placement instructions in Plan."
            .into(),
        confirm: "Continue export",
    })
}
/// Only the changes to a site, checked and ready to write.
#[derive(Clone, Debug)]
pub struct Delivery {
    pub package: World,
    /// The box to write.
    pub area: Area,
    pub changes: Changes,
    /// What the build check found with the site around it.
    pub findings: Report,
    /// Cells that the file clears.
    pub cleared: i64,
}
impl Delivery {
    /// Prepare the selection, or everything. Runs complete scans, so use a snapshot.
    pub fn prepare(w: &World, selection: Option<Area>) -> Result<Self> {
        archive(w)?; // A newer format could hold installed objects that are not seen here.
        if has_installed_objects(w) {
            fail!(
                "Installed objects need a fresh survey. Issue reviewed changes from Plan → Construction \
                 progress."
            );
        }
        let area = selection.unwrap_or_else(|| delivery_bounds(w));
        let (changes, package) = change_package(w, area)?;
        if changes.blocked().next().is_some() {
            fail!("Protected cells or existing objects would be affected.");
        }
        if changes.total() == 0 {
            fail!("No remaining changes on this site.");
        }
        let site = attached_survey(w)?;
        check_supports(&site.terrain, &package, &site.protected)?;
        let findings = check_build(&package, area, Around::Site(&site.terrain), 0);
        let area = delivery_bounds(&package);
        let cleared = clear_count(&package, area)?;
        Ok(Self { package, area, changes, findings, cleared })
    }
    /// What to ask before writing, in this order.
    pub fn questions(&self) -> Vec<Question> {
        let finding = self.findings.issues.first().map(|first| Question {
            title: "Site checks",
            text: format!(
                "{} with survey support. First at {}\n{}\nExport anyway?",
                amount(self.findings.count as i64, "finding"),
                coords(first.at, "  "),
                first.reason
            ),
            details: String::new(),
            confirm: "Yes",
        });
        finding.into_iter().chain(clear_question(self.cleared)).collect()
    }
}
/// A file name for a project title, without the extension.
pub fn file_stem(title: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ' ' | '-');
    let name: String = title.chars().map(|c| if plain(c) { c } else { '_' }).collect();
    take_utf16(&name, 140).to_owned()
}

/// What "Placement instructions" asks about the empty cells of a selection.
pub fn placement_question(w: &World, selection: Area) -> Result<String> {
    let mut placed = 0;
    w.visit(selection, |_, _| placed += 1);
    let cleared = clear_count(w, selection)?;
    let untouched = selection.volume() as i64 - placed - cleared;
    Ok(format!(
        "{} placed   ·   {} cleared   ·   {} untouched",
        number(placed),
        number(cleared),
        number(untouched)
    ))
}
/// Shown below that question.
pub const PLACEMENT_HELP: &str = "Choose what happens to existing site blocks in the empty cells of this \
                                  selection. Placed blocks always take priority.";
/// Make the empty cells of a selection remove what is there, or leave it alone. Run
/// inside an edit named "Placement instructions".
pub fn mark_gaps(w: &mut World, selection: Area, clear: bool) -> Result {
    w.intent.mark(selection, clear, "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::block;

    #[test]
    fn names_and_questions() {
        assert_eq!(file_stem("Tøwn: hall / 2.v1"), "T_wn_ hall _ 2.v1");
        assert_eq!(file_stem(&"a".repeat(200)).len(), 140);
        assert_eq!(clear_question(0), None);
        let text = clear_question(37_031).unwrap().text;
        assert_eq!(text, "Placement can remove existing blocks in 37,031 empty cells.");
        let mut w = World::default();
        w.put(Pos::ZERO, block("stone")).unwrap();
        w.intent.mark(Area::new(Pos::ZERO, Pos::X), true, "").unwrap();
        let text = placement_question(&w, Area::new(Pos::ZERO, Pos::new(3, 0, 0))).unwrap();
        assert_eq!(text, "1 placed   ·   1 cleared   ·   2 untouched");
    }
}
