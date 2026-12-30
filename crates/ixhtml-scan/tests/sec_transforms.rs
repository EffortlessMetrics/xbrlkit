//! SEC EDGAR 26.1, transform/conf/tests.xml, plus whole-input regressions.
use anyhow::Context;
use xbrlkit_inline::{
    TransformError, parse_inline_document, transform_by_name, transform_non_numeric,
};

const SEC: &str = "http://www.sec.gov/inlineXBRL/transformation/2015-08-31";
const SEC_HTTPS: &str = "https://www.sec.gov/inlineXBRL/transformation/2015-08-31";

const BALLOTS: &[(&str, Option<&str>)] = &[
    ("☐", Some("false")),
    (" \t☑\n", Some("true")),
    ("☒", Some("true")),
    ("☐ Example", None),
    ("☐  label", None),
    ("☒☐", None),
    ("☐ ☑", None),
    ("☑☑", None),
    ("X", None),
    ("x", None),
    ("□", None),
    ("\u{a0}☐", None),
];

const DURATIONS: &[(&str, Option<&str>)] = &[
    ("Four Years", Some("P4Y")),
    ("seven\u{a0}days", Some("P7D")),
    ("twelve-years", Some("P12Y")),
    ("no days", Some("P0D")),
    ("one year and six months", Some("P1Y6M")),
    ("two months one day", Some("P2M1D")),
    ("twelve years, six months and four days", Some("P12Y6M4D")),
    ("three years, 11 months and four days", Some("P3Y11M4D")),
    ("one year no months and four days", Some("P1Y4D")),
    ("one year and twenty-one days", Some("P1Y21D")),
    ("one hundred years", Some("P100Y")),
    ("Thirty Months and Forty Five Days", Some("P30M45D")),
    ("one hundred and thirty-six days", Some("P136D")),
    ("twelve-hundred-four years", Some("P1204Y")),
    ("Nineteen Hundred and Ninety‐Nine Days", Some("P1999D")),
    ("One\u{a0}Hundred\u{2007}and\tEight-Months", Some("P108M")),
    ("no years, Zero Months and zero days", Some("P0D")),
    ("0000 years 0 months 0001 days", Some("P0000Y0M0001D")),
    (
        "9999 years, 2000 months and 9999 days",
        Some("P9999Y2000M9999D"),
    ),
    ("1-year,-and Two Months—three-days", Some("P1Y2M3D")),
    // In EDGAR 26.1 the separator belongs to years/months, even at EOF.
    ("one year-", Some("P1Y")),
    ("one year, ", Some("P1Y")),
    ("one month and ", Some("P1M")),
    ("one month\u{a0}", Some("P1M")),
    ("one day-", None),
    ("two days and ", None),
    ("one hundred-and two years", None),
    ("one hundred And two years", None),
    ("one hundred and years", None),
    ("two years And six months", None),
    ("one year and twenty-ONE days", None),
    ("one year and twenty--one days", None),
    ("one year and twenty -one days", None),
    ("one year and twenty- one days", None),
    ("one year and twenty and one days", None),
    ("one year and twenty ten days", None),
    ("one year and two three days", None),
    ("one year and twenty 1 days", None),
    ("one year and 2 hundred days", None),
    ("one year and one hundred and 2 days", None),
    ("one year and zero hundred days", None),
    ("one year and twenty hundred days", None),
    ("one year and one thousand days", None),
    ("one year and 10000 days", None),
    ("one year and ٠١ days", None),
    ("one year and +3 days", None),
    ("one year and three days later", None),
    ("one hundred months and three years", None),
    ("no years and one year", None),
    (" \u{a0}two years ", None),
    ("one yearly", None),
    ("one year and six months later", None),
    ("two years and", None),
    ("one year,", None),
    ("one year,three days", None),
    ("one day two years", None),
    ("two years three years", None),
    ("seven days\u{a0}", None),
    ("ONE YEAR", None),
];

#[test]
fn sec_formats_consume_the_entire_input() {
    for (local, cases) in [("boolballotbox", BALLOTS), ("durwordsen", DURATIONS)] {
        for &(raw, expected) in cases {
            for ns in [SEC, SEC_HTTPS] {
                let result = transform_by_name(ns, local, raw);
                if let Some(value) = expected {
                    assert_eq!(result.as_deref(), Ok(value), "{raw:?}");
                } else {
                    assert_eq!(
                        result,
                        Err(TransformError::InvalidInput {
                            local: local.to_string(),
                            input: raw.split_whitespace().collect::<Vec<_>>().join(" "),
                        }),
                        "{raw:?}"
                    );
                }
            }
            let format = format!("ixt-sec:{local}");
            assert_eq!(
                transform_non_numeric(raw, Some(&format)).as_deref(),
                expected,
                "{raw:?}"
            );
        }
    }
}

#[test]
fn rejected_sec_facts_keep_the_source_and_warn() -> anyhow::Result<()> {
    for (local, cases) in [("boolballotbox", BALLOTS), ("durwordsen", DURATIONS)] {
        for &(raw, expected) in cases {
            let xml = format!(
                r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:s="{SEC}">
                <ix:nonNumeric name="a" contextRef="c" format="s:{local}">{raw}</ix:nonNumeric>
            </html>"#
            );
            let doc = parse_inline_document(&xml, "member.htm")?;
            assert_eq!(doc.facts.len(), 1);
            let fact = doc.facts.first().context("missing fact")?;
            assert_eq!(fact.raw, raw);
            assert_eq!(
                fact.value,
                expected.unwrap_or_else(|| raw.trim()),
                "{raw:?}"
            );
            let report = doc.to_report();
            assert_eq!(
                report.facts.first().context("missing report fact")?.value,
                fact.value
            );
            assert_eq!(report.findings, doc.findings);
            if expected.is_some() {
                assert!(doc.findings.is_empty(), "{raw:?}");
            } else {
                assert_eq!(doc.findings.len(), 1, "{raw:?}");
                let warning = doc.findings.first().context("missing warning")?;
                assert_eq!(warning.rule_id, "XBRL.INLINE.UNTRANSFORMED_FORMAT");
                assert_eq!(warning.severity, "warning");
                assert!(warning.message.ends_with(&format!(": s:{local}")));
            }
        }
    }
    Ok(())
}

#[test]
fn registry_dashes_work_within_and_between_duration_components() {
    for dash in
        "-\u{058a}\u{05be}\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}\u{2015}\u{fe58}\u{fe63}\u{ff0d}"
            .chars()
    {
        let raw = "one-hundred-twenty-one-years,-and two-months-three-days"
            .replace('-', &dash.to_string());
        assert_eq!(
            transform_by_name(SEC, "durwordsen", &raw).as_deref(),
            Ok("P121Y2M3D"),
            "{raw:?}"
        );
        let raw = format!("one hundred{dash}and two days");
        assert!(
            matches!(
                transform_by_name(SEC, "durwordsen", &raw),
                Err(TransformError::InvalidInput { .. })
            ),
            "{raw:?}"
        );
    }
}

// A continuation can complete or invalidate a count. No prefix of the
// second fact may be reported as a successfully transformed duration.
#[test]
fn continued_durations_use_the_whole_rendered_text() -> anyhow::Result<()> {
    let xml = format!(
        r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:sec="{SEC_HTTPS}">
            <ix:nonNumeric name="a" contextRef="c" format="sec:durwordsen" continuedAt="rest">one year and <b>twenty</b><ix:exclude>label</ix:exclude>-</ix:nonNumeric>
            <ix:continuation id="rest">one days</ix:continuation>
            <ix:nonNumeric name="b" contextRef="c" format="sec:durwordsen" continuedAt="bad"> one hundred years and </ix:nonNumeric>
            <ix:continuation id="bad">twenty&#xA0;2 days </ix:continuation>
        </html>"#
    );
    let doc = parse_inline_document(&xml, "continued.htm")?;
    let [first, second] = doc.facts.as_slice() else {
        anyhow::bail!("expected two facts")
    };
    assert_eq!(first.raw, "one year and twenty-one days");
    assert_eq!(first.value, "P1Y21D");
    assert_eq!(second.raw, " one hundred years and twenty\u{a0}2 days ");
    assert_eq!(second.value, second.raw.trim());
    let report = doc.to_report();
    assert_eq!(report.findings, doc.findings);
    let [valid, rejected] = report.facts.as_slice() else {
        anyhow::bail!("expected two canonical facts")
    };
    assert_eq!(valid.value, first.value);
    assert_eq!(rejected.value, second.value);
    let [warning] = report.findings.as_slice() else {
        anyhow::bail!("expected one warning")
    };
    assert_eq!(warning.rule_id, "XBRL.INLINE.UNTRANSFORMED_FORMAT");
    assert_eq!(warning.severity, "warning");
    assert!(warning.message.ends_with(": sec:durwordsen"));
    Ok(())
}
