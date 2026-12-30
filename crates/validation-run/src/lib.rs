//! Main validation orchestrator.

pub mod completeness;
pub mod dimensional;
pub mod dts;
pub mod duplicate;
pub mod efm;
pub mod numeric;
mod required;
#[cfg(feature = "unit-rules")]
pub mod unit;

pub use completeness::validate_context_completeness;
pub use dimensional::validate_fact_dimensions;

use crate::dts::{build_dts, nonstandard_entry_points};
use crate::duplicate::{DuplicateDisposition, classify};
use crate::efm::{
    validate_inline_restrictions, validate_inline_usages, validate_required_facts,
    validate_required_facts_for_form, validate_taxonomy_years,
};
use crate::numeric::validate_negative_values;
use std::collections::{BTreeMap, BTreeSet};
use xbrlkit_contexts::{ContextSet, parse_contexts};
use xbrlkit_inline::{InlineDocument, UnitSet, assemble};
use xbrlkit_profiles::ProfilePack;
use xbrlkit_receipts::{Receipt, RunResult};
use xbrlkit_report_types::{CanonicalReport, Fact, ValidationFinding};
use xbrlkit_taxonomy_types::DimensionTaxonomy;
use xbrlkit_taxonomy_types::DtsDescriptor;

#[derive(Debug, Clone)]
pub struct ValidationRun {
    pub report: CanonicalReport,
    pub receipt: Receipt,
}

#[derive(Debug, Clone)]
pub struct TaxonomyResolutionRun {
    pub dts: DtsDescriptor,
    pub receipt: Receipt,
}

/// Scans text fixtures, comparing required names literally. This scanner
/// cannot verify XML namespace identity. Use [`validate_filing`] with parsed
/// members and expanded concepts to check a filing.
#[must_use]
pub fn validate_html_members(members: &[(&str, &str)], profile: &ProfilePack) -> ValidationRun {
    let mut report = assemble(members);
    for (member, html) in members {
        report
            .findings
            .extend(validate_inline_restrictions(member, html, profile));
    }
    // Validate required facts after assembly
    report
        .findings
        .extend(efm::validate_fixture_required_facts(&report.facts, profile));
    // Validate negative values where prohibited
    let prohibited_concepts = profile
        .numeric_rules
        .as_ref()
        .map_or_default(|nr| nr.negative_value_rules.prohibited_concepts.clone());
    report.findings.extend(validate_negative_values(
        &report.facts,
        &prohibited_concepts,
    ));
    let subject = format!("{} members", report.members.len());
    finalize_validation(report, subject)
}

/// Checks duplicates within a [`CanonicalReport`]. This API compares context
/// and unit IDs literally and treats reported non-numeric languages as
/// applicable. It cannot resolve aliases or determine concept types.
/// See [`validate_filing`] and [`FilingRunInput::with_text_fact_types`].
#[must_use]
pub fn validate_duplicate_report(report: CanonicalReport) -> ValidationRun {
    let subject = format!("{} members", report.members.len());
    let mut run = finalize_validation(report, subject);
    run.receipt.notes.push(
        "Report only. Context and unit IDs compared literally. Non-numeric languages assumed applicable.".into(),
    );
    run
}

#[must_use]
pub fn validate_taxonomy_entry_points(
    entry_points: &[String],
    profile: &ProfilePack,
) -> ValidationRun {
    let report = CanonicalReport {
        members: entry_points.to_vec(),
        facts: Vec::new(),
        findings: validate_taxonomy_years(entry_points, profile),
    };
    finalize_validation(report, format!("{} entry points", entry_points.len()))
}

#[must_use]
pub fn resolve_taxonomy_entry_points(
    entry_points: &[String],
    profile: &ProfilePack,
) -> TaxonomyResolutionRun {
    let dts = build_dts(profile, entry_points.to_vec());
    let missing = nonstandard_entry_points(&dts, profile);
    let result = if missing.is_empty() {
        RunResult::Success
    } else {
        RunResult::Error
    };
    let mut receipt = Receipt::new(
        "taxonomy.resolve",
        format!("{} entry points", dts.entry_points.len()),
        result,
    );
    if !missing.is_empty() {
        receipt.notes.push(format!(
            "non-standard taxonomy locations: {}",
            missing.join(", ")
        ));
    }
    TaxonomyResolutionRun { dts, receipt }
}

fn finalize_validation(report: CanonicalReport, subject: String) -> ValidationRun {
    let disposition = classify(&report);
    finalize_with_duplicates(report, subject, &disposition)
}

fn finalize_with_duplicates(
    mut report: CanonicalReport,
    subject: String,
    disposition: &DuplicateDisposition,
) -> ValidationRun {
    apply_duplicate_fact_findings(&mut report, disposition);
    let mut receipt = Receipt::new("validation.report", subject, run_result(&report));
    if !report.findings.is_empty() {
        receipt
            .notes
            .push(format!("{} finding(s)", report.findings.len()));
    }
    ValidationRun { report, receipt }
}

fn apply_duplicate_fact_findings(report: &mut CanonicalReport, disposition: &DuplicateDisposition) {
    match disposition {
        DuplicateDisposition::None => {}
        DuplicateDisposition::Consistent => {
            report.findings.push(ValidationFinding::new(
                "XBRL.DUPLICATE_FACT.CONSISTENT",
                "info",
                "Consistent duplicate facts detected",
            ));
        }
        DuplicateDisposition::Inconsistent => {
            report.findings.push(ValidationFinding::new(
                "XBRL.DUPLICATE_FACT.INCONSISTENT",
                "error",
                "Inconsistent duplicate facts detected",
            ));
        }
    }
}

fn run_result(report: &CanonicalReport) -> RunResult {
    if report
        .findings
        .iter()
        .any(|finding| finding.severity == "error")
    {
        RunResult::Error
    } else if report
        .findings
        .iter()
        .any(|finding| finding.severity == "warning")
    {
        RunResult::Warning
    } else {
        RunResult::Success
    }
}

/// Parse and validate contexts from an XBRL instance.
///
/// # Errors
/// Returns error if XML parsing fails.
pub fn validate_contexts(xbrl_xml: &str) -> Result<(ContextSet, Vec<ValidationFinding>), String> {
    let mut findings = Vec::new();

    let context_set =
        parse_contexts(xbrl_xml).map_err(|e| format!("Failed to parse contexts: {e}"))?;

    // Check for contexts without entity identifiers
    for context in context_set.iter() {
        if context.entity.value.is_empty() {
            findings.push(ValidationFinding::for_context(
                "XBRL.CONTEXT.MISSING_ENTITY",
                "error",
                &context.id,
                format!("Context {} has no entity identifier", context.id),
            ));
        }

        // Check for contexts with dimensional information
        let dim_count = xbrlkit_contexts::get_dimensional_members(context).len();
        if dim_count > 0 {
            findings.push(ValidationFinding::for_context(
                "XBRL.CONTEXT.HAS_DIMENSIONS",
                "info",
                &context.id,
                format!("Context {} has {dim_count} dimensional members", context.id),
            ));
        }
    }

    Ok((context_set, findings))
}

/// Validate dimensional aspects of facts using dimensional-rules crate.
///
/// # Arguments
/// * `facts` - The facts to validate
/// * `context_set` - The contexts referenced by the facts
/// * `dim_taxonomy` - The dimension taxonomy for validation
///
/// # Returns
/// Vector of validation findings for dimensional errors.
#[must_use]
pub fn validate_dimensions(
    facts: &[Fact],
    context_set: &ContextSet,
    dim_taxonomy: &DimensionTaxonomy,
) -> Vec<ValidationFinding> {
    use crate::dimensional::validate_fact_dimensions;

    let results = validate_fact_dimensions(facts, context_set, dim_taxonomy);
    let mut findings = Vec::new();

    for result in results {
        for finding in result.findings {
            findings.push(finding);
        }
        // Note: MISSING_REQUIRED findings are already included in result.findings
        // by validate_context_dimensions, so we don't need to add them again
    }

    findings
}

/// Validate context completeness using streaming parser for large files.
///
/// For files >100MB, uses SAX-style streaming to avoid DOM memory overhead.
/// Collects facts and validates context references in a single pass.
///
/// # Arguments
/// * `xbrl_xml` - The XBRL XML content
///
/// # Returns
/// Vector of validation findings for missing context references.
#[must_use]
pub fn validate_context_completeness_streaming(xbrl_xml: &str) -> Vec<ValidationFinding> {
    use std::collections::HashSet;
    use xbrlkit_stream::{FactHandler, StreamingContext, StreamingFact, XbrlStreamReader};

    struct ContextCompletenessHandler {
        facts: Vec<StreamingFact>,
        contexts: HashSet<String>,
    }

    impl FactHandler for ContextCompletenessHandler {
        fn on_fact(&mut self, fact: StreamingFact) -> anyhow::Result<()> {
            self.facts.push(fact);
            Ok(())
        }

        fn on_context(&mut self, context: StreamingContext) -> anyhow::Result<()> {
            self.contexts.insert(context.id);
            Ok(())
        }
    }

    let handler = ContextCompletenessHandler {
        facts: Vec::new(),
        contexts: HashSet::new(),
    };

    let reader = XbrlStreamReader::new(std::io::Cursor::new(xbrl_xml), handler);

    match reader.parse() {
        Ok(handler) => {
            let mut findings = Vec::new();

            // Check for facts referencing non-existent contexts
            for fact in &handler.facts {
                if !handler.contexts.contains(&fact.context_ref) {
                    findings.push(ValidationFinding::for_context(
                        "XBRL.CONTEXT.MISSING_REF",
                        "error",
                        &fact.context_ref,
                        format!(
                            "Fact '{}' references undefined context '{}'",
                            fact.concept, fact.context_ref
                        ),
                    ));
                }
            }

            findings
        }
        Err(e) => {
            vec![ValidationFinding::new(
                "XBRL.STREAM_PARSE_ERROR",
                "error",
                format!("Streaming parse failed: {e}"),
            )]
        }
    }
}

/// Returns true when the content size exceeds [`DEFAULT_STREAMING_THRESHOLD_MB`].
///
/// Callers that already know their document size can use this to choose the
/// streaming reader instead of the DOM parser.
#[must_use]
pub fn should_use_streaming(content_size_bytes: usize) -> bool {
    streaming_threshold_bytes(DEFAULT_STREAMING_THRESHOLD_MB)
        .is_some_and(|limit| content_size_bytes > limit)
}

/// Default size above which callers are advised to use the streaming reader.
pub const DEFAULT_STREAMING_THRESHOLD_MB: usize = 100;

fn streaming_threshold_bytes(threshold_mb: usize) -> Option<usize> {
    threshold_mb.checked_mul(1024)?.checked_mul(1024)
}

/// What the submission header says about the filing.
///
/// Values are as written in the header, not normalized: `form` may be a
/// variant such as `10-K/A`, and `period_of_report` is `YYYYMMDD`. An empty or
/// absent value means the header did not state it, so a rule that needs it
/// must report that it could not run rather than pass.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct FilingHeader {
    pub form: Option<String>,
    /// Every CIK the header states, in header order: the filer, any
    /// co-registrants, and any other party the header identifies.
    pub ciks: Vec<String>,
    pub period_of_report: Option<String>,
}

impl FilingHeader {
    #[must_use]
    pub fn new(form: Option<String>, ciks: Vec<String>, period_of_report: Option<String>) -> Self {
        Self {
            form,
            ciks,
            period_of_report,
        }
    }
}

/// Everything the integrated filing run needs.
///
/// The contract is explicit on purpose: facts alone are not a filing, and a
/// report without contexts, units, the inline member sources and the profile
/// cannot be validated. Callers either supply all of it or get an explicit
/// unsupported-input error before this function is reached.
///
/// Build it with [`FilingRunInput::new`]; optional inputs have a `with_`
/// method, so adding one does not break callers.
#[non_exhaustive]
pub struct FilingRunInput<'a> {
    /// Assembled report; incoming findings are preserved.
    pub report: &'a CanonicalReport,
    pub contexts: &'a ContextSet,
    pub units: &'a UnitSet,
    pub taxonomy: &'a DimensionTaxonomy,
    pub profile: &'a ProfilePack,
    /// Parsed members supply inline restrictions and required-value evidence.
    pub members: &'a [&'a InlineDocument],
    /// The submission header; `None` when the caller has no submission.
    pub header: Option<&'a FilingHeader>,
    text_fact_types: Option<&'a BTreeMap<String, bool>>,
}

impl<'a> FilingRunInput<'a> {
    #[must_use]
    pub fn new(
        report: &'a CanonicalReport,
        contexts: &'a ContextSet,
        units: &'a UnitSet,
        taxonomy: &'a DimensionTaxonomy,
        profile: &'a ProfilePack,
        members: &'a [&'a InlineDocument],
    ) -> Self {
        Self {
            report,
            contexts,
            units,
            taxonomy,
            profile,
            members,
            header: None,
            text_fact_types: None,
        }
    }

    /// Supplies the OIM text classification by expanded concept name. Use
    /// `true` for text facts and `false` for non-text facts (e.g. dates and
    /// Booleans). Omit unresolved concepts. If language would change a group
    /// whose type is unknown, the run separates languages and reports the gap.
    #[must_use]
    pub fn with_text_fact_types(mut self, types: &'a BTreeMap<String, bool>) -> Self {
        self.text_fact_types = Some(types);
        self
    }

    /// Supplies the submission header.
    #[must_use]
    pub fn with_header(mut self, header: &'a FilingHeader) -> Self {
        self.header = Some(header);
        self
    }
}

/// Run every supported validation for a filing in one explicit operation.
///
/// Pipeline: inline restrictions on the real members, unit resolution,
/// context completeness, dimensional verification, numeric precision,
/// prohibited negative values, required facts, duplicate classification.
/// The receipt is finalized exactly once, after every finding is present.
#[must_use]
pub fn validate_filing(input: &FilingRunInput<'_>) -> ValidationRun {
    let mut report = input.report.clone();

    for member in input.members {
        report
            .findings
            .extend(validate_inline_usages(member, input.profile));
    }
    report
        .findings
        .extend(validate_unit_references(&report.facts, input.units));
    report
        .findings
        .extend(validate_context_completeness(&report.facts, input.contexts));

    if input.taxonomy.dimensions.is_empty() && input.taxonomy.concept_hypercubes.is_empty() {
        report.findings.push(ValidationFinding::new(
            "XBRL.TAXONOMY.NOT_RESOLVED",
            "warning",
            "No dimension taxonomy was resolved; dimensional checks were not run",
        ));
    } else {
        let (verified, unverified) = partition_dimension_findings(validate_dimensions(
            &report.facts,
            input.contexts,
            input.taxonomy,
        ));
        report.findings.extend(verified);
        if !unverified.is_empty() {
            report.findings.push(ValidationFinding::new(
                "XBRL.DIMENSION.UNVERIFIED",
                "info",
                format!(
                    "{} dimension(s) could not be verified because the resolved taxonomy does not define their domain, or their value type is not supported: {}",
                    unverified.len(),
                    unverified.into_iter().collect::<Vec<_>>().join(", ")
                ),
            ));
        }
    }

    report
        .findings
        .extend(numeric::validate_decimal_precision(&report.facts));

    let prohibited_concepts = input
        .profile
        .numeric_rules
        .as_ref()
        .map_or_else(Vec::new, |rules| {
            rules.negative_value_rules.prohibited_concepts.clone()
        });
    report.findings.extend(validate_negative_values(
        &report.facts,
        &prohibited_concepts,
    ));
    report.findings.extend(required::validate(input));

    let subject = format!(
        "{} facts in {} member(s)",
        report.facts.len(),
        report.members.len()
    );
    let (disposition, unknown) = duplicate::classify_filing(input);
    if !unknown.is_empty() {
        report.findings.push(ValidationFinding::new(
            "XBRL.FACT.LANGUAGE_UNVERIFIED",
            "warning",
            format!(
                "Compared languages separately because text status is unknown for: {}",
                unknown.into_iter().collect::<Vec<_>>().join(", ")
            ),
        ));
    }
    let mut run = finalize_with_duplicates(report, subject, &disposition);
    let profile_digest = {
        use sha2::Digest as _;
        let serialized = serde_json::to_string(input.profile).unwrap_or_default();
        format!("{:x}", sha2::Sha256::digest(serialized.as_bytes()))
    };
    run.receipt
        .notes
        .push(format!("profile: {} {}", input.profile.id, profile_digest));
    run
}

/// Splits dimension findings into verified results and taxonomy gaps.
///
/// `XBRL.DIMENSION.UNKNOWN` and `XBRL.DIMENSION.NO_DOMAIN` mean the resolved
/// taxonomy cannot decide the pair, not that the filing is wrong: the loader
/// only sees the linkbases it could resolve. `TYPED_VALUE_NOT_CHECKED` means the
/// engine cannot check the value type. They are collapsed into one
/// explicit "unverified" informational finding instead of being reported as
/// filing errors or silently dropped.
fn partition_dimension_findings(
    findings: Vec<ValidationFinding>,
) -> (Vec<ValidationFinding>, BTreeSet<String>) {
    let mut verified = Vec::new();
    let mut unverified = BTreeSet::new();
    for finding in findings {
        match finding.rule_id.as_str() {
            "XBRL.DIMENSION.UNKNOWN"
            | "XBRL.DIMENSION.NO_DOMAIN"
            | "XBRL.DIMENSION.TYPED_VALUE_NOT_CHECKED" => {
                if let Some(dimension) = finding.member {
                    unverified.insert(dimension);
                }
            }
            _ => verified.push(finding),
        }
    }
    (verified, unverified)
}

/// Checks that every `unitRef` resolves to a declared unit.
#[must_use]
pub fn validate_unit_references(facts: &[Fact], units: &UnitSet) -> Vec<ValidationFinding> {
    facts
        .iter()
        .filter_map(|fact| {
            let unit_ref = fact.unit_ref.as_deref()?;
            units.get(unit_ref).is_none().then(|| {
                ValidationFinding::for_fact(
                    "XBRL.UNIT.UNDEFINED",
                    "error",
                    fact,
                    format!("Fact references undefined unit '{unit_ref}'"),
                )
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;

    use super::{FilingHeader, FilingRunInput, streaming_threshold_bytes, validate_filing};
    use std::collections::BTreeMap;
    use xbrlkit_inline::parse_inline_document;
    use xbrlkit_profiles::{InlineRules, ProfilePack};
    use xbrlkit_taxonomy_types::DimensionTaxonomy;

    /// Rule ids of the `SEC.` findings for one member under `profile`.
    fn sec_rules(
        html: &str,
        profile: &ProfilePack,
        header: Option<&FilingHeader>,
    ) -> anyhow::Result<Vec<String>> {
        let document = parse_inline_document(html, "member.htm").context("parse")?;
        let report = document.to_report();
        let taxonomy = DimensionTaxonomy::new();
        let members = [&document];
        let mut input = FilingRunInput::new(
            &report,
            &document.contexts,
            &document.units,
            &taxonomy,
            profile,
            &members,
        );
        if let Some(header) = header {
            input = input.with_header(header);
        }
        Ok(validate_filing(&input)
            .report
            .findings
            .into_iter()
            .map(|finding| finding.rule_id)
            .filter(|rule| rule.starts_with("SEC."))
            .collect())
    }

    #[test]
    fn typed_values_are_checked_against_the_domain_element_of_a_loaded_taxonomy()
    -> anyhow::Result<()> {
        let findings = |domain_type: &str, value: &str| -> anyhow::Result<Vec<_>> {
            let dir = tempfile::tempdir().context("temp dir")?;
            let path = dir.path().join("t.xsd");
            let schema = format!(
                r##"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:t"
                    xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
                    xmlns:xbrli="http://www.xbrl.org/2003/instance">
                <xs:element name="Axis" substitutionGroup="xbrldt:dimensionItem"
                    type="xbrli:stringItemType" xbrldt:typedDomainRef="#domain"/>
                <xs:element name="Domain" id="domain" type="{domain_type}"/></xs:schema>"##
            );
            std::fs::write(&path, schema).context("write schema")?;
            let taxonomy = taxonomy_loader::TaxonomyLoader::offline()
                .load(&path.to_string_lossy())
                .context("load")?;
            let html = format!(
                r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:t="urn:t"
                    xmlns:x="http://www.xbrl.org/2003/instance"
                    xmlns:d="http://xbrl.org/2006/xbrldi">
                <ix:header><ix:resources><x:context id="c"><x:entity>
                    <x:identifier scheme="s">1</x:identifier><x:segment>
                    <d:typedMember dimension="t:Axis"><t:Domain>{value}</t:Domain></d:typedMember>
                    </x:segment></x:entity>
                    <x:period><x:instant>2024-12-31</x:instant></x:period></x:context>
                </ix:resources></ix:header>
                <ix:nonNumeric name="t:Fact" contextRef="c">text</ix:nonNumeric></html>"#
            );
            let document = parse_inline_document(&html, "member.htm").context("parse")?;
            let report = document.to_report();
            Ok(validate_filing(&FilingRunInput::new(
                &report,
                &document.contexts,
                &document.units,
                &taxonomy,
                &ProfilePack::default(),
                &[&document],
            ))
            .report
            .findings
            .into_iter()
            .filter(|finding| finding.rule_id.starts_with("XBRL.DIMENSION."))
            .collect::<Vec<_>>())
        };

        anyhow::ensure!(findings("xs:date", "2024-12-31")?.is_empty());
        let invalid = findings("xs:date", "not-a-date")?;
        anyhow::ensure!(invalid.len() == 1, "{invalid:?}");
        anyhow::ensure!(
            invalid.first().context("finding")?.rule_id == "XBRL.DIMENSION.INVALID_TYPED_VALUE"
        );
        anyhow::ensure!(invalid.first().context("finding")?.severity == "error");
        let unchecked = findings("xs:QName", "t:Fact")?;
        anyhow::ensure!(unchecked.len() == 1, "{unchecked:?}");
        anyhow::ensure!(
            unchecked.first().context("finding")?.rule_id == "XBRL.DIMENSION.UNVERIFIED"
        );
        anyhow::ensure!(
            unchecked
                .first()
                .context("finding")?
                .message
                .contains("{urn:t}Axis")
        );

        Ok(())
    }

    #[test]
    fn filing_restrictions_see_nested_hidden_and_aliased_markup_but_not_comments()
    -> anyhow::Result<()> {
        let profile = ProfilePack {
            inline_rules: InlineRules {
                banned_elements: vec!["ix:fraction".to_string(), "ix:tuple".to_string()],
                banned_attributes: vec!["xml:base".to_string(), "target".to_string()],
            },
            ..ProfilePack::default()
        };
        let banned = r#"<html xml:base="https://example.com/" xmlns:i="http://www.xbrl.org/2013/inlineXBRL">
            <i:header><i:hidden><i:tuple/></i:hidden><i:references target="t"/></i:header>
            <i:nonNumeric name="a" contextRef="c">text <i:fraction/></i:nonNumeric></html>"#;
        anyhow::ensure!(
            sec_rules(banned, &profile, None)?
                == [
                    "SEC.INLINE.NO_XML_BASE",
                    "SEC.INLINE.NO_IX_TUPLE",
                    "SEC.INLINE.NO_TARGET",
                    "SEC.INLINE.NO_IX_FRACTION",
                ]
        );
        let clean = r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL">
            <!-- <ix:fraction target="t"/> --><a target="_blank">link</a></html>"#;
        anyhow::ensure!(sec_rules(clean, &profile, None)? == Vec::<String>::new());

        Ok(())
    }

    #[test]
    fn required_facts_follow_the_form_in_the_header() -> anyhow::Result<()> {
        let profile = ProfilePack {
            required_facts: vec!["dei:Always".to_string(), "dei:Annual".to_string()],
            required_fact_namespaces: BTreeMap::from([(
                "dei".to_string(),
                vec!["urn:dei".to_string()],
            )]),
            required_fact_forms: BTreeMap::from([(
                "dei:Annual".to_string(),
                vec!["10-K".to_string()],
            )]),
            ..ProfilePack::default()
        };
        let rules = |form: Option<&str>| {
            let header = FilingHeader::new(form.map(str::to_string), Vec::new(), None);
            sec_rules("<html/>", &profile, Some(&header))
        };
        let both = [
            "SEC.REQUIRED_FACT.DEI_ALWAYS",
            "SEC.REQUIRED_FACT.DEI_ANNUAL",
        ];
        anyhow::ensure!(rules(Some("10-K/A"))? == both);
        anyhow::ensure!(rules(Some("10-Q"))? == ["SEC.REQUIRED_FACT.DEI_ALWAYS"]);
        // An unknown form cannot excuse a scoped fact.
        anyhow::ensure!(rules(None)? == both);
        anyhow::ensure!(rules(Some(""))? == both);
        anyhow::ensure!(rules(Some(" \t"))? == both);
        anyhow::ensure!(sec_rules("<html/>", &profile, None)? == both);

        Ok(())
    }

    #[test]
    fn a_form_the_profile_does_not_declare_reports_the_unchecked_scoped_facts() -> anyhow::Result<()>
    {
        let mut profile = ProfilePack {
            forms: vec!["10-K".to_string(), "10-Q".to_string()],
            required_facts: vec!["dei:Always".to_string(), "dei:Annual".to_string()],
            required_fact_namespaces: BTreeMap::from([(
                "dei".to_string(),
                vec!["urn:dei".to_string()],
            )]),
            required_fact_forms: BTreeMap::from([(
                "dei:Annual".to_string(),
                vec!["10-K".to_string()],
            )]),
            ..ProfilePack::default()
        };
        let rules = |profile: &ProfilePack, form: &str| {
            let header = FilingHeader::new(Some(form.to_string()), Vec::new(), None);
            sec_rules("<html/>", profile, Some(&header))
        };
        let always = "SEC.REQUIRED_FACT.DEI_ALWAYS";
        for form in ["S-1", "10K"] {
            anyhow::ensure!(
                rules(&profile, form)? == [always, "SEC.REQUIRED_FACTS.FORM_NOT_DECLARED"]
            );
        }
        anyhow::ensure!(rules(&profile, "10-Q/A")? == [always]);
        // Nothing was skipped, so there is nothing to report.
        profile.required_fact_forms.clear();
        anyhow::ensure!(rules(&profile, "S-1")? == [always, "SEC.REQUIRED_FACT.DEI_ANNUAL"]);

        Ok(())
    }

    #[test]
    fn streaming_threshold_converts_megabytes_to_bytes() {
        assert_eq!(streaming_threshold_bytes(100), Some(100 * 1024 * 1024));
        assert_eq!(streaming_threshold_bytes(0), Some(0));
    }

    #[test]
    fn streaming_threshold_overflow_disables_instead_of_wrapping() {
        assert_eq!(streaming_threshold_bytes(usize::MAX), None);
    }

    #[test]
    fn should_use_streaming_uses_the_default_threshold() {
        assert!(super::should_use_streaming(101 * 1024 * 1024));
        assert!(!super::should_use_streaming(100 * 1024 * 1024));
        assert!(!super::should_use_streaming(0));
    }
}
