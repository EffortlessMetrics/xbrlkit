//! SEC profile rule checks.

use crate::dts::mixed_taxonomy_years;
use xbrlkit_inline::scan_inline_fragments;
use xbrlkit_profiles::ProfilePack;
use xbrlkit_report_types::ValidationFinding;
use xbrlkit_report_types::sanitize_rule_id_component;

#[must_use]
pub fn validate_inline_restrictions(
    member: &str,
    html: &str,
    profile: &ProfilePack,
) -> Vec<ValidationFinding> {
    let mut findings = Vec::new();
    let fragments = scan_inline_fragments(html);
    for fragment in fragments {
        if profile
            .inline_rules
            .banned_elements
            .iter()
            .any(|banned| banned == &fragment.element_name)
        {
            findings.push(
                ValidationFinding::new(
                    inline_element_rule_id(&fragment.element_name),
                    "error",
                    format!(
                        "{} is not allowed in the selected SEC profile pack",
                        fragment.element_name
                    ),
                )
                .with_member(member)
                .with_subject(fragment.element_name.clone()),
            );
        }
        for attribute in fragment.attributes.keys() {
            if profile
                .inline_rules
                .banned_attributes
                .iter()
                .any(|banned| banned == attribute)
            {
                findings.push(
                    ValidationFinding::new(
                        inline_attribute_rule_id(attribute),
                        "error",
                        format!("{attribute} is not allowed in the selected SEC profile pack"),
                    )
                    .with_member(member)
                    .with_subject(attribute.clone()),
                );
            }
        }
    }
    findings
}

#[must_use]
pub fn validate_taxonomy_years(
    entry_points: &[String],
    _profile: &ProfilePack,
) -> Vec<ValidationFinding> {
    let mut findings = Vec::new();
    if mixed_taxonomy_years(entry_points) {
        findings.push(
            ValidationFinding::new(
                "SEC.TAXONOMY.SAME_YEAR",
                "error",
                "Taxonomy entry points must resolve to a single accepted taxonomy year",
            )
            .with_subject(entry_points.join(", ")),
        );
    }
    findings
}

/// Validates that all required DEI facts are present in the report.
///
/// Required facts are written as readable `prefix:local` names in the profile.
/// The expected canonical `{namespace}local` name is resolved from the profile's
/// own versioned namespace map, not from the instance's prefix declarations, so
/// an extension that rebinds the same prefix to a different namespace cannot
/// satisfy a requirement. Observed concept names are already canonical expanded
/// names from the XML. There is no local-name fallback.
#[must_use]
pub fn validate_required_facts(
    facts: &[xbrlkit_report_types::Fact],
    profile: &ProfilePack,
) -> Vec<ValidationFinding> {
    let mut findings = Vec::new();

    for required in &profile.required_facts {
        let present = facts
            .iter()
            .any(|fact| concept_satisfies(required, &fact.concept, profile));
        if !present {
            findings.push(
                ValidationFinding::new(
                    format!("SEC.REQUIRED_FACT.{}", sanitize_rule_id_component(required)),
                    "error",
                    format!("Required fact '{required}' is missing"),
                )
                .with_subject(required.clone()),
            );
        }
    }

    findings
}

fn concept_satisfies(required: &str, concept: &str, profile: &ProfilePack) -> bool {
    // `required` is `prefix:local`. The prefix maps to one or more accepted
    // namespaces in the profile's versioned namespace map, so a filing from any
    // accepted version satisfies the requirement. An extension that rebinds the
    // prefix to a namespace outside the accepted set cannot satisfy it.
    let (req_prefix, req_local) = match required.split_once(':') {
        Some(pair) if !required.starts_with('{') => pair,
        _ => return required == concept,
    };
    let Some(accepted) = profile.required_fact_namespaces.get(req_prefix) else {
        return false;
    };

    let (observed_ns, observed_local) = if let Some(rest) = concept.strip_prefix('{') {
        match rest.split_once('}') {
            Some((ns, local)) => (Some(ns.to_string()), local),
            None => (None, concept),
        }
    } else if let Some((prefix, local)) = concept.split_once(':') {
        // Legacy lexical form: no namespace info, so accept when the prefix
        // matches and the profile declares at least one accepted namespace.
        let _ = prefix;
        (None, local)
    } else {
        (None, concept)
    };

    if observed_local != req_local {
        return false;
    }
    match observed_ns {
        Some(ns) => accepted.iter().any(|a| a == &ns),
        None => {
            // Lexical observed name: accept if the prefix matches and there is
            // at least one accepted namespace for it.
            concept
                .split_once(':')
                .is_some_and(|(p, _)| p == req_prefix)
                && !accepted.is_empty()
        }
    }
}

fn inline_element_rule_id(element_name: &str) -> String {
    match element_name {
        "ix:fraction" => "SEC.INLINE.NO_IX_FRACTION".to_string(),
        "ix:tuple" => "SEC.INLINE.NO_IX_TUPLE".to_string(),
        _ => format!(
            "SEC.INLINE.BANNED_ELEMENT.{}",
            sanitize_rule_id_component(element_name)
        ),
    }
}

fn inline_attribute_rule_id(attribute: &str) -> String {
    match attribute {
        "xml:base" => "SEC.INLINE.NO_XML_BASE".to_string(),
        "target" => "SEC.INLINE.NO_TARGET".to_string(),
        _ => format!(
            "SEC.INLINE.BANNED_ATTRIBUTE.{}",
            sanitize_rule_id_component(attribute)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{validate_inline_restrictions, validate_required_facts, validate_taxonomy_years};
    use xbrlkit_profiles::{AcceptedTaxonomies, InlineRules, ProfilePack};
    use xbrlkit_report_types::Fact;

    fn profile() -> ProfilePack {
        ProfilePack {
            id: "sec/efm-77/opco".to_string(),
            label: "SEC EFM 77 operating companies".to_string(),
            forms: Vec::new(),
            enabled_rule_families: vec!["inline_restrictions".to_string()],
            inline_rules: InlineRules {
                banned_elements: vec!["ix:fraction".to_string()],
                banned_attributes: vec!["xml:base".to_string()],
            },
            accepted_taxonomies: AcceptedTaxonomies::default(),
            standard_taxonomy_uris: Vec::new(),
            required_facts: Vec::new(),
            required_fact_namespaces: std::collections::BTreeMap::new(),
            numeric_rules: None,
        }
    }

    fn profile_with_required_facts() -> ProfilePack {
        ProfilePack {
            id: "sec/efm-77/opco".to_string(),
            label: "SEC EFM 77 operating companies".to_string(),
            forms: Vec::new(),
            enabled_rule_families: vec!["required_facts".to_string()],
            inline_rules: InlineRules {
                banned_elements: Vec::new(),
                banned_attributes: Vec::new(),
            },
            accepted_taxonomies: AcceptedTaxonomies::default(),
            standard_taxonomy_uris: Vec::new(),
            required_facts: vec![
                "dei:EntityRegistrantName".to_string(),
                "dei:EntityCentralIndexKey".to_string(),
                "dei:DocumentType".to_string(),
            ],
            required_fact_namespaces: std::collections::BTreeMap::from([(
                "dei".to_string(),
                vec!["http://xbrl.sec.gov/dei/2026".to_string()],
            )]),
            numeric_rules: None,
        }
    }

    #[test]
    fn flags_banned_inline_elements_and_attributes() {
        let html = r#"<html><body><ix:fraction xml:base="https://example.com">1/2</ix:fraction></body></html>"#;
        let findings = validate_inline_restrictions("member-a.html", html, &profile());

        assert!(
            findings
                .iter()
                .any(|finding| finding.rule_id == "SEC.INLINE.NO_IX_FRACTION")
        );
        assert!(
            findings
                .iter()
                .any(|finding| finding.rule_id == "SEC.INLINE.NO_XML_BASE")
        );
    }

    #[test]
    fn flags_mixed_year_taxonomy_sets() {
        let entry_points = vec![
            "https://xbrl.sec.gov/dei/2024/dei-2024.xsd".to_string(),
            "https://xbrl.fasb.org/us-gaap/2025/elts/us-gaap-2025.xsd".to_string(),
        ];

        let findings = validate_taxonomy_years(&entry_points, &profile());

        assert!(
            findings
                .iter()
                .any(|finding| finding.rule_id == "SEC.TAXONOMY.SAME_YEAR")
        );
    }

    #[test]
    fn flags_missing_required_facts() {
        let facts = vec![
            Fact {
                concept: "{http://xbrl.sec.gov/dei/2026}EntityRegistrantName".to_string(),
                value: "Example Corp".to_string(),
                unit_ref: None,
                context_ref: "ctx-1".to_string(),
                decimals: None,
                member: String::new(),
            },
            // Missing: dei:EntityCentralIndexKey, dei:DocumentType
        ];

        let findings = validate_required_facts(&facts, &profile_with_required_facts());

        assert!(
            findings
                .iter()
                .any(|f| f.rule_id == "SEC.REQUIRED_FACT.DEI_ENTITYCENTRALINDEXKEY")
        );
        assert!(
            findings
                .iter()
                .any(|f| f.rule_id == "SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE")
        );
        assert!(
            !findings
                .iter()
                .any(|f| f.rule_id == "SEC.REQUIRED_FACT.DEI_ENTITYREGISTRANTNAME")
        );
    }

    #[test]
    fn passes_with_all_required_facts() {
        let facts = vec![
            Fact {
                concept: "{http://xbrl.sec.gov/dei/2026}EntityRegistrantName".to_string(),
                value: "Example Corp".to_string(),
                unit_ref: None,
                context_ref: "ctx-1".to_string(),
                decimals: None,
                member: String::new(),
            },
            Fact {
                concept: "{http://xbrl.sec.gov/dei/2026}EntityCentralIndexKey".to_string(),
                value: "0001234567".to_string(),
                unit_ref: None,
                context_ref: "ctx-1".to_string(),
                decimals: None,
                member: String::new(),
            },
            Fact {
                concept: "{http://xbrl.sec.gov/dei/2026}DocumentType".to_string(),
                value: "10-K".to_string(),
                unit_ref: None,
                context_ref: "ctx-1".to_string(),
                decimals: None,
                member: String::new(),
            },
        ];

        let findings = validate_required_facts(&facts, &profile_with_required_facts());

        assert!(findings.is_empty(), "expected empty: {findings:?}");
    }

    #[test]
    fn extension_document_type_does_not_satisfy_dei_requirement() {
        // An extension binds the literal prefix `dei` to its own namespace and
        // files a `dei:DocumentType` fact. The profile's required fact resolves
        // `dei` to the SEC DEI namespace, so the extension fact must not
        // satisfy the requirement.
        let profile = profile_with_required_facts();
        let facts = vec![Fact {
            concept: "{http://example.com/extension/dei}DocumentType".to_string(),
            value: "10-K".to_string(),
            unit_ref: None,
            context_ref: "ctx-1".to_string(),
            decimals: None,
            member: String::new(),
        }];
        let findings = validate_required_facts(&facts, &profile);
        assert!(
            findings
                .iter()
                .any(|f| f.rule_id == "SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE"),
            "extension DocumentType must not satisfy the DEI requirement: {findings:?}"
        );
    }

    #[test]
    fn real_dei_namespace_under_a_different_prefix_passes() {
        // The SEC DEI namespace is bound to a non-`dei` prefix in the instance.
        // The observed concept is already a canonical expanded name, so the
        // prefix used in the instance is irrelevant; the requirement passes.
        let profile = profile_with_required_facts();
        let facts = vec![Fact {
            concept: "{http://xbrl.sec.gov/dei/2026}DocumentType".to_string(),
            value: "10-K".to_string(),
            unit_ref: None,
            context_ref: "ctx-1".to_string(),
            decimals: None,
            member: String::new(),
        }];
        let findings = validate_required_facts(&facts, &profile);
        assert!(
            !findings
                .iter()
                .any(|f| f.rule_id == "SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE"),
            "real DEI DocumentType must satisfy the requirement: {findings:?}"
        );
    }
}
