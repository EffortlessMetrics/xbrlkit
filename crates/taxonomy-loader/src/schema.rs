//! XSD schema parsing for dimension elements.
//!
//! Detects:
//! - `xbrldt:hypercubeItem` elements → Hypercubes
//! - `xbrldt:dimensionItem` elements → Dimensions
//!
//! Domain members are found through the definition linkbases.

use crate::error::TaxonomyLoaderError;
use crate::xml_util::{self, unqualified_attribute};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, HashMap};
use xbrlkit_report_types::ExpandedName;
use xbrlkit_taxonomy_types::{Dimension, DimensionTaxonomy, Hypercube};

const XSD_NS: &str = "http://www.w3.org/2001/XMLSchema";
const XBRLDT_NS: &str = "http://xbrl.org/2005/xbrldt";

/// The longest chain of restrictions followed from a simple type to the
/// built-in type below it.
const MAX_DERIVATION_STEPS: usize = 64;

/// A namespace-free schema can declare the same ID under several namespaces.
type NamespaceDeclarations = HashMap<String, HashMap<String, DeclaredElement>>;

/// The declarations of all schemas of one load.
#[derive(Debug, Clone, Default)]
pub(crate) struct SchemaIndex {
    /// Document, effective target namespace, then element ID or name.
    elements: HashMap<String, NamespaceDeclarations>,
    /// Simple type to the type it restricts, if it adds no facet.
    restrictions: HashMap<String, String>,
    /// The referring namespace, document and fragment of each typed domain.
    typed_domains: BTreeMap<String, (String, String, String)>,
}

#[derive(Debug, Clone)]
struct DeclaredElement {
    /// Canonical expanded-name key.
    qname: String,
    /// Expanded-name key of the declared type, or of the type that an anonymous
    /// one restricts without a facet.
    value_type: Option<String>,
}

impl SchemaIndex {
    fn declaration(&self, document: &str, id: &str, namespace: &str) -> Option<&DeclaredElement> {
        let namespaces = self.elements.get(document)?;
        if let Some(elements) = namespaces.get(namespace) {
            return elements.get(id);
        }
        // An imported schema usually declares a different namespace. Only
        // fall back when there is one unambiguous target for the reference.
        let mut named = namespaces.iter().filter(|(ns, _)| !ns.is_empty());
        let elements = match named.next() {
            Some((_, elements)) if named.next().is_none() => elements,
            None => namespaces.get("")?,
            _ => return None,
        };
        elements.get(id)
    }

    pub(crate) fn element(&self, document: &str, id: &str, namespace: &str) -> Option<&str> {
        Some(&self.declaration(document, id, namespace)?.qname)
    }

    /// Gives each typed dimension the type of its domain element, which can be
    /// declared in a schema that is loaded after the dimension.
    pub(crate) fn set_typed_value_types(&self, taxonomy: &mut DimensionTaxonomy) {
        for (dimension, (namespace, document, id)) in &self.typed_domains {
            let declared = self
                .declaration(document, id, namespace)
                .and_then(|element| element.value_type.as_deref());
            if let Some(declared) = declared
                && let Some(Dimension::Typed { value_type, .. }) =
                    taxonomy.dimensions.get_mut(dimension)
            {
                *value_type = self.value_type(declared);
            }
        }
    }

    /// Returns `xs:` and the local name for a built-in type and for one that
    /// restricts it without a facet, and otherwise the expanded name of the
    /// declared type.
    fn value_type(&self, declared: &str) -> String {
        let mut current = declared;
        for _ in 0..MAX_DERIVATION_STEPS {
            if let Some(local) = current
                .strip_prefix('{')
                .and_then(|name| name.strip_prefix(XSD_NS))
                .and_then(|name| name.strip_prefix('}'))
            {
                return format!("xs:{local}");
            }
            let Some(base) = self.restrictions.get(current) else {
                break;
            };
            current = base;
        }
        declared.to_string()
    }
}

/// Parses an XSD schema file, adds its dimension elements to `taxonomy` and
/// records its declarations in `index`.
///
/// `target_ns` differs from the `targetNamespace` attribute only when a schema
/// without one is included in another schema.
pub(crate) fn parse_schema(
    content: &str,
    path: &str,
    target_ns: &str,
    taxonomy: &mut DimensionTaxonomy,
    index: &mut SchemaIndex,
) -> Result<(), TaxonomyLoaderError> {
    let doc = Document::parse(content)?;

    for node in doc.root_element().children() {
        match (node.tag_name().namespace(), node.tag_name().name()) {
            (Some(XSD_NS), "element") => parse_element(node, path, target_ns, taxonomy, index),
            (Some(XSD_NS), "simpleType") => {
                if let Some(name) = unqualified_attribute(node, "name")
                    && let Some(base) = restricted_type(node, target_ns)
                {
                    index
                        .restrictions
                        .insert(expanded_key(target_ns, name), base);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The canonical key of a name; no namespace gives an unqualified one.
fn expanded_key(namespace: &str, local: &str) -> String {
    if namespace.is_empty() {
        ExpandedName::unqualified(local).key()
    } else {
        ExpandedName::new(namespace, local).key()
    }
}

/// Resolves a type reference. In a schema without a target namespace an
/// unqualified reference means the namespace that it is included in.
fn type_key(reference: &str, node: Node<'_, '_>, target_ns: &str) -> String {
    let reference = reference.trim();
    let (prefix, local) = reference
        .split_once(':')
        .map_or((None, reference), |(prefix, local)| (Some(prefix), local));
    match node.lookup_namespace_uri(prefix) {
        Some(namespace) => expanded_key(namespace, local),
        None if prefix.is_some() => format!("?{reference}"),
        None if unqualified_attribute(node.document().root_element(), "targetNamespace")
            .is_some() =>
        {
            expanded_key("", local)
        }
        None => expanded_key(target_ns, local),
    }
}

/// Returns the type that a `simpleType` element restricts, or `None` if it adds
/// a facet, or is a list or union.
fn restricted_type(simple_type: Node<'_, '_>, target_ns: &str) -> Option<String> {
    let mut simple_type = simple_type;
    loop {
        let restriction = simple_type
            .children()
            .find(|child| child.has_tag_name((XSD_NS, "restriction")))?;
        let mut anonymous_base = None;
        for child in restriction.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "annotation" => {}
                "simpleType" => anonymous_base = Some(child),
                _ => return None,
            }
        }
        if let Some(base) = unqualified_attribute(restriction, "base") {
            return Some(type_key(base, restriction, target_ns));
        }
        simple_type = anonymous_base?;
    }
}

/// Parses an individual element definition.
fn parse_element(
    node: Node<'_, '_>,
    path: &str,
    target_ns: &str,
    taxonomy: &mut DimensionTaxonomy,
    index: &mut SchemaIndex,
) {
    let name = unqualified_attribute(node, "name").unwrap_or("").trim();
    let substitution_group = unqualified_attribute(node, "substitutionGroup")
        .unwrap_or("")
        .trim();
    let (prefix, local) = substitution_group
        .split_once(':')
        .map_or((None, substitution_group), |(prefix, local)| {
            (Some(prefix), local)
        });

    // Skip if no name
    if name.is_empty() {
        return;
    }

    // Canonical identity is target namespace + local name, never a document
    // prefix.
    let qname = expanded_key(target_ns, name);

    // Index by schema element id when present, otherwise by local name.
    let element_id = unqualified_attribute(node, "id")
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .unwrap_or(name);
    let element = DeclaredElement {
        qname: qname.clone(),
        value_type: match unqualified_attribute(node, "type") {
            Some(reference) => Some(type_key(reference, node, target_ns)),
            None => node
                .children()
                .find(|child| child.has_tag_name((XSD_NS, "simpleType")))
                .and_then(|simple_type| restricted_type(simple_type, target_ns)),
        },
    };
    let namespaces = index.elements.entry(path.to_owned()).or_default();
    namespaces
        .entry(target_ns.to_owned())
        .or_default()
        .insert(element_id.to_owned(), element);

    if node.lookup_namespace_uri(prefix) != Some(XBRLDT_NS) {
        return;
    }
    if local == "hypercubeItem" {
        taxonomy
            .hypercubes
            .entry(qname.clone())
            .or_insert_with(|| Hypercube::new(&qname));
    }

    // Check for dimensionItem
    if local == "dimensionItem" {
        // `xbrldt:typedDomainRef` marks a typed dimension. It names the element
        // that holds the values; the type of the dimension itself is only that
        // of an abstract item.
        let dimension =
            if let Some(typed_domain_ref) = node.attribute((XBRLDT_NS, "typedDomainRef")) {
                let domain = xml_util::resolve_reference(path, node, typed_domain_ref);
                if let Some(id) = domain.fragment {
                    index
                        .typed_domains
                        .insert(qname.clone(), (target_ns.to_owned(), domain.document, id));
                }
                Dimension::Typed {
                    qname,
                    // Stays if the domain element or its type is not found.
                    value_type: typed_domain_ref.to_string(),
                    required: false,
                }
            } else {
                Dimension::Explicit {
                    qname,
                    default_domain: None,
                    required: false,
                }
            };
        taxonomy.add_dimension(dimension);
    }
}

pub(crate) fn target_namespace(content: &str) -> Result<String, TaxonomyLoaderError> {
    let doc = Document::parse(content)?;
    let root = doc.root_element();
    if !root.has_tag_name((XSD_NS, "schema")) {
        return Err(TaxonomyLoaderError::MissingElement(
            "XSD schema root".into(),
        ));
    }
    Ok(unqualified_attribute(root, "targetNamespace")
        .unwrap_or("")
        .trim()
        .to_string())
}

/// How the target namespace of a schema follows from the way it was reached.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum NamespaceRule {
    /// An entrypoint or locator target: any namespace.
    Any,
    /// An import: the namespace it names.
    Import(String),
    /// An include: that of the including schema, which a schema without one
    /// takes over (XML Schema 1.0 part 1, section 4.2.1).
    Include(String),
}

impl NamespaceRule {
    /// Returns the target namespace of a schema whose `targetNamespace` is
    /// `actual`.
    pub(crate) fn target<'a>(&'a self, actual: &'a str) -> Result<&'a str, TaxonomyLoaderError> {
        match self {
            Self::Include(including) if actual.is_empty() => Ok(including),
            Self::Import(expected) | Self::Include(expected) if actual != expected => {
                let edge = if matches!(self, Self::Import(_)) {
                    "imported"
                } else {
                    "included"
                };
                Err(TaxonomyLoaderError::InvalidSchemaRef(format!(
                    "expected {edge} namespace {expected:?}, found {actual:?}"
                )))
            }
            _ => Ok(actual),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct SchemaRef {
    pub path: String,
    pub namespace: NamespaceRule,
}

/// Extracts the import/include references of a schema with this target
/// namespace.
pub(crate) fn extract_import_refs(
    content: &str,
    base_path: &str,
    target_ns: &str,
) -> Result<Vec<SchemaRef>, TaxonomyLoaderError> {
    let doc = Document::parse(content)?;
    let mut refs = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for node in doc.root_element().children() {
        let tag = node.tag_name().name();
        if node.tag_name().namespace() == Some(XSD_NS)
            && (tag == "import" || tag == "include")
            && let Some(schema_location) = unqualified_attribute(node, "schemaLocation")
        {
            let resolved = xml_util::resolve_reference(base_path, node, schema_location);
            let reference = SchemaRef {
                path: resolved.document,
                namespace: if tag == "import" {
                    NamespaceRule::Import(
                        unqualified_attribute(node, "namespace")
                            .unwrap_or("")
                            .trim()
                            .to_string(),
                    )
                } else {
                    NamespaceRule::Include(target_ns.to_string())
                },
            };
            if seen.insert(reference.clone()) {
                refs.push(reference);
                crate::discovery::check_count(refs.len())?;
            }
        }
    }

    Ok(refs)
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;

    use super::*;

    /// Parses `content` as `test.xsd` under its own target namespace.
    fn parse(content: &str) -> anyhow::Result<(DimensionTaxonomy, SchemaIndex)> {
        let target_ns = target_namespace(content).context("schema root")?;
        let mut taxonomy = DimensionTaxonomy::new();
        let mut index = SchemaIndex::default();
        parse_schema(content, "test.xsd", &target_ns, &mut taxonomy, &mut index)
            .context("schema parse")?;
        index.set_typed_value_types(&mut taxonomy);
        Ok((taxonomy, index))
    }

    const TEST_SCHEMA: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
            xmlns:xbrli="http://www.xbrl.org/2001/instance"
            xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
            xmlns:us-gaap="http://fasb.org/us-gaap/2024"
            targetNamespace="http://fasb.org/us-gaap/2024"
            elementFormDefault="qualified">

    <xsd:import namespace="http://www.xbrl.org/2001/instance"
              schemaLocation="http://www.xbrl.org/2001/xbrl-instance-2001-12-31.xsd"/>
    <xsd:import namespace="http://xbrl.org/2005/xbrldt"
              schemaLocation="http://www.xbrl.org/2005/xbrldt-2005.xsd"/>

    <xsd:element id="us-gaap_StatementTable"
                 name="StatementTable"
                 substitutionGroup="xbrldt:hypercubeItem"
                 type="xbrli:stringItemType"
                 xbrli:periodType="duration"
                 abstract="true"/>

    <xsd:element id="us-gaap_StatementScenarioAxis"
                 name="StatementScenarioAxis"
                 substitutionGroup="xbrldt:dimensionItem"
                 type="xbrli:stringItemType"
                 xbrli:periodType="duration"
                 abstract="true"/>

</xsd:schema>
"#;

    #[test]
    fn test_parse_schema_detects_hypercube() -> anyhow::Result<()> {
        let (taxonomy, _) = parse(TEST_SCHEMA)?;

        // Debug output
        // eprintln!("Hypercubes: {:?}", taxonomy.hypercubes.keys().collect::<Vec<_>>());

        anyhow::ensure!(
            taxonomy
                .hypercubes
                .contains_key("{http://fasb.org/us-gaap/2024}StatementTable")
        );
        anyhow::ensure!(taxonomy.hypercubes.len() == 1);

        Ok(())
    }

    #[test]
    fn test_parse_schema_detects_dimension() -> anyhow::Result<()> {
        let (taxonomy, _) = parse(TEST_SCHEMA)?;

        anyhow::ensure!(
            taxonomy
                .dimensions
                .contains_key("{http://fasb.org/us-gaap/2024}StatementScenarioAxis")
        );
        anyhow::ensure!(taxonomy.dimensions.len() == 1);

        Ok(())
    }

    #[test]
    fn test_extract_import_refs() -> anyhow::Result<()> {
        let refs = extract_import_refs(TEST_SCHEMA, "test.xsd", "http://fasb.org/us-gaap/2024")
            .context("expected a value")?;
        anyhow::ensure!(refs.len() == 2);
        anyhow::ensure!(refs.iter().any(|r| r.path.contains("xbrl-instance")));
        anyhow::ensure!(refs.iter().any(|r| r.path.contains("xbrldt-2005")));

        Ok(())
    }

    #[test]
    fn parses_typed_dimension_from_the_shared_fixture() -> anyhow::Result<()> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/synthetic/taxonomy/standard-location-01/schema.xsd");
        let content = std::fs::read_to_string(path).context("fixture schema")?;
        let (taxonomy, _) = parse(&content)?;

        match taxonomy
            .dimensions
            .get("{http://example.com/demo}CustomerAxis")
        {
            Some(Dimension::Typed { value_type, .. }) => {
                anyhow::ensure!(value_type == "xs:string", "typed dimension value space");
            }
            other => anyhow::bail!("expected a typed dimension, got {other:?}"),
        }
        anyhow::ensure!(
            matches!(
                taxonomy
                    .dimensions
                    .get("{http://example.com/demo}ScenarioAxis"),
                Some(Dimension::Explicit { .. })
            ),
            "ScenarioAxis stays explicit"
        );
        anyhow::ensure!(
            taxonomy
                .hypercubes
                .contains_key("{http://example.com/demo}StatementTable")
        );

        Ok(())
    }

    #[test]
    fn target_namespace_identity_ignores_named_and_default_prefixes() -> anyhow::Result<()> {
        // Both xmlns="…" and xmlns:tns="…" map the target namespace; identity
        // is the expanded name, not either document prefix.
        let schema = r#"<?xml version="1.0"?>
<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
            xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
            xmlns="http://example.com/tns"
            xmlns:tns="http://example.com/tns"
            targetNamespace="http://example.com/tns">
  <xsd:element name="Axis" id="tns_Axis"
               substitutionGroup="xbrldt:dimensionItem" type="xsd:string"/>
</xsd:schema>"#;
        let (taxonomy, index) = parse(schema)?;
        anyhow::ensure!(
            taxonomy
                .dimensions
                .contains_key("{http://example.com/tns}Axis"),
            "expected expanded name, got {:?}",
            taxonomy.dimensions.keys().collect::<Vec<_>>()
        );
        anyhow::ensure!(
            !taxonomy.dimensions.contains_key("tns:Axis"),
            "document prefix must not appear in semantic identity"
        );
        anyhow::ensure!(
            !taxonomy.dimensions.contains_key(":Axis"),
            "empty-prefix identity must not be produced"
        );
        anyhow::ensure!(
            index.element("test.xsd", "tns_Axis", "") == Some("{http://example.com/tns}Axis")
        );

        Ok(())
    }

    #[test]
    fn schema_index_uses_name_when_element_has_no_id() -> anyhow::Result<()> {
        let schema = r#"<?xml version="1.0"?>
<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
            xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
            targetNamespace="http://example.com/noid">
  <xsd:element name="Axis"
               substitutionGroup="xbrldt:dimensionItem" type="xsd:string"/>
</xsd:schema>"#;
        let (_, index) = parse(schema)?;
        anyhow::ensure!(
            index.element("test.xsd", "Axis", "") == Some("{http://example.com/noid}Axis")
        );

        Ok(())
    }
}
