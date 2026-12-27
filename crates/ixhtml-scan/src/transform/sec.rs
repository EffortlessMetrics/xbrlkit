//! SEC 2015 transformations shared by EDGAR 26.1 and 26.3.
//! Source: Arelle/EDGAR transform/__init__.py, Git blob
//! 6c686a832c472b61773b5c167aa8566d036ab30d (SEC staff).
use super::{decimal, trim_xml};

mod word;

/// Match the plugin's binary64 conversion, including the multiplication
/// before truncation. Fixed precision prints the entire represented integer
/// even above 2^53. Casting to an integer would saturate large results.
pub(super) fn weeks(raw: &str) -> Option<String> {
    let n = decimal(trim_xml(raw))?;
    let days = (n.abs() * 7.0).trunc();
    if !days.is_finite() {
        return None;
    }
    let sign = if n < 0.0 && days != 0.0 { "-" } else { "" };
    Some(format!("{sign}P{days:.0}D"))
}

// The outside of a label accepts only XML whitespace. Positions between
// words accept any nonempty run of Unicode whitespace.
fn label(raw: &str) -> Option<&str> {
    let text = trim_xml(raw);
    (!text.is_empty() && text.trim() == text).then_some(text)
}

fn matches_word(value: &str, expected: &str) -> bool {
    match expected {
        "U.S." => value == expected,
        "BOX" | "BYX" | "BZX" | "C2" | "EDGA" | "EDGX" | "NASDAQ" | "BX" | "GEMX" | "ISE"
        | "MRX" | "PHLX" | "NYSE" => value.eq_ignore_ascii_case(expected),
        // Only the initial letter varies, even in MIAX and PEARL.
        _ => match (
            value.as_bytes().split_first(),
            expected.as_bytes().split_first(),
        ) {
            (Some((a, rest)), Some((b, tail))) => a.eq_ignore_ascii_case(b) && rest == tail,
            _ => false,
        },
    }
}

fn matches_name(value: &str, spelling: &str) -> bool {
    let mut words = value.split_whitespace();
    spelling
        .split_ascii_whitespace()
        .all(|part| words.next().is_some_and(|word| matches_word(word, part)))
        && words.next().is_none()
}

pub(super) fn state_province(raw: &str) -> Option<String> {
    let text = label(raw)?;
    STATES
        .iter()
        .find_map(|&(name, code)| matches_name(text, name).then(|| code.to_owned()))
}

// Samoa, Newfoundland and the two Quebec spellings have explicit
// alternatives in this registry. The separate country registry has its
// own codes and a different grammar for province names.
const STATES: &[(&str, &str)] = &[
    ("Alabama", "AL"),
    ("Alaska", "AK"),
    ("Arizona", "AZ"),
    ("Arkansas", "AR"),
    ("California", "CA"),
    ("Colorado", "CO"),
    ("Connecticut", "CT"),
    ("Delaware", "DE"),
    ("Florida", "FL"),
    ("Georgia", "GA"),
    ("Hawaii", "HI"),
    ("Idaho", "ID"),
    ("Illinois", "IL"),
    ("Indiana", "IN"),
    ("Iowa", "IA"),
    ("Kansas", "KS"),
    ("Kentucky", "KY"),
    ("Louisiana", "LA"),
    ("Maine", "ME"),
    ("Maryland", "MD"),
    ("Massachusetts", "MA"),
    ("Michigan", "MI"),
    ("Minnesota", "MN"),
    ("Mississippi", "MS"),
    ("Missouri", "MO"),
    ("Montana", "MT"),
    ("Nebraska", "NE"),
    ("Nevada", "NV"),
    ("New Hampshire", "NH"),
    ("New Jersey", "NJ"),
    ("New Mexico", "NM"),
    ("New York", "NY"),
    ("North Carolina", "NC"),
    ("North Dakota", "ND"),
    ("Ohio", "OH"),
    ("Oklahoma", "OK"),
    ("Oregon", "OR"),
    ("Pennsylvania", "PA"),
    ("Rhode Island", "RI"),
    ("South Carolina", "SC"),
    ("South Dakota", "SD"),
    ("Tennessee", "TN"),
    ("Texas", "TX"),
    ("Utah", "UT"),
    ("Vermont", "VT"),
    ("Virginia", "VA"),
    ("Washington", "WA"),
    ("West Virginia", "WV"),
    ("Wisconsin", "WI"),
    ("Wyoming", "WY"),
    ("District of Columbia", "DC"),
    ("Samoa", "AS"),
    ("American Samoa", "AS"),
    ("Guam", "GU"),
    ("Northern Mariana Islands", "MP"),
    ("Puerto Rico", "PR"),
    ("United States Minor Outlying Islands", "UM"),
    ("Virgin Islands, U.S.", "VI"),
    ("Alberta", "AB"),
    ("British Columbia", "BC"),
    ("Manitoba", "MB"),
    ("New Brunswick", "NB"),
    ("Newfoundland", "NL"),
    ("Newfoundland and Labrador", "NL"),
    ("Nova Scotia", "NS"),
    ("Northwest Territories", "NT"),
    ("Nunavut", "NU"),
    ("Ontario", "ON"),
    ("Prince Edward Island", "PE"),
    ("Quebec", "QC"),
    ("Québec", "QC"),
    ("Saskatchewan", "SK"),
    ("Yukon", "YT"),
];

#[derive(PartialEq, Eq, Clone, Copy)]
enum Suffix {
    Bare,
    Llc,
    Inc,
}

const EXCHANGES: &[(&str, Suffix, &str)] = &[
    ("BOX Exchange", Suffix::Llc, "BOX"),
    ("Cboe BYX Exchange", Suffix::Inc, "CboeBYX"),
    ("Cboe BZX Exchange", Suffix::Inc, "CboeBZX"),
    ("Cboe C2 Exchange", Suffix::Inc, "C2"),
    ("Cboe EDGA Exchange", Suffix::Inc, "CboeEDGA"),
    ("Cboe EDGX Exchange", Suffix::Inc, "CboeEDGX"),
    ("Cboe Exchange", Suffix::Inc, "CBOE"),
    ("Chicago Stock Exchange", Suffix::Inc, "CHX"),
    ("Investors Exchange", Suffix::Llc, "IEX"),
    (
        "Miami International Securities Exchange",
        Suffix::Llc,
        "MIAX",
    ),
    ("MIAX PEARL", Suffix::Llc, "PEARL"),
    ("NASDAQ BX", Suffix::Inc, "BX"),
    ("NASDAQ GEMX", Suffix::Llc, "GEMX"),
    ("NASDAQ ISE", Suffix::Llc, "ISE"),
    ("NASDAQ MRX", Suffix::Llc, "MRX"),
    ("NASDAQ PHLX", Suffix::Llc, "Phlx"),
    ("NYSE", Suffix::Bare, "NYSE"),
    ("New York Stock Exchange", Suffix::Llc, "NYSE"),
    ("NYSE American", Suffix::Llc, "NYSEAMER"),
    ("NYSE Arca", Suffix::Inc, "NYSEArca"),
    ("NYSE National", Suffix::Inc, "NYSENAT"),
    ("NASDAQ", Suffix::Bare, "NASDAQ"),
    ("NASDAQ Stock Market", Suffix::Llc, "NASDAQ"),
    ("NASDAQ Global Market", Suffix::Llc, "NASDAQ"),
    ("NASDAQ Global Select Market", Suffix::Llc, "NASDAQ"),
];

fn company(text: &str) -> (&str, Suffix) {
    let Some((head, tail)) = text.rsplit_once(char::is_whitespace) else {
        return (text, Suffix::Bare);
    };
    let suffix = match tail {
        "Inc" | "inc" | "Inc." | "inc." => Suffix::Inc,
        other if other.eq_ignore_ascii_case("LLC") => Suffix::Llc,
        _ => return (text, Suffix::Bare),
    };
    let name = head.trim_end();
    (name.strip_suffix(',').unwrap_or(name), suffix)
}

pub(super) fn exchange(raw: &str) -> Option<String> {
    let text = label(raw)?;
    let (name, article) = match text.split_once(char::is_whitespace) {
        Some(("The" | "the", rest)) => (rest.trim_start(), true),
        _ => (text, false),
    };
    let (name, suffix) = company(name);
    // A comma must follow the exchange name immediately.
    if name.ends_with(char::is_whitespace) {
        return None;
    }
    EXCHANGES.iter().find_map(|&(spelling, allowed, code)| {
        ((suffix == Suffix::Bare || suffix == allowed)
            && !(article && code == "Phlx")
            && matches_name(name, spelling))
        .then(|| code.to_owned())
    })
}

pub(super) fn filer_category(raw: &str) -> Option<String> {
    let (start, last) = label(raw)?.rsplit_once(char::is_whitespace)?;
    if !matches!(last, "filer" | "Filer") {
        return None;
    }
    let before = start.trim_end();
    let prefix = before
        .strip_suffix("accelerated")
        .or_else(|| before.strip_suffix("Accelerated"))?;
    if prefix.is_empty() {
        return Some("Accelerated Filer".to_owned());
    }
    if prefix.ends_with(char::is_whitespace) && matches!(prefix.trim_end(), "Large" | "large") {
        return Some("Large Accelerated Filer".to_owned());
    }
    let separator = prefix
        .strip_prefix("Non")
        .or_else(|| prefix.strip_prefix("non"))?;
    (!separator.is_empty() && !separator.chars().any(word::is_word))
        .then(|| "Non-accelerated Filer".to_owned())
}
