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

use crate::error::TaxonomyLoaderError;
use crate::xml_util;
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use xbrlkit_report_types::ExpandedName;
use xbrlkit_taxonomy_types::{DimensionTaxonomy, Domain, DomainMember, Hypercube};

const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
const XBRLDT_NS: &str = "http://xbrl.org/2005/xbrldt";

/// Arc role URIs for dimension relationships.
pub const ARCROLE_HYPERCUBE_DIMENSION: &str = "http://xbrl.org/int/dim/arcrole/hypercube-dimension";
pub const ARCROLE_DIMENSION_DOMAIN: &str = "http://xbrl.org/int/dim/arcrole/dimension-domain";
pub const ARCROLE_DOMAIN_MEMBER: &str = "http://xbrl.org/int/dim/arcrole/domain-member";
pub const ARCROLE_DIMENSION_DEFAULT: &str = "http://xbrl.org/int/dim/arcrole/dimension-default";
pub const ARCROLE_ALL: &str = "http://xbrl.org/int/dim/arcrole/all";
pub const ARCROLE_NOT_ALL: &str = "http://xbrl.org/int/dim/arcrole/notAll";

/// A dimensional relationship, identified as XBRL 2.1 section 3.5.3.9.7.4
/// identifies equivalent ones: every attribute counts except `use`, `priority`
/// and the `XLink` ones.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Relationship {
    role: String,
    arcrole: String,
    from: String,
    /// The `order` attribute as a canonical decimal.
    order: String,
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
    arcs: BTreeMap<Relationship, (i64, bool)>,
}

/// `(role, parent)` to the domain-member relationships leaving the parent.
type MemberNetwork<'a> = HashMap<(&'a str, &'a str), Vec<&'a Relationship>>;

impl DefinitionArcs {
    /// Adds every relationship that is not prohibited to the taxonomy.
    pub fn add_to(&self, taxonomy: &mut DimensionTaxonomy) {
        // Each domain with the roles its member network starts in, and whether
        // a dimension may report the domain itself.
        let mut domains: BTreeMap<&str, (BTreeSet<&str>, bool)> = BTreeMap::new();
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
                    let (roles, usable) = domains.entry(&arc.to).or_default();
                    roles.insert(arc.next_role());
                    *usable |= arc.is_usable();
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

        for (qname, (roles, usable)) in domains {
            let domain = taxonomy
                .domains
                .entry(qname.to_string())
                .or_insert_with(|| Domain::new(qname));
            if usable {
                domain.add_member(DomainMember {
                    qname: qname.to_string(),
                    ..DomainMember::default()
                });
            }
            for role in roles {
                add_reachable_members(domain, role, &members);
            }
        }
    }
}

/// Adds the usable members reachable from the domain in the network that starts
/// in `role`.
///
/// A member is left out when any arc of this network makes it unusable, while
/// one that is usable in another network of the same domain stays.
fn add_reachable_members(domain: &mut Domain, role: &str, members: &MemberNetwork<'_>) {
    let head = domain.qname.clone();

    let mut reached = Vec::new();
    let mut pending = vec![(role, head.as_str())];
    let mut visited = HashSet::new();
    while let Some(source) = pending.pop() {
        if visited.insert(source) {
            for arc in members.get(&source).into_iter().flatten() {
                pending.push((arc.next_role(), &arc.to));
                reached.push(*arc);
            }
        }
    }
    let unusable: HashSet<&str> = reached
        .iter()
        .filter(|arc| !arc.is_usable())
        .map(|arc| arc.to.as_str())
        .collect();

    // The second walk carries the nearest usable ancestor of each source. The
    // first path to a member decides its parent, and a parent is always added
    // before its children, which keeps the hierarchy free of cycles.
    let mut pending = vec![(role, head.as_str(), None)];
    visited.clear();
    while let Some((role, source, parent)) = pending.pop() {
        if !visited.insert((role, source)) {
            continue;
        }
        for arc in members.get(&(role, source)).into_iter().flatten() {
            let target = arc.to.as_str();
            if target != head && !unusable.contains(target) && !domain.contains(target) {
                domain.add_member(DomainMember {
                    qname: target.to_string(),
                    parent: parent.map(str::to_string),
                    order: arc.order.parse().unwrap_or(0),
                    label: None,
                });
            }
            let below = if target != head && domain.contains(target) {
                Some(target)
            } else {
                parent
            };
            pending.push((arc.next_role(), target, below));
        }
    }
}

/// Parses the definition links in a linkbase, or in a schema with embedded
/// linkbases.
pub fn parse_definition_linkbase(
    content: &str,
    definition_arcs: &mut DefinitionArcs,
    element_index: &HashMap<String, String>,
) -> Result<(), TaxonomyLoaderError> {
    let doc = Document::parse(content)?;

    // Extract namespace prefixes
    let ns_map = xml_util::extract_namespaces(&doc);

    for node in doc.root_element().descendants() {
        if node.tag_name().name() == "definitionLink" {
            parse_definition_link(node, &ns_map, definition_arcs, element_index);
        }
    }
    Ok(())
}

/// Parses a single definitionLink element.
fn parse_definition_link(
    link_node: Node<'_, '_>,
    ns_map: &HashMap<String, String>,
    definition_arcs: &mut DefinitionArcs,
    element_index: &HashMap<String, String>,
) {
    // Collect all locators (xlink:href -> canonical expanded-name mappings)
    let locators = extract_locators(link_node, ns_map, element_index);

    let role = link_node.attribute((XLINK_NS, "role")).unwrap_or("");

    // Collect all arcs
    for node in link_node.children() {
        let tag_name = node.tag_name().name();
        if tag_name == "definitionArc" {
            parse_definition_arc(node, role, &locators, definition_arcs);
        }
    }
}

/// Extracts locator elements mapping xlink:label to canonical expanded names.
fn extract_locators(
    link_node: Node<'_, '_>,
    ns_map: &HashMap<String, String>,
    element_index: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut locators = HashMap::new();

    for node in link_node.children() {
        if node.tag_name().name() == "loc" {
            // Access attributes by iterating since namespaced attributes aren't accessible by local name only
            let mut label = None;
            let mut href = None;

            for attr in node.attributes() {
                if attr.name().ends_with("label") {
                    label = Some(attr.value());
                } else if attr.name().ends_with("href") {
                    href = Some(attr.value());
                }
            }

            if let (Some(label), Some(href)) = (label, href) {
                let qname = extract_qname_from_href(href, ns_map, element_index);
                locators.insert(label.to_string(), qname);
            }
        }
    }

    locators
}

/// Extracts a canonical expanded-name key from an href like
/// `schema.xsd#us-gaap_StatementTable` or `schema.xsd#some_element_id`.
///
/// Resolution order:
/// 1. Look up the fragment as a schema element `id` (or `name`) in the index
///    built while parsing schemas. This handles IDs that do not encode `QNames`
///    and IDs whose encoded prefix the linkbase does not declare.
/// 2. Otherwise fall back to the `prefix_local` convention: resolve the
///    fragment prefix against the linkbase document's in-scope prefixes and
///    build the canonical expanded name from the resolved namespace URI.
/// 3. An unresolvable prefix stays visibly unresolved as `?prefix:local`
///    rather than pretending to be a namespaced identity.
///
/// A fragment with no underscore and no index entry is treated as an
/// unqualified local name.
fn extract_qname_from_href(
    href: &str,
    ns_map: &HashMap<String, String>,
    element_index: &HashMap<String, String>,
) -> String {
    if let Some((_schema, fragment)) = href.split_once('#') {
        if let Some(expanded) = element_index.get(fragment) {
            return expanded.clone();
        }
        if let Some((prefix, local)) = fragment.split_once('_') {
            if let Some(ns) = ns_map.get(prefix) {
                return ExpandedName::new(ns, local).key();
            }
            return format!("?{prefix}:{local}");
        }
        return ExpandedName::unqualified(fragment).key();
    }

    href.to_string()
}

/// Parses a definitionArc element.
fn parse_definition_arc(
    arc_node: Node<'_, '_>,
    role: &str,
    locators: &HashMap<String, String>,
    definition_arcs: &mut DefinitionArcs,
) {
    // Try to get arcrole with namespace first, then without
    let arcrole = arc_node
        .attribute("{http://www.w3.org/1999/xlink}arcrole")
        .or_else(|| arc_node.attribute("arcrole"))
        .or_else(|| {
            arc_node
                .attributes()
                .find(|a| a.name().ends_with("arcrole"))
                .map(|a| a.value())
        })
        .unwrap_or("");

    let from_label = arc_node
        .attribute("{http://www.w3.org/1999/xlink}from")
        .or_else(|| arc_node.attribute("from"))
        .or_else(|| {
            arc_node
                .attributes()
                .find(|a| a.name().ends_with("from"))
                .map(|a| a.value())
        })
        .unwrap_or("");

    let to_label = arc_node
        .attribute("{http://www.w3.org/1999/xlink}to")
        .or_else(|| arc_node.attribute("to"))
        .or_else(|| {
            arc_node
                .attributes()
                .find(|a| a.name().ends_with("to"))
                .map(|a| a.value())
        })
        .unwrap_or("");

    let from_qname = locators.get(from_label).cloned().unwrap_or_default();
    let to_qname = locators.get(to_label).cloned().unwrap_or_default();

    if from_qname.is_empty() || to_qname.is_empty() {
        return;
    }

    if !matches!(
        arcrole,
        ARCROLE_HYPERCUBE_DIMENSION
            | ARCROLE_DIMENSION_DOMAIN
            | ARCROLE_DOMAIN_MEMBER
            | ARCROLE_DIMENSION_DEFAULT
            | ARCROLE_ALL
            | ARCROLE_NOT_ALL
    ) {
        return;
    }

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

    let order = arc_node.attribute("order").unwrap_or("1").trim();
    let relationship = Relationship {
        role: role.to_string(),
        arcrole: arcrole.to_string(),
        from: from_qname,
        order: order
            .parse::<f64>()
            .map_or_else(|_| order.to_string(), |order| order.to_string()),
        to: to_qname,
        attributes,
    };
    let priority = arc_node
        .attribute("priority")
        .and_then(|priority| priority.trim().parse().ok())
        .unwrap_or(0);
    let strength = (priority, arc_node.attribute("use") == Some("prohibited"));
    definition_arcs
        .arcs
        .entry(relationship)
        .and_modify(|strongest| *strongest = strength.max(*strongest))
        .or_insert(strength);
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
) -> Result<Vec<String>, TaxonomyLoaderError> {
    let doc = Document::parse(content)?;
    let base_dir = xml_util::base_dir_from_path(base_path);

    Ok(doc
        .root_element()
        .descendants()
        .filter(|node| {
            node.tag_name().name() == "linkbaseRef"
                && may_hold_definition_links(node.attribute((XLINK_NS, "role")))
        })
        .filter_map(|node| {
            node.attribute((XLINK_NS, "href"))
                .or_else(|| node.attribute("href"))
        })
        .filter_map(|href| resolve_other_document(&base_dir, href))
        .collect())
}

/// Collects the schemas that the definition links in a linkbase, or in a
/// schema with embedded linkbases, point to. Returns `None` when the document
/// holds no definition link.
///
/// XBRL 2.1 section 3.2 makes every locator target part of the DTS.
pub fn extract_locator_schema_refs(
    content: &str,
    base_path: &str,
) -> Result<Option<BTreeSet<String>>, TaxonomyLoaderError> {
    let doc = Document::parse(content)?;
    let base_dir = xml_util::base_dir_from_path(base_path);

    let mut schema_refs = None;
    for link in doc
        .root_element()
        .descendants()
        .filter(|node| node.tag_name().name() == "definitionLink")
    {
        schema_refs.get_or_insert_with(BTreeSet::new).extend(
            link.children()
                .filter(|node| node.tag_name().name() == "loc")
                .filter_map(|loc| loc.attribute((XLINK_NS, "href")))
                .filter_map(|href| resolve_other_document(&base_dir, href)),
        );
    }
    Ok(schema_refs)
}

/// Resolves the document part of an `xlink:href`, or `None` when the href only
/// names a fragment of the document it appears in.
fn resolve_other_document(base_dir: &str, href: &str) -> Option<String> {
    let document = href.split_once('#').map_or(href, |(document, _)| document);
    (!document.is_empty()).then(|| xml_util::resolve_path(base_dir, document))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locator_resolves_cross_document_prefix_identity() {
        // The schema calls the namespace `demo`; this linkbase uses `other`.
        let mut ns_map = HashMap::new();
        ns_map.insert("other".to_string(), "http://example.com/demo".to_string());
        let element_index = HashMap::new();

        let qname =
            extract_qname_from_href("schema.xsd#other_ScenarioAxis", &ns_map, &element_index);
        assert_eq!(qname, "{http://example.com/demo}ScenarioAxis");
    }

    #[test]
    fn locator_index_resolves_non_qname_schema_id_first() {
        let mut ns_map = HashMap::new();
        ns_map.insert("other".to_string(), "http://example.com/demo".to_string());
        let mut element_index = HashMap::new();
        element_index.insert(
            "non_qname_id".to_string(),
            "{http://example.com/demo}ScenarioAxis".to_string(),
        );

        // The fragment does not encode a prefix_local QName, but the index
        // maps the schema element id to its canonical expanded name.
        let qname = extract_qname_from_href("schema.xsd#non_qname_id", &ns_map, &element_index);
        assert_eq!(qname, "{http://example.com/demo}ScenarioAxis");
    }

    #[test]
    fn locator_index_beats_prefix_fallback_when_linkbase_lacks_prefix() {
        let ns_map = HashMap::new();
        let mut element_index = HashMap::new();
        element_index.insert(
            "alpha_ScenarioAxis".to_string(),
            "{http://example.com/demo}ScenarioAxis".to_string(),
        );

        let qname =
            extract_qname_from_href("schema.xsd#alpha_ScenarioAxis", &ns_map, &element_index);
        assert_eq!(qname, "{http://example.com/demo}ScenarioAxis");
    }

    #[test]
    fn locator_unresolved_prefix_fallback_is_explicit() {
        let ns_map = HashMap::new();
        let element_index = HashMap::new();
        let qname =
            extract_qname_from_href("schema.xsd#unknown_ScenarioAxis", &ns_map, &element_index);
        assert_eq!(qname, "?unknown:ScenarioAxis");
    }

    #[test]
    fn locator_without_fragment_or_match_stays_unqualified() {
        let ns_map = HashMap::new();
        let element_index = HashMap::new();
        assert_eq!(
            extract_qname_from_href("schema.xsd#LocalOnly", &ns_map, &element_index),
            "LocalOnly"
        );
    }
}
