//! XBRL Context parsing with XBRL Dimensions support.
//!
//! Contexts in XBRL provide:
//! - Entity identifier (who)
//! - Period (when)
//! - Dimensional information (what slice of data)
//!
//! XBRL Dimensions adds explicit dimensions via segment/scenario containers.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use xbrlkit_report_types::ExpandedName;

const XBRLI: &str = "http://www.xbrl.org/2003/instance";

/// Normalized context identifier.
///
/// XML `ID`/`IDREF` values (including XBRL `contextRef`) are case-sensitive,
/// so `Ctx-A` and `ctx-a` are distinct contexts. Only the surrounding
/// whitespace permitted by XML attribute-value normalization is removed.
#[must_use]
pub fn normalize_context_id(raw: &str) -> String {
    raw.trim().to_string()
}

/// Entity identifier with scheme and value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EntityIdentifier {
    pub scheme: String,
    pub value: String,
}

/// Time period for a context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Period {
    /// A specific instant in time (e.g., 2024-12-31)
    Instant(String),
    /// A duration with start and end dates
    Duration { start: String, end: String },
    /// Forever (rarely used)
    #[default]
    Forever,
}

/// A dimensional member reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DimensionMember {
    /// Canonical expanded-name key for the dimension, e.g.
    /// `{http://fasb.org/us-gaap/2023}StatementScenarioAxis`.
    /// An unresolved prefix stays explicit as `?prefix:local`.
    pub dimension: String,
    /// Canonical expanded-name key for the member (or typed value for typed
    /// dimensions). Explicit members use the same canonical key form.
    pub member: String,
    /// Whether this is a typed dimension value vs explicit member
    pub is_typed: bool,
    /// For typed dimensions, the actual value
    pub typed_value: Option<String>,
}

/// Dimensional container (segment or scenario).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DimensionalContainer {
    /// Explicit dimension-member pairs
    pub dimensions: Vec<DimensionMember>,
    /// Raw XML content for complex cases
    pub raw_xml: Option<String>,
}

/// A complete XBRL context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Context {
    /// Context ID (normalized)
    pub id: String,
    /// Entity identifier
    pub entity: EntityIdentifier,
    /// Optional entity segment (dimensional)
    pub entity_segment: Option<DimensionalContainer>,
    /// Time period
    pub period: Period,
    /// Optional scenario (dimensional or other)
    pub scenario: Option<DimensionalContainer>,
}

/// Collection of contexts indexed by ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ContextSet {
    contexts: BTreeMap<String, Context>,
}

impl ContextSet {
    /// Create an empty context set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a context to the set.
    pub fn insert(&mut self, context: Context) {
        self.contexts.insert(context.id.clone(), context);
    }

    /// Get a context by ID.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Context> {
        self.contexts.get(&normalize_context_id(id))
    }

    /// Iterate over all contexts.
    pub fn iter(&self) -> impl Iterator<Item = &Context> {
        self.contexts.values()
    }

    /// Number of contexts.
    #[must_use]
    pub fn len(&self) -> usize {
        self.contexts.len()
    }

    /// Check if empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.contexts.is_empty()
    }
}

/// Errors that can occur during context parsing.
#[derive(Debug, thiserror::Error)]
pub enum ContextError {
    #[error("XML parsing error: {0}")]
    Xml(String),
    #[error("Missing required element: {0}")]
    MissingElement(String),
    #[error("Invalid period format: {0}")]
    InvalidPeriod(String),
    #[error("Invalid entity identifier: {0}")]
    InvalidEntity(String),
}

/// Parse contexts from an XBRL instance document XML.
///
/// This legacy reader leaves unprefixed dimension and member names
/// unqualified. For filing validation use [`parse_contexts_with_diagnostics`]
/// to resolve the default namespace and surface unrepresented content.
///
/// # Errors
///
/// Returns an error if the XML is malformed or a context is missing required
/// entity or period data, has an empty entity identifier, or has an incomplete
/// duration period.
pub fn parse_contexts(xml: &str) -> Result<ContextSet, ContextError> {
    let mut set = ContextSet::new();

    if xml.trim().is_empty() {
        return Ok(set);
    }

    let doc = roxmltree::Document::parse(xml).map_err(|e| ContextError::Xml(e.to_string()))?;

    // Find all context elements anywhere in the document
    for node in doc.descendants() {
        if node.is_element()
            && node.tag_name().name() == "context"
            && let Some(id_attr) = node.attribute("id")
        {
            let context =
                parse_context_element(&node, id_attr, &mut Vec::new(), QNameDefaults::Unqualified)?;
            set.insert(context);
        }
    }

    Ok(set)
}

/// What [`parse_contexts_with_diagnostics`] found wrong with one context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ContextDiagnosticKind {
    /// The context has unusable entity or period data and is not in the set.
    Malformed,
    /// The context has no `id`, or a blank one, and is not in the set.
    MissingId,
    /// An earlier context has the same `id`. The set holds the later one, as
    /// it does for [`parse_contexts`].
    DuplicateId,
    /// The context is in the set, but part of its segment or scenario is not
    /// represented in the model, so contexts that differ only there look equal.
    DroppedContent,
}

/// One problem found while parsing contexts.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ContextDiagnostic {
    pub kind: ContextDiagnosticKind,
    /// The normalized context id; `None` only for
    /// [`ContextDiagnosticKind::MissingId`].
    pub context_id: Option<String>,
    /// Complete sentence that names the context.
    pub message: String,
}

/// The usable contexts of a document plus everything that is wrong with them.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct ContextParse {
    pub contexts: ContextSet,
    /// In document order. Empty means nothing was skipped, replaced or dropped.
    pub diagnostics: Vec<ContextDiagnostic>,
}

/// Parse contexts, keeping the usable ones when others are not.
///
/// Unlike [`parse_contexts`], which stops at the first bad context and does
/// not mention skipped content, this reports every problem as a
/// [`ContextDiagnostic`]. Callers must surface the diagnostics: a non-empty
/// list means the set does not fully describe the document. Only `context`
/// elements in the XBRL instance namespace are considered. Unprefixed
/// dimension and member `QName` values use the in-scope default namespace.
///
/// # Errors
///
/// Returns an error only when `xml` is not well-formed.
pub fn parse_contexts_with_diagnostics(xml: &str) -> Result<ContextParse, ContextError> {
    let mut parsed = ContextParse::default();
    if xml.trim().is_empty() {
        return Ok(parsed);
    }
    let doc = roxmltree::Document::parse(xml).map_err(|e| ContextError::Xml(e.to_string()))?;

    for (index, node) in doc
        .descendants()
        .filter(|node| node.has_tag_name((XBRLI, "context")))
        .enumerate()
    {
        let id = normalize_context_id(node.attribute("id").unwrap_or_default());
        if id.is_empty() {
            parsed.diagnostics.push(ContextDiagnostic {
                kind: ContextDiagnosticKind::MissingId,
                context_id: None,
                message: format!("Context number {} in the document has no id", index + 1),
            });
            continue;
        }
        let mut diagnose = |kind, message| {
            parsed.diagnostics.push(ContextDiagnostic {
                kind,
                context_id: Some(id.clone()),
                message,
            });
        };
        let mut dropped = Vec::new();
        match parse_context_element(&node, &id, &mut dropped, QNameDefaults::InScope) {
            Ok(context) => {
                if parsed.contexts.get(&id).is_some() {
                    diagnose(
                        ContextDiagnosticKind::DuplicateId,
                        format!("Context id '{id}' is declared more than once"),
                    );
                }
                for content in dropped {
                    diagnose(
                        ContextDiagnosticKind::DroppedContent,
                        format!("Context '{id}' has content that is not represented: {content}"),
                    );
                }
                parsed.contexts.insert(context);
            }
            Err(error) => diagnose(
                ContextDiagnosticKind::Malformed,
                format!("Context '{id}' could not be parsed: {error}"),
            ),
        }
    }

    Ok(parsed)
}

#[derive(Clone, Copy)]
enum QNameDefaults {
    Unqualified,
    InScope,
}

/// Parse a single context element, describing in `dropped` any segment or
/// scenario content the model cannot hold.
fn parse_context_element(
    node: &roxmltree::Node<'_, '_>,
    id: &str,
    dropped: &mut Vec<String>,
    defaults: QNameDefaults,
) -> Result<Context, ContextError> {
    let entity_node = find_child(node, "entity")
        .ok_or_else(|| ContextError::MissingElement("entity".to_string()))?;

    let entity = parse_entity(&entity_node)?;
    let entity_segment = find_child(&entity_node, "segment")
        .map(|n| parse_dimensional_container(&n, dropped, defaults))
        .transpose()?;

    let period_node = find_child(node, "period")
        .ok_or_else(|| ContextError::MissingElement("period".to_string()))?;
    let period = parse_period(&period_node)?;

    let scenario = find_child(node, "scenario")
        .map(|n| parse_dimensional_container(&n, dropped, defaults))
        .transpose()?;

    Ok(Context {
        id: normalize_context_id(id),
        entity,
        entity_segment,
        period,
        scenario,
    })
}

// A comment or processing instruction can split one simple value into
// several text nodes. In particular, Node::text() returns only the first.
fn simple_value(node: roxmltree::Node<'_, '_>) -> String {
    node.children()
        .filter(roxmltree::Node::is_text)
        .filter_map(|n| n.text())
        .collect()
}

fn nonempty_value(node: roxmltree::Node<'_, '_>) -> Option<String> {
    let value = simple_value(node);
    let trimmed = value.trim_matches([' ', '\n', '\r', '\t']);
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Parse entity identifier.
fn parse_entity(node: &roxmltree::Node<'_, '_>) -> Result<EntityIdentifier, ContextError> {
    let identifier_node = find_child(node, "identifier")
        .ok_or_else(|| ContextError::MissingElement("identifier".to_string()))?;

    let scheme = identifier_node
        .attribute("scheme")
        .unwrap_or("http://www.sec.gov/CIK")
        .to_string();

    let value = nonempty_value(identifier_node)
        .ok_or_else(|| ContextError::InvalidEntity("empty identifier".to_string()))?;

    Ok(EntityIdentifier { scheme, value })
}

/// Parse period element.
fn parse_period(node: &roxmltree::Node<'_, '_>) -> Result<Period, ContextError> {
    if let Some(instant) = find_child(node, "instant") {
        let date = nonempty_value(instant)
            .ok_or_else(|| ContextError::InvalidPeriod("empty instant".to_string()))?;
        return Ok(Period::Instant(date));
    }

    let start_date = find_child(node, "startDate").and_then(nonempty_value);

    let end_date = find_child(node, "endDate").and_then(nonempty_value);

    match (start_date, end_date) {
        (Some(start), Some(end)) => Ok(Period::Duration { start, end }),
        (None, None) => Ok(Period::Forever),
        _ => Err(ContextError::InvalidPeriod(
            "partial duration (only start or end date)".to_string(),
        )),
    }
}

/// Parse dimensional container (segment or scenario).
fn parse_dimensional_container(
    node: &roxmltree::Node<'_, '_>,
    dropped: &mut Vec<String>,
    defaults: QNameDefaults,
) -> Result<DimensionalContainer, ContextError> {
    let before = dropped.len();
    let container = node.tag_name().name();
    let mut dimensions = Vec::new();

    for child in node.children().filter(roxmltree::Node::is_element) {
        let tag_name = child.tag_name().name();

        if !matches!(tag_name, "explicitMember" | "typedMember")
            || child.tag_name().namespace() != Some("http://xbrl.org/2006/xbrldi")
        {
            dropped.push(format!("element {tag_name} in the {container}"));
            continue;
        }
        let dim_attr = child
            .attribute("dimension")
            .filter(|axis| !axis.trim().is_empty())
            .ok_or_else(|| {
                ContextError::MissingElement(format!(
                    "dimension attribute on {tag_name} in the {container}"
                ))
            })?;
        if tag_name == "explicitMember" {
            dimensions.push(DimensionMember {
                dimension: resolve_qname_value(&child, dim_attr, defaults),
                member: resolve_qname_value(&child, &simple_value(child), defaults),
                is_typed: false,
                typed_value: None,
            });
        } else {
            let mut elements = child.children().filter(roxmltree::Node::is_element);
            let value = elements.next();
            if elements.next().is_some()
                || value.is_none_or(|node| {
                    node.attributes().len() > 0 || node.children().any(|inner| inner.is_element())
                })
            {
                dropped.push(format!(
                    "the structured value of typed dimension {dim_attr} in the {container}"
                ));
            }

            // Preserve whitespace. The typed domain may be xs:string.
            let text = value.map_or_default(simple_value);
            dimensions.push(DimensionMember {
                dimension: resolve_qname_value(&child, dim_attr, defaults),
                member: text.clone(),
                is_typed: true,
                typed_value: Some(text),
            });
        }
    }

    Ok(DimensionalContainer {
        dimensions,
        // Even callers of parse_contexts without diagnostics must be able
        // to distinguish partially represented containers.
        raw_xml: (dropped.len() != before)
            .then(|| node.document().input_text()[node.range()].to_string()),
    })
}

/// Resolves a QName-valued attribute or element text to its canonical
/// expanded-name key at the XML source node.
///
/// - `prefix:local` resolves `prefix` with `Node::lookup_namespace_uri` and
///   stores `{namespace}local`; the document prefix is not part of identity.
/// - An unresolvable prefix is kept visibly unresolved as `?prefix:local`.
/// - The legacy reader alone leaves unprefixed names unqualified.
fn resolve_qname_value(
    node: &roxmltree::Node<'_, '_>,
    lexical: &str,
    defaults: QNameDefaults,
) -> String {
    let trimmed = lexical.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some((prefix, local)) = trimmed.split_once(':') {
        if let Some(namespace) = node.lookup_namespace_uri(Some(prefix)) {
            return ExpandedName::new(namespace, local).key();
        }
        return format!("?{trimmed}");
    }
    if matches!(defaults, QNameDefaults::InScope)
        && let Some(namespace) = node.lookup_namespace_uri(None)
    {
        return ExpandedName::new(namespace, trimmed).key();
    }
    ExpandedName::unqualified(trimmed).key()
}

/// Find a child element by name (local name only).
fn find_child<'a, 'b>(
    node: &roxmltree::Node<'a, 'b>,
    name: &str,
) -> Option<roxmltree::Node<'a, 'b>> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == name)
}

/// Get dimensional members from a context (combines segment and scenario).
#[must_use]
pub fn get_dimensional_members(context: &Context) -> Vec<&DimensionMember> {
    let mut members = Vec::new();

    if let Some(segment) = &context.entity_segment {
        members.extend(segment.dimensions.iter());
    }

    if let Some(scenario) = &context.scenario {
        members.extend(scenario.dimensions.iter());
    }

    members
}

/// Check if a context has any dimensional information.
#[must_use]
pub fn has_dimensions(context: &Context) -> bool {
    !get_dimensional_members(context).is_empty()
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;

    use super::*;

    #[test]
    fn test_normalize_context_id() {
        // XML IDs are case-sensitive; normalization only trims.
        assert_eq!(normalize_context_id("C-2024"), "C-2024");
        assert_eq!(normalize_context_id("  Context1  "), "Context1");
        assert_ne!(normalize_context_id("Ctx-A"), normalize_context_id("ctx-a"));
    }

    #[test]
    fn test_context_set() {
        let mut set = ContextSet::new();
        assert!(set.is_empty());

        let ctx = Context {
            id: "ctx-1".to_string(),
            entity: EntityIdentifier {
                scheme: "http://www.sec.gov/CIK".to_string(),
                value: "0000320193".to_string(),
            },
            period: Period::Instant("2024-12-31".to_string()),
            ..Context::default()
        };

        set.insert(ctx);
        assert_eq!(set.len(), 1);
        assert!(set.get("ctx-1").is_some());
        assert!(set.get("  ctx-1  ").is_some());
        assert!(set.get("CTX-1").is_none(), "context IDs are case-sensitive");
    }

    #[test]
    fn contexts_differing_only_by_case_stay_distinct() {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance">
                <context id="Ctx-A">
                    <entity><identifier scheme="http://www.sec.gov/CIK">0000320193</identifier></entity>
                    <period><instant>2024-12-31</instant></period>
                </context>
                <context id="ctx-a">
                    <entity><identifier scheme="http://www.sec.gov/CIK">0000320194</identifier></entity>
                    <period><instant>2024-12-31</instant></period>
                </context>
            </xbrl>
        "#;

        let set = parse_contexts(xml).expect("contexts parse");
        assert_eq!(set.len(), 2, "case-distinct contexts must not collapse");
        assert_eq!(
            set.get("Ctx-A").map(|c| c.entity.value.as_str()),
            Some("0000320193")
        );
        assert_eq!(
            set.get("ctx-a").map(|c| c.entity.value.as_str()),
            Some("0000320194")
        );
    }

    #[test]
    fn test_parse_instant_context() -> Result<(), String> {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance"
                  xmlns:dei="http://xbrl.sec.gov/dei/2024"
                  xmlns:xbrldi="http://xbrl.org/2006/xbrldi">
                <context id="ctx-2024" xmlns="http://www.xbrl.org/2003/instance">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                    </entity>
                    <period>
                        <instant>2024-12-31</instant>
                    </period>
                </context>
            </xbrl>
        "#;

        let set = parse_contexts(xml).map_err(|error| error.to_string())?;
        if set.len() != 1 {
            return Err(format!("expected one context, got {}", set.len()));
        }

        let ctx = set
            .get("ctx-2024")
            .ok_or_else(|| "missing ctx-2024".to_string())?;
        if ctx.entity.value != "0000320193" {
            return Err(format!(
                "expected entity value 0000320193, got {}",
                ctx.entity.value
            ));
        }
        if has_dimensions(ctx) {
            return Err("instant context unexpectedly has dimensions".to_string());
        }

        match &ctx.period {
            Period::Instant(date) if date == "2024-12-31" => Ok(()),
            Period::Instant(date) => Err(format!("expected instant 2024-12-31, got {date}")),
            period => Err(format!("expected instant period, got {period:?}")),
        }
    }

    #[test]
    fn test_parse_duration_context() -> Result<(), String> {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance">
                <context id="ctx-duration" xmlns="http://www.xbrl.org/2003/instance">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                    </entity>
                    <period>
                        <startDate>2024-01-01</startDate>
                        <endDate>2024-12-31</endDate>
                    </period>
                </context>
            </xbrl>
        "#;

        let set = parse_contexts(xml).map_err(|error| error.to_string())?;
        let ctx = set
            .get("ctx-duration")
            .ok_or_else(|| "missing ctx-duration".to_string())?;

        match &ctx.period {
            Period::Duration { start, end } if start == "2024-01-01" && end == "2024-12-31" => {
                Ok(())
            }
            Period::Duration { start, end } => Err(format!(
                "expected duration 2024-01-01 to 2024-12-31, got {start} to {end}"
            )),
            period => Err(format!("expected duration period, got {period:?}")),
        }
    }

    #[test]
    fn test_parse_dimensional_context() {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance"
                  xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
                  xmlns:us-gaap="http://fasb.org/us-gaap/2024">
                <context id="ctx-dim" xmlns="http://www.xbrl.org/2003/instance">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                        <segment>
                            <xbrldi:explicitMember dimension="us-gaap:StatementScenarioAxis">
                                us-gaap:ScenarioActualMember
                            </xbrldi:explicitMember>
                        </segment>
                    </entity>
                    <period>
                        <instant>2024-12-31</instant>
                    </period>
                </context>
            </xbrl>
        "#;

        let set = parse_contexts(xml).unwrap();
        let ctx = set.get("ctx-dim").unwrap();

        assert!(has_dimensions(ctx));

        let members = get_dimensional_members(ctx);
        assert_eq!(members.len(), 1);
        assert_eq!(
            members[0].dimension,
            "{http://fasb.org/us-gaap/2024}StatementScenarioAxis"
        );
        assert_eq!(
            members[0].member,
            "{http://fasb.org/us-gaap/2024}ScenarioActualMember"
        );
    }

    #[test]
    fn test_parse_typed_member_context() {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance"
                  xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
                  xmlns:dim="http://example.com/dim"
                  xmlns:cust="http://example.com/cust">
                <context id="ctx-typed" xmlns="http://www.xbrl.org/2003/instance">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                        <segment>
                            <xbrldi:typedMember dimension="dim:CustomerAxis">
                                <cust:customerId>12345</cust:customerId>
                            </xbrldi:typedMember>
                        </segment>
                    </entity>
                    <period>
                        <instant>2024-12-31</instant>
                    </period>
                </context>
            </xbrl>
        "#;

        let set = parse_contexts(xml).unwrap();
        assert_eq!(set.len(), 1);

        let ctx = set.get("ctx-typed").unwrap();
        assert!(has_dimensions(ctx));

        let members = get_dimensional_members(ctx);
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].dimension, "{http://example.com/dim}CustomerAxis");
        assert_eq!(members[0].member, "12345");
        assert!(members[0].is_typed);
        assert_eq!(members[0].typed_value, Some("12345".to_string()));
    }

    #[test]
    fn test_parse_typed_member_in_scenario() {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance"
                  xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
                  xmlns:dim="http://example.com/dim">
                <context id="ctx-scenario-typed" xmlns="http://www.xbrl.org/2003/instance">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                    </entity>
                    <period>
                        <instant>2024-12-31</instant>
                    </period>
                    <scenario>
                        <xbrldi:typedMember dimension="dim:DateRangeAxis">
                            <dim:dateValue>2024-01-15</dim:dateValue>
                        </xbrldi:typedMember>
                    </scenario>
                </context>
            </xbrl>
        "#;

        let set = parse_contexts(xml).unwrap();
        let ctx = set.get("ctx-scenario-typed").unwrap();

        let members = get_dimensional_members(ctx);
        assert_eq!(members.len(), 1);
        assert_eq!(
            members[0].dimension,
            "{http://example.com/dim}DateRangeAxis"
        );
        assert_eq!(members[0].member, "2024-01-15");
        assert!(members[0].is_typed);
    }

    #[test]
    fn test_parse_mixed_explicit_and_typed_members() {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance"
                  xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
                  xmlns:us-gaap="http://fasb.org/us-gaap/2024"
                  xmlns:dim="http://example.com/dim">
                <context id="ctx-mixed" xmlns="http://www.xbrl.org/2003/instance">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                        <segment>
                            <xbrldi:explicitMember dimension="us-gaap:StatementScenarioAxis">
                                us-gaap:ScenarioActualMember
                            </xbrldi:explicitMember>
                            <xbrldi:typedMember dimension="dim:ProductAxis">
                                <dim:productCode>PROD-789</dim:productCode>
                            </xbrldi:typedMember>
                        </segment>
                    </entity>
                    <period>
                        <instant>2024-12-31</instant>
                    </period>
                </context>
            </xbrl>
        "#;

        let set = parse_contexts(xml).unwrap();
        let ctx = set.get("ctx-mixed").unwrap();

        let members = get_dimensional_members(ctx);
        assert_eq!(members.len(), 2);

        // Explicit member
        let explicit = members.iter().find(|m| !m.is_typed).unwrap();
        assert_eq!(
            explicit.dimension,
            "{http://fasb.org/us-gaap/2024}StatementScenarioAxis"
        );
        assert_eq!(
            explicit.member,
            "{http://fasb.org/us-gaap/2024}ScenarioActualMember"
        );
        assert!(!explicit.is_typed);

        // Typed member
        let typed = members.iter().find(|m| m.is_typed).unwrap();
        assert_eq!(typed.dimension, "{http://example.com/dim}ProductAxis");
        assert_eq!(typed.member, "PROD-789");
        assert!(typed.is_typed);
    }

    #[test]
    fn test_parse_typed_member_with_namespace_prefix() {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance"
                  xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
                  xmlns:dim="http://example.com/dim"
                  xmlns:open="http://www.nbb.be/be/fr/cbso/dict/dom/open">
                <context id="ctx-nbb" xmlns="http://www.xbrl.org/2003/instance">
                    <entity>
                        <identifier scheme="http://www.fgov.be">1234567890</identifier>
                    </entity>
                    <period>
                        <instant>2024-12-31</instant>
                    </period>
                    <scenario>
                        <xbrldi:typedMember dimension="dim:afnp">
                            <open:str>John</open:str>
                        </xbrldi:typedMember>
                    </scenario>
                </context>
            </xbrl>
        "#;

        let set = parse_contexts(xml).unwrap();
        let ctx = set.get("ctx-nbb").unwrap();

        let members = get_dimensional_members(ctx);
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].dimension, "{http://example.com/dim}afnp");
        assert_eq!(members[0].member, "John");
        assert!(members[0].is_typed);
    }

    #[test]
    fn test_parse_typed_member_empty_value() {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance"
                  xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
                  xmlns:dim="http://example.com/dim">
                <context id="ctx-empty" xmlns="http://www.xbrl.org/2003/instance">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                    </entity>
                    <period>
                        <instant>2024-12-31</instant>
                    </period>
                    <scenario>
                        <xbrldi:typedMember dimension="dim:EmptyAxis">
                            <dim:value></dim:value>
                        </xbrldi:typedMember>
                    </scenario>
                </context>
            </xbrl>
        "#;

        let set = parse_contexts(xml).unwrap();
        let ctx = set.get("ctx-empty").unwrap();

        let members = get_dimensional_members(ctx);
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].dimension, "{http://example.com/dim}EmptyAxis");
        assert_eq!(members[0].member, "");
        assert!(members[0].is_typed);
    }

    #[test]
    fn xbrl_context_equivalent_namespaces_with_different_prefixes_share_key() {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance"
                  xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
                  xmlns:a="http://example.com/dim"
                  xmlns:b="http://example.com/dim">
                <context id="ctx-a">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                        <segment>
                            <xbrldi:explicitMember dimension="a:ScenarioAxis">
                                a:ScenarioActualMember
                            </xbrldi:explicitMember>
                        </segment>
                    </entity>
                    <period><instant>2024-12-31</instant></period>
                </context>
                <context id="ctx-b">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                        <segment>
                            <xbrldi:explicitMember dimension="b:ScenarioAxis">
                                b:ScenarioActualMember
                            </xbrldi:explicitMember>
                        </segment>
                    </entity>
                    <period><instant>2024-12-31</instant></period>
                </context>
            </xbrl>
        "#;
        let set = parse_contexts(xml).expect("contexts parse");
        let members_a = get_dimensional_members(set.get("ctx-a").expect("ctx-a"));
        let members_b = get_dimensional_members(set.get("ctx-b").expect("ctx-b"));
        assert_eq!(members_a.len(), 1);
        assert_eq!(members_b.len(), 1);
        assert_eq!(members_a[0].dimension, members_b[0].dimension);
        assert_eq!(members_a[0].member, members_b[0].member);
        assert_eq!(
            members_a[0].dimension,
            "{http://example.com/dim}ScenarioAxis"
        );
        assert_eq!(
            members_a[0].member,
            "{http://example.com/dim}ScenarioActualMember"
        );
    }

    #[test]
    fn xbrl_context_distinct_namespaces_with_same_local_differ() {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance"
                  xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
                  xmlns:a="http://example.com/dim"
                  xmlns:other="http://example.com/other">
                <context id="ctx-a">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                        <segment>
                            <xbrldi:explicitMember dimension="a:ScenarioAxis">
                                a:ScenarioActualMember
                            </xbrldi:explicitMember>
                        </segment>
                    </entity>
                    <period><instant>2024-12-31</instant></period>
                </context>
                <context id="ctx-other">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                        <segment>
                            <xbrldi:explicitMember dimension="other:ScenarioAxis">
                                other:ScenarioActualMember
                            </xbrldi:explicitMember>
                        </segment>
                    </entity>
                    <period><instant>2024-12-31</instant></period>
                </context>
            </xbrl>
        "#;
        let set = parse_contexts(xml).expect("contexts parse");
        let members_a = get_dimensional_members(set.get("ctx-a").expect("ctx-a"));
        let members_other = get_dimensional_members(set.get("ctx-other").expect("ctx-other"));
        assert_ne!(members_a[0].dimension, members_other[0].dimension);
        assert_ne!(members_a[0].member, members_other[0].member);
        assert_eq!(
            members_other[0].member,
            "{http://example.com/other}ScenarioActualMember"
        );
    }

    #[test]
    fn xbrl_context_default_namespace_declarations_and_unprefixed_qnames() {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance"
                  xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
                  xmlns:d="http://example.com/dim">
                <context id="ctx-default">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                        <segment>
                            <xbrldi:explicitMember dimension="d:Axis">
                                d:Member
                            </xbrldi:explicitMember>
                            <xbrldi:explicitMember dimension="LocalAxis">
                                LocalMember
                            </xbrldi:explicitMember>
                        </segment>
                    </entity>
                    <period><instant>2024-12-31</instant></period>
                </context>
            </xbrl>
        "#;
        let set = parse_contexts(xml).expect("contexts parse");
        let members = get_dimensional_members(set.get("ctx-default").expect("ctx-default"));
        assert_eq!(members.len(), 2);
        assert_eq!(members[0].dimension, "{http://example.com/dim}Axis");
        assert_eq!(members[0].member, "{http://example.com/dim}Member");
        // Unprefixed QName values stay unqualified; default namespace is not
        // silently applied to QName-valued attributes or text.
        assert_eq!(members[1].dimension, "LocalAxis");
        assert_eq!(members[1].member, "LocalMember");
    }

    #[test]
    fn xbrl_context_unresolved_prefix_is_explicit() {
        let xml = r#"
            <xbrl xmlns="http://www.xbrl.org/2003/instance"
                  xmlns:xbrldi="http://xbrl.org/2006/xbrldi">
                <context id="ctx-unresolved">
                    <entity>
                        <identifier scheme="http://www.sec.gov/CIK">0000320193</identifier>
                        <segment>
                            <xbrldi:explicitMember dimension="foo:Axis">
                                bar:Member
                            </xbrldi:explicitMember>
                        </segment>
                    </entity>
                    <period><instant>2024-12-31</instant></period>
                </context>
            </xbrl>
        "#;
        let set = parse_contexts(xml).expect("contexts parse");
        let members = get_dimensional_members(set.get("ctx-unresolved").expect("ctx-unresolved"));
        assert_eq!(members[0].dimension, "?foo:Axis");
        assert_eq!(members[0].member, "?bar:Member");
    }

    #[test]
    fn diagnostics_report_every_problem_and_keep_usable_contexts() -> anyhow::Result<()> {
        let context = |attributes: &str, entity: &str, period: &str| {
            format!(
                r#"<context {attributes}><entity><identifier scheme="s">1</identifier>{entity}</entity>
                <period>{period}</period></context>"#
            )
        };
        let instant = "<instant>2024-12-31</instant>";
        let xml = format!(
            r#"<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:d="http://xbrl.org/2006/xbrldi" xmlns:e="urn:e">
            <e:context/>{}{}{}{}{}{}</xbrl>"#,
            context(r#"id="good""#, "", instant),
            context(r#"id="bad""#, "", "<instant/>"),
            context("", "", instant),
            context(r#"id="good""#, "", "<instant>2025-12-31</instant>"),
            context(
                r#"id="extra""#,
                r#"<segment><e:note/>
                <d:typedMember dimension="e:A"><e:v><e:part>1</e:part></e:v></d:typedMember>
                <d:typedMember dimension="e:B"><e:v code="A">1</e:v></d:typedMember></segment>"#,
                instant
            ),
            context(
                r#"id="clean""#,
                r#"<segment><d:explicitMember dimension="e:A">e:M</d:explicitMember>
                <d:typedMember dimension="e:T"><e:v>1</e:v></d:typedMember></segment>"#,
                instant
            ),
        );

        let parsed = parse_contexts_with_diagnostics(&xml).context("well-formed")?;

        let ids: Vec<_> = parsed.contexts.iter().map(|c| c.id.as_str()).collect();
        anyhow::ensure!(ids == ["clean", "extra", "good"]);
        anyhow::ensure!(
            parsed.contexts.get("good").map(|c| &c.period)
                == Some(&Period::Instant("2025-12-31".to_string()))
        );
        let found: Vec<_> = parsed
            .diagnostics
            .iter()
            .map(|d| (d.kind, d.context_id.as_deref()))
            .collect();
        anyhow::ensure!(
            found
                == [
                    (ContextDiagnosticKind::Malformed, Some("bad")),
                    (ContextDiagnosticKind::MissingId, None),
                    (ContextDiagnosticKind::DuplicateId, Some("good")),
                    (ContextDiagnosticKind::DroppedContent, Some("extra")),
                    (ContextDiagnosticKind::DroppedContent, Some("extra")),
                    (ContextDiagnosticKind::DroppedContent, Some("extra")),
                ]
        );
        anyhow::ensure!(parse_contexts_with_diagnostics("<xbrl>").is_err());

        Ok(())
    }

    #[test]
    fn test_empty_xml() {
        let set = parse_contexts("").unwrap();
        assert!(set.is_empty());
    }
}
