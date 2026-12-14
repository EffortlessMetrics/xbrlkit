//! Pattern matching for concept → expected unit type mapping

use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Expected unit type for a concept
#[derive(Debug, Clone, PartialEq)]
pub enum ExpectedUnitType {
    /// Monetary/currency unit (iso4217:XXX)
    Monetary,
    /// Share count unit (xbrli:shares)
    Shares,
    /// Pure/dimensionless unit (xbrli:pure)
    Pure,
    /// Per-share derived unit
    PerShare,
    /// Custom pattern match
    Custom(String),
}

/// Pre-compiled default patterns, built once and shared by all instances.
/// An invalid literal is skipped instead of panicking at init; the
/// compile-and-match test below fails the build if a default rule goes
/// missing.
static DEFAULT_PATTERNS: LazyLock<Vec<(Regex, ExpectedUnitType)>> = LazyLock::new(|| {
    [
        // Share-related concepts → Shares unit
        (r"(?i).*shares.*", ExpectedUnitType::Shares),
        // Per-share concepts → PerShare unit
        (r"(?i).*pershare.*", ExpectedUnitType::PerShare),
        (r"(?i).*per.*share.*", ExpectedUnitType::PerShare),
        // Employee-related → Pure unit
        (r"(?i).*employees.*", ExpectedUnitType::Pure),
        // Percentage/ratio → Pure unit
        (r"(?i).*percentage.*", ExpectedUnitType::Pure),
        (r"(?i).*ratio.*", ExpectedUnitType::Pure),
    ]
    .into_iter()
    .filter_map(|(pattern, unit)| Regex::new(pattern).ok().map(|regex| (regex, unit)))
    .collect()
});

/// Pre-compiled monetary heuristics, shared like the defaults.
static MONETARY_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(?i).*(revenue|sales|income|profit|loss|expense|cost|asset|liabilit).*",
        r"(?i).*(cash|debt|equity|capital|dividend|payment|price).*",
        r"(?i).*(balance|amount|value|gain|proceed).*",
    ]
    .into_iter()
    .filter_map(|pattern| Regex::new(pattern).ok())
    .collect()
});

/// Pattern-based concept matcher for unit type determination
pub struct ConceptUnitPatterns {
    /// Explicit concept name → expected unit type
    explicit: HashMap<String, ExpectedUnitType>,
    /// Regex patterns → expected unit type
    patterns: Vec<(Regex, ExpectedUnitType)>,
}

impl ConceptUnitPatterns {
    /// Create a new pattern matcher with default patterns
    pub fn new() -> Self {
        Self {
            explicit: HashMap::new(),
            patterns: DEFAULT_PATTERNS.clone(),
        }
    }

    /// Add an explicit concept mapping
    pub fn add_explicit(&mut self, concept: impl Into<String>, unit_type: ExpectedUnitType) {
        self.explicit.insert(concept.into(), unit_type);
    }

    /// Add a custom regex pattern
    pub fn add_pattern(
        &mut self,
        pattern: &str,
        unit_type: ExpectedUnitType,
    ) -> Result<(), regex::Error> {
        let regex = Regex::new(pattern)?;
        self.patterns.push((regex, unit_type));
        Ok(())
    }

    /// Determine expected unit type for a concept
    #[must_use]
    pub fn expected_type(&self, concept: &str) -> Option<ExpectedUnitType> {
        // Check explicit mappings first
        if let Some(unit_type) = self.explicit.get(concept) {
            return Some(unit_type.clone());
        }

        // Check patterns in order
        for (regex, unit_type) in &self.patterns {
            if regex.is_match(concept) {
                return Some(unit_type.clone());
            }
        }

        None
    }

    /// Check if concept appears to be monetary
    ///
    /// This is a heuristic based on common naming patterns.
    /// For more accuracy, use explicit configuration or taxonomy type info.
    pub fn is_likely_monetary(&self, concept: &str) -> bool {
        for regex in MONETARY_PATTERNS.iter() {
            if regex.is_match(concept) {
                // But exclude share-related concepts
                if !concept.to_lowercase().contains("share") {
                    return true;
                }
            }
        }

        false
    }
}

impl Default for ConceptUnitPatterns {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shares_pattern() {
        let patterns = ConceptUnitPatterns::new();
        assert_eq!(
            patterns.expected_type("us-gaap:CommonStockSharesOutstanding"),
            Some(ExpectedUnitType::Shares)
        );
    }

    #[test]
    fn test_pershare_pattern() {
        let patterns = ConceptUnitPatterns::new();
        assert_eq!(
            patterns.expected_type("us-gaap:EarningsPerShare"),
            Some(ExpectedUnitType::PerShare)
        );
    }

    #[test]
    fn test_employees_pattern() {
        let patterns = ConceptUnitPatterns::new();
        assert_eq!(
            patterns.expected_type("us-gaap:NumberOfEmployees"),
            Some(ExpectedUnitType::Pure)
        );
    }

    #[test]
    fn test_monetary_heuristic() {
        let patterns = ConceptUnitPatterns::new();
        assert!(patterns.is_likely_monetary("us-gaap:Revenue"));
        assert!(patterns.is_likely_monetary("us-gaap:Assets"));
        assert!(!patterns.is_likely_monetary("us-gaap:CommonStockSharesOutstanding"));
    }

    #[test]
    fn test_all_cached_patterns_compile_and_match_expected_concepts() {
        // Guards the fallible static init: a silently dropped literal would
        // shrink these tables and remove a default rule.
        assert_eq!(DEFAULT_PATTERNS.len(), 6);
        assert_eq!(MONETARY_PATTERNS.len(), 3);

        let patterns = ConceptUnitPatterns::new();
        let default_match_cases = [
            ("us-gaap:CommonStockSharesOutstanding", "us-gaap:Revenue"),
            ("us-gaap:EarningsPerShare", "us-gaap:Revenue"),
            ("us-gaap:PricePerCommonShare", "us-gaap:Revenue"),
            ("us-gaap:NumberOfEmployees", "us-gaap:Revenue"),
            ("us-gaap:PercentageOfAssets", "us-gaap:Revenue"),
            ("us-gaap:DebtToEquityRatio", "us-gaap:Revenue"),
        ];
        for (index, ((regex, _), (positive, negative))) in
            DEFAULT_PATTERNS.iter().zip(default_match_cases).enumerate()
        {
            assert!(
                regex.is_match(positive),
                "default pattern {index} did not match {positive}"
            );
            assert!(
                !regex.is_match(negative),
                "default pattern {index} unexpectedly matched {negative}"
            );
            assert!(
                patterns.expected_type(positive).is_some(),
                "default pattern {index} mapped {positive} to no unit"
            );
        }

        let monetary_match_cases = [
            ("us-gaap:Revenue", "us-gaap:Cash"),
            ("us-gaap:Cash", "us-gaap:Balance"),
            ("us-gaap:Balance", "us-gaap:Revenue"),
        ];
        for (index, (regex, (positive, negative))) in MONETARY_PATTERNS
            .iter()
            .zip(monetary_match_cases)
            .enumerate()
        {
            assert!(
                regex.is_match(positive),
                "monetary pattern {index} did not match {positive}"
            );
            assert!(
                !regex.is_match(negative),
                "monetary pattern {index} unexpectedly matched {negative}"
            );
        }
    }
}
