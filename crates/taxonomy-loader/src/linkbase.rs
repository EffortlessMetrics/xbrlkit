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
    canonical_prefixes: &HashMap<String, String>,
) -> Result<(), TaxonomyLoaderError> {
    let doc = Document::parse(content)?;

    // Extract namespace prefixes
    let ns_map = xml_util::extract_namespaces(&doc);

    // Find all linkbaseRef elements to locate definition links
    // Process all link:definitionLink elements
    for node in doc.root_element().descendants() {
        if node.tag_name().name() == "definitionLink" {
            parse_definition_link(node, &ns_map, taxonomy, canonical_prefixes);
        }
    }
    Ok(())
}

/// Parses a single definitionLink element.
fn parse_definition_link(
    link_node: Node<'_, '_>,
    ns_map: &HashMap<String, String>,
    taxonomy: &mut xbrlkit_taxonomy_types::DimensionTaxonomy,
    canonical_prefixes: &HashMap<String, String>,
) {
    // Collect all locators (xlink:href -> QName mappings)
    let locators = extract_locators(link_node, ns_map, canonical_prefixes);

    // Collect all arcs
    for node in link_node.children() {
        let tag_name = node.tag_name().name();
        if tag_name == "definitionArc" {
            parse_definition_arc(node, &locators, taxonomy);
        }
    }
}

/// Extracts locator elements mapping xlink:label to `QName`.
fn extract_locators(
    link_node: Node<'_, '_>,
    ns_map: &HashMap<String, String>,
    canonical_prefixes: &HashMap<String, String>,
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
                let qname = extract_qname_from_href(href, ns_map, canonical_prefixes);
                locators.insert(label.to_string(), qname);
            }
        }
    }

    locators
}

/// Extracts `QName` from href like "schema.xsd#us-gaap_StatementTable".
///
/// The identity must agree with the schema parser. The fragment prefix is
/// resolved to a namespace URI, then mapped through the canonical prefixes the
/// loader learned from the schemas, so a linkbase that declares a different
/// prefix for the same namespace still yields the schema's identity. The
/// linkbase's own named prefix and finally the URI's last segment are
/// fallbacks.
fn extract_qname_from_href(
    href: &str,
    ns_map: &HashMap<String, String>,
    canonical_prefixes: &HashMap<String, String>,
) -> String {
    // Parse the fragment identifier
    if let Some((_schema, fragment)) = href.split_once('#') {
        // Fragment is typically the element ID, which often contains the QName
        // with underscores instead of colons (e.g., "us-gaap_StatementTable")
        if let Some((prefix, local)) = fragment.split_once('_') {
            // Map prefix to namespace if available
            if let Some(ns) = ns_map.get(prefix) {
                if let Some(canonical) = canonical_prefixes.get(ns) {
                    return format!("{canonical}:{local}");
                }
                let preferred = ns_map
                    .iter()
                    .filter(|(candidate, uri)| *uri == ns && !candidate.is_empty())
                    .map(|(candidate, _)| candidate.as_str())
                    .min()
                    .unwrap_or_else(|| ns.split('/').next_back().unwrap_or(prefix));
                return format!("{preferred}:{local}");
            }
            return format!("{prefix}:{local}");
        }
        return fragment.to_string();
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
        let mut canonical = HashMap::new();
        canonical.insert("http://example.com/demo".to_string(), "demo".to_string());

        let qname = extract_qname_from_href("schema.xsd#other_ScenarioAxis", &ns_map, &canonical);
        assert_eq!(qname, "demo:ScenarioAxis");
    }

    #[test]
    fn locator_falls_back_to_its_own_named_prefix() {
        let mut ns_map = HashMap::new();
        ns_map.insert("other".to_string(), "http://example.com/demo".to_string());
        let canonical = HashMap::new();
        let qname = extract_qname_from_href("schema.xsd#other_ScenarioAxis", &ns_map, &canonical);
        assert_eq!(qname, "other:ScenarioAxis");
    }
}
