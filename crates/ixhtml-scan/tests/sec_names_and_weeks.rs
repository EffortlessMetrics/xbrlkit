//! Scenarios for the EDGAR 26.1 and 26.3 SEC transform registries.
//! The HTTPS namespace is also recognized by xbrlkit.
use xbrlkit_inline::{
    TransformError, parse_inline_document, transform_by_name, transform_non_numeric,
};

const SEC: &str = "http://www.sec.gov/inlineXBRL/transformation/2015-08-31";
const ALIAS: &str = "https://www.sec.gov/inlineXBRL/transformation/2015-08-31";

fn cases(local: &str, valid: &[(&str, &str)], invalid: &[&str]) {
    let qname = format!("ixt-sec:{local}");
    for &(raw, expected) in valid {
        for ns in [SEC, ALIAS] {
            assert_eq!(
                transform_by_name(ns, local, raw).as_deref(),
                Ok(expected),
                "{raw:?}"
            );
        }
        assert_eq!(
            transform_non_numeric(raw, Some(&qname)).as_deref(),
            Some(expected)
        );
    }
    for &raw in invalid {
        for ns in [SEC, ALIAS] {
            assert_eq!(
                transform_by_name(ns, local, raw),
                Err(TransformError::InvalidInput {
                    local: local.to_owned(),
                    input: raw.split_whitespace().collect::<Vec<_>>().join(" "),
                }),
                "{raw:?}"
            );
        }
        assert_eq!(transform_non_numeric(raw, Some(&qname)), None);
    }
    for ns in [
        "urn:foreign",
        "http://www.xbrl.org/inlineXBRL/transformation/2022-02-16",
    ] {
        assert!(matches!(
            transform_by_name(ns, local, "52"),
            Err(TransformError::UnsupportedFormat { .. })
        ));
    }
}

#[test]
fn state_province_and_territory_names_have_registry_specific_spelling() {
    cases(
        "stateprovnameen",
        &[
            (" California\r", "CA"),
            ("new\u{a0}York", "NY"),
            ("Quebec", "QC"),
            ("québec", "QC"),
            ("Samoa", "AS"),
            ("american Samoa", "AS"),
            ("Newfoundland", "NL"),
            ("Newfoundland And Labrador", "NL"),
            ("Virgin Islands, U.S.", "VI"),
            ("United States Minor Outlying Islands", "UM"),
            ("District Of Columbia", "DC"),
        ],
        &[
            "CALIFORNIA",
            "Ontario Canada",
            "Ontario, Canada",
            "CA",
            "QUÉBEC",
            "Virgin Islands, US",
            "Virgin Islands, u.s.",
            "U.S. Virgin Islands",
            "\u{a0}Alaska",
            "New York\u{202f}",
            "Que\u{301}bec",
        ],
    );
}

#[test]
fn exchanges_require_a_complete_market_name_and_its_own_suffix() {
    cases(
        "exchnameen",
        &[
            ("NASDAQ BX", "BX"),
            ("the nASDaQ bx, Inc.", "BX"),
            ("NYSE Arca", "NYSEArca"),
            ("NYSE American LLC", "NYSEAMER"),
            ("NYse National Inc", "NYSENAT"),
            ("NYSE", "NYSE"),
            ("The New York Stock Exchange LLC", "NYSE"),
            ("NASDAQ", "NASDAQ"),
            ("The Nasdaq Global\u{2007}Select Market, llC", "NASDAQ"),
            ("the Cboe EDGx exchange, inc.", "CboeEDGX"),
            ("NASDAQ PHLX, LLC", "Phlx"),
            ("mIAX pEARL, LLC", "PEARL"),
            ("Box exchange", "BOX"),
        ],
        &[
            "NYSE American Extra",
            "NASDAQ BX LLC",
            "The NASDAQ PHLX",
            "NYSE LLC",
            "NASDAQ, LLC",
            "The Nasdaq Global Select",
            "CBOE Exchange",
            "MIAX Pearl",
            "BOX Exchange , LLC",
            "NYSE Arca,INC.",
            "NYSE Arca, Inc. Extra",
            "The The NYSE",
            "BOX EXCHANGE",
        ],
    );
}

#[test]
fn filer_category_non_word_separator_includes_more_than_ascii_hyphen() {
    cases(
        "entityfilercategoryen",
        &[
            ("Large accelerated filer", "Large Accelerated Filer"),
            ("accelerated\tFiler", "Accelerated Filer"),
            ("Non‑accelerated filer", "Non-accelerated Filer"),
            ("non Accelerated Filer", "Non-accelerated Filer"),
            ("Non /— accelerated filer", "Non-accelerated Filer"),
            ("Non✨Accelerated filer", "Non-accelerated Filer"),
            ("Non²accelerated filer", "Non-accelerated Filer"),
        ],
        &[
            "Nonaccelerated filer",
            "NON-ACCELERATED FILER",
            "Non_Accelerated Filer",
            "non\u{301}accelerated filer",
            "Non\u{200c}Accelerated Filer",
            "Non\u{203f}Accelerated Filer",
            "Non\u{1e950}accelerated filer",
            "LargeAccelerated Filer",
            "Smaller reporting company",
            "accelerated filer\u{a0}",
        ],
    );
}

#[test]
fn weeks_truncate_after_binary64_multiplication_and_never_round_or_saturate() {
    cases(
        "durweek",
        &[
            ("52", "P364D"),
            ("1.5", "P10D"),
            ("-.15", "-P1D"),
            ("-0.1", "P0D"),
            ("1.", "P7D"),
            ("+0.5", "P3D"),
            (" -0.00\n", "P0D"),
            ("+.999", "P6D"),
            ("0.14285714285714285", "P1D"),
            ("0.1428571428571428", "P0D"),
            ("9007199254740993", "P63050394783186944D"),
            ("18446744073709551616", "P129127208515966861312D"),
        ],
        &[
            ".",
            "+",
            "1e2",
            "1,000",
            "١",
            "1.0.0",
            "1 2",
            "−1",
            "1\u{a0}",
            "\u{2007}1",
            "\u{b}52",
            "inf",
            "NaN",
            &"9".repeat(308),
            &"9".repeat(309),
        ],
    );
}

#[test]
fn continuations_and_rejections_preserve_rendered_input_and_findings() -> anyhow::Result<()> {
    for namespace in [SEC, ALIAS] {
        let xml = format!(
            r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:s="{namespace}">
          <ix:nonNumeric name="a" contextRef="c" format="s:exchnameen" continuedAt="tail"><b>NASDAQ</b><ix:exclude>ignore</ix:exclude></ix:nonNumeric>
          <ix:continuation id="tail"> BX</ix:continuation>
          <ix:nonNumeric name="b" contextRef="c" format="s:exchnameen" continuedAt="bad"> NYSE American</ix:nonNumeric>
          <ix:continuation id="bad"> Extra </ix:continuation>
          <ix:nonNumeric name="c" contextRef="c" format="s:durweek">&#160;52</ix:nonNumeric>
          <ix:nonNumeric name="d" contextRef="c" format="s:stateprovnameen"> CA </ix:nonNumeric>
          <ix:nonNumeric name="e" contextRef="c" format="s:entityfilercategoryen"> Nonaccelerated filer </ix:nonNumeric>
          <ix:nonNumeric name="f" contextRef="c" format="s:countrynameen">Canada</ix:nonNumeric>
        </html>"#
        );
        let doc = parse_inline_document(&xml, "input.htm")?;
        let actual: Vec<_> = doc
            .facts
            .iter()
            .map(|f| (f.raw.as_str(), f.value.as_str()))
            .collect();
        assert_eq!(
            actual,
            [
                ("NASDAQ BX", "BX"),
                (" NYSE American Extra ", "NYSE American Extra"),
                ("\u{a0}52", "52"),
                (" CA ", "CA"),
                (" Nonaccelerated filer ", "Nonaccelerated filer"),
                ("Canada", "Canada")
            ]
        );
        let report = doc.to_report();
        assert_eq!(report.findings, doc.findings);
        let [warning] = doc.findings.as_slice() else {
            anyhow::bail!("expected one aggregate warning")
        };
        assert_eq!(warning.rule_id, "XBRL.INLINE.UNTRANSFORMED_FORMAT");
        assert_eq!(warning.severity, "warning");
        assert!(warning.message.ends_with(
            ": s:countrynameen, s:durweek, s:entityfilercategoryen, s:exchnameen, s:stateprovnameen"
        ));
        assert!(matches!(
            transform_by_name(namespace, "countrynameen", "Canada"),
            Err(TransformError::UnsupportedFormat { .. })
        ));
    }
    Ok(())
}
