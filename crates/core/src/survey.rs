//! The surveyed site under a design, and the areas nobody may touch.

use crate::format::{digest, load_file, load_project, project_bytes};
use crate::meta::{area, point, read_area, read_point};
use crate::objects::{delivery_bounds, entity_cell, entity_footprint, entity_support};
use crate::pattern::Stamp;
use crate::{Area, Clip, Id, Intent, Map, Pos, Result, Tag, Transform, World, fail, legal};
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, Weak};

pub use crate::site::validate_site_edit;

/// Where the survey is stored among the project's extensions.
pub const SURVEY: &str = "Survey";
const MAX_PROTECTED: usize = 4096;

#[derive(Clone, Debug, Default)]
pub struct Survey {
    pub name: String,
    /// World position of the lower corner after turning.
    pub anchor: Pos,
    /// Quarter turns in the lowest two bits, after a mirror along X when bit 2 is set.
    pub orientation: u8,
    /// Blocks and objects at their world positions.
    pub terrain: World,
    pub protected: Vec<Area>,
    pub index: ObjectIndex,
}
impl Survey {
    pub fn protects(&self, p: Pos) -> bool {
        self.protected.iter().any(|a| a.has(p))
    }
    /// Objects of the terrain that stand in a section or lean on something in it,
    /// as positions in `terrain.entities`.
    pub fn objects_in(&self, key: Pos) -> &[usize] {
        let build = || {
            let mut sections: Map<Vec<usize>> = Map::default();
            for (i, object) in self.terrain.entities.iter().enumerate() {
                let mut around = entity_footprint(object);
                if let (Some(p), Some(support)) = (entity_cell(object), entity_support(object)) {
                    around.include(around.moved(support - p));
                }
                around.sections().cells().for_each(|key| sections.entry(key).or_default().push(i));
            }
            sections
        };
        self.index.0.get_or_init(build).get(&key).map_or(&[], Vec::as_slice)
    }
}
/// Built when it is first needed.
#[derive(Clone, Debug, Default)]
pub struct ObjectIndex(OnceLock<Map<Vec<usize>>>);

/// The survey stored in a project. Decoding happens once for the same data.
pub fn survey(w: &World) -> Result<Option<Arc<Survey>>> {
    let Some(tag) = w.extensions.get(SURVEY) else { return Ok(None) };
    // The address answers most calls. After an edit of other project data only the
    // address changes, and after one of the protected areas the terrain stays.
    struct Known {
        owner: Weak<BTreeMap<String, Tag>>,
        terrain: [u8; 32],
        survey: Arc<Survey>,
    }
    static KNOWN: Mutex<VecDeque<Known>> = Mutex::new(VecDeque::new());
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let owner = Arc::downgrade(&w.extensions);
    if let Some(k) = known().iter().find(|k| k.owner.ptr_eq(&owner)) {
        return Ok(Some(k.survey.clone()));
    }
    let bytes: &[u8] = match tag.get("Terrain") {
        Some(Tag::Bytes(bytes)) => bytes,
        _ => &[],
    };
    let terrain = digest(bytes);
    let same = known().iter().find(|k| k.terrain == terrain).map(|k| k.survey.clone());
    let survey = Arc::new(read(tag, bytes, same.as_deref())?);
    let mut known = known();
    known.push_front(Known { owner, terrain, survey: survey.clone() });
    known.truncate(4);
    Ok(Some(survey))
}
fn read(tag: &Tag, bytes: &[u8], same: Option<&Survey>) -> Result<Survey> {
    let anchor = read_point(tag.get("Anchor"))?;
    let orientation = tag.int("Orientation", 0);
    let protected = tag.list_of("Protected");
    if !(0..8).contains(&orientation) || protected.len() > MAX_PROTECTED {
        fail!("Invalid survey orientation or protected regions");
    }
    let (terrain, index) = match same {
        Some(s) => (s.terrain.clone(), s.index.clone()),
        None => (load_project(bytes)?, ObjectIndex::default()),
    };
    if !terrain.extensions.is_empty() || terrain.count == 0 {
        fail!("Choose a nonempty survey without embedded projects.");
    }
    if terrain.entities.iter().any(|e| entity_cell(e).is_none()) {
        fail!("A surveyed object has no usable coordinates.");
    }
    Ok(Survey {
        name: tag.text("Name").to_owned(),
        anchor,
        orientation: orientation as u8,
        terrain,
        protected: protected.iter().map(|b| read_area(Some(b))).collect::<Result<_>>()?,
        index,
    })
}
/// The survey, for work that makes no sense without one.
pub fn attached_survey(w: &World) -> Result<Arc<Survey>> {
    match survey(w)? {
        Some(site) => Ok(site),
        None => fail!("Attach a survey first."),
    }
}
/// What will be at a cell: the design, a cleared cell, or the site.
pub fn site_block(w: &World, survey: Option<&Survey>, p: Pos) -> Id {
    match survey {
        Some(s) => over_site(w, &s.terrain, p),
        None => w.get(p),
    }
}
/// The same with only the blocks of the site.
pub fn over_site(w: &World, site: &World, p: Pos) -> Id {
    let id = w.get(p);
    if !id.is_air() {
        return id;
    }
    let ground = site.get(p);
    if ground.is_air() || w.intent.clears(p) { Id::AIR } else { ground }
}

/// A file to use as a survey. Its usual anchor is `delivery_bounds(&terrain).lo`.
pub fn load_terrain(path: &Path) -> Result<World> {
    let terrain = load_file(path)?.world;
    if terrain.count == 0 {
        fail!("No occupied site cells found.");
    }
    Ok(terrain)
}
fn areas(protected: &[Area]) -> Tag {
    Tag::list(protected.iter().map(|b| area(*b)).collect())
}
/// Put a site under the design, turned as asked and with its lower corner at the
/// anchor. The protected areas of an earlier survey stay.
pub fn attach_survey(w: &mut World, terrain: &World, anchor: Pos, orientation: u8) -> Result {
    if !legal(anchor) || orientation > 7 {
        fail!("Invalid survey anchor or orientation.");
    }
    if terrain.count == 0 {
        fail!("The survey must contain terrain.");
    }
    let protected = survey(w)?.map_or(Vec::new(), |s| s.protected.clone());
    let mut site =
        World { title: terrain.title.clone(), data_version: terrain.data_version, ..World::default() };
    let bounds = delivery_bounds(terrain);
    if orientation == 0 && anchor == bounds.lo {
        site.chunks = terrain.chunks.clone();
        site.count = terrain.count;
        site.entities = terrain.entities.clone();
    } else {
        let mut clip = Clip::copy(terrain, bounds, false)?;
        clip.world.intent = Intent::default();
        if orientation & 4 != 0 {
            clip.transform(Transform::MirrorX)?;
        }
        for _ in 0..orientation & 3 {
            clip.transform(Transform::Rotate)?;
        }
        clip.stamp(&mut site, anchor, Stamp { duplicate: false, include_parts: false, ..Stamp::default() })?;
    }
    let data = Tag::map([
        ("Anchor", point(anchor)),
        ("Orientation", i32::from(orientation).into()),
        ("Name", site.title.as_str().into()),
        ("Terrain", project_bytes(&site)?.into()),
        ("Protected", areas(&protected)),
    ]);
    w.extensions_mut().insert(SURVEY.into(), data);
    Ok(())
}
/// Take the site away again, with its protected areas.
pub fn detach_survey(w: &mut World) {
    if w.extensions.contains_key(SURVEY) {
        w.extensions_mut().remove(SURVEY);
    }
}
/// Protect an area, or stop protecting exactly that one. Its terrain stays the same
/// data to the last byte, as other project data refers to its fingerprint.
pub fn protect_area(w: &mut World, region: Area, protect: bool) -> Result {
    let Some(site) = survey(w)?.filter(|_| region.valid() && region.legal()) else {
        fail!("Select a valid survey region.");
    };
    let mut protected = site.protected.clone();
    if !protect {
        protected.retain(|b| *b != region);
    } else if !protected.contains(&region) {
        protected.push(region);
    }
    if protected.len() > MAX_PROTECTED {
        fail!("Limit protection to 4,096 regions.");
    }
    if let Some(data) = w.extensions_mut().get_mut(SURVEY) {
        data.set("Protected", areas(&protected));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block;

    fn at(x: i32, y: i32, z: i32) -> Pos {
        Pos::new(x, y, z)
    }
    fn strip() -> World {
        let mut w = World { title: "Strip".into(), ..World::default() };
        for p in Area::new(at(0, 60, 0), at(5, 60, 2)).cells() {
            w.put(p, block("dirt")).unwrap();
        }
        w.put(at(0, 61, 0), block("oak_stairs[facing=east]")).unwrap();
        let stand = Tag::map([
            ("id", "minecraft:armor_stand".into()),
            ("Pos", Tag::list([5.5, 61.0, 2.5].map(Tag::Double).into())),
        ]);
        w.entities_mut().push(stand);
        w
    }
    #[test]
    fn attach_turn_and_protect() {
        let mut w = World::default();
        assert!(survey(&w).unwrap().is_none());
        attach_survey(&mut w, &strip(), at(0, 60, 0), 0).unwrap();
        let site = survey(&w).unwrap().unwrap();
        assert_eq!((w.count, site.terrain.count, site.name.as_str()), (0, 19, "Strip"));
        assert_eq!(site_block(&w, Some(&site), at(3, 60, 1)), block("dirt"));
        w.intent.mark(Area::at(at(3, 60, 1)), true, "").unwrap();
        assert_eq!(site_block(&w, Some(&site), at(3, 60, 1)), Id::AIR);
        assert_eq!(site.objects_in(at(0, 3, 0)), [0], "the floor is in the section below");
        assert!(site.objects_in(at(0, 4, 0)).is_empty());

        // Not decoded again: for the same data, other data, and other protected areas.
        assert!(Arc::ptr_eq(&survey(&w).unwrap().unwrap(), &site));
        let chunk = |s: &Survey| s.terrain.chunks[&at(0, 3, 0)].clone();
        w.extensions_mut().insert("Notes".into(), Tag::default());
        assert!(Arc::ptr_eq(&chunk(&survey(&w).unwrap().unwrap()), &chunk(&site)));
        let terrain = w.extensions[SURVEY].get("Terrain").cloned();
        let path = Area::new(at(1, 60, 1), at(2, 60, 1));
        protect_area(&mut w, path, true).unwrap();
        protect_area(&mut w, path, true).unwrap();
        let locked = survey(&w).unwrap().unwrap();
        assert_eq!(locked.protected, [path]);
        assert!(locked.protects(path.lo) && !site.protects(path.lo));
        assert!(Arc::ptr_eq(&chunk(&locked), &chunk(&site)));
        assert_eq!(w.extensions[SURVEY].get("Terrain").cloned(), terrain);

        // Another survey keeps them.
        attach_survey(&mut w, &strip(), at(-9, 30, 0), 4 + 1).unwrap();
        let turned = survey(&w).unwrap().unwrap();
        assert_eq!((turned.protected.as_slice(), turned.orientation), (&[path][..], 5));
        assert_eq!(turned.terrain.bounds(), Area::new(at(-9, 30, 0), at(-7, 31, 5)));
        assert_eq!(turned.terrain.get(at(-7, 31, 5)), block("oak_stairs[facing=north]"));
        assert_eq!(entity_cell(&turned.terrain.entities[0]), Some(at(-9, 31, 0)));
        protect_area(&mut w, path, false).unwrap();
        assert!(survey(&w).unwrap().unwrap().protected.is_empty());
        let reopened = load_project(&project_bytes(&w).unwrap()).unwrap();
        assert_eq!(survey(&reopened).unwrap().unwrap().terrain.count, 19);
        detach_survey(&mut w);
        assert!(survey(&w).unwrap().is_none());
    }
    #[test]
    fn refusals() {
        let mut w = World::default();
        let text = |r: Result| r.unwrap_err().0;
        assert_eq!(text(protect_area(&mut w, Area::at(Pos::ZERO), true)), "Select a valid survey region.");
        assert_eq!(
            text(attach_survey(&mut w, &strip(), Pos::ZERO, 8)),
            "Invalid survey anchor or orientation."
        );
        assert_eq!(
            text(attach_survey(&mut w, &World::default(), Pos::ZERO, 0)),
            "The survey must contain terrain."
        );
        attach_survey(&mut w, &strip(), Pos::ZERO, 0).unwrap();
        assert_eq!(text(protect_area(&mut w, Area::EMPTY, true)), "Select a valid survey region.");
        let good = w.extensions[SURVEY].clone();
        let mut with = |key: &str, value: Tag| {
            let mut bad = good.clone();
            bad.set(key, value);
            w.extensions_mut().insert(SURVEY.into(), bad);
            survey(&w).unwrap_err().0
        };
        assert_eq!(with("Orientation", 8.into()), "Invalid survey orientation or protected regions");
        let many = Tag::list(vec![area(Area::at(Pos::ZERO)); 4097]);
        assert_eq!(with("Protected", many), "Invalid survey orientation or protected regions");
        assert_eq!(with("Anchor", Tag::default()), "Invalid project coordinate");
        let empty = project_bytes(&World::default()).unwrap();
        assert_eq!(with("Terrain", empty.into()), "Choose a nonempty survey without embedded projects.");
        let mut nested = strip();
        nested.extensions_mut().insert(SURVEY.into(), Tag::default());
        let nested = project_bytes(&nested).unwrap();
        assert_eq!(with("Terrain", nested.into()), "Choose a nonempty survey without embedded projects.");
        let mut lost = strip();
        lost.entities_mut()[0].remove("Pos");
        let lost = project_bytes(&lost).unwrap();
        assert_eq!(with("Terrain", lost.into()), "A surveyed object has no usable coordinates.");
    }
}
