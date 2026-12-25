//! Non-numeric Inline XBRL value transformations.
//!
//! XBRL 2.1 stores non-numeric facts as their lexical XML Schema value, but
//! Inline XBRL facts are written the way a human reads them and carry a
//! `format` that says how to recover that value. `dei:DocumentPeriodEndDate`
//! is the clearest example: the document says "September 26, 2026" and the
//! fact is `2026-09-26`.
//!
//! Only transformations whose result is fully determined by the lexical text
//! are implemented here. The SEC transformation registry also contains
//! name-normalizing transforms (`ixt-sec:exchnameen`,
//! `ixt-sec:stateprovnameen`, `ixt-sec:entityfilercategoryen`) that require the
//! registry's own tables; those are reported by the caller as untransformed
//! rather than guessed.

const TR_2020: &str = "http://www.xbrl.org/inlineXBRL/transformation/2020-02-12";
const TR_2022: &str = "http://www.xbrl.org/inlineXBRL/transformation/2022-02-16";
const SEC_2015: &str = "http://www.sec.gov/inlineXBRL/transformation/2015-08-31";
const SEC_2015_HTTPS: &str = "https://www.sec.gov/inlineXBRL/transformation/2015-08-31";

/// Why [`transform_by_name`] produced no value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TransformError {
    /// This library does not implement the transformation. Nothing is known
    /// about the fact, so the text must not be reported as invalid.
    #[error("transformation {{{namespace}}}{local} is not implemented")]
    UnsupportedFormat { namespace: String, local: String },
    /// The transformation is implemented and its parser rejects the text.
    #[error("{input:?} is not valid input for transformation {local}")]
    InvalidInput { local: String, input: String },
}

/// Applies the non-numeric transformation `{namespace}local` to `raw`.
///
/// `namespace` is the registry namespace that the `format` prefix is bound to
/// at the fact, so the caller resolves the prefix in the scope of that node
/// and the prefix itself never matters. An implemented transformation is
/// matched only in the registries that define it.
///
/// # Errors
/// [`TransformError::UnsupportedFormat`] when no transformation is implemented
/// under that name, and [`TransformError::InvalidInput`] when one is but `raw`
/// is not in the lexical space its parser accepts.
pub fn transform_by_name(
    namespace: &str,
    local: &str,
    raw: &str,
) -> Result<String, TransformError> {
    let text = normalize_space(raw);
    let value = match (namespace, local) {
        (TR_2020 | TR_2022, "fixed-true") => Some("true".to_string()),
        (TR_2020 | TR_2022, "fixed-false") => Some("false".to_string()),
        (TR_2020 | TR_2022, "fixed-zero") => Some("0".to_string()),
        (TR_2020 | TR_2022, "date-monthname-day-year-en") => month_day_year(&text),
        (TR_2020 | TR_2022, "date-monthname-day-en") => month_day(&text),
        (SEC_2015 | SEC_2015_HTTPS, "boolballotbox") => ballot_box(&text),
        (SEC_2015 | SEC_2015_HTTPS, "duryear") => duration_years(&text),
        (SEC_2015 | SEC_2015_HTTPS, "durmonth") => duration_months(&text),
        (SEC_2015 | SEC_2015_HTTPS, "durwordsen") => duration_words(&text),
        _ => {
            return Err(TransformError::UnsupportedFormat {
                namespace: namespace.to_string(),
                local: local.to_string(),
            });
        }
    };
    value.ok_or(TransformError::InvalidInput {
        local: local.to_string(),
        input: text,
    })
}

/// Applies a transformation named with a conventional `ixt:` or `ixt-sec:`
/// prefix, for callers that have no namespace context.
///
/// Returns `None` when the format is absent or not implemented and when the
/// text is not valid for it. Use [`transform_by_name`] to tell those apart.
#[must_use]
pub fn transform_non_numeric(raw: &str, format: Option<&str>) -> Option<String> {
    let (namespace, local) = match format?.trim().split_once(':')? {
        ("ixt", local) => (TR_2022, local),
        ("ixt-sec", local) => (SEC_2015, local),
        _ => return None,
    };
    transform_by_name(namespace, local, raw).ok()
}

/// Collapses whitespace, including the non-breaking spaces that HTML
/// entities leave between a month name and a day.
fn normalize_space(raw: &str) -> String {
    raw.replace(['\u{a0}', '\u{2007}', '\u{202f}'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn ballot_box(text: &str) -> Option<String> {
    if text.contains(['\u{2612}', '\u{2611}', 'x', 'X']) {
        Some("true".to_string())
    } else if text.contains(['\u{2610}', '\u{25a1}']) {
        Some("false".to_string())
    } else {
        None
    }
}

/// Splits `text` after its leading ASCII digits.
fn split_digits(text: &str) -> (&str, &str) {
    let end = text
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(text.len());
    text.split_at_checked(end).unwrap_or((text, ""))
}

/// Splits text that starts with a month name and a day into the month, the
/// day and what follows the day.
///
/// The registry patterns need one or more non-digits after the month name and
/// accept the three-letter abbreviations, so an abbreviation followed by
/// anything but a digit covers `Dec`, `Dec.`, `Sept.` and the full names. The
/// abbreviations are case-sensitive.
fn split_month_day(text: &str) -> Option<(u8, u8, &str)> {
    const MONTHS: [(&str, &str); 12] = [
        ("Jan", "JAN"),
        ("Feb", "FEB"),
        ("Mar", "MAR"),
        ("Apr", "APR"),
        ("May", "MAY"),
        ("Jun", "JUN"),
        ("Jul", "JUL"),
        ("Aug", "AUG"),
        ("Sep", "SEP"),
        ("Oct", "OCT"),
        ("Nov", "NOV"),
        ("Dec", "DEC"),
    ];
    let (month, rest) = (1..).zip(MONTHS).find_map(|(month, (title, upper))| {
        let rest = text
            .strip_prefix(title)
            .or_else(|| text.strip_prefix(upper))?;
        Some((month, rest))
    })?;
    let day_start = rest.find(|ch: char| ch.is_ascii_digit())?;
    let (day, rest) = split_digits(rest.get(day_start..)?);
    if day_start == 0 || day.len() > 2 {
        return None;
    }
    Some((month, day.parse().ok()?, rest))
}

/// Whether the month has that day; without a year, February has 29 days.
fn is_day_of_month(year: Option<u16>, month: u8, day: u8) -> bool {
    let days = match month {
        2 if year.is_none_or(|year| {
            year.is_multiple_of(400) || (year.is_multiple_of(4) && !year.is_multiple_of(100))
        }) =>
        {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day)
}

fn month_day_year(text: &str) -> Option<String> {
    let (month, day, rest) = split_month_day(text)?;
    let digits = rest.trim_start_matches(|ch: char| !ch.is_ascii_digit());
    if digits.len() == rest.len() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let year: u16 = match digits.len() {
        1 | 2 => 2000 + digits.parse::<u16>().ok()?,
        4 => digits.parse().ok()?,
        _ => return None,
    };
    // XML Schema 1.0 has no year zero.
    (year > 0 && is_day_of_month(Some(year), month, day))
        .then(|| format!("{year:04}-{month:02}-{day:02}"))
}

fn month_day(text: &str) -> Option<String> {
    let (month, day, ordinal) = split_month_day(text)?;
    let is_ordinal = ordinal.len() <= 2 && ordinal.bytes().all(|byte| byte.is_ascii_alphabetic());
    (is_ordinal && is_day_of_month(None, month, day)).then(|| format!("--{month:02}-{day:02}"))
}

/// Parses the `[+-]?([0-9]+(\.[0-9]*)?|\.[0-9]+)` input of the SEC numeric
/// durations, which excludes the exponents and names `f64` also parses.
fn decimal(text: &str) -> Option<f64> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if !unsigned
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        return None;
    }
    text.parse().ok().filter(|value: &f64| value.is_finite())
}

/// Average days in a month, as the SEC transformations define it.
const DAYS_PER_MONTH: f64 = 30.4375;

// `xs:duration` allows a fraction only on seconds, so the SEC transformations
// carry the fraction of a year or month into the smaller units and drop what
// is left below one day.
fn duration_years(text: &str) -> Option<String> {
    let value = decimal(text)?;
    let years = value.abs().trunc();
    let months = (value.abs() - years) * 12.0;
    let days = months.fract() * DAYS_PER_MONTH;
    Some(format_duration(
        value < 0.0,
        &[(years, 'Y'), (months.trunc(), 'M'), (days.trunc(), 'D')],
    ))
}

fn duration_months(text: &str) -> Option<String> {
    let value = decimal(text)?;
    let months = value.abs().trunc();
    let days = (value.abs() - months) * DAYS_PER_MONTH;
    Some(format_duration(
        value < 0.0,
        &[(months, 'M'), (days.trunc(), 'D')],
    ))
}

/// Writes the leading component always and the others only when not zero.
/// Hours follow the time designator.
fn format_duration(negative: bool, components: &[(f64, char)]) -> String {
    let is_zero = components.iter().all(|(count, _)| *count == 0.0);
    let mut out = String::from(if negative && !is_zero { "-P" } else { "P" });
    for (index, (count, unit)) in components.iter().enumerate() {
        if index == 0 || *count != 0.0 {
            if *unit == 'H' {
                out.push('T');
            }
            out.push_str(&count.to_string());
            out.push(*unit);
        }
    }
    out
}

fn duration_words(text: &str) -> Option<String> {
    let lowered = text.to_ascii_lowercase();
    let mut parts = lowered.split_whitespace();
    let count = words_to_number(parts.next()?)?;
    let unit = parts.next()?;
    let suffix = if unit.starts_with("year") {
        "Y"
    } else if unit.starts_with("month") {
        "M"
    } else if unit.starts_with("day") {
        "D"
    } else {
        return None;
    };
    Some(format!("P{count}{suffix}"))
}

fn words_to_number(word: &str) -> Option<u32> {
    const WORDS: [(&str, u32); 20] = [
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
        ("twenty", 20),
    ];
    WORDS
        .iter()
        .find(|(name, _)| *name == word)
        .map(|(_, value)| *value)
}

#[cfg(test)]
mod tests {
    use super::{SEC_2015, TR_2020, TransformError, transform_by_name, transform_non_numeric};

    #[test]
    fn unsupported_formats_and_invalid_input_are_distinct() -> anyhow::Result<()> {
        anyhow::ensure!(
            transform_by_name(TR_2020, "date-monthname-day-year-en", "May 1, 2026")
                == Ok("2026-05-01".to_string())
        );
        anyhow::ensure!(
            transform_by_name(TR_2020, "date-monthname-day-year-en", " not a\u{a0}date ")
                == Err(TransformError::InvalidInput {
                    local: "date-monthname-day-year-en".to_string(),
                    input: "not a date".to_string(),
                })
        );
        for (namespace, local) in [
            (SEC_2015, "stateprovnameen"),
            (SEC_2015, "fixed-true"),
            ("urn:foreign", "fixed-true"),
        ] {
            anyhow::ensure!(
                transform_by_name(namespace, local, "x")
                    == Err(TransformError::UnsupportedFormat {
                        namespace: namespace.to_string(),
                        local: local.to_string(),
                    })
            );
        }

        Ok(())
    }

    #[test]
    fn transforms_month_name_dates() {
        assert_eq!(
            transform_non_numeric(
                "September\u{a0}26, 2026",
                Some("ixt:date-monthname-day-year-en")
            ),
            Some("2026-09-26".to_string())
        );
        assert_eq!(
            transform_non_numeric("September\u{a0}26", Some("ixt:date-monthname-day-en")),
            Some("--09-26".to_string())
        );
    }

    #[test]
    fn transforms_checkboxes_and_fixed_values() {
        assert_eq!(
            transform_non_numeric("\u{2612}", Some("ixt-sec:boolballotbox")),
            Some("true".to_string())
        );
        assert_eq!(
            transform_non_numeric("\u{2610}", Some("ixt-sec:boolballotbox")),
            Some("false".to_string())
        );
        assert_eq!(
            transform_non_numeric("\u{2014}", Some("ixt:fixed-true")),
            Some("true".to_string())
        );
        assert_eq!(
            transform_non_numeric("anything", Some("ixt:fixed-false")),
            Some("false".to_string())
        );
    }

    #[test]
    fn transforms_durations() -> anyhow::Result<()> {
        anyhow::ensure!(
            transform_non_numeric("9.70", Some("ixt-sec:duryear")) == Some("P9Y8M12D".to_string())
        );
        anyhow::ensure!(
            transform_non_numeric("12", Some("ixt-sec:durmonth")) == Some("P12M".to_string())
        );
        anyhow::ensure!(
            transform_non_numeric("four years", Some("ixt-sec:durwordsen"))
                == Some("P4Y".to_string())
        );
        Ok(())
    }

    #[test]
    fn leaves_unknown_formats_untransformed() {
        assert_eq!(
            transform_non_numeric("California", Some("ixt-sec:stateprovnameen")),
            None
        );
        assert_eq!(transform_non_numeric("10-K", None), None);
    }

    #[test]
    fn full_dates_require_a_year_and_durations_carry_fractions() -> anyhow::Result<()> {
        let name = "date-monthname-day-year-en";
        for input in ["May 1", "May 1, 0000", "Feb 29, 2025"] {
            anyhow::ensure!(
                transform_by_name(super::TR_2022, name, input).is_err(),
                "{input}"
            );
        }
        anyhow::ensure!(transform_by_name(super::TR_2022, name, "Feb 29, 2024")? == "2024-02-29");
        anyhow::ensure!(transform_by_name(SEC_2015, "duryear", "9.7")? == "P9Y8M12D");
        anyhow::ensure!(transform_by_name(SEC_2015, "durmonth", "1.5")? == "P1M15D");
        Ok(())
    }
}
