//! Exact xs:decimal identity and traversal order for definition arcs.

use std::cmp::Ordering;

#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum ArcOrder {
    Decimal(String),
    // Keep malformed attributes distinct for equivalence, with the same
    // fallback traversal position as an omitted order.
    Invalid(String),
}

impl ArcOrder {
    pub(super) fn parse(text: &str) -> Self {
        let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        if (whole.is_empty() && fraction.is_empty())
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return Self::Invalid(text.to_owned());
        }
        let whole = whole.trim_start_matches('0');
        let fraction = fraction.trim_end_matches('0');
        if whole.is_empty() && fraction.is_empty() {
            return Self::Decimal("0".into());
        }
        let sign = if text.starts_with('-') { "-" } else { "" };
        let whole = if whole.is_empty() { "0" } else { whole };
        let point = if fraction.is_empty() { "" } else { "." };
        Self::Decimal(format!("{sign}{whole}{point}{fraction}"))
    }

    pub(super) fn text(&self) -> &str {
        match self {
            Self::Decimal(value) | Self::Invalid(value) => value,
        }
    }

    fn position(&self) -> &str {
        match self {
            Self::Decimal(value) => value,
            Self::Invalid(_) => "1",
        }
    }

    pub(super) fn cmp_position(&self, other: &Self) -> Ordering {
        // Absolute canonical decimals with the same number of whole digits
        // sort lexicographically, including when one is a prefix of the other.
        fn magnitude(a: &str, b: &str) -> Ordering {
            let width = |s: &str| s.find('.').unwrap_or(s.len());
            width(a).cmp(&width(b)).then_with(|| a.cmp(b))
        }

        let (a, b) = (self.position(), other.position());
        match (a.strip_prefix('-'), b.strip_prefix('-')) {
            (Some(a), Some(b)) => magnitude(b, a),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => magnitude(a, b),
        }
    }
}

/// Canonical integer priority. Arc order also accepts fractions, while
/// priorities retain their previous zero fallback for malformed input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Priority(ArcOrder);

impl Default for Priority {
    fn default() -> Self {
        Self(ArcOrder::Decimal("0".into()))
    }
}

impl Priority {
    pub(super) fn parse(text: &str) -> Self {
        let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Self::default();
        }
        Self(ArcOrder::parse(text))
    }

    pub(super) fn bytes(&self) -> usize {
        self.0.text().len()
    }
}

impl Ord for Priority {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp_position(&other.0)
    }
}

impl PartialOrd for Priority {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_zero_and_decimal_spellings_share_identity() -> anyhow::Result<()> {
        for (a, b) in [("-0.0", "0"), ("-.50", "-00.5"), ("+01.", "1.00")] {
            let (a, b) = (ArcOrder::parse(a), ArcOrder::parse(b));
            anyhow::ensure!(a == b && a.cmp_position(&b).is_eq(), "{a:?} {b:?}");
        }
        let invalid = ArcOrder::parse("1e0");
        let one = ArcOrder::parse("1");
        anyhow::ensure!(invalid != one && invalid.cmp_position(&one).is_eq());
        Ok(())
    }
}
