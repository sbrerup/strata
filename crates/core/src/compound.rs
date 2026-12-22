//! The fields of a compound, in the order of their names.

use crate::Tag;
use std::iter::Map;
use std::{slice, vec};

/// A plain list, because a file of a few kilobytes can hold millions of compounds with one
/// field each. Hardly any has more than twenty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compound(Vec<(String, Tag)>);

type Field = (String, Tag);
impl Compound {
    pub const fn new() -> Self {
        Self(Vec::new())
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Where a field is, or where it belongs.
    fn find(&self, key: &str) -> Result<usize, usize> {
        self.0.binary_search_by(|(name, _)| name.as_str().cmp(key))
    }
    pub fn contains_key(&self, key: &str) -> bool {
        self.find(key).is_ok()
    }
    pub fn get(&self, key: &str) -> Option<&Tag> {
        self.find(key).ok().map(|i| &self.0[i].1)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Tag> {
        self.find(key).ok().map(|i| &mut self.0[i].1)
    }
    /// The field, which starts as an empty compound when it was missing.
    pub fn field(&mut self, key: &str) -> &mut Tag {
        let i = self.find(key).unwrap_or_else(|i| {
            self.0.insert(i, (key.to_owned(), Tag::default()));
            i
        });
        &mut self.0[i].1
    }
    pub fn insert(&mut self, key: String, value: Tag) -> Option<Tag> {
        match self.find(&key) {
            Ok(i) => Some(std::mem::replace(&mut self.0[i].1, value)),
            Err(i) => {
                self.0.insert(i, (key, value));
                None
            }
        }
    }
    pub fn remove(&mut self, key: &str) -> Option<Tag> {
        self.find(key).ok().map(|i| self.0.remove(i).1)
    }
    pub fn iter(&self) -> Iter<'_> {
        self.0.iter().map(|(key, value)| (key, value))
    }
    pub fn keys(&self) -> impl ExactSizeIterator<Item = &String> {
        self.0.iter().map(|f| &f.0)
    }
    pub fn values(&self) -> impl ExactSizeIterator<Item = &Tag> {
        self.0.iter().map(|f| &f.1)
    }
    pub fn values_mut(&mut self) -> impl ExactSizeIterator<Item = &mut Tag> {
        self.0.iter_mut().map(|f| &mut f.1)
    }
}
/// In any order. The last of several with the same name counts.
impl From<Vec<Field>> for Compound {
    fn from(mut fields: Vec<Field>) -> Self {
        if !fields.is_sorted_by(|a, b| a.0 < b.0) {
            fields.sort_by(|a, b| a.0.cmp(&b.0));
            fields.dedup_by(|later, kept| {
                let same = later.0 == kept.0;
                if same {
                    std::mem::swap(later, kept);
                }
                same
            });
        }
        fields.shrink_to_fit();
        Self(fields)
    }
}
impl FromIterator<Field> for Compound {
    fn from_iter<T: IntoIterator<Item = Field>>(fields: T) -> Self {
        Vec::from_iter(fields).into()
    }
}
impl Extend<Field> for Compound {
    fn extend<T: IntoIterator<Item = Field>>(&mut self, fields: T) {
        let mut all = std::mem::take(&mut self.0);
        all.extend(fields);
        *self = all.into();
    }
}
type Iter<'a> = Map<slice::Iter<'a, Field>, fn(&'a Field) -> (&'a String, &'a Tag)>;
impl<'a> IntoIterator for &'a Compound {
    type Item = (&'a String, &'a Tag);
    type IntoIter = Iter<'a>;
    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}
impl IntoIterator for Compound {
    type Item = Field;
    type IntoIter = vec::IntoIter<Field>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_a_sorted_map() {
        let mut seed = 7u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) % n
        };
        let (mut ours, mut theirs) = (Compound::new(), std::collections::BTreeMap::new());
        for i in 0..3000 {
            let key = format!("k{}", next(40));
            let value = Tag::Int(i);
            match next(5) {
                0 => assert_eq!(ours.remove(&key), theirs.remove(&key)),
                1 => {
                    let more: Vec<_> = (0..next(9)).map(|n| (format!("k{}", next(40)), n.into())).collect();
                    let more = more.into_iter().map(|(k, n): (String, i64)| (k, Tag::Long(n)));
                    let more: Vec<_> = more.collect();
                    ours.extend(more.clone());
                    theirs.extend(more);
                }
                2 => assert_eq!(ours.field(&key), theirs.entry(key).or_default()),
                _ => assert_eq!(ours.insert(key.clone(), value.clone()), theirs.insert(key, value)),
            }
            assert!(ours.iter().eq(theirs.iter()));
            let key = format!("k{}", next(40));
            assert_eq!(
                (ours.get(&key), ours.contains_key(&key)),
                (theirs.get(&key), theirs.contains_key(&key))
            );
        }
    }
}
