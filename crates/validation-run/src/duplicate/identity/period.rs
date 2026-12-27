//! Keys for the time interval, independent of the XML date spelling.
//! XBRL 2.1 §4.7.2 and xBRL-XML §3.2 distinguish start from end dates.

use xbrlkit_contexts::Period;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PeriodKey<'a> {
    Forever,
    Instant(Time<'a>),
    Duration(Time<'a>, Time<'a>),
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Time<'a> {
    // An absent timezone must not be treated as UTC.
    zoned: bool,
    seconds: i64,
    // Preserve arbitrary fractional precision, excluding redundant zeroes.
    fraction: &'a str,
}

pub(super) fn key(period: &Period) -> Option<PeriodKey<'_>> {
    Some(match period {
        Period::Forever => PeriodKey::Forever,
        Period::Instant(end) => PeriodKey::Instant(time(end, true)?),
        Period::Duration { start, end } => {
            PeriodKey::Duration(time(start, false)?, time(end, true)?)
        }
    })
}

fn digits(text: &str, width: usize) -> Option<i64> {
    (text.len() == width && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok())?
}

// Gregorian days from 0001-01-01. Leave out-of-range or unsupported
// declarations distinct by ID instead of guessing at their meaning.
fn day(date: &str) -> Option<i64> {
    let (y, rest) = date.split_once('-')?;
    let (m, d) = rest.split_once('-')?;
    let year = digits(y, 4)?;
    let month = usize::try_from(digits(m, 2)?).ok()?.checked_sub(1)?;
    let day = digits(d, 2)?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let months = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if year == 0 || !(1..=*months.get(month)?).contains(&day) {
        return None;
    }
    let y = year - 1;
    Some(365 * y + y / 4 - y / 100 + y / 400 + months[..month].iter().sum::<i64>() + day - 1)
}

fn time(text: &str, end: bool) -> Option<Time<'_>> {
    let (date, rest) = text.trim().split_at_checked(10)?;
    let mut seconds = day(date)? * 86_400;
    let (clock, zone) = rest.split_at(rest.find(['Z', '+', '-']).unwrap_or(rest.len()));
    let mut fraction = "";
    if clock.is_empty() {
        if end {
            seconds += 86_400;
        }
    } else {
        let (hh, rest) = clock.strip_prefix('T')?.split_once(':')?;
        let (mm, ss) = rest.split_once(':')?;
        let ss = if let Some((integer, frac)) = ss.split_once('.') {
            if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            fraction = frac.trim_end_matches('0');
            integer
        } else {
            ss
        };
        let (h, m, s) = (digits(hh, 2)?, digits(mm, 2)?, digits(ss, 2)?);
        if h > 24 || m > 59 || s > 59 || (h == 24 && (m != 0 || s != 0 || !fraction.is_empty())) {
            return None;
        }
        seconds += h * 3600 + m * 60 + s;
    }
    if !matches!(zone, "" | "Z") {
        let (sign, offset) = match zone.as_bytes().first()? {
            b'+' => (1, zone.get(1..)?),
            b'-' => (-1, zone.get(1..)?),
            _ => return None,
        };
        let (hh, mm) = offset.split_once(':')?;
        let (h, m) = (digits(hh, 2)?, digits(mm, 2)?);
        if h > 14 || m > 59 || (h == 14 && m != 0) {
            return None;
        }
        seconds -= sign * (h * 3600 + m * 60);
    }
    Some(Time {
        zoned: !zone.is_empty(),
        seconds,
        fraction,
    })
}

#[cfg(test)]
mod tests {
    use super::time;

    #[test]
    fn start_end_fraction_and_zone_are_all_significant() {
        for (a, end, b) in [
            ("2025-12-31", true, "2026-01-01T00:00:00"),
            ("2025-12-31", false, "2025-12-31T00:00:00"),
            ("2000-02-29", true, "2000-03-01T00:00:00"),
            ("1900-02-28Z", true, "1900-03-01T01:30:00+01:30"),
            ("2024-02-28T24:00:00", false, "2024-02-29T00:00:00.0"),
            (
                "2025-11-01T12:01:23.1200Z",
                false,
                "2025-11-01T10:31:23.12-01:30",
            ),
        ] {
            let actual = time(a, end).expect("valid date");
            assert!(
                actual == time(b, false).expect("valid datetime"),
                "{a} and {b}"
            );
        }
        let instant = time("2026-01-01T00:00:00Z", true).unwrap();
        for other in [
            "2026-01-01T00:00:00",
            "2026-01-01T00:00:00.00000000001Z",
            "2026-01-01T00:00:00+00:01",
        ] {
            assert!(Some(&instant) != time(other, true).as_ref());
        }
    }

    #[test]
    fn unsupported_periods_do_not_share_an_invalid_key() {
        for value in [
            "",
            "1900-02-29",
            "2025-13-10",
            "2025-00-01",
            "2023-01-00",
            "2024-12-31T24:00:00.1Z",
            "2024-01-01Zjunk",
            "2025-12-31Z01:00",
            "2025-12-31T00:00:00Z01:00",
            "2024-01-01T02:60:00",
            "2024-01-01T00:00:00+14:01",
            "2024-01-01T00:00:00.",
            "2024-01-0\u{a0}",
            "0000-01-01",
        ] {
            assert!(time(value, true).is_none(), "{value}");
        }
    }
}
