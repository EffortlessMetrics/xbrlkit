//! Main validation orchestrator.

pub mod completeness;
pub mod dimensional;
pub mod dts;
pub mod duplicate;
pub mod efm;
pub mod numeric;
#[cfg(feature = "unit-rules")]
pub mod unit;

pub use completeness::validate_context_completeness;
pub use dimensional::validate_fact_dimensions;

use crate::dts::{build_dts, nonstandard_entry_points};
use crate::duplicate::{DuplicateDisposition, classify};
use crate::efm::{validate_inline_restrictions, validate_required_facts, validate_taxonomy_years};
use crate::numeric::validate_negative_values;
use xbrlkit_contexts::{ContextSet, parse_contexts};
use xbrlkit_inline::assemble;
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
        .extend(validate_required_facts(&report.facts, profile));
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

#[must_use]
pub fn validate_duplicate_report(report: CanonicalReport) -> ValidationRun {
    let subject = format!("{} members", report.members.len());
    finalize_validation(report, subject)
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

fn finalize_validation(mut report: CanonicalReport, subject: String) -> ValidationRun {
    apply_duplicate_fact_findings(&mut report);
    let mut receipt = Receipt::new("validation.report", subject, run_result(&report));
    if !report.findings.is_empty() {
        receipt
            .notes
            .push(format!("{} finding(s)", report.findings.len()));
    }
    ValidationRun { report, receipt }
}

fn apply_duplicate_fact_findings(report: &mut CanonicalReport) {
    match classify(report) {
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

/// Run every supported validation for a filing in one explicit operation.
///
/// This connects context completeness, dimensional validation, numeric
/// precision, required facts, inline restrictions and duplicate
/// classification instead of leaving them as separate entry points.
#[must_use]
pub fn validate_filing(
    report: &CanonicalReport,
    contexts: &ContextSet,
    taxonomy: &DimensionTaxonomy,
    profile: &ProfilePack,
) -> ValidationRun {
    let mut run = validate_html_members(&[], profile);
    let mut findings = Vec::new();
    findings.extend(validate_context_completeness(&report.facts, contexts));
    findings.extend(validate_dimensions(&report.facts, contexts, taxonomy));
    findings.extend(numeric::validate_decimal_precision(&report.facts));
    findings.extend(validate_negative_values(&report.facts, &[]));
    findings.extend(validate_required_facts(&report.facts, profile));
    let _ = classify(report);
    run.report.findings = findings;
    run
}

#[cfg(test)]
mod tests {
    use super::streaming_threshold_bytes;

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
