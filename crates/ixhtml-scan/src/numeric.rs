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

/// Normalizes one inline numeric lexical to a canonical decimal string.
///
/// # Errors
/// Returns [`NumericError`] when the text is empty or is not a sequence of
/// digits with at most one decimal separator after formatting is applied.
pub fn normalize_numeric(
    raw: &str,
    format: Option<&str>,
    scale: Option<i32>,
    sign: i32,
) -> Result<String, NumericError> {
    let mut text = raw.trim().replace('\u{a0}', " ");
    if text.is_empty() {
        return Err(NumericError::Empty);
    }
    let format = format.unwrap_or_default().to_ascii_lowercase();

    if format.contains("fixed-zero") {
        return Ok("0".to_string());
    }
    if (format.contains("numword") || format.contains("num-word"))
        && let Some(value) = number_words(&text)
    {
        let scaled = match scale {
            Some(s) if s >= 0 => value * 10_i128.pow(u32::try_from(s).unwrap_or(0)),
            Some(s) => value / 10_i128.pow(s.unsigned_abs()),
            None => value,
        };
        let final_value = if sign < 0 && scaled != 0 {
            -scaled
        } else {
            scaled
        };
        return Ok(final_value.to_string());
    }
    if (format.contains("zerodash") || format.contains("zero-dash"))
        && matches!(text.as_str(), "-" | "\u{2013}" | "\u{2014}")
    {
        return Ok("0".to_string());
    }

    let mut negative = false;
    if text.starts_with('(') && text.ends_with(')') && text.len() >= 2 {
        negative = true;
        text = text[1..text.len() - 1].trim().to_string();
    }

    if format.contains("comma-decimal") || format.contains("commadecimal") {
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

    if text.is_empty() {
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
    Ok(canonical_decimal(
        &shift_decimal(&text, scale.unwrap_or(0)),
        negative,
    ))
}

/// Parses English number words used by `ixt-sec:numwordsen`.
///
/// Supports units through ninety-nine, hundreds, and thousand/million/
/// billion scale words, so `twenty-one` and `one hundred` normalize the same
/// way as their digit forms.
fn number_words(text: &str) -> Option<i128> {
    const UNITS: [(&str, i128); 21] = [
        ("zero", 0),
        ("no", 0),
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

    let mut total = 0_i128;
    let mut current = 0_i128;
    let mut saw_word = false;
    for word in text
        .to_ascii_lowercase()
        .split(|ch: char| ch.is_whitespace() || ch == '-')
        .filter(|word| !word.is_empty())
    {
        saw_word = true;
        if word == "and" {
            continue;
        }
        if let Some((_, value)) = UNITS.iter().find(|(name, _)| *name == word) {
            current = current.checked_add(*value)?;
            continue;
        }
        if let Some((_, value)) = TENS.iter().find(|(name, _)| *name == word) {
            current = current.checked_add(*value)?;
            continue;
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
    }
}
