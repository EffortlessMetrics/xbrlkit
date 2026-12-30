//! Resolve each complete declaration once. The first ID in each equivalence
//! class is a private group key, never a replacement for the reported ID.

mod period;

use crate::FilingRunInput;
use std::collections::{BTreeMap, BTreeSet};
use xbrlkit_contexts::{Context, DimensionalContainer};
use xbrlkit_inline::Unit;
use xbrlkit_taxonomy_types::{Dimension, DimensionTaxonomy};

#[derive(Default)]
pub(super) struct References<'a> {
    contexts: BTreeMap<&'a str, &'a str>,
    units: BTreeMap<&'a str, &'a str>,
}

fn representatives<'a, K: Ord>(
    items: impl Iterator<Item = (&'a str, K)>,
) -> BTreeMap<&'a str, &'a str> {
    let mut ids = BTreeMap::new();
    items
        .map(|(id, key)| (id, *ids.entry(key).or_insert(id)))
        .collect()
}

impl<'a> References<'a> {
    pub(super) fn new(input: &'a FilingRunInput<'_>) -> Self {
        // In particular, dropping arbitrary XML can make unequal contexts
        // look equal. Incomplete declarations can match only their own ID.
        let mut bad_contexts = BTreeSet::new();
        let mut bad_units = BTreeSet::new();
        for finding in input
            .report
            .findings
            .iter()
            .chain(input.members.iter().flat_map(|member| &member.findings))
        {
            let Some(id) = finding.subject.as_deref() else {
                continue;
            };
            match finding.rule_id.as_str() {
                "XBRL.CONTEXT.DROPPED_CONTENT"
                | "XBRL.CONTEXT.DUPLICATE_ID"
                | "XBRL.CONTEXT.PARSE" => {
                    bad_contexts.insert(id);
                }
                "XBRL.UNIT.UNRESOLVED_MEASURE" => {
                    bad_units.insert(id);
                }
                _ => {}
            }
        }
        Self {
            contexts: representatives(
                input
                    .contexts
                    .iter()
                    .filter(|c| !bad_contexts.contains(c.id.as_str()))
                    .filter_map(|c| Some((c.id.as_str(), context_key(c, input.taxonomy)?))),
            ),
            units: representatives(
                input
                    .units
                    .iter()
                    .filter(|u| !bad_units.contains(u.id.as_str()))
                    .filter_map(|u| Some((u.id.as_str(), unit_key(u)?))),
            ),
        }
    }

    pub(super) fn context(&self, id: &'a str) -> &'a str {
        self.contexts.get(id.trim()).copied().unwrap_or(id)
    }

    pub(super) fn unit(&self, id: &'a str) -> &'a str {
        self.units.get(id).copied().unwrap_or(id)
    }
}

fn resolved(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('?')
}

fn measures(side: &[String]) -> Option<Vec<&str>> {
    let mut names = side.iter().map(String::as_str).collect::<Vec<_>>();
    names.sort_unstable();
    names.iter().all(|m| resolved(m)).then_some(names)
}

// Both sides are bags of expanded names. Sorting preserves multiplicity,
// unlike a set. The two sides must never be cancelled or interchanged.
fn unit_key(unit: &Unit) -> Option<(Vec<&str>, Vec<&str>)> {
    if unit.numerator.is_empty() || unit.id.is_empty() {
        return None;
    }
    Some((measures(&unit.numerator)?, measures(&unit.denominator)?))
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Member<'a> {
    Explicit(&'a str),
    Typed(&'a str),
}

type Dimensions<'a> = BTreeMap<&'a str, Member<'a>>;

// Flattening loses the namespace bindings on typed text. A QName may
// even use the default namespace. For unknown types, only compare text
// that cannot spell a QName, such as the numeric code "007".
fn unresolved_typed_name(axis: &str, text: &str, taxonomy: &DimensionTaxonomy) -> bool {
    if let Some(Dimension::Typed { value_type, .. }) = taxonomy.dimensions.get(axis) {
        match value_type.as_str() {
            "xs:QName" | "xs:NOTATION" => return true,
            "xs:string"
            | "xs:normalizedString"
            | "xs:token"
            | "xs:anyURI"
            | "xs:dateTime"
            | "xs:time"
            | "xs:date"
            | "xs:boolean" => return false,
            _ => {}
        }
    }
    text.trim_start()
        .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || !c.is_ascii())
}

fn dimensions<'a>(
    container: Option<&'a DimensionalContainer>,
    taxonomy: &DimensionTaxonomy,
) -> Option<Dimensions<'a>> {
    let mut result = BTreeMap::new();
    if let Some(container) = container {
        if container.raw_xml.is_some() || container.dimensions.is_empty() {
            return None;
        }
        for dim in &container.dimensions {
            let value = if dim.is_typed {
                let text = dim.typed_value.as_deref()?;
                if unresolved_typed_name(&dim.dimension, text, taxonomy) {
                    return None;
                }
                Member::Typed(text)
            } else if resolved(&dim.member) {
                Member::Explicit(&dim.member)
            } else {
                return None;
            };
            if !resolved(&dim.dimension) || result.insert(dim.dimension.as_str(), value).is_some() {
                return None;
            }
        }
    }
    Some(result)
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct ContextKey<'a> {
    scheme: String,
    identifier: String,
    period: period::PeriodKey<'a>,
    segment: Dimensions<'a>,
    scenario: Dimensions<'a>,
}

fn context_key<'a>(context: &'a Context, taxonomy: &DimensionTaxonomy) -> Option<ContextKey<'a>> {
    // xbrli:identifier extends xs:token and its scheme is an xs:anyURI.
    let collapse = |s: &str| s.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    let scheme = collapse(&context.entity.scheme);
    let identifier = collapse(&context.entity.value);
    if context.id.is_empty() || scheme.is_empty() || identifier.is_empty() {
        return None;
    }
    Some(ContextKey {
        scheme,
        identifier,
        period: period::key(&context.period)?,
        segment: dimensions(context.entity_segment.as_ref(), taxonomy)?,
        scenario: dimensions(context.scenario.as_ref(), taxonomy)?,
    })
}
