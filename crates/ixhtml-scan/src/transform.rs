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
        (SEC_2015 | SEC_2015_HTTPS, "duryear") => duration(&text, "Y"),
        (SEC_2015 | SEC_2015_HTTPS, "durmonth") => duration(&text, "M"),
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

fn month_number(name: &str) -> Option<u8> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let lowered = name.to_ascii_lowercase();
    let lowered = lowered.trim_end_matches('.');
    MONTHS
        .iter()
        .position(|month| *month == lowered)
        .map(|index| u8::try_from(index).unwrap_or(0) + 1)
}

fn month_day_year(text: &str) -> Option<String> {
    let (month, day, year) = split_month_day(text)?;
    Some(format!("{year}-{month:02}-{day:02}"))
}

fn month_day(text: &str) -> Option<String> {
    let (month, day, _) = split_month_day(text)?;
    Some(format!("--{month:02}-{day:02}"))
}

/// Parses `Month D` or `Month D, YYYY`.
fn split_month_day(text: &str) -> Option<(u8, u8, i32)> {
    let cleaned = text.replace(',', " ");
    let mut parts = cleaned.split_whitespace();
    let month = month_number(parts.next()?)?;
    let day = parts.next()?.parse::<u8>().ok()?;
    let year = match parts.next() {
        Some(value) => value.parse::<i32>().ok()?,
        None => 0,
    };
    if !(1..=31).contains(&day) {
        return None;
    }
    Some((month, day, year))
}

fn duration(text: &str, unit: &str) -> Option<String> {
    let value = text.trim();
    let parsed = value.parse::<f64>().ok()?;
    if !parsed.is_finite() || parsed <= 0.0 {
        return None;
    }
    Some(format!("P{}{unit}", trim_decimal(value)))
}

fn trim_decimal(value: &str) -> String {
    let value = value.trim();
    if let Some((whole, fraction)) = value.split_once('.') {
        let fraction = fraction.trim_end_matches('0');
        if fraction.is_empty() {
            return whole.to_string();
        }
        return format!("{whole}.{fraction}");
    }
    value.to_string()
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
    fn transforms_durations() {
        assert_eq!(
            transform_non_numeric("9.70", Some("ixt-sec:duryear")),
            Some("P9.7Y".to_string())
        );
        assert_eq!(
            transform_non_numeric("12", Some("ixt-sec:durmonth")),
            Some("P12M".to_string())
        );
        assert_eq!(
            transform_non_numeric("four years", Some("ixt-sec:durwordsen")),
            Some("P4Y".to_string())
        );
    }

    #[test]
    fn leaves_unknown_formats_untransformed() {
        assert_eq!(
            transform_non_numeric("California", Some("ixt-sec:stateprovnameen")),
            None
        );
        assert_eq!(transform_non_numeric("10-K", None), None);
    }
}
