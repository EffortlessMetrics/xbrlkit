//! Typed dimension value validation.

use super::findings;
use std::num::{IntErrorKind, ParseIntError};
use std::ops::RangeInclusive;
use xbrlkit_contexts::DimensionMember;
use xbrlkit_report_types::ValidationFinding;
use xbrlkit_taxonomy_types::Dimension;

/// Validate a typed dimension value against its declared `value_type`.
pub(super) fn validate_typed_dimension_value(
    dim_member: &DimensionMember,
    dimension: &Dimension,
) -> Result<(), ValidationFinding> {
    let value = dim_member
        .typed_value
        .as_deref()
        .unwrap_or(&dim_member.member);

    // Get the value_type from the typed dimension
    let value_type = match dimension {
        Dimension::Typed { value_type, .. } => value_type.as_str(),
        Dimension::Explicit { .. } => return Ok(()), // Should not happen since we checked is_typed()
    };

    // Check for empty value
    if value.trim().is_empty() {
        return Err(ValidationFinding::new(
            "XBRL.DIMENSION.EMPTY_TYPED_VALUE",
            "error",
            format!("Typed dimension {} has empty value", dim_member.dimension),
        )
        .with_member(&dim_member.dimension)
        .with_subject(value));
    }

    let value = value.trim();
    let is_valid = match value_type {
        // anyURI needs URI-reference checks after XLink escaping. Leave it
        // on the unsupported path until both steps are implemented.
        "xs:string" | "xs:normalizedString" | "xs:token" => true,
        "xs:decimal" => is_decimal(value),
        "xs:date" => is_date(value),
        "xs:dateTime" => is_datetime(value),
        "xs:boolean" => matches!(
            value.to_ascii_lowercase().as_str(),
            "true" | "false" | "1" | "0"
        ),
        _ => match integer_range(value_type) {
            Some(range) => parse_integer(value).is_some_and(|integer| range.contains(&integer)),
            None => return Err(findings::typed_value_not_checked(dim_member, value_type)),
        },
    };
    if is_valid {
        return Ok(());
    }
    Err(ValidationFinding::new(
        "XBRL.DIMENSION.INVALID_TYPED_VALUE",
        "error",
        format!(
            "Value '{value}' is not a valid {value_type} for dimension {}",
            dim_member.dimension
        ),
    )
    .with_member(&dim_member.dimension)
    .with_subject(value))
}

/// Optional sign and digits with an optional point, such as `5.` or `-.5`.
fn is_decimal(value: &str) -> bool {
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    !(whole.is_empty() && fraction.is_empty()) && is_digits(whole) && is_digits(fraction)
}

fn is_digits(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The values of `xs:integer` and the types derived from it; `None` for other
/// types.
fn integer_range(value_type: &str) -> Option<RangeInclusive<i128>> {
    Some(match value_type {
        "xs:integer" => i128::MIN..=i128::MAX,
        "xs:nonNegativeInteger" => 0..=i128::MAX,
        "xs:positiveInteger" => 1..=i128::MAX,
        "xs:nonPositiveInteger" => i128::MIN..=0,
        "xs:negativeInteger" => i128::MIN..=-1,
        "xs:long" => i64::MIN.into()..=i64::MAX.into(),
        "xs:int" => i32::MIN.into()..=i32::MAX.into(),
        "xs:short" => i16::MIN.into()..=i16::MAX.into(),
        "xs:byte" => i8::MIN.into()..=i8::MAX.into(),
        "xs:unsignedLong" => 0..=u64::MAX.into(),
        "xs:unsignedInt" => 0..=u32::MAX.into(),
        "xs:unsignedShort" => 0..=u16::MAX.into(),
        "xs:unsignedByte" => 0..=u8::MAX.into(),
        _ => return None,
    })
}

/// Parses an integer of any length. One beyond `i128` becomes the nearest bound,
/// which [`integer_range`] places correctly for every type.
fn parse_integer(value: &str) -> Option<i128> {
    // Integer parsing can stop at overflow before reaching an invalid suffix.
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    if digits.is_empty() || !is_digits(digits) {
        return None;
    }
    value.parse().map_or_else(
        |error: ParseIntError| match error.kind() {
            IntErrorKind::PosOverflow => Some(i128::MAX),
            IntErrorKind::NegOverflow => Some(i128::MIN),
            _ => None,
        },
        Some,
    )
}

/// An `xs:date`: a calendar day with an optional timezone.
fn is_date(value: &str) -> bool {
    is_calendar_day(without_timezone(value))
}

/// An `xs:dateTime`: a calendar day, `T` and a time with an optional timezone.
fn is_datetime(value: &str) -> bool {
    value
        .split_once('T')
        .is_some_and(|(day, time)| is_calendar_day(day) && is_time(without_timezone(time)))
}

/// Removes a valid timezone (`Z` or `+hh:mm`, at most 14:00); an invalid one
/// stays and makes the rest invalid.
fn without_timezone(value: &str) -> &str {
    if let Some(rest) = value.strip_suffix('Z') {
        return rest;
    }
    let Some((rest, zone)) = value
        .len()
        .checked_sub(6)
        .and_then(|start| value.split_at_checked(start))
    else {
        return value;
    };
    let is_zone = zone.strip_prefix(['+', '-']).is_some_and(|offset| {
        offset.split_once(':').is_some_and(|(hours, minutes)| {
            match (two_digits(hours), two_digits(minutes)) {
                (Some(hours), Some(minutes)) => {
                    minutes < 60 && (hours < 14 || (hours == 14 && minutes == 0))
                }
                _ => false,
            }
        })
    });
    if is_zone { rest } else { value }
}

fn two_digits(text: &str) -> Option<u32> {
    (text.len() == 2 && is_digits(text))
        .then(|| text.parse().ok())
        .flatten()
}

/// `hh:mm:ss` with an optional fraction; `24:00:00` is the end of the day.
fn is_time(time: &str) -> bool {
    let (whole, fraction) = match time.split_once('.') {
        Some((_, "")) => return false,
        Some(parts) => parts,
        None => (time, ""),
    };
    let parts: Vec<_> = whole.split(':').map(two_digits).collect();
    let &[Some(hours), Some(minutes), Some(seconds)] = parts.as_slice() else {
        return false;
    };
    let is_midnight = minutes == 0 && seconds == 0 && fraction.bytes().all(|byte| byte == b'0');
    is_digits(fraction)
        && minutes < 60
        && seconds < 60
        && (hours < 24 || (hours == 24 && is_midnight))
}

/// Whether `day` is `YYYY-MM-DD`, with four or more year digits and an optional
/// minus sign, and names a real calendar day.
fn is_calendar_day(day: &str) -> bool {
    let mut parts = day.strip_prefix('-').unwrap_or(day).splitn(3, '-');
    let (Some(year), Some(month), Some(day)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if year.len() < 4
        || year == "0000"
        || !is_digits(year)
        || (year.len() > 4 && year.starts_with('0'))
    {
        return false;
    }
    // Leap years repeat every 400 years, so the last four digits decide.
    let Some(year) = year
        .get(year.len().saturating_sub(4)..)
        .and_then(|digits| digits.parse().ok())
    else {
        return false;
    };
    match (two_digits(month), two_digits(day)) {
        (Some(month), Some(day)) => (1..=days_in_month(year, month)).contains(&day),
        _ => false,
    }
}

/// Days in the given month for a proleptic Gregorian year, or 0 for a month
/// outside 1..=12.
fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Gregorian leap-year rule: divisible by 4, but not 100 unless also by 400.
fn is_leap_year(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}
