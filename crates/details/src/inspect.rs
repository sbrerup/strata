//! What the Details panel works on: the blocks and objects it lists, and one edit
//! of each. A window and a test drive the same code.

use crate::blocks::BlockForm;
use crate::changes::changed_details;
use crate::furniture::{Kind, ObjectForm, Spot, create, spot};
use std::collections::BTreeSet;
use std::sync::Arc;
use strata_core::objects::{editable_tile, entity_cell, entity_inside};
use strata_core::survey::{Survey, site_block};
use strata_core::{Area, DIRS, Id, Pos, Result, Tag, World, coords, fail, local, nbt, spoken};

/// Names of the undo steps.
pub const BLOCK_EDIT: &str = "Block details";
pub const OBJECT_EDIT: &str = "Furniture";
pub const OBJECT_MOVE: &str = "Move furnishing";

pub const NO_BLOCKS: &str = "Place or select a sign, banner, chest, barrel, shulker box, hopper, dropper or \
    dispenser to edit it here.";
pub const TOO_MANY_BLOCKS: &str = "Select a smaller area to edit individual details.";
pub const FITS: &str = "Green marks the footprint. Blue marks the supporting block.";
const MAX_BLOCKS: usize = 10_000;
/// Java 1.21.5, which first stored text as data. Before, it was JSON inside a string.
const PLAIN_TEXT: i32 = 4325;

fn is_json(text: Option<&Tag>) -> bool {
    text.and_then(Tag::as_str).is_some_and(|s| s.starts_with(['{', '[', '"']))
}
/// "Oak Sign    ·    4  62  5"
pub fn block_label(id: Id, p: Pos) -> String {
    format!("{}    ·    {}", id.title(), coords(p, "  "))
}
/// "Text display    ·    3  62  7"
pub fn object_label(object: &Tag) -> String {
    let place = entity_cell(object).map_or_else(String::new, |p| coords(p, "  "));
    let name = Kind::of(object).map_or_else(|| object.text("id").to_owned(), Kind::label);
    format!("{}    ·    {place}", spoken(&name))
}

/// Every block in the area whose contents can be edited, from the bottom up: those of
/// the design and the visible ones of the site. Refused when there are too many to list.
pub fn editable_blocks(w: &World, survey: Option<&Survey>, area: Area) -> Result<Vec<Pos>> {
    let mut seen = vec![None; usize::from(u16::MAX) + 1];
    let mut editable = |id: Id| *seen[usize::from(id.0)].get_or_insert_with(|| !editable_tile(id).is_empty());
    let mut found = Vec::new();
    let mut collect = |source: &World, visible: &dyn Fn(Pos) -> bool| {
        for (key, chunk) in source.sections_in(area) {
            // Most sections hold none, and their list of states tells.
            if !chunk.states().into_iter().any(&mut editable) {
                continue;
            }
            for (i, _) in chunk.blocks().filter(|(_, id)| editable(*id)) {
                let p = key * 16 + local(i);
                if area.has(p) && found.len() <= MAX_BLOCKS && visible(p) {
                    found.push(p);
                }
            }
        }
    };
    collect(w, &|_| true);
    if let Some(survey) = survey {
        collect(&survey.terrain, &|p| w.get(p).is_air() && !w.intent.clears(p));
    }
    if found.len() > MAX_BLOCKS {
        fail!("{TOO_MANY_BLOCKS}");
    }
    found.sort_unstable_by_key(|p| (p.y, p.z, p.x));
    Ok(found)
}
/// Objects with a form, by their place in `World::entities`.
pub fn editable_objects(w: &World, area: Option<Area>) -> Vec<usize> {
    let listed = |object: &Tag| {
        Kind::of(object).is_some()
            && entity_cell(object).is_some()
            && area.is_none_or(|a| entity_inside(object, a))
    };
    w.entities.iter().enumerate().filter(|(_, e)| listed(e)).map(|(i, _)| i).collect()
}

/// What the pointer was on when the panel opened.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Target {
    pub cell: Pos,
    /// Out of the face that was hit.
    pub normal: Option<Pos>,
    pub object: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Existing(usize),
    Add(Kind),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Blocks,
    Furniture,
}
/// What the panel shows first.
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    pub page: Page,
    /// Or the reason why none are listed.
    pub blocks: Result<Vec<Pos>>,
    /// Place in `blocks`.
    pub block: usize,
    pub objects: Vec<usize>,
    pub object: Choice,
    /// Where a new object starts and what it faces.
    pub at: Pos,
    pub normal: Pos,
    /// Names and areas for the light check, the best one first.
    pub floors: Vec<(String, Area)>,
}
impl Opening {
    /// `everything` is what the view shows, and `rest` the cell to use when nothing is
    /// selected or pointed at.
    pub fn new(
        w: &World,
        survey: Option<&Survey>,
        everything: Area,
        target: Option<Target>,
        rest: Pos,
    ) -> Self {
        let area = if target.is_some() { everything } else { w.selection.unwrap_or(everything) };
        let picked = target.map(|t| t.cell).or(w.selection.map(|s| s.lo)).unwrap_or(rest);
        let normal = target.and_then(|t| t.normal).unwrap_or(DIRS[2]);
        let occupied = !site_block(w, survey, picked).is_air();
        let blocks = match editable_blocks(w, survey, area) {
            Ok(none) if none.is_empty() => Err(strata_core::Error::new(NO_BLOCKS)),
            // One that was clicked opens, however many others there are.
            Err(_) if target.is_some() && !editable_tile(site_block(w, survey, picked)).is_empty() => {
                Ok(vec![picked])
            }
            listed => listed,
        };
        let block = blocks.as_ref().ok().and_then(|b| b.iter().position(|p| *p == picked));
        let objects = editable_objects(w, w.selection.filter(|_| target.is_none()));
        let object = match target {
            Some(t) => match t.object.filter(|i| objects.contains(i)) {
                Some(i) => Choice::Existing(i),
                None => Choice::Add(Kind::ArmorStand),
            },
            None => objects.first().map_or(Choice::Add(Kind::ArmorStand), |i| Choice::Existing(*i)),
        };
        let furniture = target.is_some_and(|t| t.object.is_some() || block.is_none());
        let mut floors = Vec::new();
        if let Some(selection) = w.selection {
            floors.push(("Selection".to_owned(), selection));
        } else {
            let levels: BTreeSet<i32> = w.entities.iter().filter_map(entity_cell).map(|p| p.y - 1).collect();
            if let (Some(low), Some(high)) = (levels.first(), levels.last()) {
                let (mut lo, mut hi) = (everything.lo, everything.hi);
                (lo.y, hi.y) = (*low, *high);
                floors.push((format!("Below furniture · Y {low} to {high}"), Area { lo, hi }));
            }
            floors.push(("Full visible site".to_owned(), everything));
        }
        Self {
            page: if blocks.is_err() || furniture { Page::Furniture } else { Page::Blocks },
            blocks,
            block: block.unwrap_or(0),
            objects,
            object,
            at: if occupied { picked + normal } else { picked },
            normal,
            floors,
        }
    }
}

/// One undo step may replace contents on purpose. Its caller already showed what changes.
fn allow_change(w: &mut World) {
    if let Some(edit) = &mut w.active {
        edit.allow_detail_change = true;
    }
}

/// The contents of one block while they are being edited.
#[derive(Clone, Debug)]
pub struct BlockEdit {
    pub cell: Pos,
    pub id: Id,
    pub form: BlockForm,
    opened: BlockForm,
    original: Tag,
    stored: Option<Arc<Tag>>,
}
impl BlockEdit {
    pub fn open(w: &World, survey: Option<&Survey>, cell: Pos) -> Result<Self> {
        let id = site_block(w, survey, cell);
        let kind = editable_tile(id);
        if kind.is_empty() {
            fail!("{NO_BLOCKS}");
        }
        let source = match survey {
            Some(s) if w.get(cell).is_air() => &s.terrain,
            _ => w,
        };
        let stored = source.tile(cell).cloned();
        let mut original = stored.as_deref().cloned().unwrap_or_default();
        let known = original.text("id");
        if original.has("id") && !["", kind].contains(&known.strip_prefix("minecraft:").unwrap_or(known)) {
            fail!("This block has an unsupported data type. Its data is protected.");
        }
        original.set("id", format!("minecraft:{kind}"));
        let mut lines = ["front_text", "back_text"]
            .into_iter()
            .filter_map(|side| original.get(side))
            .flat_map(|side| side.list_of("messages"));
        if source.data_version < PLAIN_TEXT && lines.any(|line| is_json(Some(line))) {
            fail!("This sign uses structured, filtered or legacy text. Its original data is protected.");
        }
        let opened = BlockForm::from_tag(&original)?;
        Ok(Self { cell, id, form: opened.clone(), opened, original, stored })
    }
    /// The data to store, or None when nothing was changed.
    pub fn result(&self) -> Result<Option<Tag>> {
        if self.form == self.opened {
            return Ok(None);
        }
        self.form.write(&self.original).map(Some)
    }
    /// A line for each change, or why the contents cannot be stored.
    pub fn changes(&self) -> Result<String> {
        // Compare with an untouched form, so that filling in what a blank sign leaves
        // out does not look like an edit.
        Ok(match self.result()? {
            Some(after) => changed_details(&self.opened.write(&self.original)?, &after),
            None => String::new(),
        })
    }
    /// Store the contents during an edit named `BLOCK_EDIT`. A block of the site becomes
    /// part of the design. False when there was nothing to store.
    pub fn save(&self, w: &mut World, survey: Option<&Survey>) -> Result<bool> {
        let Some(data) = self.result()? else { return Ok(false) };
        nbt::encode(&data)?; // What a file cannot hold must not get into the project.
        let now = match survey {
            Some(s) if w.get(self.cell).is_air() => s.terrain.tile(self.cell),
            _ => w.tile(self.cell),
        };
        if site_block(w, survey, self.cell) != self.id || now != self.stored.as_ref() {
            fail!("This block changed in the meantime. Open it again to edit it.");
        }
        allow_change(w);
        w.put_with(self.cell, self.id, Some(Arc::new(data)))?;
        Ok(true)
    }
}

/// One object while it is being edited, or a new one.
#[derive(Clone, Debug)]
pub struct ObjectEdit {
    /// Place in `World::entities`, or None for a new object.
    pub index: Option<usize>,
    pub form: ObjectForm,
    opened: ObjectForm,
    original: Tag,
}
impl ObjectEdit {
    pub fn open(w: &World, index: usize) -> Result<Self> {
        let Some(original) = w.entities.get(index).cloned() else { fail!("This object is no longer there.") };
        if w.data_version < PLAIN_TEXT && is_json(original.get("text")) {
            fail!("Formatted display text is protected.");
        }
        let opened = ObjectForm::from_tag(&original)?;
        Ok(Self { index: Some(index), form: opened.clone(), opened, original })
    }
    /// See `furniture::create`.
    pub fn new(kind: Kind, at: Pos, normal: Pos, material: Id) -> Result<Self> {
        let original = create(kind, at, normal, material);
        let opened = ObjectForm::from_tag(&original)?;
        Ok(Self { index: None, form: opened.clone(), opened, original })
    }
    /// The object to store, or None when nothing was changed.
    pub fn result(&self) -> Result<Option<Tag>> {
        if self.index.is_some() && self.form == self.opened {
            return Ok(None);
        }
        self.form.write(&self.original).map(Some)
    }
    /// A line for each change. Empty for a new object.
    pub fn changes(&self) -> Result<String> {
        Ok(match self.result()? {
            Some(after) if self.index.is_some() => changed_details(&self.original, &after),
            _ => String::new(),
        })
    }
    /// The cells to show for the object as it is in the form, and what is wrong with them.
    pub fn spot(&self, w: &World, survey: Option<&Survey>, clip: Option<i32>) -> Result<Spot> {
        let next = self.result()?;
        let next = next.as_ref().unwrap_or(&self.original);
        let Some(cell) = entity_cell(next) else { fail!("The object is outside the project.") };
        let mut out = spot(w, survey, next, self.index, clip);
        let before = self.index.and_then(|_| entity_cell(&self.original));
        let hidden = |p: Pos| clip.is_some_and(|y| p.y > y);
        if out.problem.is_none() && (hidden(cell) || before.is_some_and(hidden)) {
            out.problem = Some("Turn off Clip Y to edit an object above the visible layers.".to_owned());
        }
        Ok(out)
    }
    fn check_unchanged(&self, w: &World) -> Result {
        if self.index.is_some_and(|i| w.entities.get(i) != Some(&self.original)) {
            fail!("This object changed in the meantime. Open it again to edit it.");
        }
        Ok(())
    }
    /// Store the object during an edit named `OBJECT_EDIT`. A new one goes to the end of
    /// the list. False when there was nothing to store.
    pub fn save(&self, w: &mut World, survey: Option<&Survey>, clip: Option<i32>) -> Result<bool> {
        let Some(object) = self.result()? else { return Ok(false) };
        nbt::encode(&object)?;
        self.check_unchanged(w)?;
        if let Some(problem) = self.spot(w, survey, clip)?.problem {
            fail!("{problem}");
        }
        allow_change(w);
        match self.index.and_then(|i| w.entities_mut().get_mut(i)) {
            Some(place) => *place = object,
            None => w.entities_mut().push(object),
        }
        Ok(true)
    }
    /// Take the object out during an edit named `OBJECT_EDIT`.
    pub fn delete(&self, w: &mut World) -> Result {
        self.check_unchanged(w)?;
        if let Some(i) = self.index {
            remove_object(w, i);
        }
        Ok(())
    }
}
/// Swap one object for a changed version, such as one from `furniture::moved` or
/// `furniture::turned`, during an edit.
pub fn replace_object(w: &mut World, index: usize, object: Tag) -> Result {
    if index >= w.entities.len() {
        fail!("This object is no longer there.");
    }
    allow_change(w);
    w.entities_mut()[index] = object;
    Ok(())
}
/// Take one object out, during an edit.
pub fn remove_object(w: &mut World, index: usize) {
    if index < w.entities.len() {
        allow_change(w);
        w.entities_mut().remove(index);
    }
}
