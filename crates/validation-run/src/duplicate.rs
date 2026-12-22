//! Duplicate fact policy.
//!
//! XBRL 2.1 allows the same fact to appear more than once. Duplicates are
//! *consistent* when their values agree at the least precise `decimals`
//! declared for the group; comparing the lexical strings directly reports
//! false conflicts for filings that present a rounded and an exact value of
//! the same fact (for example `22.5` billion with `decimals="-8"` and
//! `22,487` million with `decimals="-6"`).

use std::collections::BTreeMap;
use xbrlkit_report_types::{CanonicalReport, Fact};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DuplicateDisposition {
    None,
    Consistent,
    Inconsistent,
}

#[must_use]
pub fn classify(report: &CanonicalReport) -> DuplicateDisposition {
    let mut groups = BTreeMap::<(String, String, Option<String>), Vec<&Fact>>::new();
    for fact in &report.facts {
        groups
            .entry((
                fact.concept.clone(),
                fact.context_ref.clone(),
                fact.unit_ref.clone(),
            ))
            .or_default()
            .push(fact);
    }

    let mut saw_duplicate = false;
    for facts in groups.values() {
        if facts.len() < 2 {
            continue;
        }
        saw_duplicate = true;
        // The group is consistent iff every fact's value, rounded to the
        // coarsest precision declared anywhere in the group, agrees. This is
        // order-independent: the coarsest precision is a property of the whole
        // group, not of whichever fact happened to come first.
        let group_precision = facts
            .iter()
            .map(|fact| fact.decimals.as_deref().and_then(parse_precision))
            .fold(None, |acc, p| match (acc, p) {
                (None, other) => other,
                (other, None) => other,
                (Some(Precision::Exact), Some(Precision::Places(n))) => Some(Precision::Places(n)),
                (Some(Precision::Places(n)), Some(Precision::Exact)) => Some(Precision::Places(n)),
                (Some(Precision::Places(a)), Some(Precision::Places(b))) => {
                    Some(Precision::Places(a.min(b)))
                }
                (Some(Precision::Exact), Some(Precision::Exact)) => Some(Precision::Exact),
            });
        let Precision::Places(places) = group_precision.unwrap_or(Precision::Exact) else {
            // All facts exact: they must be lexically identical.
            let first = facts[0].value.as_str();
            if facts.iter().any(|f| f.value != first) {
                return DuplicateDisposition::Inconsistent;
            }
            continue;
        };
        let mut scaled: Vec<i128> = Vec::with_capacity(facts.len());
        for fact in facts {
            match scaled_integer(&fact.value, places) {
                Some(v) => scaled.push(v),
                None => return DuplicateDisposition::Inconsistent,
            }
        }
        let first = scaled[0];
        if scaled.iter().any(|v| *v != first) {
            return DuplicateDisposition::Inconsistent;
        }
    }

    if saw_duplicate {
        DuplicateDisposition::Consistent
    } else {
        DuplicateDisposition::None
    }
}

/// Compares two facts for the same concept, context and unit.
///
/// Numeric facts with declared `decimals` are compared after rounding both
/// values to the coarser of the two precisions. Anything else is compared
/// exactly.
#[must_use]
pub fn values_agree_at_declared_precision(left: &Fact, right: &Fact) -> bool {
    if left.value == right.value {
        return true;
    }
    let Some(left_precision) = left.decimals.as_deref().and_then(parse_precision) else {
        return false;
    };
    let Some(right_precision) = right.decimals.as_deref().and_then(parse_precision) else {
        return false;
    };
    let Precision::Places(places) = coarser(left_precision, right_precision) else {
        // Both are exact, and their lexical values differ.
        return false;
    };
    let (Some(left_value), Some(right_value)) = (
        scaled_integer(&left.value, places),
        scaled_integer(&right.value, places),
    ) else {
        return false;
    };
    left_value == right_value
}

/// How precisely a fact states its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Precision {
    /// `decimals="INF"`: the value is exact as written.
    Exact,
    /// The number of digits after the decimal point, possibly negative.
    Places(i32),
}

/// The precision at which two facts can be compared: the coarser of the two,
/// because a rounded value says nothing about digits it discarded.
fn coarser(left: Precision, right: Precision) -> Precision {
    match (left, right) {
        (Precision::Exact, Precision::Exact) => Precision::Exact,
        (Precision::Places(places), Precision::Exact)
        | (Precision::Exact, Precision::Places(places)) => Precision::Places(places),
        (Precision::Places(left), Precision::Places(right)) => Precision::Places(left.min(right)),
    }
}

fn parse_precision(value: &str) -> Option<Precision> {
    let trimmed = value.trim();
    if trimmed.eq_ignore_ascii_case("INF") {
        return Some(Precision::Exact);
    }
    trimmed.parse::<i32>().ok().map(Precision::Places)
}

/// Returns `value * 10^decimals` rounded to the nearest integer, half away
/// from zero. Two values agree at `decimals` places exactly when their scaled
/// integers are equal, which avoids constructing rounded decimal strings.
fn scaled_integer(value: &str, decimals: i32) -> Option<i128> {
    if !(-30..=30).contains(&decimals) {
        return None;
    }
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (negative, unsigned) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if integer.is_empty() && fraction.is_empty() {
        return None;
    }
    if !integer.chars().all(|ch| ch.is_ascii_digit())
        || !fraction.chars().all(|ch| ch.is_ascii_digit())
    {
        return None;
    }
    let mut mantissa: i128 = 0;
    for digit in integer.bytes().chain(fraction.bytes()) {
        mantissa = mantissa
            .checked_mul(10)?
            .checked_add(i128::from(digit - b'0'))?;
    }
    if negative {
        mantissa = -mantissa;
    }
    let fraction_len = i32::try_from(fraction.len()).ok()?;
    let shift = decimals - fraction_len;
    if shift >= 0 {
        mantissa.checked_mul(10_i128.checked_pow(u32::try_from(shift).ok()?)?)
    } else {
        let divisor = 10_i128.checked_pow(u32::try_from(-shift).ok()?)?;
        let quotient = mantissa / divisor;
        let remainder = mantissa % divisor;
        let round_up = remainder.unsigned_abs() * 2 >= divisor.unsigned_abs();
        Some(if round_up {
            quotient + mantissa.signum()
        } else {
            quotient
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{DuplicateDisposition, classify, values_agree_at_declared_precision};
    use xbrlkit_report_types::{CanonicalReport, Fact};

    fn fact(value: &str) -> Fact {
        Fact {
            concept: "us-gaap:Assets".to_string(),
            context_ref: "c1".to_string(),
            unit_ref: Some("u1".to_string()),
            decimals: None,
            value: value.to_string(),
            member: "member-a.html".to_string(),
        }
    }

    fn precise(value: &str, decimals: &str) -> Fact {
        Fact {
            decimals: Some(decimals.to_string()),
            ..fact(value)
        }
    }

    #[test]
    fn classify_returns_none_when_no_duplicates_exist() {
        let report = CanonicalReport {
            members: vec!["member-a.html".to_string()],
            facts: vec![fact("100")],
            findings: Vec::new(),
        };

        assert_eq!(classify(&report), DuplicateDisposition::None);
    }

    #[test]
    fn classify_returns_consistent_when_duplicate_values_match() {
        let report = CanonicalReport {
            members: vec!["member-a.html".to_string()],
            facts: vec![fact("100"), fact("100")],
            findings: Vec::new(),
        };

        assert_eq!(classify(&report), DuplicateDisposition::Consistent);
    }

    #[test]
    fn classify_returns_inconsistent_when_duplicate_values_differ() {
        let report = CanonicalReport {
            members: vec!["member-a.html".to_string()],
            facts: vec![fact("100"), fact("101")],
            findings: Vec::new(),
        };

        assert_eq!(classify(&report), DuplicateDisposition::Inconsistent);
    }

    #[test]
    fn rounded_and_exact_values_agree_at_the_coarser_decimals() {
        let rounded = precise("22500000000", "-8");
        let exact = precise("22487000000", "-6");
        assert!(values_agree_at_declared_precision(&rounded, &exact));

        let report = CanonicalReport {
            members: vec!["member-a.html".to_string()],
            facts: vec![rounded, exact],
            findings: Vec::new(),
        };
        assert_eq!(classify(&report), DuplicateDisposition::Consistent);
    }

    #[test]
    fn values_outside_the_tolerance_are_inconsistent() {
        let first = precise("23242000000", "-8");
        let second = precise("22487000000", "-6");
        assert!(!values_agree_at_declared_precision(&first, &second));
        let report = CanonicalReport {
            members: vec!["member-a.html".to_string()],
            facts: vec![first, second],
            findings: Vec::new(),
        };
        assert_eq!(classify(&report), DuplicateDisposition::Inconsistent);
    }

    #[test]
    fn exact_precision_requires_equal_values() {
        let inf = precise("100", "INF");
        let two = precise("100.00", "2");
        assert!(values_agree_at_declared_precision(&inf, &inf));
        assert!(!values_agree_at_declared_precision(
            &inf,
            &precise("100.5", "INF")
        ));
        assert!(values_agree_at_declared_precision(
            &two,
            &precise("100", "2")
        ));
    }
}
