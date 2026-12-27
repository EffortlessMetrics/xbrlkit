//! Namespace-aware Inline XBRL extraction.
//!
//! This is the semantic path used for real filings: it parses one inline
//! member as XML, resolves concept and dimension `QName`s to canonical
//! expanded names, extracts contexts and units, applies `sign`/`scale`/
//! `format` to numeric values, joins continuations, drops `ix:exclude`
//! content and records the diagnostics that make an unsupported or
//! incomplete document visible instead of silently empty.

mod content;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use xbrlkit_contexts::{ContextDiagnosticKind, ContextSet, parse_contexts_with_diagnostics};
use xbrlkit_report_types::{CanonicalReport, Fact, ValidationFinding};

use crate::numeric::{MAX_SCALE_MAGNITUDE, NumericTransform, normalize_with_transform};
use crate::transform::transform_by_name;

const IX_2013: &str = "http://www.xbrl.org/2013/inlineXBRL";
const IX_2008: &str = "http://www.xbrl.org/2008/inlineXBRL";
const XBRLI: &str = "http://www.xbrl.org/2003/instance";
const LINKBASE: &str = "http://www.xbrl.org/2003/linkbase";
const XLINK: &str = "http://www.w3.org/1999/xlink";
pub(super) const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
pub(super) const XML: &str = "http://www.w3.org/XML/1998/namespace";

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
#[non_exhaustive]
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
    /// Relevant content before transformation. For escaped facts this is
    /// serialized, untrusted markup, never safe-to-render HTML.
    pub raw: String,
    pub nil: bool,
    /// See [`Fact::language`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub hidden: bool,
    pub member: String,
    pub order: usize,
}

/// Whether an [`InlineUsage`] is an element or an attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InlineUsageKind {
    Element,
    Attribute,
}

/// One use of a construct that a filing profile may restrict.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct InlineUsage {
    pub kind: InlineUsageKind,
    /// Canonical name, independent of the prefixes the document uses.
    ///
    /// Elements are `ix:local`. Attributes are the bare local name when
    /// unprefixed, `xml:local` or `xsi:local` in those two namespaces, and
    /// `{namespace}local` in any other.
    pub name: String,
}

/// A parsed inline document.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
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
    /// Every inline XBRL element with all of its attributes, plus every
    /// attribute in the XML namespace (such as `xml:base`) on any other
    /// element, at any depth. One entry per occurrence, in document order with
    /// an element before its attributes. Comments and text are not markup and
    /// are never listed.
    pub usages: Vec<InlineUsage>,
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
                    nil: fact.nil,
                    language: fact.language.clone(),
                })
                .collect(),
            findings: self.findings.clone(),
        }
    }
}

pub(super) fn is_inline_namespace(namespace: Option<&str>) -> bool {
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
    // A QName value uses the default namespace, even in an unqualified
    // attribute such as name on ix:nonNumeric.
    Some(
        node.lookup_namespace_uri(None)
            .map_or_else(|| trimmed.to_string(), |ns| format!("{{{ns}}}{trimmed}")),
    )
}

/// Resolves a `format` lexical to its registry namespace and local name in
/// the scope of `node`. `None` means the prefix is not bound.
fn resolve_format<'a>(
    node: &roxmltree::Node<'a, '_>,
    lexical: &'a str,
) -> Option<(&'a str, &'a str)> {
    let lexical = lexical.trim();
    let (prefix, local) = lexical
        .split_once(':')
        .map_or((None, lexical), |(prefix, local)| (Some(prefix), local));
    node.lookup_namespace_uri(prefix)
        .map(|namespace| (namespace, local))
}

/// Inline XBRL 1.1 §§11.2.2 and 12.2.2. The target inherits language
/// from ix:references, not the surrounding XHTML. An explicit empty
/// language on the fact clears the target default.
fn fact_language(
    node: &roxmltree::Node<'_, '_>,
    targets: &BTreeMap<&str, Option<&str>>,
) -> Option<String> {
    let target = node.attribute("target").unwrap_or_default();
    let lang = if let Some(default) = targets.get(target) {
        node.attribute((XML, "lang")).or(*default)
    } else {
        // A loose fragment without ix:references has no target document.
        // Preserve the fragment reader's source-language convention.
        node.ancestors()
            .find_map(|ancestor| ancestor.attribute((XML, "lang")))
    };
    lang.map(str::trim)
        .filter(|lang| !lang.is_empty())
        .map(str::to_string)
}

/// Records what [`InlineDocument::usages`] promises for one element.
fn collect_usages(node: &roxmltree::Node<'_, '_>, usages: &mut Vec<InlineUsage>) {
    let inline = is_inline_namespace(node.tag_name().namespace());
    if inline {
        usages.push(InlineUsage {
            kind: InlineUsageKind::Element,
            name: format!("ix:{}", node.tag_name().name()),
        });
    }
    for attribute in node.attributes() {
        let local = attribute.name();
        let name = match attribute.namespace() {
            Some(XML) => format!("xml:{local}"),
            _ if !inline => continue,
            None => local.to_string(),
            Some(XSI) => format!("xsi:{local}"),
            Some(namespace) => format!("{{{namespace}}}{local}"),
        };
        usages.push(InlineUsage {
            kind: InlineUsageKind::Attribute,
            name,
        });
    }
}

pub(super) fn finding_for_continuation(
    member: &str,
    concept: &str,
    message: &str,
) -> ValidationFinding {
    finding(
        "XBRL.INLINE.CONTINUATION",
        "error",
        member,
        format!("Fact '{concept}' has an unusable continuation: {message}"),
    )
    .with_subject(concept.to_string())
}

/// Parses the member's contexts, turning every diagnostic into a finding.
fn collect_contexts(xml: &str, member: &str, findings: &mut Vec<ValidationFinding>) -> ContextSet {
    match parse_contexts_with_diagnostics(xml) {
        Ok(parsed) => {
            findings.extend(parsed.diagnostics.into_iter().map(|diagnostic| {
                let (rule, severity) = match diagnostic.kind {
                    ContextDiagnosticKind::MissingId => ("XBRL.CONTEXT.MISSING_ID", "error"),
                    ContextDiagnosticKind::DuplicateId => ("XBRL.CONTEXT.DUPLICATE_ID", "error"),
                    // Legal XBRL that this tool cannot compare, not a defect.
                    ContextDiagnosticKind::DroppedContent => {
                        ("XBRL.CONTEXT.DROPPED_CONTENT", "warning")
                    }
                    _ => ("XBRL.CONTEXT.PARSE", "error"),
                };
                ValidationFinding {
                    subject: diagnostic.context_id,
                    ..finding(rule, severity, member, diagnostic.message)
                }
            }));
            parsed.contexts
        }
        Err(error) => {
            findings.push(finding(
                "XBRL.CONTEXT.PARSE",
                "error",
                member,
                format!("Contexts could not be parsed: {error}"),
            ));
            ContextSet::new()
        }
    }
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
        let mut add_measure = |node: &roxmltree::Node<'_, '_>, target: &mut Vec<String>| {
            let lexical: String = node
                .children()
                .filter(roxmltree::Node::is_text)
                .filter_map(|n| n.text())
                .collect();
            if let Some(key) = resolve_qname(node, &lexical) {
                target.push(key);
            } else {
                findings.push(
                    finding(
                        "XBRL.UNIT.UNRESOLVED_MEASURE",
                        "error",
                        member,
                        format!("Unit '{id}' has an unresolvable measure '{lexical}'"),
                    )
                    .with_subject(&id),
                );
            }
        };
        for child in node.children().filter(roxmltree::Node::is_element) {
            match child.tag_name().name() {
                "measure" => add_measure(&child, &mut unit.numerator),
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
                            add_measure(&measure, target);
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
    target_languages: BTreeMap<&'a str, Option<&'a str>>,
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
    /// Registry namespace and local name of a non-numeric fact's `format`.
    transform: Option<(String, String)>,
    numeric: NumericAttributes,
    nil: bool,
    language: Option<String>,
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
        Some(value) => resolve_format(node, value)
            .and_then(|(namespace, local)| NumericTransform::resolve(namespace, local)),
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

    let nil = matches!(
        node.attribute((XSI, "nil")).map(str::trim),
        Some("true" | "1")
    );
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
    let (transform, language) = if local == "nonNumeric" {
        let transform = format.as_deref().and_then(|format| {
            let resolved = resolve_format(node, format);
            if resolved.is_none() {
                report(
                    "XBRL.INLINE.UNRESOLVED_PREFIX",
                    format!(
                        "Format {format:?} of fact '{name}' uses a prefix that is not bound in the document"
                    ),
                );
            }
            resolved.map(|(namespace, local)| (namespace.to_string(), local.to_string()))
        });
        (
            transform,
            fact_language(node, &diagnostics.target_languages),
        )
    } else {
        (None, None)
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
        transform,
        numeric,
        nil,
        language,
        hidden,
    })
}

/// Compute the value from its plain or serialized relevant content.
fn fact_value(
    attributes: &FactAttributes,
    raw: &str,
    escaped: bool,
    diagnostics: &mut Diagnostics<'_>,
) -> String {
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

    if let Some((namespace, local)) = &attributes.transform {
        // Unsupported formats and rejected input are still reported alike: the
        // parsers accept less than the registries allow, so a rejection does
        // not yet show that the filing is wrong.
        if let Ok(value) = transform_by_name(namespace, local, raw) {
            return value;
        }
        diagnostics.untransformed.extend(attributes.format.clone());
    }
    let value = if escaped {
        raw.to_owned()
    } else {
        raw.replace("\r\n", "\n").trim().to_string()
    };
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
fn extract_fact<'a, 'input>(
    node: &roxmltree::Node<'a, 'input>,
    local: &str,
    order: usize,
    content: &content::Content<'a, 'input>,
    diagnostics: &mut Diagnostics<'_>,
) -> Option<InlineFact> {
    let attributes = read_fact_attributes(node, local, diagnostics)?;
    let (raw, value) = match content.render(*node, diagnostics.member, &attributes.concept) {
        Ok((raw, escaped)) => {
            let value = fact_value(&attributes, &raw, escaped, diagnostics);
            (raw, value)
        }
        Err(problem) => {
            diagnostics.findings.push(problem);
            (String::new(), String::new())
        }
    };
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
        language: attributes.language,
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
    let contexts = collect_contexts(body, member, &mut findings);
    let units = parse_units(&document, member, &mut findings);

    let content = content::Content::new(&document, member);

    let mut target_languages = BTreeMap::new();
    for node in document
        .descendants()
        .filter(|node| is_inline_element(node, "references"))
    {
        let target = node.attribute("target").unwrap_or_default();
        let language = target_languages.entry(target).or_insert(None);
        if let Some(lang) = node.attribute((XML, "lang")) {
            *language = Some(lang);
        }
    }

    let mut element_counts = BTreeMap::new();
    let mut untransformed = BTreeSet::new();
    let mut facts = Vec::new();
    let mut usages = Vec::new();
    {
        let mut diagnostics = Diagnostics {
            member,
            findings: &mut findings,
            untransformed: &mut untransformed,
            target_languages,
        };
        for (order, node) in document
            .descendants()
            .filter(roxmltree::Node::is_element)
            .enumerate()
        {
            collect_usages(&node, &mut usages);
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

            if let Some(fact) = extract_fact(&node, local, order, &content, &mut diagnostics) {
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
        usages,
    })
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;

    use super::{InlineParseError, InlineUsageKind, parse_inline_document};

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
    fn report_facts_carry_nil_and_the_language_in_scope() -> anyhow::Result<()> {
        let filing = r#"<html xml:lang="en-US" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
            xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
            <ix:nonNumeric name="a" contextRef="c">inherited</ix:nonNumeric>
            <p xml:lang="fr"><b lang="de"><ix:nonNumeric name="b" contextRef="c">nearest</ix:nonNumeric></b></p>
            <ix:nonNumeric xml:lang="es" name="c" contextRef="c" xsi:nil="true"/>
            <p xml:lang=""><ix:nonNumeric name="d" contextRef="c">undeclared</ix:nonNumeric></p>
            <ix:nonFraction name="e" contextRef="c" unitRef="u">2</ix:nonFraction>
        </html>"#;
        let report = parse_inline_document(filing, "member.htm")
            .context("parse")?
            .to_report();
        let facts: Vec<_> = report
            .facts
            .iter()
            .map(|fact| (fact.concept.as_str(), fact.nil, fact.language.as_deref()))
            .collect();
        anyhow::ensure!(
            facts
                == [
                    ("a", false, Some("en-US")),
                    ("b", false, Some("fr")),
                    ("c", true, Some("es")),
                    ("d", false, None),
                    ("e", false, None),
                ]
        );

        Ok(())
    }

    #[test]
    fn a_fact_uses_its_own_target_language_and_can_clear_it() -> anyhow::Result<()> {
        let doc = parse_inline_document(
            r#"<html xml:lang="nl" xmlns:i="http://www.xbrl.org/2013/inlineXBRL">
            <i:references/><i:references target="en" xml:lang="en-US"/>
            <i:references target="fr" xml:lang="fr"/>
            <i:nonNumeric name="label" contextRef="c">No default</i:nonNumeric>
            <i:nonNumeric name="label" contextRef="c" target="en">English</i:nonNumeric>
            <i:nonNumeric name="label" contextRef="c" target="en" xml:lang="EN-us">English</i:nonNumeric>
            <i:nonNumeric name="label" contextRef="c" target="fr">Français</i:nonNumeric>
            <i:nonNumeric name="label" contextRef="c" target="fr" xml:lang="">Reset</i:nonNumeric>
        </html>"#,
            "test.htm",
        )?;
        let languages: Vec<_> = doc
            .facts
            .iter()
            .map(|fact| fact.language.as_deref())
            .collect();
        assert_eq!(
            languages,
            [None, Some("en-US"), Some("EN-us"), Some("fr"), None]
        );
        Ok(())
    }

    #[test]
    fn usages_are_canonical_and_cover_nested_and_non_inline_markup() -> anyhow::Result<()> {
        let filing = r#"<html xml:base="https://example.com/" target="t" xmlns:i="http://www.xbrl.org/2013/inlineXBRL"
            xmlns:ix="urn:not-inline" xmlns:x="urn:x">
            <!-- <i:tuple/> --><ix:fraction/>
            <i:nonNumeric name="a" contextRef="c"><p><i:fraction target="t" x:target="u"/></p></i:nonNumeric>
        </html>"#;
        let document = parse_inline_document(filing, "member.htm").context("parse")?;
        let usages: Vec<_> = document
            .usages
            .iter()
            .map(|usage| (usage.kind, usage.name.as_str()))
            .collect();
        anyhow::ensure!(
            usages
                == [
                    (InlineUsageKind::Attribute, "xml:base"),
                    (InlineUsageKind::Element, "ix:nonNumeric"),
                    (InlineUsageKind::Attribute, "name"),
                    (InlineUsageKind::Attribute, "contextRef"),
                    (InlineUsageKind::Element, "ix:fraction"),
                    (InlineUsageKind::Attribute, "target"),
                    (InlineUsageKind::Attribute, "{urn:x}target"),
                ]
        );

        Ok(())
    }

    #[test]
    fn non_numeric_formats_resolve_by_namespace_and_report_failures() -> anyhow::Result<()> {
        let filing = r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
            xmlns:alias="http://www.xbrl.org/inlineXBRL/transformation/2020-02-12" xmlns:ixt="urn:foreign">
            <ix:nonNumeric name="a" contextRef="c" format="alias:date-monthname-day-year-en">May 1, 2026</ix:nonNumeric>
            <ix:nonNumeric name="short" contextRef="c" format="alias:date-monthname-day-year-en">May 1, 26</ix:nonNumeric>
            <ix:nonNumeric name="b" contextRef="c" format="alias:date-monthname-day-year-en">banana</ix:nonNumeric>
            <ix:nonNumeric name="d" contextRef="c" format="ixt:fixed-true">foreign</ix:nonNumeric>
            <ix:nonNumeric name="e" contextRef="c" format="nope:fixed-true">unbound</ix:nonNumeric>
        </html>"#;
        let document = parse_inline_document(filing, "member.htm").context("parse")?;
        let values: Vec<_> = document.facts.iter().map(|f| f.value.as_str()).collect();
        anyhow::ensure!(values == ["2026-05-01", "2026-05-01", "banana", "foreign", "unbound"]);
        let findings: Vec<_> = document
            .findings
            .iter()
            .map(|f| {
                (
                    f.rule_id.as_str(),
                    f.severity.as_str(),
                    f.subject.as_deref(),
                )
            })
            .collect();
        anyhow::ensure!(
            findings
                == [
                    ("XBRL.INLINE.UNRESOLVED_PREFIX", "error", Some("e")),
                    ("XBRL.INLINE.UNTRANSFORMED_FORMAT", "warning", None),
                ]
        );
        anyhow::ensure!(
            document
                .findings
                .get(1)
                .context("second finding")?
                .message
                .ends_with(": alias:date-monthname-day-year-en, ixt:fixed-true")
        );

        Ok(())
    }

    #[test]
    fn a_bad_context_is_reported_without_losing_the_good_ones() -> anyhow::Result<()> {
        let (before, context) = DOC.split_once("<xbrli:context ").context("context")?;
        let filing =
            format!(r#"{before}<xbrli:context id="bad"/><xbrli:context/><xbrli:context {context}"#);
        let document = parse_inline_document(&filing, "member.htm").context("parse")?;
        anyhow::ensure!(document.contexts.get("c-1").is_some());
        let findings: Vec<_> = document
            .findings
            .iter()
            .filter(|f| f.rule_id.starts_with("XBRL.CONTEXT."))
            .map(|f| {
                (
                    f.rule_id.as_str(),
                    f.severity.as_str(),
                    f.subject.as_deref(),
                )
            })
            .collect();
        anyhow::ensure!(
            findings
                == [
                    ("XBRL.CONTEXT.PARSE", "error", Some("bad")),
                    ("XBRL.CONTEXT.MISSING_ID", "error", None),
                ]
        );

        Ok(())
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

    #[test]
    fn only_schema_instance_nil_marks_a_fact_nil() -> anyhow::Result<()> {
        let xml = r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
            xmlns:i="http://www.w3.org/2001/XMLSchema-instance" xmlns:other="urn:other">
            <ix:nonNumeric name="a" contextRef="c" i:nil=" 1 "/>
            <ix:nonNumeric name="b" contextRef="c" other:nil="true">b</ix:nonNumeric>
            <ix:nonNumeric name="c" contextRef="c" nil="true">c</ix:nonNumeric></html>"#;
        let report = parse_inline_document(xml, "member.htm")?.to_report();
        let nil = report.facts.iter().map(|fact| fact.nil).collect::<Vec<_>>();
        anyhow::ensure!(nil == [true, false, false], "nil flags: {nil:?}");
        anyhow::ensure!(
            !report
                .findings
                .iter()
                .any(|f| f.rule_id == "XBRL.INLINE.EMPTY_VALUE")
        );
        Ok(())
    }

    #[test]
    fn a_dimension_member_without_an_axis_is_malformed() -> anyhow::Result<()> {
        for member in ["explicitMember", "typedMember"] {
            let xml = format!(
                r#"<xbrl xmlns="http://www.xbrl.org/2003/instance" xmlns:d="http://xbrl.org/2006/xbrldi">
                <context id="c"><entity><identifier scheme="urn:test">1</identifier>
                <segment><d:{member}/></segment></entity>
                <period><instant>2026-01-01</instant></period></context></xbrl>"#
            );
            let report = parse_inline_document(&xml, "member.htm")?.to_report();
            anyhow::ensure!(
                report
                    .findings
                    .iter()
                    .any(|f| f.severity == "error" && f.message.contains("dimension")),
                "{member}: {:?}",
                report.findings
            );
        }
        Ok(())
    }
}
