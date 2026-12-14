//! Definition linkbase parsing for dimension relationships.
//!
//! Parses arcs:
//! - `hypercube-dimension` → Hypercube → Dimension
//! - `dimension-domain` → Dimension → Domain
//! - `domain-member` → Parent → Child member
//! - `all`/`notAll` → Closed vs open hypercubes

use crate::error::TaxonomyLoaderError;
use crate::xml_util;
use roxmltree::{Document, Node};
use std::collections::HashMap;
use xbrlkit_report_types::ExpandedName;
use xbrlkit_taxonomy_types::{Domain, DomainMember, Hypercube};

/// Arc role URIs for dimension relationships.
pub const ARCROLE_HYPERCUBE_DIMENSION: &str = "http://xbrl.org/int/dim/arcrole/hypercube-dimension";
pub const ARCROLE_DIMENSION_DOMAIN: &str = "http://xbrl.org/int/dim/arcrole/dimension-domain";
pub const ARCROLE_DOMAIN_MEMBER: &str = "http://xbrl.org/int/dim/arcrole/domain-member";
pub const ARCROLE_ALL: &str = "http://xbrl.org/int/dim/arcrole/all";
pub const ARCROLE_NOT_ALL: &str = "http://xbrl.org/int/dim/arcrole/notAll";

/// Parses a definition linkbase file.
pub fn parse_definition_linkbase(
    content: &str,
    taxonomy: &mut xbrlkit_taxonomy_types::DimensionTaxonomy,
    element_index: &HashMap<String, String>,
) -> Result<(), TaxonomyLoaderError> {
    let doc = Document::parse(content)?;

    // Extract namespace prefixes
    let ns_map = xml_util::extract_namespaces(&doc);

    // Find all linkbaseRef elements to locate definition links
    // Process all link:definitionLink elements
    for node in doc.root_element().descendants() {
        if node.tag_name().name() == "definitionLink" {
            parse_definition_link(node, &ns_map, taxonomy, element_index);
        }
    }
    Ok(())
}

/// Parses a single definitionLink element.
fn parse_definition_link(
    link_node: Node<'_, '_>,
    ns_map: &HashMap<String, String>,
    taxonomy: &mut xbrlkit_taxonomy_types::DimensionTaxonomy,
    element_index: &HashMap<String, String>,
) {
    // Collect all locators (xlink:href -> canonical expanded-name mappings)
    let locators = extract_locators(link_node, ns_map, element_index);

    // Collect all arcs
    for node in link_node.children() {
        let tag_name = node.tag_name().name();
        if tag_name == "definitionArc" {
            parse_definition_arc(node, &locators, taxonomy);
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
    locators: &HashMap<String, String>,
    taxonomy: &mut xbrlkit_taxonomy_types::DimensionTaxonomy,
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

    match arcrole {
        ARCROLE_HYPERCUBE_DIMENSION => {
            // Link hypercube to dimension
            link_hypercube_dimension(taxonomy, &from_qname, &to_qname);
        }
        ARCROLE_DIMENSION_DOMAIN => {
            // Link dimension to domain
            taxonomy.link_dimension_domain(from_qname.clone(), to_qname.clone());

            // Ensure domain exists
            if !taxonomy.domains.contains_key(&to_qname) {
                taxonomy.add_domain(Domain::new(&to_qname));
            }
        }
        ARCROLE_DOMAIN_MEMBER => {
            // Add member to domain
            add_domain_member(taxonomy, &from_qname, &to_qname, order);
        }
        ARCROLE_ALL => {
            // Closed hypercube - all dimensions required
            link_concept_hypercube(taxonomy, &from_qname, &to_qname, true);
        }
        ARCROLE_NOT_ALL => {
            // Open hypercube - dimensions optional
            link_concept_hypercube(taxonomy, &from_qname, &to_qname, false);
        }
        _ => {
            // Unknown arcrole, ignore
        }
    }
}

/// Links a hypercube to a dimension.
fn link_hypercube_dimension(
    taxonomy: &mut xbrlkit_taxonomy_types::DimensionTaxonomy,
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
    taxonomy: &mut xbrlkit_taxonomy_types::DimensionTaxonomy,
    concept_qname: &str,
    hypercube_qname: &str,
    is_all: bool,
) {
    taxonomy.associate_concept_hypercube(concept_qname, hypercube_qname, is_all);
}

/// Adds a member to a domain.
///
/// A `domain-member` arc whose parent is itself a member (an `Actual -> Child`
/// arc) extends the domain that already contains the parent and records the
/// parent link. When the parent is not a known member it is treated as the
/// domain (the usual `Domain -> Member` arc).
fn add_domain_member(
    taxonomy: &mut xbrlkit_taxonomy_types::DimensionTaxonomy,
    parent_qname: &str,
    member_qname: &str,
    order: i32,
) {
    let host_domain = taxonomy
        .domains
        .iter()
        .find(|(_, domain)| domain.members.contains_key(parent_qname))
        .map(|(qname, _)| qname.clone());
    let domain_qname = host_domain.unwrap_or_else(|| parent_qname.to_string());

    let domain = taxonomy
        .domains
        .entry(domain_qname.clone())
        .or_insert_with(|| Domain::new(&domain_qname));

    let parent = if parent_qname == domain_qname {
        None
    } else {
        Some(parent_qname.to_string())
    };

    domain.add_member(DomainMember {
        qname: member_qname.to_string(),
        parent,
        order,
        label: None,
    });
}

/// Extracts linkbase references from a schema.
pub fn extract_linkbase_refs(
    content: &str,
    base_path: &str,
) -> Result<Vec<String>, TaxonomyLoaderError> {
    let doc = Document::parse(content)?;
    let mut refs = Vec::new();

    let base_dir = xml_util::base_dir_from_path(base_path);

    for node in doc.root_element().descendants() {
        // Check for linkbaseRef with or without namespace prefix
        let tag_name = node.tag_name();
        let local_name = tag_name.name();

        let is_linkbase_ref = local_name == "linkbaseRef";

        if is_linkbase_ref {
            // Try namespaced attribute first, then fallback to prefixed name
            let href = node
                .attribute("{http://www.w3.org/1999/xlink}href")
                .or_else(|| node.attribute("href"))
                .or_else(|| {
                    // Look for xlink:href as a prefixed attribute
                    node.attributes()
                        .find(|a| {
                            a.name().ends_with("href")
                                && a.namespace() == Some("http://www.w3.org/1999/xlink")
                        })
                        .map(|a| a.value())
                });

            if let Some(href) = href {
                let resolved = xml_util::resolve_path(&base_dir, href);
                // Only process definition linkbases
                if resolved.ends_with("_def.xml") || resolved.contains("definition") {
                    refs.push(resolved);
                }
            }
        }
    }
    Ok(refs)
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
