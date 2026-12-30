//! Numeric validation rules for XBRL reports.
//!
//! This crate provides validation rules for numeric facts in XBRL reports,
//! including negative value detection where prohibited by taxonomy
//! and decimal precision validation per SEC EFM 6.5.37.

use xbrlkit_report_types::{Fact, ValidationFinding, sanitize_rule_id_component};

pub mod decimal_precision;

pub use decimal_precision::validate_decimal_precision;

/// Validates that numeric facts don't have negative values where prohibited.
///
/// A negative value is considered prohibited if:
/// 1. The concept name matches known non-negative patterns (`Shares`, `Count`, `NumberOf`)
/// 2. The concept is explicitly listed in the prohibited concepts list
///
/// # Arguments
/// * `facts` - The facts to validate
/// * `prohibited_concepts` - List of concept names that explicitly prohibit negative values
///
/// # Returns
/// Vector of validation findings for negative value errors.
#[must_use]
pub fn validate_negative_values(
    facts: &[Fact],
    prohibited_concepts: &[String],
) -> Vec<ValidationFinding> {
    let mut findings = Vec::new();

    for fact in facts {
        // Check if this is a numeric fact with a negative value
        if let Some(is_negative) = is_negative_numeric(&fact.value)
            && is_negative
            && concept_prohibits_negative(&fact.concept, prohibited_concepts)
        {
            findings.push(ValidationFinding::for_fact(
                format!(
                    "SEC.NEGATIVE_VALUE.{}",
                    sanitize_rule_id_component(&fact.concept)
                ),
                "error",
                fact,
                format!(
                    "Concept '{}' has negative value '{}' but does not allow negative values",
                    fact.concept, fact.value
                ),
            ));
        }
    }

    findings
}

/// Checks if a value represents a negative numeric.
///
/// Returns:
/// - `Some(true)` if the value is a negative number
/// - `Some(false)` if the value is a non-negative number
/// - `None` if the value is not numeric
fn is_negative_numeric(value: &str) -> Option<bool> {
    // Trim whitespace
    let trimmed = value.trim();

    // Check for parentheses notation (accounting negative): (123) means -123
    if trimmed.starts_with('(') && trimmed.ends_with(')') {
        return Some(true);
    }

    // Try to parse as float
    match trimmed.parse::<f64>() {
        Ok(num) => Some(num < 0.0),
        Err(_) => None,
    }
}

/// Determines if a concept prohibits negative values.
///
/// A concept prohibits negative values if:
/// 1. It's in the explicit prohibited list
/// 2. Its name matches non-negative patterns (`Shares`, `Count`, `NumberOf`)
fn concept_prohibits_negative(concept: &str, prohibited_concepts: &[String]) -> bool {
    // Check explicit prohibition list
    if prohibited_concepts.iter().any(|c| c == concept) {
        return true;
    }

    // Only the local name carries a hint about the quantity. A namespace
    // URI or a caller's choice of prefix must not change its sign policy.
    let local = concept.rsplit(['}', ':']).next().unwrap_or(concept);
    let concept_lower = local.to_ascii_lowercase();

    // Shares-related concepts (share counts can't be negative)
    if concept_lower.contains("shares") {
        return true;
    }

    // "Accounts" and "Discount" contain the letters "count" but can
    // denote signed amounts. Match a count word, including in CamelCase.
    if local.split(|c: char| !c.is_alphabetic()).any(is_count_word) {
        return true;
    }

    // NumberOf patterns
    if concept_lower.contains("numberof") || concept_lower.contains("number_of") {
        return true;
    }

    // Employee count
    if concept_lower.contains("employees") && concept_lower.contains("number") {
        return true;
    }

    false
}

fn is_count_word(word: &str) -> bool {
    let is_count = |part: &str| {
        ["count", "counts", "headcount", "headcounts"]
            .iter()
            .any(|token| part.eq_ignore_ascii_case(token))
    };
    // Split lowerCamelCase and acronyms (USCount, DISCOUNTRate) without
    // allocating or taking a substring out of an unrelated word.
    let mut chars = word.char_indices().peekable();
    let mut start = 0;
    let mut previous_lower = false;
    while let Some((i, ch)) = chars.next() {
        if i != 0
            && ch.is_uppercase()
            && (previous_lower || chars.peek().is_some_and(|(_, next)| next.is_lowercase()))
        {
            if is_count(&word[start..i]) {
                return true;
            }
            start = i;
        }
        previous_lower = ch.is_lowercase();
    }
    is_count(&word[start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(concept: &str, value: &str) -> Fact {
        Fact {
            concept: concept.to_string(),
            value: value.to_string(),
            unit_ref: None,
            context_ref: "ctx-1".to_string(),
            decimals: None,
            member: String::new(),
            ..Fact::default()
        }
    }

    #[test]
    fn account_changes_are_not_counts() {
        for name in [
            "{http://fasb.org/us-gaap/2025}IncreaseDecreaseInAccountsReceivable",
            "us-gaap:IncreaseDecreaseInAccountsPayable",
            "ext:DiscountRate",
            "ext:DISCOUNTRate",
            "ext:ACCOUNTS",
            "ext:countdown",
            "ext:Counterbalance",
            "ext:Countries",
            "ext:CustomerCountry",
            "ext:CounterpartyExposure",
            "ext:CountryRiskAdjustment",
            "{https://shares.example/count/}NetIncomeLoss",
            "Count:NetIncomeLoss",
        ] {
            assert!(
                validate_negative_values(&[fact(name, "-42")], &[]).is_empty(),
                "{name}"
            );
        }
        let name = "ext:IncreaseDecreaseInAccountsPayable";
        assert_eq!(
            validate_negative_values(&[fact(name, "-1")], &[name.into()]).len(),
            1
        );
    }

    #[test]
    fn negative_count_tokens_are_still_rejected() {
        for name in [
            "{urn:ext}CustomerCount",
            "ext:AccountCount",
            "ext:Headcount",
            "ext:CountOfCustomers",
            "ext:countOfCustomers",
            "ext:countsByEntity",
            "ext:EmployeeHeadcount",
            "ext:headcountOfEmployees",
            "ext:HeadcountsOfEmployees",
            "ext:employeeHeadcounts",
            "ext:CustomerCOUNT",
            "ext:USCountOfCustomers",
            "ext:Employees_Count",
            "ext:EventCounts",
            "ext:NumberOfEmployees",
            "dei:EntityCommonStockSharesOutstanding",
        ] {
            assert_eq!(
                validate_negative_values(&[fact(name, "-1")], &[]).len(),
                1,
                "{name}"
            );
        }
    }

    #[test]
    fn detects_negative_shares_outstanding() {
        let facts = vec![fact("dei:EntityCommonStockSharesOutstanding", "-1000")];
        let prohibited: Vec<String> = Vec::new();

        let findings = validate_negative_values(&facts, &prohibited);

        assert_eq!(findings.len(), 1);
        assert!(
            findings[0]
                .rule_id
                .contains("SEC.NEGATIVE_VALUE.DEI_ENTITYCOMMONSTOCKSHARESOUTSTANDING")
        );
        assert_eq!(findings[0].severity, "error");
    }

    #[test]
    fn detects_negative_with_parentheses() {
        let facts = vec![fact("dei:EntityCommonStockSharesOutstanding", "(1000)")];
        let prohibited: Vec<String> = Vec::new();

        let findings = validate_negative_values(&facts, &prohibited);

        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn allows_positive_shares() {
        let facts = vec![fact("dei:EntityCommonStockSharesOutstanding", "1000000")];
        let prohibited: Vec<String> = Vec::new();

        let findings = validate_negative_values(&facts, &prohibited);

        assert!(findings.is_empty(), "unexpected findings: {findings:?}");
    }

    #[test]
    fn detects_negative_employee_count() {
        let facts = vec![fact("dei:EntityNumberOfEmployees", "-50")];
        let prohibited: Vec<String> = Vec::new();

        let findings = validate_negative_values(&facts, &prohibited);

        assert_eq!(findings.len(), 1);
        assert!(
            findings[0]
                .rule_id
                .contains("SEC.NEGATIVE_VALUE.DEI_ENTITYNUMBEROFEMPLOYEES")
        );
    }

    #[test]
    fn detects_explicitly_prohibited_concept() {
        let facts = vec![fact("custom:MyShareCount", "-100")];
        let prohibited = vec!["custom:MyShareCount".to_string()];

        let findings = validate_negative_values(&facts, &prohibited);

        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn ignores_non_numeric_values() {
        let facts = vec![fact("dei:EntityRegistrantName", "Example Corp")];
        let prohibited: Vec<String> = Vec::new();

        let findings = validate_negative_values(&facts, &prohibited);

        assert!(findings.is_empty(), "unexpected findings: {findings:?}");
    }

    #[test]
    fn ignores_negative_on_unrelated_concepts() {
        // Net income can be negative (loss)
        let facts = vec![fact("us-gaap:NetIncomeLoss", "-5000000")];
        let prohibited: Vec<String> = Vec::new();

        let findings = validate_negative_values(&facts, &prohibited);

        assert!(findings.is_empty(), "unexpected findings: {findings:?}");
    }

    #[test]
    fn is_negative_numeric_handles_various_formats() {
        assert_eq!(is_negative_numeric("-100"), Some(true));
        assert_eq!(is_negative_numeric("100"), Some(false));
        assert_eq!(is_negative_numeric("0"), Some(false));
        assert_eq!(is_negative_numeric("(100)"), Some(true));
        assert_eq!(is_negative_numeric("abc"), None);
        assert_eq!(is_negative_numeric("-100.50"), Some(true));
        assert_eq!(is_negative_numeric("100.50"), Some(false));
    }
}
