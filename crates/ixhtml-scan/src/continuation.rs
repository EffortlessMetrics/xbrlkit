//! Inline XBRL 1.1 §§4 and 11. Resolve only the chain starting at the fact.
//! A nested fact's own continuedAt never splices text into its parent.
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

#[derive(Clone)]
pub(super) struct Location {
    pub member: usize,
    pub range: Range<usize>,
}

struct Link<'a, T> {
    location: Location,
    next: Option<&'a str>,
    value: T,
}

/// The semantic parser indexes XML nodes. Loose IXDS assembly indexes the
/// scanner's fragments across the supplied members, in the same ID space.
pub(super) struct Links<'a, T> {
    targets: BTreeMap<&'a str, Option<Link<'a, T>>>,
    other_ids: BTreeSet<&'a str>,
    references: BTreeMap<&'a str, usize>,
}

impl<'a, T: Copy> Links<'a, T> {
    pub fn new() -> Self {
        Self {
            targets: BTreeMap::new(),
            other_ids: BTreeSet::new(),
            references: BTreeMap::new(),
        }
    }

    pub fn other_id(&mut self, id: &'a str) {
        self.other_ids.insert(id);
    }

    pub fn reference(&mut self, next: Option<&'a str>) {
        if let Some(id) = next {
            *self.references.entry(id).or_default() += 1;
        }
    }

    pub fn insert(&mut self, id: &'a str, location: Location, next: Option<&'a str>, value: T) {
        self.targets
            .entry(id)
            .and_modify(|v| *v = None)
            .or_insert(Some(Link {
                location,
                next,
                value,
            }));
    }

    pub fn follow(&self, start: &Location, mut next: Option<&'a str>) -> Result<Vec<T>, String> {
        let mut parts = Vec::new();
        let mut seen = BTreeSet::new();
        let mut locations = vec![start];
        while let Some(id) = next {
            if !seen.insert(id) {
                return Err(format!("continuation cycle at '{id}'"));
            }
            if seen.len() > 256 {
                return Err("continuation chain exceeds 256 links".to_owned());
            }
            let link = self
                .targets
                .get(id)
                .ok_or_else(|| format!("missing continuation '{id}'"))?
                .as_ref()
                .ok_or_else(|| format!("duplicate continuation '{id}'"))?;
            if self.other_ids.contains(id) {
                return Err(format!(
                    "continuation id '{id}' also belongs to another element"
                ));
            }
            let here = &link.location;
            if locations.iter().any(|p| {
                p.member == here.member
                    && p.range.start < here.range.end
                    && here.range.start < p.range.end
            }) {
                return Err(format!("nested continuation '{id}'"));
            }
            locations.push(here);
            parts.push(link.value);
            next = link.next;
        }
        if let Some(id) = seen
            .into_iter()
            .find(|id| self.references.get(id).is_some_and(|n| *n > 1))
        {
            return Err(format!("continuation '{id}' is referenced more than once"));
        }
        Ok(parts)
    }
}
