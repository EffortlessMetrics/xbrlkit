//! Non-numeric Inline XBRL value transformations.
//!
//! XBRL 2.1 stores non-numeric facts as their lexical XML Schema value, but
//! Inline XBRL facts are written the way a human reads them and carry a
//! `format` that says how to recover that value. `dei:DocumentPeriodEndDate`
//! is the clearest example: the document says "September 26, 2026" and the
//! fact is `2026-09-26`.
//!
//! SEC exchange, state/province and filer names use the versioned SEC
//! tables. Other registries and unknown formats remain unsupported.

mod sec;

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
/// matched by registry. For compatibility xbrlkit also accepts HTTPS for the
/// SEC 2015 namespace. The SEC plugin itself registers only the HTTP URI.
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
    let invalid = |input| TransformError::InvalidInput {
        local: local.to_string(),
        input,
    };
    let normalized = |parse: fn(&str) -> Option<String>| {
        let text = normalize_space(raw);
        parse(&text).ok_or_else(|| invalid(text))
    };
    // These SEC patterns need the original separators. Build the normalized
    // error payload only on rejection.
    let original =
        |parse: fn(&str) -> Option<String>| parse(raw).ok_or_else(|| invalid(normalize_space(raw)));
    match (namespace, local) {
        (TR_2020 | TR_2022, "fixed-true") => Ok("true".to_string()),
        (TR_2020 | TR_2022, "fixed-false") => Ok("false".to_string()),
        (TR_2020 | TR_2022, "fixed-zero") => Ok("0".to_string()),
        (TR_2020 | TR_2022, "date-monthname-day-year-en") => normalized(month_day_year),
        (TR_2020 | TR_2022, "date-monthname-day-en") => normalized(month_day),
        (SEC_2015 | SEC_2015_HTTPS, "boolballotbox") => original(ballot_box),
        (SEC_2015 | SEC_2015_HTTPS, "duryear") => normalized(duration_years),
        (SEC_2015 | SEC_2015_HTTPS, "durmonth") => normalized(duration_months),
        (SEC_2015 | SEC_2015_HTTPS, "durwordsen") => original(duration_words),
        (SEC_2015 | SEC_2015_HTTPS, "durweek") => original(sec::weeks),
        (SEC_2015 | SEC_2015_HTTPS, "stateprovnameen") => original(sec::state_province),
        (SEC_2015 | SEC_2015_HTTPS, "exchnameen") => original(sec::exchange),
        (SEC_2015 | SEC_2015_HTTPS, "entityfilercategoryen") => original(sec::filer_category),
        _ => Err(TransformError::UnsupportedFormat {
            namespace: namespace.to_string(),
            local: local.to_string(),
        }),
    }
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
    let mut words = raw.split_whitespace();
    let Some(first) = words.next() else {
        return String::new();
    };
    // InvalidInput owns the normalized text. Size it without a temporary
    // copy of the input or a vector of every word in a malformed fact.
    let len = words
        .clone()
        .fold(first.len(), |n, word| n + 1 + word.len());
    let mut text = String::with_capacity(len);
    text.push_str(first);
    for word in words {
        text.push(' ');
        text.push_str(word);
    }
    text
}

// The SEC patterns allow XML whitespace at the edges, not arbitrary
// Unicode whitespace. Match against the original input.
fn trim_xml(text: &str) -> &str {
    text.trim_matches([' ', '\t', '\n', '\r'])
}

fn ballot_box(raw: &str) -> Option<String> {
    match trim_xml(raw) {
        "☐" => Some("false".to_string()),
        "☑" | "☒" => Some("true".to_string()),
        _ => None,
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

// EDGAR 26.1 durwordsen allows an initial capital on each word except "and".
// Leave the separator in the tail, as its meaning depends on the preceding word.
fn duration_token(text: &str) -> Option<(&str, &str)> {
    let end = text
        .find(|ch: char| !ch.is_ascii_alphanumeric())
        .unwrap_or(text.len());
    let (word, tail) = text.split_at_checked(end)?;
    if word.is_empty() || word.bytes().skip(1).any(|b| b.is_ascii_uppercase()) {
        return None;
    }
    Some((word, tail))
}

fn duration_separator(text: &str) -> Option<&str> {
    const DASHES: &str =
        "-\u{058a}\u{05be}\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}\u{2015}\u{fe58}\u{fe63}\u{ff0d}";
    text.strip_prefix(|ch: char| DASHES.contains(ch))
        .or_else(|| text.strip_prefix(char::is_whitespace).map(str::trim_start))
}

fn skip_and(text: &str) -> &str {
    text.strip_prefix("and")
        .and_then(|tail| tail.strip_prefix(char::is_whitespace))
        .map_or(text, str::trim_start)
}

// One through nineteen, or a multiple of ten optionally followed by one
// through nine. Require the separator before the next word or unit.
fn under_hundred(text: &str) -> Option<(u16, &str)> {
    let (word, tail) = duration_token(text)?;
    let value = words_to_number(word)?;
    let rest = duration_separator(tail)?;
    if value >= 20
        && let Some((next, tail)) = duration_token(rest)
        && let Some(ones @ 1..=9) = words_to_number(next)
    {
        return Some((value + ones, duration_separator(tail)?));
    }
    Some((value, rest))
}

fn duration_count<'a>(text: &'a str, out: &mut String) -> Option<&'a str> {
    use std::fmt::Write;

    let (word, tail) = duration_token(text)?;
    if word.eq_ignore_ascii_case("zero") || word.eq_ignore_ascii_case("no") {
        return duration_separator(tail);
    }
    // Unlike zero words, digit strings keep the unit and any leading zeros.
    if word.len() <= 4 && word.bytes().all(|b| b.is_ascii_digit()) {
        out.push_str(word);
        return duration_separator(tail);
    }

    // Only one through nineteen can multiply "hundred", so the largest
    // spelled count is 19 * 100 + 99.
    let (mut value, mut rest) = under_hundred(text)?;
    if value < 20
        && let Some((next, tail)) = duration_token(rest)
        && next.eq_ignore_ascii_case("hundred")
    {
        value *= 100;
        rest = duration_separator(tail)?;
        // EDGAR's text2num preprocessing removes "and" only between spaces.
        // "hundred-three" works, but "hundred-and three" does not.
        let remainder = if tail.starts_with(char::is_whitespace) {
            skip_and(rest)
        } else {
            rest
        };
        // With no low part, leave rest intact. A dangling "and" then
        // fails the required unit match.
        if let Some((low, tail)) = under_hundred(remainder) {
            value += low;
            rest = tail;
        }
    }
    write!(out, "{value}").ok()?;
    Some(rest)
}

fn duration_words(raw: &str) -> Option<String> {
    let mut text = raw.trim_start_matches([' ', '\t', '\n', '\r']);
    let mut units = [("year", 'Y'), ("month", 'M'), ("day", 'D')].into_iter();
    // P plus at most three four-digit counts and their designators.
    let mut out = String::with_capacity(16);
    out.push('P');
    loop {
        let before = out.len();
        let rest = duration_count(text, &mut out)?;
        let (unit, tail) = duration_token(rest)?;
        let unit = unit.strip_suffix('s').unwrap_or(unit);
        // Advancing the iterator enforces order even for omitted zero words.
        let (_, suffix) = units.find(|(name, _)| unit.eq_ignore_ascii_case(name))?;
        if out.len() > before {
            out.push(suffix);
        }

        // Years and months can consume a separator and optional "and" even
        // when no smaller unit follows. Days allow only XML edge whitespace.
        if suffix == 'D' {
            if !trim_xml(tail).is_empty() {
                return None;
            }
            break;
        }
        if tail.is_empty() {
            break;
        }
        let after_comma = tail.strip_prefix(',').unwrap_or(tail);
        text = skip_and(duration_separator(after_comma)?);
        if trim_xml(text).is_empty() {
            break;
        }
    }
    if out == "P" {
        out.push_str("0D");
    }
    Some(out)
}

fn words_to_number(word: &str) -> Option<u16> {
    const WORDS: [(&str, u16); 27] = [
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
        ("thirty", 30),
        ("forty", 40),
        ("fifty", 50),
        ("sixty", 60),
        ("seventy", 70),
        ("eighty", 80),
        ("ninety", 90),
    ];
    WORDS
        .iter()
        .find(|(name, _)| word.eq_ignore_ascii_case(name))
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
            (SEC_2015, "edgarprovcountryen"),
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
            transform_non_numeric("California", Some("ixt-sec:edgarprovcountryen")),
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
