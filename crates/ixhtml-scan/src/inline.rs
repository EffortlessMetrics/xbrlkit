//! Namespace-aware Inline XBRL extraction.
//!
//! This is the semantic path used for real filings: it parses one inline
//! member as XML, resolves concept and dimension `QName`s to canonical
//! expanded names, extracts contexts and units, applies `sign`/`scale`/
//! `format` to numeric values, joins continuations, drops `ix:exclude`
//! content and records the diagnostics that make an unsupported or
//! incomplete document visible instead of silently empty.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use xbrlkit_contexts::{ContextSet, parse_contexts};
use xbrlkit_report_types::{CanonicalReport, Fact, ValidationFinding};

use crate::numeric::{MAX_SCALE_MAGNITUDE, NumericTransform, normalize_with_transform};
use crate::transform::transform_non_numeric;

const IX_2013: &str = "http://www.xbrl.org/2013/inlineXBRL";
const IX_2008: &str = "http://www.xbrl.org/2008/inlineXBRL";
const XBRLI: &str = "http://www.xbrl.org/2003/instance";
const LINKBASE: &str = "http://www.xbrl.org/2003/linkbase";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

/// Why an inline document could not be parsed at all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InlineParseError {
    #[error("inline XML parse error: {0}")]
    Xml(String),
    #[error("inline document has no root element")]
    Empty,
}

/// A unit definition from the inline document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Unit {
    pub id: String,
    pub numerator: Vec<String>,
    pub denominator: Vec<String>,
}

impl Unit {
    /// Renders the unit as `numerator per denominator` expanded names.
    #[must_use]
    pub fn display(&self) -> String {
        let numerator = self.numerator.join("*");
        if self.denominator.is_empty() {
            numerator
        } else {
            format!("{numerator}/{}", self.denominator.join("*"))
        }
    }
}

/// Collection of units indexed by `unitRef`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UnitSet {
    units: BTreeMap<String, Unit>,
}

impl UnitSet {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, unit: Unit) {
        self.units.insert(unit.id.clone(), unit);
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Unit> {
        self.units.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Unit> {
        self.units.values()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.units.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }
}

/// One extracted inline fact before it is flattened into a [`Fact`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InlineFact {
    pub element: String,
    /// Canonical `{namespace}local` concept, or `?prefix:local` when the
    /// prefix is not bound in the document.
    pub concept: String,
    /// The `name` attribute exactly as written.
    pub name: String,
    pub context_ref: Option<String>,
    pub unit_ref: Option<String>,
    pub decimals: Option<String>,
    pub precision: Option<String>,
    pub scale: Option<i32>,
    pub sign: i32,
    pub format: Option<String>,
    pub value: String,
    pub raw: String,
    pub nil: bool,
    pub hidden: bool,
    pub member: String,
    pub order: usize,
}

/// A parsed inline document.
#[derive(Debug, Clone, Default)]
pub struct InlineDocument {
    pub member: String,
    pub facts: Vec<InlineFact>,
    pub contexts: ContextSet,
    pub units: UnitSet,
    /// Prefix declarations in scope anywhere in the document.
    pub prefixes: BTreeMap<String, String>,
    pub schema_refs: Vec<String>,
    pub findings: Vec<ValidationFinding>,
    pub element_counts: BTreeMap<String, usize>,
}

impl InlineDocument {
    /// Flattens the extracted facts into the canonical report model.
    ///
    /// Incoming parse diagnostics are carried into the report so an incomplete
    /// document cannot produce a clean result.
    #[must_use]
    pub fn to_report(&self) -> CanonicalReport {
        CanonicalReport {
            members: vec![self.member.clone()],
            facts: self
                .facts
                .iter()
                .map(|fact| Fact {
                    concept: fact.concept.clone(),
                    context_ref: fact.context_ref.clone().unwrap_or_default(),
                    unit_ref: fact.unit_ref.clone(),
                    decimals: fact.decimals.clone(),
                    value: fact.value.clone(),
                    member: self.member.clone(),
                })
                .collect(),
            findings: self.findings.clone(),
        }
    }
}

fn is_inline_namespace(namespace: Option<&str>) -> bool {
    matches!(namespace, Some(IX_2013 | IX_2008))
}

fn is_element(node: &roxmltree::Node<'_, '_>, local: &str) -> bool {
    node.is_element() && node.tag_name().name() == local
}

fn is_inline_element(node: &roxmltree::Node<'_, '_>, local: &str) -> bool {
    is_element(node, local) && is_inline_namespace(node.tag_name().namespace())
}

fn is_exclude(node: &roxmltree::Node<'_, '_>) -> bool {
    is_inline_element(node, "exclude")
}

fn finding(rule: &str, severity: &str, member: &str, message: String) -> ValidationFinding {
    ValidationFinding::new(rule, severity, message).with_member(member)
}

/// Resolves a `QName` lexical to a canonical `{namespace}local` key.
///
/// Returns `None` when a prefix is used but not bound at `node`, matching the
/// explicit unresolved form used for context dimensions.
fn resolve_qname(node: &roxmltree::Node<'_, '_>, lexical: &str) -> Option<String> {
    let trimmed = lexical.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((prefix, local)) = trimmed.split_once(':') {
        return node
            .lookup_namespace_uri(Some(prefix))
            .map(|namespace| format!("{{{namespace}}}{local}"));
    }
    Some(trimmed.to_string())
}

struct ExtractedText {
    text: String,
    finding: Option<ValidationFinding>,
}

fn append_children(node: &roxmltree::Node<'_, '_>, out: &mut String) {
    for child in node.children() {
        if child.is_text() {
            out.push_str(child.text().unwrap_or_default());
        } else if child.is_element() && !is_exclude(&child) {
            append_children(&child, out);
        }
    }
}

/// Renders fact content, dropping `ix:exclude` subtrees and following
/// `continuedAt` chains.
fn rendered_text(
    node: &roxmltree::Node<'_, '_>,
    continuations: &BTreeMap<String, roxmltree::Node<'_, '_>>,
    member: &str,
    concept: &str,
) -> ExtractedText {
    let mut text = String::new();
    append_children(node, &mut text);

    let mut finding = None;
    let mut seen = BTreeSet::new();
    let mut next = node.attribute("continuedAt").map(str::to_string);
    let mut steps = 0_usize;
    while let Some(id) = next {
        if !seen.insert(id.clone()) {
            finding = Some(finding_for_continuation(
                member,
                concept,
                &format!("continuation cycle at '{id}'"),
            ));
            break;
        }
        steps += 1;
        if steps > 256 {
            finding = Some(finding_for_continuation(
                member,
                concept,
                "continuation chain exceeds 256 links",
            ));
            break;
        }
        let Some(continuation) = continuations.get(&id) else {
            finding = Some(finding_for_continuation(
                member,
                concept,
                &format!("missing continuation '{id}'"),
            ));
            break;
        };
        append_children(continuation, &mut text);
        next = continuation.attribute("continuedAt").map(str::to_string);
    }

    ExtractedText { text, finding }
}

fn finding_for_continuation(member: &str, concept: &str, message: &str) -> ValidationFinding {
    finding(
        "XBRL.INLINE.CONTINUATION",
        "error",
        member,
        format!("Fact '{concept}' has an unusable continuation: {message}"),
    )
    .with_subject(concept.to_string())
}

fn parse_units(
    document: &roxmltree::Document<'_>,
    member: &str,
    findings: &mut Vec<ValidationFinding>,
) -> UnitSet {
    let mut units = UnitSet::new();
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        if node.tag_name().name() != "unit"
            || node.tag_name().namespace() != Some(XBRLI)
            || node.attribute("id").is_none()
        {
            continue;
        }
        let id = node.attribute("id").unwrap_or_default().to_string();
        let mut unit = Unit {
            id: id.clone(),
            ..Unit::default()
        };
        let mut divide_numerator = Vec::new();
        let mut divide_denominator = Vec::new();
        for child in node.children().filter(roxmltree::Node::is_element) {
            match child.tag_name().name() {
                "measure" => {
                    let lexical = child.text().unwrap_or_default();
                    match resolve_qname(&child, lexical) {
                        Some(key) => unit.numerator.push(key),
                        None => findings.push(finding(
                            "XBRL.UNIT.UNRESOLVED_MEASURE",
                            "error",
                            member,
                            format!("Unit '{id}' has an unresolvable measure '{lexical}'"),
                        )),
                    }
                }
                "divide" => {
                    for part in child.children().filter(roxmltree::Node::is_element) {
                        let target = match part.tag_name().name() {
                            "unitNumerator" => &mut divide_numerator,
                            "unitDenominator" => &mut divide_denominator,
                            _ => continue,
                        };
                        for measure in part.children().filter(roxmltree::Node::is_element) {
                            if measure.tag_name().name() != "measure" {
                                continue;
                            }
                            let lexical = measure.text().unwrap_or_default();
                            if let Some(key) = resolve_qname(&measure, lexical) {
                                target.push(key);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        unit.numerator.extend(divide_numerator);
        unit.denominator = divide_denominator;
        units.insert(unit);
    }
    units
}

fn collect_prefixes(document: &roxmltree::Document<'_>) -> BTreeMap<String, String> {
    let mut prefixes = BTreeMap::new();
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        for namespace in node.namespaces() {
            let Some(prefix) = namespace.name() else {
                continue;
            };
            prefixes
                .entry(prefix.to_string())
                .or_insert_with(|| namespace.uri().to_string());
        }
    }
    prefixes
}

fn collect_schema_refs(document: &roxmltree::Document<'_>) -> Vec<String> {
    document
        .descendants()
        .filter(|node| node.has_tag_name((LINKBASE, "schemaRef")))
        .filter_map(|node| node.attribute((XLINK, "href")))
        .map(str::to_string)
        .collect()
}

fn strip_wrapper(xml: &str) -> (&str, bool) {
    let body = xml.trim_start_matches('\u{feff}').trim_start();
    if let Some(rest) = body.strip_prefix("<XBRL>") {
        (rest.trim_start(), true)
    } else {
        (body, false)
    }
}

/// Diagnostics and shared state for one member's fact extraction.
struct Diagnostics<'a> {
    member: &'a str,
    findings: &'a mut Vec<ValidationFinding>,
    untransformed: &'a mut BTreeSet<String>,
}

/// The attributes a fact needs before its value can be interpreted.
struct FactAttributes {
    name: String,
    concept: String,
    context_ref: Option<String>,
    unit_ref: Option<String>,
    decimals: Option<String>,
    precision: Option<String>,
    format: Option<String>,
    numeric: NumericAttributes,
    nil: bool,
    hidden: bool,
}

struct NumericAttributes {
    scale: Option<i32>,
    sign: i32,
    transform: Option<NumericTransform>,
    invalid: bool,
}

impl Default for NumericAttributes {
    fn default() -> Self {
        Self {
            scale: None,
            sign: 1,
            transform: None,
            invalid: false,
        }
    }
}

fn read_numeric_attributes(
    node: &roxmltree::Node<'_, '_>,
    format: Option<&str>,
    name: &str,
    report: &mut impl FnMut(&str, String),
) -> NumericAttributes {
    let numeric_transform = match format {
        None => Some(NumericTransform::DotDecimal),
        Some(value) => {
            let value = value.trim();
            let (prefix, name) = value
                .split_once(':')
                .map_or((None, value), |(prefix, name)| (Some(prefix), name));
            node.lookup_namespace_uri(prefix)
                .and_then(|namespace| NumericTransform::resolve(namespace, name))
        }
    };

    let mut invalid_numeric_attributes = false;
    if let Some(value) = format
        && numeric_transform.is_none()
    {
        invalid_numeric_attributes = true;
        report(
            "XBRL.INLINE.UNSUPPORTED_NUMERIC_FORMAT",
            format!("Numeric fact '{name}' uses unsupported or unbound format {value:?}"),
        );
    }
    let raw_sign = node.attribute("sign");
    let sign = match raw_sign {
        None => 1,
        Some("-") => -1,
        Some(value) => {
            invalid_numeric_attributes = true;
            report(
                "XBRL.INLINE.INVALID_SIGN",
                format!("Numeric fact '{name}' has invalid sign {value:?}; expected '-'"),
            );
            1
        }
    };
    let raw_scale = node.attribute("scale");
    let scale = raw_scale.and_then(|value| value.trim().parse::<i32>().ok());
    if let Some(value) = raw_scale
        && scale.is_none_or(|scale| scale.unsigned_abs() > MAX_SCALE_MAGNITUDE)
    {
        invalid_numeric_attributes = true;
        report(
            "XBRL.INLINE.INVALID_SCALE",
            format!("Numeric fact '{name}' has malformed or unsupported scale {value:?}"),
        );
    }
    NumericAttributes {
        scale,
        sign,
        transform: numeric_transform,
        invalid: invalid_numeric_attributes,
    }
}

/// Reads a fact's attributes and reports the structural problems that still
/// leave a usable fact (an unbound prefix, a missing `contextRef`).
fn read_fact_attributes(
    node: &roxmltree::Node<'_, '_>,
    local: &str,
    diagnostics: &mut Diagnostics<'_>,
) -> Option<FactAttributes> {
    let member = diagnostics.member;
    let Some(name) = node.attribute("name").map(str::to_string) else {
        diagnostics.findings.push(finding(
            "XBRL.INLINE.MISSING_NAME",
            "error",
            member,
            format!("ix:{local} element has no name attribute"),
        ));
        return None;
    };
    let concept = resolve_qname(node, &name).unwrap_or_else(|| format!("?{name}"));
    if concept.starts_with('?') {
        diagnostics.findings.push(
            finding(
                "XBRL.INLINE.UNRESOLVED_PREFIX",
                "error",
                member,
                format!("Concept '{name}' uses a prefix that is not bound in the document"),
            )
            .with_subject(concept.clone()),
        );
    }

    let nil = node.attribute((XSI, "nil")) == Some("true")
        || node
            .attributes()
            .any(|attribute| attribute.name() == "nil" && attribute.value() == "true");
    let hidden = node
        .ancestors()
        .any(|ancestor| ancestor.is_element() && is_inline_element(&ancestor, "hidden"));
    let decimals = node.attribute("decimals").map(str::to_string);
    let precision = node.attribute("precision").map(str::to_string);
    let unit_ref = node.attribute("unitRef").map(str::to_string);
    let context_ref = node.attribute("contextRef").map(str::to_string);
    let format = node.attribute("format").map(str::to_string);
    let mut report = |rule: &str, message: String| {
        diagnostics
            .findings
            .push(finding(rule, "error", member, message).with_subject(concept.clone()));
    };
    let numeric = if local == "nonFraction" {
        read_numeric_attributes(node, format.as_deref(), &name, &mut report)
    } else {
        NumericAttributes::default()
    };
    if decimals.is_some() && precision.is_some() {
        report(
            "XBRL.INLINE.DECIMALS_AND_PRECISION",
            format!("Fact '{name}' has both decimals and precision"),
        );
    }
    if context_ref.is_none() {
        report(
            "XBRL.INLINE.MISSING_CONTEXT",
            format!("Fact '{name}' has no contextRef"),
        );
    }
    if local == "nonFraction" && unit_ref.is_none() && !nil {
        report(
            "XBRL.INLINE.MISSING_UNIT",
            format!("Numeric fact '{name}' has no unitRef"),
        );
    }

    Some(FactAttributes {
        name,
        concept,
        context_ref,
        unit_ref,
        decimals,
        precision,
        format,
        numeric,
        nil,
        hidden,
    })
}

/// Computes a fact's value from its rendered text.
fn fact_value(attributes: &FactAttributes, raw: &str, diagnostics: &mut Diagnostics<'_>) -> String {
    if attributes.nil || attributes.numeric.invalid {
        return String::new();
    }
    let member = diagnostics.member;
    let name = &attributes.name;
    let concept = &attributes.concept;
    if let Some(transform) = attributes.numeric.transform {
        return match normalize_with_transform(
            raw,
            transform,
            attributes.numeric.scale,
            attributes.numeric.sign,
        ) {
            Ok(value) => value,
            Err(error) => {
                diagnostics.findings.push(
                    finding(
                        "XBRL.INLINE.INVALID_NUMERIC",
                        "error",
                        member,
                        format!("Fact '{name}' has an invalid numeric value: {error}"),
                    )
                    .with_subject(concept.clone()),
                );
                String::new()
            }
        };
    }

    if let Some(value) = transform_non_numeric(raw, attributes.format.as_deref()) {
        return value;
    }
    if let Some(format) = attributes.format.as_deref() {
        diagnostics.untransformed.insert(format.to_string());
    }
    let value = raw.replace("\r\n", "\n").trim().to_string();
    if value.is_empty() {
        diagnostics.findings.push(
            finding(
                "XBRL.INLINE.EMPTY_VALUE",
                "error",
                member,
                format!("Non-numeric fact '{name}' has an empty value"),
            )
            .with_subject(concept.clone()),
        );
    }
    value
}

/// Extracts one `ix:nonFraction` or `ix:nonNumeric` element.
fn extract_fact(
    node: &roxmltree::Node<'_, '_>,
    local: &str,
    order: usize,
    continuations: &BTreeMap<String, roxmltree::Node<'_, '_>>,
    diagnostics: &mut Diagnostics<'_>,
) -> Option<InlineFact> {
    let attributes = read_fact_attributes(node, local, diagnostics)?;
    let rendered = rendered_text(node, continuations, diagnostics.member, &attributes.concept);
    if let Some(finding) = rendered.finding {
        diagnostics.findings.push(finding);
    }
    let raw = rendered.text;
    let value = fact_value(&attributes, &raw, diagnostics);
    Some(InlineFact {
        element: local.to_string(),
        concept: attributes.concept,
        name: attributes.name,
        context_ref: attributes.context_ref,
        unit_ref: attributes.unit_ref,
        decimals: attributes.decimals,
        precision: attributes.precision,
        scale: attributes.numeric.scale,
        sign: attributes.numeric.sign,
        format: attributes.format,
        value,
        raw,
        nil: attributes.nil,
        hidden: attributes.hidden,
        member: diagnostics.member.to_string(),
        order,
    })
}

/// Parses one inline member.
///
/// # Errors
/// Returns [`InlineParseError`] when the member is empty or is not
/// well-formed XML. Everything short of that becomes an explicit finding on
/// the returned document.
pub fn parse_inline_document(xml: &str, member: &str) -> Result<InlineDocument, InlineParseError> {
    let (mut body, wrapped) = strip_wrapper(xml);
    if wrapped {
        body = body.trim_end();
        if let Some(rest) = body.strip_suffix("</XBRL>") {
            body = rest.trim_end();
        }
    }
    if body.is_empty() {
        return Err(InlineParseError::Empty);
    }
    let document = roxmltree::Document::parse(body)
        .map_err(|error| InlineParseError::Xml(error.to_string()))?;

    let prefixes = collect_prefixes(&document);
    let schema_refs = collect_schema_refs(&document);

    let mut findings = Vec::new();
    let contexts = match parse_contexts(body) {
        Ok(contexts) => contexts,
        Err(error) => {
            findings.push(finding(
                "XBRL.CONTEXT.PARSE",
                "error",
                member,
                format!("Contexts could not be parsed: {error}"),
            ));
            ContextSet::new()
        }
    };
    let units = parse_units(&document, member, &mut findings);

    let continuations: BTreeMap<String, roxmltree::Node<'_, '_>> = document
        .descendants()
        .filter(|node| is_inline_element(node, "continuation"))
        .filter_map(|node| node.attribute("id").map(|id| (id.to_string(), node)))
        .collect();

    let mut element_counts = BTreeMap::new();
    let mut untransformed = BTreeSet::new();
    let mut facts = Vec::new();
    {
        let mut diagnostics = Diagnostics {
            member,
            findings: &mut findings,
            untransformed: &mut untransformed,
        };
        for (order, node) in document
            .descendants()
            .filter(roxmltree::Node::is_element)
            .enumerate()
        {
            let Some(namespace) = node.tag_name().namespace() else {
                continue;
            };
            if !is_inline_namespace(Some(namespace)) {
                continue;
            }
            let local = node.tag_name().name();
            *element_counts.entry(local.to_string()).or_insert(0) += 1;
            if !matches!(local, "nonFraction" | "nonNumeric") {
                continue;
            }

            if let Some(fact) = extract_fact(&node, local, order, &continuations, &mut diagnostics)
            {
                facts.push(fact);
            }
        }
    }

    if !untransformed.is_empty() {
        findings.push(finding(
            "XBRL.INLINE.UNTRANSFORMED_FORMAT",
            "warning",
            member,
            format!(
                "{} non-numeric transformation(s) are not implemented; their facts keep the untransformed source text: {}",
                untransformed.len(),
                untransformed.into_iter().collect::<Vec<_>>().join(", ")
            ),
        ));
    }

    if facts.is_empty() {
        findings.push(finding(
            "XBRL.INLINE.NO_FACTS",
            "error",
            member,
            "Inline document contains no ix:nonFraction or ix:nonNumeric facts".to_string(),
        ));
    }

    Ok(InlineDocument {
        member: member.to_string(),
        facts,
        contexts,
        units,
        prefixes,
        schema_refs,
        findings,
        element_counts,
    })
}

#[cfg(test)]
mod tests {
    use super::{InlineParseError, parse_inline_document};

    const DOC: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"
      xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
      xmlns:xbrli="http://www.xbrl.org/2003/instance"
      xmlns:xbrldi="http://www.xbrl.org/2003/instance"
      xmlns:us-gaap="http://fasb.org/us-gaap/2026"
      xmlns:dei="http://xbrl.sec.gov/dei/2026"
      xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
      xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
<body>
<ix:header>
<ix:resources>
<xbrli:unit id="usd"><xbrli:measure>iso4217:USD</xbrli:measure></xbrli:unit>
<xbrli:context id="c-1">
  <xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">0000320193</xbrli:identifier></xbrli:entity>
  <xbrli:period><xbrli:startDate>2025-09-28</xbrli:startDate><xbrli:endDate>2026-09-26</xbrli:endDate></xbrli:period>
</xbrli:context>
</ix:resources>
<ix:hidden>
  <ix:nonNumeric name="dei:DocumentType" contextRef="c-1">10-K</ix:nonNumeric>
</ix:hidden>
</ix:header>
<p><ix:nonFraction name="us-gaap:Revenue" contextRef="c-1" unitRef="usd" decimals="-6" scale="6" sign="-">1,234<ix:exclude>footnote</ix:exclude></ix:nonFraction></p>
<ix:continuation id="cont-1" continuedAt="cont-2">tailed</ix:continuation>
<ix:continuation id="cont-2"> end</ix:continuation>
<ix:nonNumeric name="dei:DocumentType" contextRef="c-1" continuedAt="cont-1">10-K con</ix:nonNumeric>
</body></html>"#;

    #[test]
    fn schema_references_require_linkbase_elements_and_xlink_attributes() {
        let filing = r#"<html
            xmlns:lb="http://www.xbrl.org/2003/linkbase"
            xmlns:arc="http://www.w3.org/1999/xlink"
            xmlns:ext="urn:extension">
            <ext:schemaRef arc:href="foreign-element.xsd"/>
            <schemaRef arc:href="unqualified-element.xsd"/>
            <lb:schemaRef href="unqualified-attribute.xsd"/>
            <lb:schemaRef ext:href="foreign-attribute.xsd"/>
            <lb:schemaRef arc:href="first.xsd"/>
            <schemaRef xmlns="http://www.xbrl.org/2003/linkbase" arc:href="second.xsd"/>
        </html>"#;
        let document = parse_inline_document(filing, "member.htm").expect("parse");
        assert_eq!(document.schema_refs, ["first.xsd", "second.xsd"]);
    }

    #[test]
    fn resolves_concepts_and_units_to_canonical_names() {
        let document = parse_inline_document(DOC, "member.htm").expect("parse");
        assert_eq!(document.contexts.len(), 1);
        assert_eq!(document.units.len(), 1);
        let unit = document.units.get("usd").expect("unit");
        assert_eq!(
            unit.numerator,
            vec!["{http://www.xbrl.org/2003/iso4217}USD".to_string()]
        );
        assert_eq!(
            document.prefixes.get("dei").map(String::as_str),
            Some("http://xbrl.sec.gov/dei/2026")
        );
    }

    #[test]
    fn normalizes_numeric_values_and_hides_excludes() {
        let document = parse_inline_document(DOC, "member.htm").expect("parse");
        let revenue = document
            .facts
            .iter()
            .find(|fact| fact.concept.contains("Revenue"))
            .expect("revenue fact");
        assert_eq!(revenue.value, "-1234000000");
        assert!(!revenue.raw.contains("footnote"));
        assert_eq!(revenue.member, "member.htm");
    }

    #[test]
    fn number_words_normalize_only_in_the_sec_registry() {
        let filing = r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
            xmlns:alias="http://www.sec.gov/inlineXBRL/transformation/2015-08-31"
            xmlns:secure="https://www.sec.gov/inlineXBRL/transformation/2015-08-31"
            xmlns:ixt-sec="urn:foreign">
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" format="alias:numwordsen" sign="-" scale="3">two</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" format="secure:numwordsen" scale="-2">two</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" format="alias:numwordsen" sign="-" scale="3">no</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" format="alias:numwordsen">zero</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" format="alias:numwordsen">None</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" format="alias:numwordsen">and</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" format="ixt-sec:numwordsen">2</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" format="unbound:num-dot-decimal">2</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u">no</ix:nonFraction>
        </html>"#;
        let document = parse_inline_document(filing, "member.htm").expect("parse");
        let values: Vec<_> = document
            .facts
            .iter()
            .map(|fact| fact.value.as_str())
            .collect();
        assert_eq!(values, ["-2000", "0.02", "0", "0", "0", "", "", "", ""]);
        assert_eq!(
            document
                .findings
                .iter()
                .filter(|f| f.rule_id == "XBRL.INLINE.INVALID_NUMERIC")
                .count(),
            2
        );
        assert_eq!(
            document
                .findings
                .iter()
                .filter(|f| f.rule_id == "XBRL.INLINE.UNSUPPORTED_NUMERIC_FORMAT")
                .count(),
            2
        );
    }

    #[test]
    fn malformed_numeric_attributes_cannot_yield_a_canonical_number() {
        let filing = r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL">
            <ix:nonFraction name="amount" contextRef="c" unitRef="u">2</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" scale="3">2</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" scale="3" sign="-">2</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" scale="3.0">2</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" scale="2147483647">2</ix:nonFraction>
            <ix:nonFraction name="amount" contextRef="c" unitRef="u" sign="−">2</ix:nonFraction>
        </html>"#;
        let document = parse_inline_document(filing, "member.htm").expect("parse");
        let values: Vec<_> = document
            .facts
            .iter()
            .map(|fact| fact.value.as_str())
            .collect();
        assert_eq!(values, ["2", "2000", "-2000", "", "", ""]);
        assert!(document.facts.iter().all(|fact| fact.raw == "2"));
        let errors: Vec<_> = document
            .findings
            .iter()
            .filter(|finding| finding.severity == "error")
            .map(|finding| finding.rule_id.as_str())
            .collect();
        assert_eq!(
            errors,
            [
                "XBRL.INLINE.INVALID_SCALE",
                "XBRL.INLINE.INVALID_SCALE",
                "XBRL.INLINE.INVALID_SIGN",
            ]
        );
    }

    #[test]
    fn marks_hidden_facts_and_joins_continuations() {
        let document = parse_inline_document(DOC, "member.htm").expect("parse");
        let hidden = document
            .facts
            .iter()
            .find(|fact| fact.name == "dei:DocumentType" && fact.hidden)
            .expect("hidden fact");
        assert_eq!(hidden.value, "10-K");

        let continued = document
            .facts
            .iter()
            .find(|fact| fact.name == "dei:DocumentType" && !fact.hidden)
            .expect("continued fact");
        assert_eq!(continued.raw.trim(), "10-K contailed end");
    }

    #[test]
    fn reports_unbound_prefixes_and_empty_documents() {
        let bad = DOC.replace("name=\"dei:DocumentType\"", "name=\"nope:DocumentType\"");
        let document = parse_inline_document(&bad, "member.htm").expect("parse");
        assert!(
            document
                .findings
                .iter()
                .any(|finding| finding.rule_id == "XBRL.INLINE.UNRESOLVED_PREFIX")
        );
        assert!(
            document
                .facts
                .iter()
                .any(|fact| fact.concept.starts_with("?nope:"))
        );

        let empty = parse_inline_document("<html/>", "member.htm").expect("parse");
        assert!(
            empty
                .findings
                .iter()
                .any(|finding| finding.rule_id == "XBRL.INLINE.NO_FACTS")
        );
    }

    #[test]
    fn strips_the_sec_xbrl_wrapper() {
        let wrapped = format!("<XBRL>\n{DOC}\n</XBRL>");
        let document = parse_inline_document(&wrapped, "member.htm").expect("parse");
        assert!(document.facts.len() >= 3);
    }

    #[test]
    fn rejects_non_xml_content() {
        assert!(matches!(
            parse_inline_document("{\"facts\": []}", "report.json"),
            Err(InlineParseError::Xml(_))
        ));
    }
}
