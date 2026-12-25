//! Definition linkbase parsing for dimension relationships.
//!
//! Parses arcs:
//! - `hypercube-dimension` → Hypercube → Dimension
//! - `dimension-domain` → Dimension → Domain
//! - `domain-member` → Parent → Child member
//! - `all`/`notAll` → Primary item → Hypercube, positive or excluding
//!
//! `xbrldt:closed`, `xbrldt:contextElement` and the inheritance of hypercubes
//! through `domain-member` arcs are not read.

use crate::error::TaxonomyLoaderError;
use crate::xml_util;
use roxmltree::{Document, Node};
use std::collections::{BTreeSet, HashMap, HashSet};
use xbrlkit_report_types::ExpandedName;
use xbrlkit_taxonomy_types::{DimensionTaxonomy, Domain, DomainMember, Hypercube};

const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
const XBRLDT_NS: &str = "http://xbrl.org/2005/xbrldt";

/// Arc role URIs for dimension relationships.
pub const ARCROLE_HYPERCUBE_DIMENSION: &str = "http://xbrl.org/int/dim/arcrole/hypercube-dimension";
pub const ARCROLE_DIMENSION_DOMAIN: &str = "http://xbrl.org/int/dim/arcrole/dimension-domain";
pub const ARCROLE_DOMAIN_MEMBER: &str = "http://xbrl.org/int/dim/arcrole/domain-member";
pub const ARCROLE_ALL: &str = "http://xbrl.org/int/dim/arcrole/all";
pub const ARCROLE_NOT_ALL: &str = "http://xbrl.org/int/dim/arcrole/notAll";

/// The dimension-domain and domain-member arcs of one load.
///
/// Relationships form a network per link role and their document order carries
/// no meaning, so the domains are built only once every arc is known.
#[derive(Default)]
pub struct DomainArcs {
    /// Each domain with the role its member network starts in.
    domains: BTreeSet<(String, String)>,
    /// `(role, parent)` to the arcs leaving the parent in that role.
    members: HashMap<(String, String), Vec<MemberArc>>,
}

struct MemberArc {
    member: String,
    order: i32,
    /// Role the relationships below the member continue in.
    next_role: String,
}

impl DomainArcs {
    /// Adds every domain, with the members reachable from it, to the taxonomy.
    ///
    /// A domain declared in several roles gets the members of all of them.
    pub fn add_domains_to(&self, taxonomy: &mut DimensionTaxonomy) {
        for (domain_qname, domain_role) in &self.domains {
            let domain = taxonomy
                .domains
                .entry(domain_qname.clone())
                .or_insert_with(|| Domain::new(domain_qname));
            let mut pending = vec![(domain_role, domain_qname)];
            let mut visited = HashSet::new();
            while let Some((role, parent)) = pending.pop() {
                if !visited.insert((role, parent)) {
                    continue;
                }
                let arcs = self.members.get(&(role.clone(), parent.clone()));
                for arc in arcs.into_iter().flatten() {
                    pending.push((&arc.next_role, &arc.member));
                    // The first path to a member decides its parent, which
                    // keeps the hierarchy free of cycles.
                    if arc.member != *domain_qname && !domain.contains(&arc.member) {
                        domain.add_member(DomainMember {
                            qname: arc.member.clone(),
                            parent: (parent != domain_qname).then(|| parent.clone()),
                            order: arc.order,
                            label: None,
                        });
                    }
                }
            }
        }
    }
}

/// Parses the definition links in a linkbase, or in a schema with embedded
/// linkbases.
pub fn parse_definition_linkbase(
    content: &str,
    taxonomy: &mut DimensionTaxonomy,
    domain_arcs: &mut DomainArcs,
    element_index: &HashMap<String, String>,
) -> Result<(), TaxonomyLoaderError> {
    let doc = Document::parse(content)?;

    // Extract namespace prefixes
    let ns_map = xml_util::extract_namespaces(&doc);

    for node in doc.root_element().descendants() {
        if node.tag_name().name() == "definitionLink" {
            parse_definition_link(node, &ns_map, taxonomy, domain_arcs, element_index);
        }
    }
    Ok(())
}

/// Parses a single definitionLink element.
fn parse_definition_link(
    link_node: Node<'_, '_>,
    ns_map: &HashMap<String, String>,
    taxonomy: &mut DimensionTaxonomy,
    domain_arcs: &mut DomainArcs,
    element_index: &HashMap<String, String>,
) {
    // Collect all locators (xlink:href -> canonical expanded-name mappings)
    let locators = extract_locators(link_node, ns_map, element_index);

    let role = link_node.attribute((XLINK_NS, "role")).unwrap_or("");

    // Collect all arcs
    for node in link_node.children() {
        let tag_name = node.tag_name().name();
        if tag_name == "definitionArc" {
            parse_definition_arc(node, role, &locators, taxonomy, domain_arcs);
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
    taxonomy: &mut DimensionTaxonomy,
    domain_arcs: &mut DomainArcs,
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

    let order_str = arc_node.attribute("order").unwrap_or("0");
    let order: i32 = order_str.parse().unwrap_or(0);

    let from_qname = locators.get(from_label).cloned().unwrap_or_default();
    let to_qname = locators.get(to_label).cloned().unwrap_or_default();

    if from_qname.is_empty() || to_qname.is_empty() {
        return;
    }

    // Relationships that continue from this arc do so in its target role.
    let next_role = arc_node
        .attribute((XBRLDT_NS, "targetRole"))
        .unwrap_or(role)
        .to_string();

    match arcrole {
        ARCROLE_HYPERCUBE_DIMENSION => {
            // Link hypercube to dimension
            link_hypercube_dimension(taxonomy, &from_qname, &to_qname);
        }
        ARCROLE_DIMENSION_DOMAIN => {
            // Link dimension to domain
            taxonomy.link_dimension_domain(from_qname.clone(), to_qname.clone());
            domain_arcs.domains.insert((to_qname, next_role));
        }
        ARCROLE_DOMAIN_MEMBER => {
            domain_arcs
                .members
                .entry((role.to_string(), from_qname))
                .or_default()
                .push(MemberArc {
                    member: to_qname,
                    order,
                    next_role,
                });
        }
        ARCROLE_ALL => {
            // Positive hypercube: the primary item must be valid against it
            link_concept_hypercube(taxonomy, &from_qname, &to_qname, true);
        }
        ARCROLE_NOT_ALL => {
            // Excluding hypercube: the primary item must not be valid against it
            link_concept_hypercube(taxonomy, &from_qname, &to_qname, false);
        }
        _ => {
            // Unknown arcrole, ignore
        }
    }
}

/// Links a hypercube to a dimension.
fn link_hypercube_dimension(
    taxonomy: &mut DimensionTaxonomy,
    hypercube_qname: &str,
    dimension_qname: &str,
) {
    // Get or create the hypercube
    let hypercube = taxonomy
        .hypercubes
        .entry(hypercube_qname.to_string())
        .or_insert_with(|| Hypercube::new(hypercube_qname));

    hypercube.add_dimension(dimension_qname.to_string(), false);
}

/// Links a concept to a hypercube.
fn link_concept_hypercube(
    taxonomy: &mut DimensionTaxonomy,
    concept_qname: &str,
    hypercube_qname: &str,
    is_all: bool,
) {
    taxonomy.associate_concept_hypercube(concept_qname, hypercube_qname, is_all);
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
