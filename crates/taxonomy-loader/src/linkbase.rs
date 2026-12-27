//! Definition linkbase parsing for dimension relationships.
//!
//! Parses arcs:
//! - `hypercube-dimension` → Hypercube → Dimension
//! - `dimension-domain` → Dimension → Domain
//! - `domain-member` → Parent → Child member
//! - `dimension-default` → Dimension → Default member
//! - `all`/`notAll` → Primary item → Hypercube, positive or excluding
//!
//! `xbrldt:closed`, `xbrldt:contextElement` and the inheritance of hypercubes
//! through `domain-member` arcs are not read.

mod order;

use crate::error::TaxonomyLoaderError;
use crate::schema::SchemaIndex;
use crate::xml_util::{self, Reference};
use order::{ArcOrder, Priority};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use xbrlkit_report_types::ExpandedName;
use xbrlkit_taxonomy_types::{DimensionTaxonomy, Domain, DomainMember, Hypercube};

const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
const LINK_NS: &str = "http://www.xbrl.org/2003/linkbase";
const XBRLDT_NS: &str = "http://xbrl.org/2005/xbrldt";

/// Arc role URIs for dimension relationships.
pub const ARCROLE_HYPERCUBE_DIMENSION: &str = "http://xbrl.org/int/dim/arcrole/hypercube-dimension";
pub const ARCROLE_DIMENSION_DOMAIN: &str = "http://xbrl.org/int/dim/arcrole/dimension-domain";
pub const ARCROLE_DOMAIN_MEMBER: &str = "http://xbrl.org/int/dim/arcrole/domain-member";
pub const ARCROLE_DIMENSION_DEFAULT: &str = "http://xbrl.org/int/dim/arcrole/dimension-default";
pub const ARCROLE_ALL: &str = "http://xbrl.org/int/dim/arcrole/all";
pub const ARCROLE_NOT_ALL: &str = "http://xbrl.org/int/dim/arcrole/notAll";

/// The most relationships read from a DTS, and the most followed to build its
/// domains.
///
/// Arcs between shared labels and domains that share members multiply, so a
/// small hostile linkbase can stand for more relationships than fit in memory.
/// The largest pinned filing has fewer than 2,000.
const MAX_RELATIONSHIPS: usize = 1_000_000;
/// Count expanded relationships and materialized members separately from input XML.
/// This is a work limit, including equivalent arcs, not an allocator limit.
const MAX_RELATIONSHIP_BYTES: usize = 256 * 1024 * 1024;

fn too_many_relationships() -> TaxonomyLoaderError {
    TaxonomyLoaderError::InvalidLinkbaseRef(format!(
        "the definition linkbases hold more than {MAX_RELATIONSHIPS} dimensional relationships"
    ))
}

/// A dimensional relationship, identified as XBRL 2.1 section 3.5.3.9.7.4
/// identifies equivalent ones: every attribute counts except `use`, `priority`
/// and the `XLink` ones.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Relationship {
    role: String,
    arcrole: String,
    from: String,
    order: ArcOrder,
    to: String,
    /// The remaining attributes; `usable` and `closed` only when they differ
    /// from their schema default.
    attributes: BTreeMap<(String, String), String>,
}

impl Relationship {
    fn xbrldt_attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .get(&(XBRLDT_NS.to_string(), name.to_string()))
            .map(String::as_str)
    }

    /// Whether the target may be reported as a dimension value.
    fn is_usable(&self) -> bool {
        self.xbrldt_attribute("usable").is_none()
    }

    /// The role that relationships leaving the target are looked up in.
    fn next_role(&self) -> &str {
        self.xbrldt_attribute("targetRole").unwrap_or(&self.role)
    }
}

/// The dimensional relationships of one load.
///
/// Relationships form a network per link role, their document order carries no
/// meaning, and any linkbase can prohibit an arc of another, so the taxonomy is
/// built only once every arc is known.
#[derive(Default)]
pub struct DefinitionArcs {
    /// Each relationship with the highest `(priority, is prohibited)` among its
    /// equivalent arcs. At equal priority the prohibiting arc wins.
    arcs: BTreeMap<Relationship, (Priority, bool)>,
    /// The number of relationships read, equivalent ones included.
    read: usize,
    expanded_bytes: usize,
}

/// `(role, parent)` to the domain-member relationships leaving the parent.
type MemberNetwork<'a> = HashMap<(&'a str, &'a str), Vec<&'a Relationship>>;

/// All dimension-domain roots in one starting role contribute to the
/// effective domain, including exclusions reached via a target role.
type AxisRole<'a> = (&'a str, &'a str);

#[derive(Default)]
struct EffectiveDomain<'a> {
    included: BTreeSet<&'a str>,
    excluded: BTreeSet<&'a str>,
}

impl<'a> EffectiveDomain<'a> {
    fn add_root(&mut self, arc: &'a Relationship) {
        if arc.is_usable() {
            self.included.insert(&arc.to);
        } else {
            self.excluded.insert(&arc.to);
        }
    }
}

fn charge_bytes(used: &mut usize, bytes: usize) -> Result<(), TaxonomyLoaderError> {
    *used = used.saturating_add(bytes);
    if *used > MAX_RELATIONSHIP_BYTES {
        return Err(TaxonomyLoaderError::InvalidLinkbaseRef(format!(
            "definition linkbases exceed {MAX_RELATIONSHIP_BYTES} expanded relationship bytes"
        )));
    }
    Ok(())
}

// Domain::add_member stores the name in the map key, record and (for
// roots) root list. A non-root record owns its parent's name instead.
fn charge_member(
    used: &mut usize,
    name: &str,
    parent: Option<&str>,
) -> Result<(), TaxonomyLoaderError> {
    let extra = parent.unwrap_or(name);
    let bytes = size_of::<(String, DomainMember, String)>()
        .saturating_add(name.len().saturating_mul(2))
        .saturating_add(extra.len());
    charge_bytes(used, bytes)
}

impl DefinitionArcs {
    /// Charge the full locator product before cloning any relationship.
    fn charge_expansion(
        &mut self,
        sources: &[String],
        targets: &[String],
        shared: usize,
    ) -> Result<(), TaxonomyLoaderError> {
        let pairs = sources.len().saturating_mul(targets.len());
        self.read = self.read.saturating_add(pairs);
        if self.read > MAX_RELATIONSHIPS {
            return Err(too_many_relationships());
        }

        let bytes = |names: &[String]| {
            names
                .iter()
                .map(String::len)
                .fold(0usize, usize::saturating_add)
        };
        let amount = pairs
            .saturating_mul(shared)
            .saturating_add(bytes(sources).saturating_mul(targets.len()))
            .saturating_add(bytes(targets).saturating_mul(sources.len()));
        charge_bytes(&mut self.expanded_bytes, amount)
    }

    /// Adds every relationship that is not prohibited to the taxonomy.
    pub fn add_to(&self, taxonomy: &mut DimensionTaxonomy) -> Result<(), TaxonomyLoaderError> {
        // Each domain with its starting networks and the axis roles that use them.
        let mut domains: BTreeMap<&str, BTreeMap<&str, BTreeSet<AxisRole<'_>>>> = BTreeMap::new();
        let mut effective: BTreeMap<AxisRole<'_>, EffectiveDomain<'_>> = BTreeMap::new();
        let mut members = MemberNetwork::new();

        for (arc, (_, prohibited)) in &self.arcs {
            if *prohibited {
                continue;
            }
            match arc.arcrole.as_str() {
                ARCROLE_HYPERCUBE_DIMENSION => taxonomy
                    .hypercubes
                    .entry(arc.from.clone())
                    .or_insert_with(|| Hypercube::new(&arc.from))
                    .add_dimension(&arc.to, false),
                ARCROLE_DIMENSION_DOMAIN => {
                    taxonomy.link_dimension_domain(&arc.from, &arc.to);
                    let axis = (arc.from.as_str(), arc.role.as_str());
                    domains
                        .entry(&arc.to)
                        .or_default()
                        .entry(arc.next_role())
                        .or_default()
                        .insert(axis);
                    effective.entry(axis).or_default().add_root(arc);
                }
                ARCROLE_DOMAIN_MEMBER => {
                    members.entry((&arc.role, &arc.from)).or_default().push(arc);
                }
                ARCROLE_DIMENSION_DEFAULT => {
                    taxonomy
                        .dimension_defaults
                        .insert(arc.from.clone(), arc.to.clone());
                }
                // `all` is a positive hypercube, which the primary item must be
                // valid against; `notAll` an excluding one.
                _ => taxonomy.associate_concept_hypercube(
                    &arc.from,
                    &arc.to,
                    arc.arcrole == ARCROLE_ALL,
                ),
            }
        }

        // The arcs are sorted by the text of `order`, where 10 precedes 2.
        for arcs in members.values_mut() {
            arcs.sort_by(|a, b| a.order.cmp_position(&b.order));
        }

        let mut followed = 0_usize;
        // All domains and per-dimension overrides share the same DTS budget.
        let mut bytes = self.expanded_bytes;
        for (qname, roles) in domains {
            let domain = taxonomy
                .domains
                .entry(qname.to_string())
                .or_insert_with(|| Domain::new(qname));
            if roles.values().flatten().any(|axis| {
                effective
                    .get(axis)
                    .is_some_and(|set| set.included.contains(qname))
            }) {
                charge_member(&mut bytes, qname, None)?;
                domain.add_member(DomainMember {
                    qname: qname.to_string(),
                    ..DomainMember::default()
                });
            }
            for (role, dimensions) in roles {
                let reached =
                    add_reachable_members(domain, role, &members, &mut followed, &mut bytes)?;
                // Counted like the relationships: dimensions that share a
                // domain multiply its members.
                let size = reached
                    .included
                    .len()
                    .saturating_add(reached.excluded.len());
                followed = followed.saturating_add(size.saturating_mul(dimensions.len()));
                if followed > MAX_RELATIONSHIPS {
                    return Err(too_many_relationships());
                }
                for axis in dimensions {
                    let set = effective.entry(axis).or_default();
                    set.included.extend(&reached.included);
                    set.excluded.extend(&reached.excluded);
                }
            }
        }
        // Apply exclusions before unioning independent roles. An unusable
        // member does not disable the descendants reached through it.
        let mut reportable: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for ((dimension, _), set) in effective {
            reportable
                .entry(dimension)
                .or_default()
                .extend(set.included.difference(&set.excluded).copied());
        }

        store_membership_overrides(taxonomy, reportable, &mut bytes)
    }
}

fn store_membership_overrides(
    taxonomy: &mut DimensionTaxonomy,
    reportable: BTreeMap<&str, BTreeSet<&str>>,
    bytes: &mut usize,
) -> Result<(), TaxonomyLoaderError> {
    // A domain holds the members of every dimension that uses it. Where
    // that is more than the dimension itself reaches, keep the difference.
    for (dimension, members) in reportable {
        let is_shared = taxonomy
            .domains_for_dimension(dimension)
            .filter_map(|name| taxonomy.domains.get(name))
            .flat_map(|domain| domain.members.keys())
            .any(|member| !members.contains(member.as_str()));
        if is_shared {
            charge_bytes(bytes, dimension.len())?;
            for name in &members {
                charge_bytes(bytes, size_of::<String>().saturating_add(name.len()))?;
            }
            taxonomy.dimension_members.insert(
                dimension.to_string(),
                members.into_iter().map(str::to_string).collect(),
            );
        }
    }
    Ok(())
}

/// Add usable descendants to the shared domain tree. Return both sets
/// so exclusions apply across roots of the same effective domain.
fn add_reachable_members<'a>(
    domain: &mut Domain,
    role: &str,
    members: &MemberNetwork<'a>,
    followed: &mut usize,
    bytes: &mut usize,
) -> Result<EffectiveDomain<'a>, TaxonomyLoaderError> {
    let head = domain.qname.clone();

    let mut reached = Vec::new();
    let mut pending = vec![(role, head.as_str())];
    let mut visited = HashSet::new();
    while let Some(source) = pending.pop() {
        if visited.insert(source) {
            let arcs = members
                .get(&source)
                .map_or_else(Default::default, Vec::as_slice);
            *followed = followed.saturating_add(arcs.len());
            if *followed > MAX_RELATIONSHIPS {
                return Err(too_many_relationships());
            }
            for arc in arcs {
                pending.push((arc.next_role(), &arc.to));
                reached.push(*arc);
            }
        }
    }
    let unusable: BTreeSet<&str> = reached
        .iter()
        .filter(|arc| !arc.is_usable())
        .map(|arc| arc.to.as_str())
        .collect();

    // The second walk carries the nearest usable ancestor of each source. The
    // shortest path to a member decides its parent, then the order of the arcs.
    // A parent is always added before its children, which keeps the hierarchy
    // free of cycles.
    let mut pending = VecDeque::from([(role, head.as_str(), None)]);
    visited.clear();
    while let Some((role, source, parent)) = pending.pop_front() {
        if !visited.insert((role, source)) {
            continue;
        }
        for arc in members.get(&(role, source)).into_iter().flatten() {
            let target = arc.to.as_str();
            if target != head && !unusable.contains(target) && !domain.contains(target) {
                charge_member(bytes, target, parent)?;
                domain.add_member(DomainMember {
                    qname: target.to_string(),
                    parent: parent.map(str::to_string),
                    order: arc.order.text().parse().unwrap_or(0),
                    label: None,
                });
            }
            let below = if target != head && domain.contains(target) {
                Some(target)
            } else {
                parent
            };
            pending.push_back((arc.next_role(), target, below));
        }
    }
    Ok(EffectiveDomain {
        included: reached
            .iter()
            .map(|arc| arc.to.as_str())
            .filter(|target| *target != head && !unusable.contains(target))
            .collect(),
        excluded: unusable,
    })
}

/// One view of a linkbase. The same document may be referenced by
/// distinct IDs or included under different target namespaces.
pub(crate) struct DefinitionSource {
    pub reference: Reference,
    pub namespace: String,
    pub content: Rc<str>,
}

impl DefinitionSource {
    fn selects(&self, node: Node<'_, '_>) -> bool {
        node.has_tag_name((LINK_NS, "linkbase"))
            && self.reference.fragment.as_deref().is_none_or(|id| {
                xml_util::unqualified_attribute(node, "id").map(str::trim) == Some(id)
            })
    }

    fn links<'a, 'input>(
        &'a self,
        doc: &'a Document<'input>,
    ) -> impl Iterator<Item = Node<'a, 'input>> {
        doc.descendants()
            .filter(|node| self.selects(*node))
            .flat_map(|base| base.children())
            .filter(|node| node.has_tag_name((LINK_NS, "definitionLink")))
    }

    /// Check the requested target even if its document was already imported.
    pub fn check_linkbase(&self) -> Result<(), TaxonomyLoaderError> {
        let doc = Document::parse(&self.content)?;
        if doc.descendants().any(|node| self.selects(node)) {
            return Ok(());
        }
        let path = &self.reference.document;
        let location = if xml_util::has_uri_scheme(path) {
            crate::scrub_url_from_message(path, path)
        } else {
            path.clone()
        };
        Err(TaxonomyLoaderError::InvalidLinkbaseRef(format!(
            "{location} holds no matching linkbase"
        )))
    }

    /// Locate only the schemas reached from the selected definition links.
    pub fn locator_schemas(&self) -> Result<Option<BTreeSet<String>>, TaxonomyLoaderError> {
        let doc = Document::parse(&self.content)?;
        let mut schemas = None;
        for link in self.links(&doc) {
            let targets = schemas.get_or_insert_with(BTreeSet::new);
            for loc in link
                .children()
                .filter(|node| node.has_tag_name((LINK_NS, "loc")))
            {
                if let Some(href) = loc.attribute((XLINK_NS, "href")) {
                    let reference =
                        xml_util::resolve_reference(&self.reference.document, loc, href);
                    targets.insert(reference.document);
                    crate::discovery::check_count(targets.len())?;
                }
            }
        }
        Ok(schemas)
    }
}

pub(crate) fn parse_definition_linkbase(
    source: &DefinitionSource,
    definition_arcs: &mut DefinitionArcs,
    schema_index: &SchemaIndex,
) -> Result<(), TaxonomyLoaderError> {
    let doc = Document::parse(&source.content)?;
    let ns_map = xml_util::extract_namespaces(&doc);
    for node in source.links(&doc) {
        parse_definition_link(node, source, &ns_map, definition_arcs, schema_index)?;
    }
    Ok(())
}

/// Parses a single definitionLink element.
fn parse_definition_link(
    link_node: Node<'_, '_>,
    source: &DefinitionSource,
    ns_map: &HashMap<String, String>,
    definition_arcs: &mut DefinitionArcs,
    schema_index: &SchemaIndex,
) -> Result<(), TaxonomyLoaderError> {
    let locators = extract_locators(link_node, source, ns_map, schema_index);

    let role = link_node.attribute((XLINK_NS, "role")).unwrap_or("").trim();

    // Collect all arcs
    for node in link_node.children() {
        if node.has_tag_name((LINK_NS, "definitionArc")) {
            parse_definition_arc(node, role, &locators, definition_arcs)?;
        }
    }
    Ok(())
}

/// Maps each `xlink:label` to the expanded names of the locators that carry it.
///
/// Locators can share a label; an arc then relates all of them.
fn extract_locators<'a>(
    link_node: Node<'a, '_>,
    source: &DefinitionSource,
    ns_map: &HashMap<String, String>,
    schema_index: &SchemaIndex,
) -> HashMap<&'a str, Vec<String>> {
    let mut locators: HashMap<&str, Vec<String>> = HashMap::new();
    for node in link_node.children() {
        if node.has_tag_name((LINK_NS, "loc"))
            && let Some(label) = node.attribute((XLINK_NS, "label"))
            && let Some(href) = node.attribute((XLINK_NS, "href"))
        {
            let reference = xml_util::resolve_reference(&source.reference.document, node, href);
            locators
                .entry(label.trim())
                .or_default()
                .push(extract_qname_from_href(
                    &reference,
                    &source.namespace,
                    ns_map,
                    schema_index,
                ));
        }
    }
    locators
}

/// Extracts a canonical expanded-name key from an href like
/// `schema.xsd#us-gaap_StatementTable` or `schema.xsd#some_element_id`.
///
/// Resolution order:
/// 1. Look up the fragment as an element `id` (or `name`) of the schema that the
///    href names, relative to the linkbase at `path`. This handles IDs that do
///    not encode `QNames`, IDs whose encoded prefix the linkbase does not
///    declare, and IDs that several schemas use.
/// 2. Otherwise fall back to the `prefix_local` convention: resolve the
///    fragment prefix against the linkbase document's in-scope prefixes and
///    build the canonical expanded name from the resolved namespace URI.
/// 3. An unresolvable prefix stays visibly unresolved as `?prefix:local`
///    rather than pretending to be a namespaced identity.
///
/// A fragment with no underscore and no index entry is treated as an
/// unqualified local name.
fn extract_qname_from_href(
    reference: &Reference,
    namespace: &str,
    ns_map: &HashMap<String, String>,
    schema_index: &SchemaIndex,
) -> String {
    if let Some(fragment) = reference.fragment.as_deref() {
        if let Some(expanded) = schema_index.element(&reference.document, fragment, namespace) {
            return expanded.to_string();
        }
        if let Some((prefix, local)) = fragment.split_once('_') {
            if let Some(ns) = ns_map.get(prefix) {
                return ExpandedName::new(ns, local).key();
            }
            return format!("?{prefix}:{local}");
        }
        return ExpandedName::unqualified(fragment).key();
    }
    reference.document.clone()
}

/// Adds the relationships of a definitionArc element: one from each locator
/// labelled `xlink:from` to each labelled `xlink:to` (XBRL 2.1 section
/// 3.5.3.9).
fn parse_definition_arc(
    arc_node: Node<'_, '_>,
    role: &str,
    locators: &HashMap<&str, Vec<String>>,
    definition_arcs: &mut DefinitionArcs,
) -> Result<(), TaxonomyLoaderError> {
    let xlink = |name: &str| arc_node.attribute((XLINK_NS, name)).unwrap_or("").trim();
    let arcrole = xlink("arcrole");
    if !matches!(
        arcrole,
        ARCROLE_HYPERCUBE_DIMENSION
            | ARCROLE_DIMENSION_DOMAIN
            | ARCROLE_DOMAIN_MEMBER
            | ARCROLE_DIMENSION_DEFAULT
            | ARCROLE_ALL
            | ARCROLE_NOT_ALL
    ) {
        return Ok(());
    }

    let (Some(sources), Some(targets)) = (locators.get(xlink("from")), locators.get(xlink("to")))
    else {
        return Ok(());
    };
    let mut attributes = BTreeMap::new();
    for attribute in arc_node.attributes() {
        let namespace = attribute.namespace().unwrap_or("");
        let value = match (namespace, attribute.name()) {
            (XLINK_NS, _) | ("", "use" | "priority" | "order") => continue,
            (XBRLDT_NS, name @ ("usable" | "closed")) => {
                let value = matches!(attribute.value().trim(), "true" | "1");
                if value == (name == "usable") {
                    continue;
                }
                value.to_string()
            }
            _ => attribute.value().trim().to_string(),
        };
        attributes.insert((namespace.to_string(), attribute.name().to_string()), value);
    }

    let regular = |name: &str| xml_util::unqualified_attribute(arc_node, name).map(str::trim);
    let order = ArcOrder::parse(regular("order").unwrap_or("1"));
    let priority = Priority::parse(regular("priority").unwrap_or("0"));
    let mut shared = size_of::<(Relationship, (Priority, bool))>()
        .saturating_add(priority.bytes())
        .saturating_add(role.len())
        .saturating_add(arcrole.len())
        .saturating_add(order.text().len());
    for ((namespace, name), value) in &attributes {
        shared = shared
            .saturating_add(size_of::<(String, String, String)>())
            .saturating_add(namespace.len())
            .saturating_add(name.len())
            .saturating_add(value.len());
    }
    definition_arcs.charge_expansion(sources, targets, shared)?;
    let strength = (priority, regular("use") == Some("prohibited"));
    for from in sources {
        for to in targets {
            definition_arcs
                .arcs
                .entry(Relationship {
                    role: role.to_string(),
                    arcrole: arcrole.to_string(),
                    from: from.clone(),
                    order: order.clone(),
                    to: to.clone(),
                    attributes: attributes.clone(),
                })
                .and_modify(|strongest| {
                    if strength > *strongest {
                        strongest.clone_from(&strength);
                    }
                })
                .or_insert_with(|| strength.clone());
        }
    }
    Ok(())
}

/// Returns whether a `linkbaseRef` with this `xlink:role` can lead to
/// definition links.
///
/// The role is optional, and without it the linkbase content is unknown, so
/// only the roles that announce another kind of linkbase rule a reference out.
fn may_hold_definition_links(role: Option<&str>) -> bool {
    !matches!(
        role,
        Some(
            "http://www.xbrl.org/2003/role/presentationLinkbaseRef"
                | "http://www.xbrl.org/2003/role/calculationLinkbaseRef"
                | "http://www.xbrl.org/2003/role/labelLinkbaseRef"
                | "http://www.xbrl.org/2003/role/referenceLinkbaseRef"
        )
    )
}

/// Extracts the references to linkbases that can hold definition links from a
/// schema.
pub fn extract_linkbase_refs(
    content: &str,
    base_path: &str,
) -> Result<Vec<Reference>, TaxonomyLoaderError> {
    let doc = Document::parse(content)?;
    let mut targets = Vec::new();
    let mut seen = HashSet::new();
    for node in doc
        .descendants()
        .filter(|node| node.has_tag_name((LINK_NS, "linkbaseRef")))
    {
        if may_hold_definition_links(node.attribute((XLINK_NS, "role")).map(str::trim))
            && let Some(href) = node
                .attribute((XLINK_NS, "href"))
                .or_else(|| xml_util::unqualified_attribute(node, "href"))
        {
            let reference = xml_util::resolve_reference(base_path, node, href);
            if seen.insert(reference.clone()) {
                targets.push(reference);
                crate::discovery::check_count(targets.len())?;
            }
        }
    }
    Ok(targets)
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;

    use super::*;

    #[test]
    fn expanded_byte_limit_counts_both_endpoints_for_every_pair() -> anyhow::Result<()> {
        let mut arcs = DefinitionArcs::default();
        let sources = ["a".to_owned(), "bb".to_owned()];
        let targets = ["1".to_owned(), "2".to_owned(), "3".to_owned()];
        // 6 pairs, 3 copies of each source and 2 copies of each target.
        let extra = 6 * 8 + 3 * 3 + 2 * 3;
        arcs.expanded_bytes = MAX_RELATIONSHIP_BYTES - extra;
        arcs.charge_expansion(&sources, &targets, 8)?;
        anyhow::ensure!(arcs.expanded_bytes == MAX_RELATIONSHIP_BYTES);
        anyhow::ensure!(arcs.charge_expansion(&sources, &targets, 8).is_err());
        Ok(())
    }

    #[test]
    fn materializing_shared_descendants_uses_the_byte_budget() -> anyhow::Result<()> {
        let mut arcs = DefinitionArcs::default();
        for (kind, from, to) in [
            (ARCROLE_DIMENSION_DOMAIN, "Axis", "First"),
            (ARCROLE_DIMENSION_DOMAIN, "Axis", "Second"),
            (ARCROLE_DOMAIN_MEMBER, "First", "Shared"),
            (ARCROLE_DOMAIN_MEMBER, "Second", "Shared"),
            (ARCROLE_DOMAIN_MEMBER, "Shared", "Leaf"),
        ] {
            arcs.arcs
                .entry(Relationship {
                    role: "r".into(),
                    arcrole: kind.into(),
                    from: from.into(),
                    to: to.into(),
                    order: ArcOrder::parse("1"),
                    attributes: BTreeMap::new(),
                })
                .or_default();
        }
        let mut tax = DimensionTaxonomy::new();
        arcs.add_to(&mut tax)?;
        anyhow::ensure!(tax.domains.len() == 2 && tax.domains.values().all(|d| d.contains("Leaf")));
        // Two roots, two copies of Shared, two copies of Leaf.
        // Leaf stores its own name twice and the parent name once.
        let payload =
            6 * size_of::<(String, DomainMember, String)>() + 3 * (5 + 6 + 2 * 6) + 2 * (2 * 4 + 6);
        arcs.expanded_bytes = MAX_RELATIONSHIP_BYTES - payload;
        arcs.add_to(&mut DimensionTaxonomy::new())?;
        arcs.expanded_bytes += 1;
        let over = arcs.add_to(&mut DimensionTaxonomy::new());
        anyhow::ensure!(
            matches!(over, Err(TaxonomyLoaderError::InvalidLinkbaseRef(message)) if message.contains("bytes"))
        );
        Ok(())
    }

    #[test]
    fn shared_axis_overrides_consume_the_same_budget() -> anyhow::Result<()> {
        let mut tax = DimensionTaxonomy::new();
        tax.link_dimension_domain("Axis", "Root");
        let mut domain = Domain::new("Root");
        for name in ["Shared", "Other"] {
            domain.add_member(DomainMember {
                qname: name.into(),
                ..DomainMember::default()
            });
        }
        tax.domains.insert("Root".into(), domain);
        let allowed = BTreeMap::from([("Axis", BTreeSet::from(["Shared"]))]);
        let payload = "Axis".len() + size_of::<String>() + "Shared".len();
        let mut bytes = MAX_RELATIONSHIP_BYTES - payload + 1;
        let over = store_membership_overrides(&mut tax, allowed.clone(), &mut bytes);
        anyhow::ensure!(over.is_err() && tax.dimension_members.is_empty());
        bytes = MAX_RELATIONSHIP_BYTES - payload;
        store_membership_overrides(&mut tax, allowed, &mut bytes)?;
        anyhow::ensure!(bytes == MAX_RELATIONSHIP_BYTES);
        anyhow::ensure!(tax.dimension_members["Axis"].contains("Shared"));
        Ok(())
    }

    /// Resolves an href in the linkbase `linkbase.xml` beside `schema.xsd`, which
    /// declares `ScenarioAxis` with this id.
    fn resolve(href: &str, element_id: &str, prefixes: &[(&str, &str)]) -> anyhow::Result<String> {
        let schema = format!(
            r#"<schema xmlns="http://www.w3.org/2001/XMLSchema">
                <element name="ScenarioAxis" id="{element_id}"/></schema>"#
        );
        let mut index = SchemaIndex::default();
        crate::schema::parse_schema(
            &schema,
            "schema.xsd",
            "http://example.com/demo",
            &mut DimensionTaxonomy::new(),
            &mut index,
        )
        .context("schema parse")?;
        let ns_map = prefixes
            .iter()
            .map(|(prefix, namespace)| ((*prefix).to_string(), (*namespace).to_string()))
            .collect();
        let doc = Document::parse(&schema)?;
        let reference = xml_util::resolve_reference("linkbase.xml", doc.root_element(), href);
        Ok(extract_qname_from_href(&reference, "", &ns_map, &index))
    }

    #[test]
    fn locator_resolves_cross_document_prefix_identity() -> anyhow::Result<()> {
        // The schema calls the namespace `demo`; this linkbase uses `other`.
        anyhow::ensure!(
            resolve(
                "schema.xsd#other_ScenarioAxis",
                "unrelated",
                &[("other", "http://example.com/demo")]
            )? == "{http://example.com/demo}ScenarioAxis"
        );

        Ok(())
    }

    #[test]
    fn locator_index_resolves_non_qname_schema_id_first() -> anyhow::Result<()> {
        // The fragment does not encode a prefix_local QName, but the index
        // maps the schema element id to its canonical expanded name.
        anyhow::ensure!(
            resolve(
                "schema.xsd#non_qname_id",
                "non_qname_id",
                &[("other", "http://example.com/demo")]
            )? == "{http://example.com/demo}ScenarioAxis"
        );

        Ok(())
    }

    #[test]
    fn locator_index_beats_prefix_fallback_when_linkbase_lacks_prefix() -> anyhow::Result<()> {
        anyhow::ensure!(
            resolve("schema.xsd#alpha_ScenarioAxis", "alpha_ScenarioAxis", &[])?
                == "{http://example.com/demo}ScenarioAxis"
        );

        Ok(())
    }

    #[test]
    fn locator_unresolved_prefix_fallback_is_explicit() -> anyhow::Result<()> {
        anyhow::ensure!(
            resolve("schema.xsd#unknown_ScenarioAxis", "unrelated", &[])?
                == "?unknown:ScenarioAxis"
        );

        Ok(())
    }

    #[test]
    fn locator_without_fragment_or_match_stays_unqualified() -> anyhow::Result<()> {
        anyhow::ensure!(resolve("schema.xsd#LocalOnly", "unrelated", &[])? == "LocalOnly");

        Ok(())
    }
}
