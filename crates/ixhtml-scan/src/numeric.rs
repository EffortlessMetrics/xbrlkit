//! Inline XBRL numeric lexical normalization.
//!
//! Inline numeric facts (`ix:nonFraction`) carry the value as rendered text,
//! plus optional `format`, `scale` and `sign` attributes. The canonical value
//! used for validation and comparison is the normalized decimal: formatting
//! separators removed, `scale` applied, `sign` applied, and trailing/leading
//! zeros removed. This is what makes a value independently checkable instead
//! of a copy of the presentation text.

/// Why a numeric lexical could not be normalized.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NumericError {
    #[error("empty numeric value")]
    Empty,
    #[error("malformed numeric value: {0}")]
    Malformed(String),
}

// Canonical decimal strings expand the exponent into literal digits. Bound
// that expansion instead of attempting a multi-gigabyte allocation.
pub(crate) const MAX_SCALE_MAGNITUDE: u32 = 4096;

/// Normalizes one inline numeric lexical to a canonical decimal string.
///
/// This helper accepts a lexical format without an XML namespace context.
/// Filing extraction resolves the format `QName` before normalizing a value.
///
/// # Errors
/// Returns [`NumericError`] for an unknown format, an unsupported scale, or
/// a value that cannot be normalized with the selected format.
pub fn normalize_numeric(
    raw: &str,
    format: Option<&str>,
    scale: Option<i32>,
    sign: i32,
) -> Result<String, NumericError> {
    let transform = match format {
        None => NumericTransform::DotDecimal,
        Some("ixt-sec:numwordsen") => NumericTransform::SecNumberWords,
        Some(lexical) => {
            let local = lexical.rsplit_once(':').map_or(lexical, |(_, local)| local);
            NumericTransform::standard(local)
                .ok_or_else(|| NumericError::Malformed(format!("unsupported format {lexical:?}")))?
        }
    };
    normalize_with_transform(raw, transform, scale, sign)
}

#[derive(Clone, Copy)]
pub(crate) enum NumericTransform {
    DotDecimal,
    CommaDecimal,
    ZeroDash,
    FixedZero,
    SecNumberWords,
}

impl NumericTransform {
    fn standard(local: &str) -> Option<Self> {
        match local {
            "num-dot-decimal" | "numdotdecimal" => Some(Self::DotDecimal),
            "num-comma-decimal" | "numcommadecimal" => Some(Self::CommaDecimal),
            "zerodash" => Some(Self::ZeroDash),
            "fixed-zero" => Some(Self::FixedZero),
            _ => None,
        }
    }

    pub(crate) fn resolve(namespace: &str, local: &str) -> Option<Self> {
        match (namespace, local) {
            (
                "http://www.sec.gov/inlineXBRL/transformation/2015-08-31"
                | "https://www.sec.gov/inlineXBRL/transformation/2015-08-31",
                "numwordsen",
            ) => Some(Self::SecNumberWords),
            (
                "http://www.xbrl.org/inlineXBRL/transformation/2011-07-31"
                | "http://www.xbrl.org/inlineXBRL/transformation/2015-02-26",
                "numdotdecimal" | "numcommadecimal" | "zerodash",
            )
            | (
                "http://www.xbrl.org/inlineXBRL/transformation/2020-02-12"
                | "http://www.xbrl.org/inlineXBRL/transformation/2022-02-16",
                "num-dot-decimal" | "num-comma-decimal" | "fixed-zero",
            ) => Self::standard(local),
            _ => None,
        }
    }
}

pub(crate) fn normalize_with_transform(
    raw: &str,
    transform: NumericTransform,
    scale: Option<i32>,
    sign: i32,
) -> Result<String, NumericError> {
    let exponent = scale.unwrap_or(0);
    if exponent.unsigned_abs() > MAX_SCALE_MAGNITUDE {
        return Err(NumericError::Malformed(format!(
            "unsupported scale {exponent}"
        )));
    }
    if matches!(transform, NumericTransform::FixedZero) {
        return Ok("0".to_string());
    }
    let mut text = raw.trim().replace('\u{a0}', " ");
    if text.is_empty() {
        return Err(NumericError::Empty);
    }
    if matches!(transform, NumericTransform::SecNumberWords) {
        let value =
            number_words(&text).ok_or_else(|| NumericError::Malformed(raw.trim().to_string()))?;
        return Ok(scaled_decimal(&value.to_string(), exponent, sign < 0));
    }
    if matches!(transform, NumericTransform::ZeroDash) {
        return if matches!(text.as_str(), "-" | "\u{2013}" | "\u{2014}") {
            Ok("0".to_string())
        } else {
            Err(NumericError::Malformed(raw.trim().to_string()))
        };
    }

    let mut negative = false;
    if text.starts_with('(') && text.ends_with(')') && text.len() >= 2 {
        negative = true;
        text = text[1..text.len() - 1].trim().to_string();
    }

    if matches!(transform, NumericTransform::CommaDecimal) {
        text = text.replace('.', "").replace(',', ".");
    } else {
        text = text.replace(',', "");
    }
    text.retain(|ch| !ch.is_whitespace() && ch != '_' && ch != '\'');

    if let Some(rest) = text.strip_prefix('-') {
        negative = !negative;
        text = rest.to_string();
    } else if let Some(rest) = text.strip_prefix('+') {
        text = rest.to_string();
    }

    if !text.bytes().any(|byte| byte.is_ascii_digit()) {
        return Err(NumericError::Malformed(raw.trim().to_string()));
    }
    let mut seen_separator = false;
    for ch in text.chars() {
        if ch == '.' {
            if seen_separator {
                return Err(NumericError::Malformed(raw.trim().to_string()));
            }
            seen_separator = true;
        } else if !ch.is_ascii_digit() {
            return Err(NumericError::Malformed(raw.trim().to_string()));
        }
    }
    if sign < 0 {
        negative = !negative;
    }
    Ok(scaled_decimal(&text, exponent, negative))
}

fn scaled_decimal(digits: &str, exponent: i32, negative: bool) -> String {
    canonical_decimal(&shift_decimal(digits, exponent), negative)
}

/// Parses English number words used by `ixt-sec:numwordsen`.
///
/// Supports units through ninety-nine, hundreds, and thousand/million/
/// billion scale words, so `twenty-one` and `one hundred` normalize the same
/// way as their digit forms.
fn number_words(text: &str) -> Option<i128> {
    const UNITS: [(&str, i128); 20] = [
        ("zero", 0),
        ("one", 1),
        ("two", 2),
        ("three", 3),
        ("four", 4),
        ("five", 5),
        ("six", 6),
        ("seven", 7),
        ("eight", 8),
        ("nine", 9),
        ("ten", 10),
        ("eleven", 11),
        ("twelve", 12),
        ("thirteen", 13),
        ("fourteen", 14),
        ("fifteen", 15),
        ("sixteen", 16),
        ("seventeen", 17),
        ("eighteen", 18),
        ("nineteen", 19),
    ];
    const TENS: [(&str, i128); 8] = [
        ("twenty", 20),
        ("thirty", 30),
        ("forty", 40),
        ("fifty", 50),
        ("sixty", 60),
        ("seventy", 70),
        ("eighty", 80),
        ("ninety", 90),
    ];

    if text.eq_ignore_ascii_case("no") || text.eq_ignore_ascii_case("none") {
        return Some(0);
    }

    let mut total = 0_i128;
    let mut current = 0_i128;
    let mut saw_word = false;
    for word in text
        .to_ascii_lowercase()
        .split(|ch: char| ch.is_whitespace() || ch == '-')
        .filter(|word| !word.is_empty())
    {
        if word == "and" {
            continue;
        }
        if let Some((_, value)) = UNITS.iter().find(|(name, _)| *name == word) {
            saw_word = true;
            current = current.checked_add(*value)?;
            continue;
        }
        if let Some((_, value)) = TENS.iter().find(|(name, _)| *name == word) {
            saw_word = true;
            current = current.checked_add(*value)?;
            continue;
        }
        if !saw_word {
            return None;
        }
        match word {
            "hundred" => current = current.checked_mul(100)?,
            "thousand" | "million" | "billion" => {
                let scale = match word {
                    "thousand" => 1_000,
                    "million" => 1_000_000,
                    _ => 1_000_000_000,
                };
                total = total.checked_add(current.checked_mul(scale)?)?;
                current = 0;
            }
            _ => return None,
        }
    }
    if saw_word {
        total.checked_add(current)
    } else {
        None
    }
}

fn shift_decimal(digits: &str, exponent: i32) -> String {
    let (integer, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let mut combined = String::with_capacity(integer.len() + fraction.len());
    combined.push_str(integer);
    combined.push_str(fraction);
    let integer_len = i64::try_from(integer.len()).unwrap_or(i64::MAX);
    let position = integer_len.saturating_add(i64::from(exponent));

    if position <= 0 {
        let zeros = usize::try_from(position.unsigned_abs()).unwrap_or(0);
        return format!("0.{}{combined}", "0".repeat(zeros));
    }
    let Ok(split) = usize::try_from(position) else {
        return combined;
    };
    if split >= combined.len() {
        let zeros = split - combined.len();
        format!("{combined}{}", "0".repeat(zeros))
    } else {
        format!("{}.{}", &combined[..split], &combined[split..])
    }
}

fn canonical_decimal(value: &str, negative: bool) -> String {
    let (integer, fraction) = value.split_once('.').unwrap_or((value, ""));
    let integer = integer.trim_start_matches('0');
    let integer = if integer.is_empty() { "0" } else { integer };
    let fraction = fraction.trim_end_matches('0');
    let magnitude = if fraction.is_empty() {
        integer.to_string()
    } else {
        format!("{integer}.{fraction}")
    };
    if negative && magnitude != "0" {
        format!("-{magnitude}")
    } else {
        magnitude
    }
}

#[cfg(test)]
mod tests {
    use super::{NumericError, normalize_numeric};

    #[test]
    fn strips_grouping_separators() {
        assert_eq!(
            normalize_numeric("478,834", Some("ixt:num-dot-decimal"), Some(6), 1).unwrap(),
            "478834000000"
        );
    }

    #[test]
    fn applies_negative_sign_attribute() {
        assert_eq!(
            normalize_numeric("1,407", Some("ixt:num-dot-decimal"), Some(6), -1).unwrap(),
            "-1407000000"
        );
    }

    #[test]
    fn preserves_decimal_fraction_and_scale() {
        assert_eq!(
            normalize_numeric("0.00001", None, None, 1).unwrap(),
            "0.00001"
        );
        assert_eq!(normalize_numeric("12.5", None, Some(2), 1).unwrap(), "1250");
    }

    #[test]
    fn handles_comma_decimal_and_zero_dash() {
        assert_eq!(
            normalize_numeric("1.234,5", Some("ixt:num-comma-decimal"), None, 1).unwrap(),
            "1234.5"
        );
        assert_eq!(
            normalize_numeric("\u{2014}", Some("ixt:zerodash"), None, 1).unwrap(),
            "0"
        );
        assert_eq!(
            normalize_numeric("42", Some("ixt:fixed-zero"), None, 1).unwrap(),
            "0"
        );
    }

    #[test]
    fn canonicalizes_negative_zero_and_leading_zeros() {
        assert_eq!(normalize_numeric("-0", None, None, 1).unwrap(), "0");
        assert_eq!(normalize_numeric("000123", None, None, 1).unwrap(), "123");
    }

    #[test]
    fn parses_english_number_words() {
        assert_eq!(
            normalize_numeric("two", Some("ixt-sec:numwordsen"), Some(0), 1).unwrap(),
            "2"
        );
        assert_eq!(
            normalize_numeric("twenty-one", Some("ixt-sec:numwordsen"), None, 1).unwrap(),
            "21"
        );
        assert_eq!(
            normalize_numeric("one hundred", Some("ixt-sec:numwordsen"), None, 1).unwrap(),
            "100"
        );
        assert!(normalize_numeric("dozen", Some("ixt-sec:numwordsen"), None, 1).is_err());
    }

    #[test]
    fn rejects_non_numeric_text() {
        assert_eq!(
            normalize_numeric("ten", None, None, 1),
            Err(NumericError::Malformed("ten".to_string()))
        );
        assert_eq!(
            normalize_numeric("  ", None, None, 1),
            Err(NumericError::Empty)
        );
        assert!(normalize_numeric("1.2.3", None, None, 1).is_err());
        assert!(normalize_numeric(".", None, None, 1).is_err());
        assert!(normalize_numeric("2", Some("ixt:unknown"), None, 1).is_err());
    }
}
