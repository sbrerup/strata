//! Objects that Strata put on the site earlier. Pasting can only add objects, so every
//! change to one of these is kept out of deliveries and confirmed one by one.

use crate::manifest::general;
use rustc_hash::FxHashMap;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use strata_core::objects::entity_cell;
use strata_core::site::object_key;
use strata_core::{Map, Result, Set, Tag, World, fail, nbt};

type Key = [u8; 32];

/// One installed object on the site that no longer matches the design.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectChange {
    /// As it was agreed.
    pub agreed: Tag,
    /// As it stands now.
    pub incoming: Tag,
    /// What should replace it. None removes it.
    pub proposed: Option<Tag>,
    /// Its place in the list of objects of the incoming survey.
    pub index: usize,
    /// Several objects could be meant, so a person has to look.
    pub ambiguous: bool,
}
impl ObjectChange {
    pub fn removal(&self) -> bool {
        self.proposed.is_none()
    }
    pub fn instructions(&self) -> String {
        let mut text = if self.ambiguous { "Check identity and count. " } else { "" }.to_owned();
        text += if self.removal() { "Remove " } else { "Replace " };
        text += &format!("survey object #{}  ·  {}", self.index + 1, describe_detail(Some(&self.incoming)));
        if let Some(to) = &self.proposed {
            text += &format!("\nWith {}", describe_detail(Some(to)));
        }
        text
    }
    /// What a saved decision was made on.
    pub fn fingerprint(&self) -> Result<Key> {
        let mut task = Tag::map([("From", self.incoming.clone()), ("Index", (self.index as i32).into())]);
        if let Some(to) = &self.proposed {
            task.set("To", to.clone());
        }
        Ok(Sha256::digest(nbt::encode(&task)?).into())
    }
}

fn number_text(tag: &Tag) -> Option<String> {
    Some(match tag {
        Tag::Float(v) => general(f64::from(*v), 8),
        Tag::Double(v) => general(*v, 15),
        _ => tag.as_i64()?.to_string(),
    })
}
fn value_text(tag: &Tag) -> String {
    match tag {
        Tag::Text(s) => s.clone(),
        Tag::List(list) => {
            format!("[{}]", list.items.iter().map(value_text).collect::<Vec<_>>().join(", "))
        }
        Tag::Map(fields) => {
            let field = |(name, value): (&String, &Tag)| format!("{name}={}", value_text(value));
            fields.iter().map(field).collect::<Vec<_>>().join("  ")
        }
        Tag::Bytes(b) => b.iter().map(|n| format!("{n:02x}")).collect(),
        Tag::Ints(v) => v.iter().map(|n| format!("{n:08x}")).collect(),
        Tag::Longs(v) => v.iter().map(|n| format!("{n:016x}")).collect(),
        _ => number_text(tag).unwrap_or_default(),
    }
}
/// The fields of an object or of block data in one line.
pub fn describe_detail(data: Option<&Tag>) -> String {
    let Some(data) = data else { return "No object".into() };
    let mut out = Vec::new();
    let id = data.text("id");
    if !id.is_empty() {
        out.push(id.rsplit(':').next().unwrap_or(id).to_owned());
    }
    let mut rest = data.clone();
    ["id", "x", "y", "z"].iter().for_each(|k| drop(rest.remove(k)));
    for key in [
        "Pos",
        "pos",
        "Rotation",
        "Facing",
        "facing",
        "text",
        "front_text",
        "back_text",
        "equipment",
        "Items",
        "items",
        "Item",
        "item",
        "Pose",
    ] {
        let Some(value) = rest.remove(key) else { continue };
        let value = value_text(&value);
        out.push(match key {
            "Pos" | "pos" => value.trim_matches(['[', ']']).to_owned(),
            _ => format!("{key}={value}"),
        });
    }
    if rest.fields().is_some_and(|f| !f.is_empty()) {
        out.push(value_text(&rest));
    }
    out.join("  ·  ")
}

/// The fields that differ, one on each line. Slots are compared by number, since one
/// more item can move all the others in the list.
pub fn changed_details(before: &Tag, after: &Tag) -> String {
    let mut lines = Vec::new();
    walk_changes(&mut lines, "", before, after);
    lines.join("\n")
}
fn changed_line(lines: &mut Vec<String>, field: String, before: Option<&Tag>, after: Option<&Tag>) {
    if before != after {
        let show = |t: Option<&Tag>| t.map_or("Empty".into(), value_text);
        lines.push(format!("{field}    {}  →  {}", show(before), show(after)));
    }
}
fn walk_changes(lines: &mut Vec<String>, prefix: &str, before: &Tag, after: &Tag) {
    let slots = |list: Option<&Tag>| {
        let mut contents = Tag::default();
        for item in list.map_or(&[][..], Tag::items) {
            contents.set(&format!("Slot {}", item.int("Slot", 0)), item.clone());
        }
        contents
    };
    let fields = [before, after].into_iter().filter_map(Tag::fields);
    let keys: BTreeSet<&String> = fields.flat_map(|f| f.keys()).collect();
    for key in keys {
        let (a, b) = (before.get(key), after.get(key));
        if a == b || key == "UUID" {
            continue;
        }
        let rows = |t: Option<&Tag>| t.map_or(0, |t| t.items().len());
        match (a, b) {
            _ if key == "Items" => walk_changes(lines, prefix, &slots(a), &slots(b)),
            _ if key == "messages" && rows(a) == rows(b) => {
                for i in 0..rows(a) {
                    let row = |t: Option<&'_ Tag>| t.and_then(|t| t.items().get(i)).cloned();
                    changed_line(lines, format!("{prefix}line {}", i + 1), row(a).as_ref(), row(b).as_ref());
                }
            }
            (Some(a @ Tag::Map(_)), Some(b @ Tag::Map(_))) => {
                walk_changes(lines, &format!("{prefix}{key} · "), a, b);
            }
            _ => changed_line(lines, format!("{prefix}{key}"), a, b),
        }
    }
}

fn signature(e: &Tag) -> Result<Key> {
    object_key([e])
}
/// Whatever identity the object has, or nothing.
fn identity(e: &Tag) -> Result<Vec<u8>> {
    let mut id = Tag::default();
    for key in ["UUID", "uuid", "UUIDMost", "UUIDLeast"] {
        if let Some(value) = e.get(key) {
            id.set(key, value.clone());
        }
    }
    if id.fields().is_some_and(|f| f.is_empty()) { Ok(Vec::new()) } else { nbt::encode(&id) }
}
/// The object wherever it stands.
fn payload(e: &Tag) -> Result<Key> {
    let mut e = e.clone();
    ["Pos", "pos", "block_pos", "TileX", "TileY", "TileZ"].iter().for_each(|k| drop(e.remove(k)));
    signature(&e)
}

/// What identifies an object, worked out once.
struct Marks {
    signature: Key,
    identity: Vec<u8>,
    payload: Key,
    cell: Option<strata_core::Pos>,
}
impl Marks {
    fn of(e: &Tag) -> Result<Self> {
        let (signature, identity, payload) = (signature(e)?, identity(e)?, payload(e)?);
        Ok(Self { signature, identity, payload, cell: entity_cell(e) })
    }
}
/// The objects of one world. Matches are reserved one by one and never by place, so two
/// displays on one block are never taken for each other.
struct Index<'a> {
    objects: &'a [Tag],
    marks: Vec<Marks>,
    exact: FxHashMap<Key, Vec<usize>>,
    ids: FxHashMap<Vec<u8>, Vec<usize>>,
    moved: FxHashMap<Key, Vec<usize>>,
    cells: Map<Vec<usize>>,
    taken: Vec<bool>,
    /// Left out of the groups, since an installed object or a change covers it.
    hidden: Vec<bool>,
}
impl<'a> Index<'a> {
    fn new(objects: &'a [Tag]) -> Result<Self> {
        let mut out = Self {
            objects,
            marks: objects.iter().map(Marks::of).collect::<Result<_>>()?,
            exact: FxHashMap::default(),
            ids: FxHashMap::default(),
            moved: FxHashMap::default(),
            cells: Map::default(),
            taken: vec![false; objects.len()],
            hidden: vec![false; objects.len()],
        };
        for (i, m) in out.marks.iter().enumerate() {
            let Some(cell) = m.cell else { fail!("Cannot match a survey object without a valid position.") };
            out.exact.entry(m.signature).or_default().push(i);
            out.moved.entry(m.payload).or_default().push(i);
            out.cells.entry(cell).or_default().push(i);
            if !m.identity.is_empty() {
                out.ids.entry(m.identity.clone()).or_default().push(i);
            }
        }
        Ok(out)
    }
    fn first(&self, candidates: Option<&Vec<usize>>) -> Option<usize> {
        candidates?.iter().copied().find(|i| !self.taken[*i])
    }
    /// The only one left, if there is just one.
    fn only(&self, candidates: Option<&Vec<usize>>) -> Option<usize> {
        let mut left = candidates?.iter().copied().filter(|i| !self.taken[*i]);
        left.next().filter(|_| left.next().is_none())
    }
    fn same_identity(&self, m: &Marks) -> Option<usize> {
        self.only(self.ids.get(&m.identity))
    }
    fn identical(&self, m: &Marks) -> Option<usize> {
        let same = self.same_identity(m).filter(|i| self.marks[*i].signature == m.signature);
        same.or_else(|| self.first(self.exact.get(&m.signature)))
    }
    fn moved(&self, m: &Marks) -> Option<usize> {
        self.only(self.moved.get(&m.payload))
    }
    fn neighbor(&self, m: &Marks) -> Option<usize> {
        self.only(self.cells.get(&m.cell?))
    }
    fn reserve(&mut self, i: usize, hide: bool) {
        self.taken[i] = true;
        self.hidden[i] = hide;
    }
}

/// Objects at one attachment cell: agreed, incoming and proposed.
pub type Groups = Map<[Vec<Tag>; 3]>;

#[derive(Default)]
pub(crate) struct Installations {
    pub changes: Vec<ObjectChange>,
    /// Pairs of the design's object and the one on site, for the next baseline.
    pub installed: Vec<Tag>,
    /// Cells of installed objects that have gone without a trace.
    pub missing: Set,
    /// All other objects.
    pub groups: Groups,
}
/// Tell changes of installed objects from additions and from the owner's own objects.
pub(crate) fn compare_installations(
    design: &World,
    installed: &[Tag],
    agreed: &World,
    incoming: &World,
) -> Result<Installations> {
    let mut out = Installations::default();
    let mut previous = Index::new(&agreed.entities)?;
    let mut live = Index::new(&incoming.entities)?;
    let mut draft = Index::new(&design.entities)?;

    let nothing = Tag::default();
    let side = |pair: &'_ Tag, key: &str| pair.get(key).cloned().unwrap_or_else(|| nothing.clone());
    struct Pair {
        observed: Tag,
        old: Marks,
        wanted: Marks,
        prior: usize,
    }
    let mut pairs = Vec::with_capacity(installed.len());
    for pair in installed {
        let (observed, wanted) = (side(pair, "Observed"), side(pair, "Design"));
        let (old, wanted) = (Marks::of(&observed)?, Marks::of(&wanted)?);
        let prior = previous.identical(&old).filter(|_| wanted.cell.is_some());
        let Some(prior) = prior.filter(|_| wanted.signature == old.signature) else {
            fail!("The agreed installation record no longer matches its survey.")
        };
        previous.reserve(prior, true);
        pairs.push(Pair { observed, old, wanted, prior });
    }

    // The owner's objects come first, even when the import renewed every identity. One
    // that was there before never becomes an installation.
    for i in 0..previous.objects.len() {
        if previous.taken[i] {
            continue;
        }
        let Some(j) = live.identical(&previous.marks[i]) else {
            if let Some(kept) = live.same_identity(&previous.marks[i]) {
                live.reserve(kept, false);
            }
            continue;
        };
        let k = draft.identical(&previous.marks[i]);
        previous.reserve(i, k.is_none());
        live.reserve(j, k.is_none());
        if let Some(k) = k {
            draft.reserve(k, false);
        }
    }

    // Find each installed object in this revision of the design. A paste may have renewed
    // the identities, so strong matches go first over all pairs.
    let context = draft.taken.clone();
    let mut target: Vec<Option<usize>> = vec![None; pairs.len()];
    for find in [Index::same_identity, Index::identical, Index::moved, Index::neighbor] {
        for (pair, target) in pairs.iter().zip(&mut target).filter(|(_, t)| t.is_none()) {
            *target = find(&draft, &pair.wanted);
            if let Some(k) = *target {
                draft.reserve(k, false);
            }
        }
    }

    // A target that is on site is done. More copies of it are dealt with below.
    let mut present = vec![false; draft.objects.len()];
    let mut completed: FxHashMap<Key, usize> = FxHashMap::default();
    for k in (0..draft.objects.len()).filter(|k| !context[*k]) {
        let Some(j) = live.identical(&draft.marks[k]) else { continue };
        live.reserve(j, false);
        present[k] = true;
        completed.insert(draft.marks[k].signature, k);
        let pair = [("Design", draft.objects[k].clone()), ("Observed", live.objects[j].clone())];
        out.installed.push(Tag::map(pair));
    }

    // Then the old versions, exact ones before any guess.
    let mut sources: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    for pair in &pairs {
        let j = live.identical(&pair.old);
        if let Some(j) = j {
            live.reserve(j, false);
        }
        sources.push(j);
    }
    let mut superseded: FxHashMap<Key, usize> = FxHashMap::default();
    for (i, pair) in pairs.iter().enumerate() {
        superseded.insert(pair.old.signature, i);
        let k = target[i];
        let done = k.is_some_and(|k| present[k]);
        if k.is_some_and(|k| done && draft.marks[k].signature == pair.old.signature) {
            previous.hidden[pair.prior] = false;
        }
        let copies = live.exact.get(&pair.old.signature).map_or(0, Vec::len);
        let mut ambiguous = done || copies > 1;
        let mut found = sources[i].or_else(|| live.same_identity(&pair.old));
        if found.is_none() && k.is_some() && !done {
            // A half finished move can leave a new identity in the wrong place. Never
            // offer another paste on top of it.
            let there = pair.old.cell.and_then(|p| live.cells.get(&p)).into_iter().flatten().copied();
            let same_kind = |j: &usize| live.objects[*j].text("id") == pair.observed.text("id");
            found = live.moved(&pair.old).or_else(|| there.filter(|j| !live.taken[*j]).find(same_kind));
            ambiguous |= found.is_some();
        }
        if let Some(index) = found {
            let k = k.filter(|_| !done);
            out.changes.push(ObjectChange {
                agreed: pair.observed.clone(),
                incoming: live.objects[index].clone(),
                proposed: k.map(|k| draft.objects[k].clone()),
                index,
                ambiguous,
            });
            live.reserve(index, true);
            if let Some(k) = k {
                draft.reserve(k, true);
            }
        } else if let (Some(k), false) = (k, done) {
            out.missing.extend(draft.marks[k].cell);
        }
    }
    for index in 0..live.objects.len() {
        if live.taken[index] {
            continue;
        }
        let key = &live.marks[index].signature;
        let old = superseded.get(key).map(|i| &pairs[*i].observed);
        let Some(agreed) = old.or_else(|| completed.get(key).map(|k| &draft.objects[*k])).cloned() else {
            continue;
        };
        let incoming = live.objects[index].clone();
        out.changes.push(ObjectChange { agreed, incoming, proposed: None, index, ambiguous: true });
        live.reserve(index, true);
    }

    for (column, index) in [&previous, &live, &draft].into_iter().enumerate() {
        for (i, e) in index.objects.iter().enumerate().filter(|(i, _)| !index.hidden[*i]) {
            if let Some(cell) = index.marks[i].cell {
                out.groups.entry(cell).or_default()[column].push(e.clone());
            }
        }
    }
    Ok(out)
}

/// Objects of the survey to draw next to the design. Those that the design has as well
/// are left out, copy by copy.
pub fn retained_objects<'a>(w: &World, terrain: &'a World) -> Result<Vec<&'a Tag>> {
    let mut proposed: BTreeMap<Key, usize> = BTreeMap::new();
    for e in w.entities.iter() {
        *proposed.entry(signature(e)?).or_default() += 1;
    }
    let mut out = Vec::new();
    for e in terrain.entities.iter() {
        match proposed.get_mut(&signature(e)?).filter(|n| **n > 0) {
            Some(n) => *n -= 1,
            None => out.push(e),
        }
    }
    Ok(out)
}
