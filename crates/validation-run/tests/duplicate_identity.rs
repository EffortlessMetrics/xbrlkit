//! Filing identity must use declarations without changing the report contract.
use std::collections::BTreeMap;
use xbrlkit_inline::{InlineDocument, parse_inline_document};
use xbrlkit_profiles::ProfilePack;
use xbrlkit_receipts::RunResult;
use xbrlkit_report_types::{CanonicalReport, Fact, ValidationFinding};
use xbrlkit_taxonomy_types::DimensionTaxonomy;
use xbrlkit_validation::{
    FilingRunInput, ValidationRun, duplicate::values_agree_at_declared_precision,
    validate_duplicate_report, validate_filing,
};

const USD: &str = "<x:measure>iso:USD</x:measure>";
const VALUE: &str = r#"<ix:nonFraction name="t:Value" contextRef="c1" unitRef="u1" decimals="0">100</ix:nonFraction>
    <ix:nonFraction name="a:Value" contextRef="c2" unitRef="u2" decimals="0">200</ix:nonFraction>"#;

fn document(left: &str, right: &str, unit1: &str, unit2: &str, facts: &str) -> InlineDocument {
    let source = format!(
        r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
        xmlns:x="http://www.xbrl.org/2003/instance" xmlns:d="http://xbrl.org/2006/xbrldi"
        xmlns:t="urn:test" xmlns:a="urn:test" xmlns:iso="http://www.xbrl.org/2003/iso4217"
        xml:lang="nl">
        <ix:references xml:lang="en-US"/>
        <x:context id="c1">{left}</x:context><x:context id="c2">{right}</x:context>
        <x:unit id="u1">{unit1}</x:unit><x:unit id="u2">{unit2}</x:unit>
        {facts}</html>"#
    );
    parse_inline_document(&source, "instance.htm").expect("valid test input")
}

fn context(segment: &str) -> String {
    format!(
        r#"<x:entity><x:identifier scheme="urn:id">Entity</x:identifier>{segment}</x:entity>
        <x:period><x:instant>2025-12-31</x:instant></x:period>"#
    )
}

fn filing(doc: &InlineDocument, report: &CanonicalReport, types: &[(&str, bool)]) -> ValidationRun {
    let types = types
        .iter()
        .map(|(k, v)| (k.to_string(), *v))
        .collect::<BTreeMap<_, _>>();
    validate_filing(
        &FilingRunInput::new(
            report,
            &doc.contexts,
            &doc.units,
            &DimensionTaxonomy::new(),
            &ProfilePack::default(),
            &[doc],
        )
        .with_text_fact_types(&types),
    )
}

fn expect(run: &ValidationRun, consistent: Option<bool>) {
    let actual: Vec<_> = run
        .report
        .findings
        .iter()
        .filter(|f| f.rule_id.starts_with("XBRL.DUPLICATE_FACT."))
        .cloned()
        .collect();
    let expected = consistent.map(|ok| {
        if ok {
            ValidationFinding::new(
                "XBRL.DUPLICATE_FACT.CONSISTENT",
                "info",
                "Consistent duplicate facts detected",
            )
        } else {
            assert_eq!(run.receipt.result, RunResult::Error);
            ValidationFinding::new(
                "XBRL.DUPLICATE_FACT.INCONSISTENT",
                "error",
                "Inconsistent duplicate facts detected",
            )
        }
    });
    assert_eq!(actual, expected.as_slice(), "{:?}", run.report.findings);
}

#[test]
fn same_serialized_report_different_declarations() {
    let c = context("");
    let tomorrow = c.replace("2025-12-31", "2026-01-01");
    let eur = USD.replace("USD", "EUR");
    for (facts, other, measure) in [
        (VALUE.replace("u2", "u1"), tomorrow.as_str(), USD),
        (VALUE.replace("c2", "c1"), c.as_str(), eur.as_str()),
    ] {
        let a = document(&c, &c, USD, USD, &facts);
        let b = document(&c, other, USD, measure, &facts);
        let report = a.to_report();
        let bytes = serde_json::to_vec(&report).unwrap();
        assert_eq!(bytes, serde_json::to_vec(&b.to_report()).unwrap());
        expect(&validate_duplicate_report(report.clone()), None);
        let run = filing(&a, &report, &[]);
        assert_eq!(run.report.facts, report.facts);
        expect(&run, Some(false));
        expect(&filing(&b, &report, &[]), None);
        assert_eq!(bytes, serde_json::to_vec(&report).unwrap());
    }
}

#[test]
fn expanded_axes_are_unordered_and_typed_strings_are_exact() {
    let explicit = r#"<d:explicitMember dimension="t:Axis">t:North</d:explicitMember>"#;
    let typed = r#"<d:typedMember dimension="t:Code"><t:Domain>007</t:Domain></d:typedMember>"#;
    let first = context(&format!("<x:segment>{explicit}{typed}</x:segment>"));
    let reordered =
        context(&format!("<x:segment>{typed}{explicit}</x:segment>")).replace("t:", "a:");
    for (second, result) in [
        (reordered.clone(), Some(false)),
        (reordered.replace("North", "South"), None),
        (reordered.replace("a:Axis", "a:Other"), None),
        (reordered.replace("007", "7"), None),
        (reordered.replace("007", " 007 "), None),
        (reordered.replace("007", "00<!--split-->7"), Some(false)),
        (reordered.replace("a:North", "missing:North"), None),
        (
            reordered.replace("</x:segment>", "<t:Other/></x:segment>"),
            None,
        ),
        (
            reordered.replace("scheme=\"urn:id\"", "scheme=\"urn:other\""),
            None,
        ),
        (reordered.replace(">Entity<", ">entity<"), None),
    ] {
        let doc = document(&first, &second, USD, USD, VALUE);
        expect(&filing(&doc, &doc.to_report(), &[]), result);
    }
}

#[test]
fn preserve_bag_multiplicity_and_division_sides() {
    let c = context("");
    let a = "<x:measure>t:A</x:measure>";
    let b = "<x:measure>t:B</x:measure>";
    let numerator = format!("{a}{a}{b}");
    let reordered = format!("{b}{a}{a}").replace("t:", "a:");
    let denominator = format!("{USD}<x:measure>t:Shares</x:measure>");
    let reversed = format!("<x:measure>t:Shares</x:measure>{USD}");
    let ratio = |n: &str, d: &str| {
        format!(
            "<x:divide><x:unitNumerator>{n}</x:unitNumerator><x:unitDenominator>{d}</x:unitDenominator></x:divide>"
        )
    };
    let u = ratio(&numerator, &denominator);
    for (left, right, result) in [
        (&numerator, reordered.clone(), Some(false)),
        (&numerator, format!("{a}{b}"), None),
        (&numerator, format!("{b}{b}{a}"), None),
        (&u, ratio(&reordered, &reversed), Some(false)),
        (&u, ratio(&reversed, &reordered), None),
        (&u, ratio(&reordered, &format!("{reversed}{USD}")), None),
        (
            &u,
            ratio(
                &reordered,
                &format!("{reversed}<x:measure>bad:Name</x:measure>"),
            ),
            None,
        ),
    ] {
        let doc = document(&c, &c, left, &right, VALUE);
        expect(&filing(&doc, &doc.to_report(), &[]), result);
    }
}

#[test]
fn language_needs_text_classification_when_it_would_change_the_result() {
    let c = context("");
    for (name, first, second, tag, is_text, expected) in [
        ("Label", "same", "same", "EN-us", true, Some(true)),
        ("Label", "first", "second", "EN-us", true, Some(false)),
        ("Label", "same", "same", "fr", true, None),
        ("Label", "first", "second", "fr", true, None),
        ("Flag", "true", "false", "fr", false, Some(false)),
        ("Day", "2025-01-01", "2025-01-02", "fr", false, Some(false)),
    ] {
        let facts = format!(
            r#"<ix:nonNumeric name="t:{name}" contextRef="c1">{first}</ix:nonNumeric>
            <ix:nonNumeric name="a:{name}" contextRef="c1" xml:lang="{tag}">{second}</ix:nonNumeric>"#
        );
        let doc = document(&c, &c, USD, USD, &facts);
        let report = doc.to_report();
        assert_eq!(report.facts[0].language.as_deref(), Some("en-US"));
        let concept = format!("{{urn:test}}{name}");
        let typed = filing(&doc, &report, &[(&concept, is_text)]);
        expect(&typed, expected);
        let gaps = |run: &ValidationRun| {
            run.report
                .findings
                .iter()
                .filter(|f| {
                    f.rule_id == "XBRL.FACT.LANGUAGE_UNVERIFIED"
                        && f.severity == "warning"
                        && f.message.contains(&concept)
                })
                .count()
        };
        assert_eq!(gaps(&typed), 0);
        let unknown = filing(&doc, &report, &[]);
        assert_eq!(gaps(&unknown), usize::from(tag == "fr"));
        expect(&unknown, if tag == "fr" { None } else { expected });
    }
}

#[test]
fn nil_and_empty_are_distinct_values_in_the_same_group() {
    let nil = Fact {
        concept: "Name".into(),
        context_ref: "c".into(),
        language: Some("en-US".into()),
        nil: true,
        ..Fact::default()
    };
    let empty = Fact {
        language: Some("EN-us".into()),
        nil: false,
        ..nil.clone()
    };
    for (a, b, ok) in [
        (&nil, &nil, true),
        (&empty, &empty, true),
        (&nil, &empty, false),
    ] {
        assert_eq!(values_agree_at_declared_precision(a, b), ok);
        let report = CanonicalReport {
            facts: vec![a.clone(), b.clone()],
            ..CanonicalReport::default()
        };
        expect(&validate_duplicate_report(report), Some(ok));
    }
}

#[test]
fn one_conflict_overrides_consistency_across_aliases() {
    let c = context("");
    let doc = document(&c, &c, USD, USD, VALUE);
    let mut report = doc.to_report();
    report.facts[0].value = "22500000000".into();
    report.facts[0].decimals = Some("-8".into());
    report.facts[0].language = Some("en".into());
    report.facts[1].value = "22487000000".into();
    report.facts[1].decimals = Some("-6".into());
    report.facts[1].language = Some("fr".into());
    expect(&filing(&doc, &report, &[]), Some(true));
    report
        .facts
        .extend(doc.to_report().facts.into_iter().map(|fact| Fact {
            concept: "{urn:test}Second".into(),
            ..fact
        }));
    expect(&filing(&doc, &report, &[]), Some(false));
    report.facts.reverse();
    expect(&filing(&doc, &report, &[]), Some(false));
}

#[test]
fn the_default_namespace_applies_to_filing_qnames() {
    let explicit = context(
        r#"<x:segment><d:explicitMember dimension="t:Axis">t:North</d:explicitMember></x:segment>"#,
    );
    let unprefixed = context(
        r#"<x:segment xmlns="urn:test"><d:explicitMember dimension="Axis">North</d:explicitMember></x:segment>"#,
    );
    let usd = r#"<x:measure xmlns="http://www.xbrl.org/2003/iso4217">USD</x:measure>"#;
    let other = r#"<x:measure xmlns="urn:test">USD</x:measure>"#;
    let facts = VALUE.replace(r#"name="a:Value""#, r#"xmlns="urn:test" name="Value""#);
    for (first, second, expected) in [(USD, usd, Some(false)), (usd, other, None)] {
        let doc = document(&explicit, &unprefixed, first, second, &facts);
        expect(&filing(&doc, &doc.to_report(), &[]), expected);
    }
}

#[test]
fn distinct_missing_definitions_never_coalesce() {
    let c = context("");
    let doc = document(&c, &c, USD, USD, VALUE);
    let mut report = doc.to_report();
    for (i, fact) in report.facts.iter_mut().enumerate() {
        fact.context_ref = format!("missing{i}");
        fact.unit_ref = Some(format!("lost{i}"));
    }
    expect(&filing(&doc, &report, &[]), None);
    report.facts[0].context_ref = "c1".into();
    report.facts[1].context_ref = "c2".into();
    expect(&filing(&doc, &report, &[]), None);
}

#[test]
fn unverified_qname_bindings_do_not_create_duplicate_conflicts() {
    fn typed(uri: &str, value: &str) -> String {
        context(&format!(
            r#"<x:segment xmlns:p="{uri}"><d:typedMember dimension="t:Code"><t:Domain xmlns="{uri}">{value}</t:Domain></d:typedMember></x:segment>"#
        ))
    }
    for text in ["p:Member", "Member"] {
        let left = typed("urn:one", text);
        let right = typed("urn:two", text);
        let doc = document(&left, &right, USD, USD, VALUE);
        let report = doc.to_report();
        for kind in ["xs:QName", "xs:NOTATION", "{urn:test}Custom", "xs:string"] {
            let mut taxonomy = DimensionTaxonomy::new();
            let axis = "{urn:test}Code";
            taxonomy.dimensions.insert(
                axis.to_string(),
                xbrlkit_taxonomy_types::Dimension::Typed {
                    qname: axis.into(),
                    value_type: kind.into(),
                    required: false,
                },
            );
            let result = validate_filing(&FilingRunInput::new(
                &report,
                &doc.contexts,
                &doc.units,
                &taxonomy,
                &ProfilePack::default(),
                &[&doc],
            ));
            expect(&result, (kind == "xs:string").then_some(false));
        }
        expect(&filing(&doc, &report, &[]), None);
    }
}

#[test]
fn malformed_timezone_is_not_equivalent_to_a_signed_offset() {
    let first = context("").replace("2025-12-31", "2025-12-31Z01:00");
    let second = context("").replace("2025-12-31", "2025-12-31-01:00");
    let doc = document(&first, &second, USD, USD, VALUE);
    expect(&filing(&doc, &doc.to_report(), &[]), None);
}

#[test]
fn signed_and_utc_periods_still_compare_by_instant() {
    let first = context("").replace("2025-12-31", "2025-12-31-01:00");
    for same in ["2026-01-01T01:00:00Z", "2026-01-01T02:00:00+01:00"] {
        let second = context("").replace("2025-12-31", same);
        let doc = document(&first, &second, USD, USD, VALUE);
        expect(&filing(&doc, &doc.to_report(), &[]), Some(false));
    }
}
