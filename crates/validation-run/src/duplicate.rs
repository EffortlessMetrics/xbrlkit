//! Duplicate fact policy.
//!
//! Numeric duplicates at equal decimals must have equal values. Otherwise the
//! entire group must be compatible with one underlying value, i.e. its
//! closed rounding intervals must have a common intersection.

mod identity;

use super::FilingRunInput;
use identity::References;
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};
use xbrlkit_report_types::{CanonicalReport, Fact};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DuplicateDisposition {
    None,
    Consistent,
    Inconsistent,
}

/// Classifies a report without declarations. Context and unit IDs must match
/// as written. A non-numeric language is treated as applicable because a
/// report has no concept types. Use [`crate::validate_filing`] for resolved
/// contexts and units and [`FilingRunInput::with_text_fact_types`] for types.
#[must_use]
pub fn classify(report: &CanonicalReport) -> DuplicateDisposition {
    compare(report, &References::default(), None).0
}

pub(super) fn classify_filing(
    input: &FilingRunInput<'_>,
) -> (DuplicateDisposition, BTreeSet<String>) {
    compare(input.report, &References::new(input), input.text_fact_types)
}

// OIM §§3.3, 5.1 and 6. First compare everything except language. Only a
// group spanning languages needs type information to distinguish a translation
// from a non-text duplicate. Never infer a datatype from a name or value.
fn compare(
    report: &CanonicalReport,
    refs: &References<'_>,
    text_fact_types: Option<&BTreeMap<String, bool>>,
) -> (DuplicateDisposition, BTreeSet<String>) {
    let mut groups = BTreeMap::new();
    for fact in &report.facts {
        let aspects = (
            fact.concept.as_str(),
            refs.context(&fact.context_ref),
            fact.unit_ref.as_deref().map(|id| refs.unit(id)),
        );
        groups.entry(aspects).or_insert_with(Vec::new).push(fact);
    }

    let mut disposition = DuplicateDisposition::None;
    let mut unknown = BTreeSet::new();
    for ((concept, _, unit), facts) in groups {
        if facts.len() < 2 {
            continue;
        }
        let text = if unit.is_some() || facts.iter().any(|f| f.decimals.is_some()) {
            Some(false)
        } else {
            text_fact_types
                .and_then(|types| types.get(concept))
                .copied()
        };
        let mut languages = BTreeMap::new();
        for fact in facts {
            let language = fact
                .language
                .as_deref()
                .filter(|_| text != Some(false))
                .map(str::trim)
                .filter(|lang| !lang.is_empty())
                .map(str::to_ascii_lowercase);
            languages
                .entry(language)
                .or_insert_with(Vec::new)
                .push(fact);
        }
        if text.is_none() && languages.len() > 1 {
            unknown.insert(concept.to_string());
        }
        for group in languages.values().filter(|g| g.len() > 1) {
            if !group_agrees(group) {
                disposition = DuplicateDisposition::Inconsistent;
            } else if disposition == DuplicateDisposition::None {
                disposition = DuplicateDisposition::Consistent;
            }
        }
    }
    (disposition, unknown)
}

/// Compares two facts for the same concept, context and unit.
#[must_use]
pub fn values_agree_at_declared_precision(left: &Fact, right: &Fact) -> bool {
    group_agrees(&[left, right])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Precision {
    Exact,
    Places(i32),
}

impl Precision {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("INF") {
            Some(Self::Exact)
        } else {
            text.parse().ok().map(Self::Places)
        }
    }

    // Half a rounding unit: 5 * 10^(-decimals - 1).
    fn radius(self) -> Option<i64> {
        match self {
            Self::Exact => None,
            Self::Places(places) => Some(-i64::from(places) - 1),
        }
    }
}

struct Decimal<'a> {
    integer: &'a str,
    fraction: &'a str,
    sign: i32,
}

impl<'a> Decimal<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let text = text.trim();
        let (sign, unsigned) = if let Some(rest) = text.strip_prefix('-') {
            (-1, rest)
        } else {
            (1, text.strip_prefix('+').unwrap_or(text))
        };
        let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        if (integer.is_empty() && fraction.is_empty())
            || !integer
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        Some(Self {
            integer,
            fraction,
            sign,
        })
    }

    fn add_to(&self, columns: &mut BTreeMap<i64, i32>, multiplier: i32) {
        let start = -i64::try_from(self.fraction.len()).expect("decimal fits in memory");
        let digits = self
            .fraction
            .bytes()
            .rev()
            .chain(self.integer.bytes().rev());
        for (exponent, digit) in (start..).zip(digits) {
            let digit = i32::from(digit - b'0') * self.sign * multiplier;
            if digit != 0 {
                *columns.entry(exponent).or_default() += digit;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Endpoint<'a> {
    center: &'a Decimal<'a>,
    // (decimal exponent, signed coefficient)
    offset: Option<(i64, i32)>,
}

impl Endpoint<'_> {
    fn compare(self, other: Self) -> Ordering {
        // Compare the exact difference without expanding empty columns. In
        // particular an i32 decimals attribute cannot cause a huge allocation.
        let mut columns = BTreeMap::new();
        self.center.add_to(&mut columns, 1);
        other.center.add_to(&mut columns, -1);
        if let Some((exponent, digit)) = self.offset {
            *columns.entry(exponent).or_default() += digit;
        }
        if let Some((exponent, digit)) = other.offset {
            *columns.entry(exponent).or_default() -= digit;
        }
        let mut result = Ordering::Equal;
        let mut carry = 0;
        let mut next_exponent = None;
        for (exponent, coefficient) in columns {
            if next_exponent.is_some_and(|next| next < exponent) && carry != 0 {
                // The two centers and two radii contribute at most 28 to a
                // column, so any carry fits in the first vacant column.
                result = carry.cmp(&0);
                carry = 0;
            }
            let value = coefficient + carry;
            carry = value / 10;
            let digit = value % 10;
            if digit != 0 {
                result = digit.cmp(&0);
            }
            next_exponent = Some(exponent + 1);
        }
        if carry == 0 { result } else { carry.cmp(&0) }
    }
}

fn group_agrees(facts: &[&Fact]) -> bool {
    // Nil is a value state. Putting it in the group key would hide conflicts
    // between a nil fact and a reported value, including an empty string.
    if facts.iter().any(|fact| fact.nil) {
        return facts.iter().all(|fact| fact.nil);
    }
    if facts.iter().any(|fact| fact.decimals.is_none()) {
        // Retain exact lexical comparison for facts lacking numeric precision.
        return facts.windows(2).all(|pair| pair[0].value == pair[1].value);
    }
    let Some(numbers) = facts
        .iter()
        .map(|fact| {
            Some((
                Precision::parse(fact.decimals.as_deref()?)?,
                Decimal::parse(&fact.value)?,
            ))
        })
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };

    let mut centers = BTreeMap::new();
    let mut lower = None::<Endpoint<'_>>;
    let mut upper = None::<Endpoint<'_>>;
    for (precision, number) in &numbers {
        let center = Endpoint {
            center: number,
            offset: None,
        };
        if let Some(prior) = centers.insert(*precision, center)
            && center.compare(prior) != Ordering::Equal
        {
            return false;
        }
        let radius = precision.radius();
        let lo = Endpoint {
            offset: radius.map(|exponent| (exponent, -5)),
            ..center
        };
        let hi = Endpoint {
            offset: radius.map(|exponent| (exponent, 5)),
            ..center
        };
        if lower.is_none_or(|old| lo.compare(old) == Ordering::Greater) {
            lower = Some(lo);
        }
        if upper.is_none_or(|old| hi.compare(old) == Ordering::Less) {
            upper = Some(hi);
        }
    }
    lower
        .zip(upper)
        .is_none_or(|(lo, hi)| lo.compare(hi) != Ordering::Greater)
}

#[cfg(test)]
mod tests {
    use super::{
        Decimal, DuplicateDisposition, Endpoint, classify, values_agree_at_declared_precision,
    };
    use xbrlkit_report_types::{CanonicalReport, Fact};

    fn fact(value: &str) -> Fact {
        Fact {
            concept: "us-gaap:Assets".to_string(),
            context_ref: "c1".to_string(),
            unit_ref: Some("u1".to_string()),
            decimals: None,
            value: value.to_string(),
            member: "member-a.html".to_string(),
            ..Fact::default()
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

    #[test]
    fn sec_example_and_touching_closed_intervals_agree() {
        assert!(values_agree_at_declared_precision(
            &precise("500", "-2"),
            &precise("550", "-1"),
        ));
        assert!(values_agree_at_declared_precision(
            &precise("500", "-2"),
            &precise("555", "-1"),
        ));
        assert!(!values_agree_at_declared_precision(
            &precise("500", "-2"),
            &precise("556", "-1"),
        ));
        assert!(values_agree_at_declared_precision(
            &precise("-500", "-2"),
            &precise("-555", "-1"),
        ));
    }

    #[test]
    fn differing_values_with_equal_decimals_never_agree() {
        assert!(!values_agree_at_declared_precision(
            &precise("501", "-2"),
            &precise("502", "-2"),
        ));
        assert!(values_agree_at_declared_precision(
            &precise("+00100.000", "INF"),
            &precise("100", "INF"),
        ));
    }

    #[test]
    fn every_permutation_checks_the_whole_group() {
        // The coarse interval covers both fine intervals, which are disjoint.
        let facts = [
            precise("500", "-2"),
            precise("470", "-1"),
            precise("540", "0"),
        ];
        let close = [
            precise("500", "-2"),
            precise("550", "-1"),
            precise("550", "INF"),
        ];
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            for (group, want) in [
                (&facts, DuplicateDisposition::Inconsistent),
                (&close, DuplicateDisposition::Consistent),
            ] {
                let report = CanonicalReport {
                    members: Vec::new(),
                    facts: order.map(|i| group[i].clone()).to_vec(),
                    findings: Vec::new(),
                };
                assert_eq!(classify(&report), want, "order {order:?}");
            }
        }
    }

    #[test]
    fn large_magnitudes_and_exponents_remain_exact_and_sparse() {
        let huge = "123456789123456789123456789123456789123456789.01";
        assert!(values_agree_at_declared_precision(
            &precise(huge, "2147483647"),
            &precise(huge, "INF"),
        ));
        assert!(!values_agree_at_declared_precision(
            &precise(huge, "2147483647"),
            &precise("1", "INF"),
        ));
        assert!(values_agree_at_declared_precision(
            &precise(huge, "-2147483648"),
            &precise("1", "INF"),
        ));
    }

    #[test]
    fn sparse_comparison_matches_scaled_integer_oracle() {
        // Scaled integer oracle uses a common -3 exponent so it has no
        // rounding. Exercise sign, opposing carries and widely spaced terms.
        let offsets = [
            None,
            Some((-3, -5)),
            Some((-2, 5)),
            Some((4, -5)),
            Some((4, 5)),
        ];
        let centers = [
            (-10001, "-100.01"),
            (-999, "-9.99"),
            (-1, "-0.01"),
            (0, "0"),
            (1, "0.01"),
            (999, "9.99"),
            (10001, "100.01"),
        ];
        let scale = |hundredths: i64, offset: Option<(i64, i32)>| {
            hundredths * 10
                + offset.map_or(0, |(exponent, digit)| {
                    i64::from(digit) * 10_i64.pow(u32::try_from(exponent + 3).unwrap())
                })
        };
        for (left_scaled, left) in centers {
            for (right_scaled, right) in centers {
                let lhs = Decimal::parse(left).unwrap();
                let rhs = Decimal::parse(right).unwrap();
                for left_offset in offsets {
                    for right_offset in offsets {
                        let left = Endpoint {
                            center: &lhs,
                            offset: left_offset,
                        };
                        let right = Endpoint {
                            center: &rhs,
                            offset: right_offset,
                        };
                        assert_eq!(
                            left.compare(right),
                            scale(left_scaled, left_offset).cmp(&scale(right_scaled, right_offset)),
                        );
                    }
                }
            }
        }
    }
}
