//! Exercise interactions that the independent inline and filing cases do not cover together.
use std::collections::BTreeMap;
use xbrlkit_rs::{
    DimensionTaxonomy, FilingRunInput, InlineDocument, ProfilePack, ValidationRun,
    parse_inline_document, validate_filing,
};

fn parse(facts: &str) -> InlineDocument {
    let context = r#"<x:entity><x:identifier scheme="urn:id">Example</x:identifier></x:entity>
        <x:period><x:instant>2025-12-31</x:instant></x:period>"#;
    let xml = format!(
        r#"<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="nl"
        xmlns:x="http://www.xbrl.org/2003/instance" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
        xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:other="urn:example"
        xmlns:alt="urn:example" xmlns:sec="http://www.sec.gov/inlineXBRL/transformation/2015-08-31">
        <ix:references xml:lang="en-US"/>
        <x:context id="a">{context}</x:context><x:context id="b">{context}</x:context>
        {facts}</html>"#
    );
    parse_inline_document(&xml, "test.htm").expect("valid inline input")
}

fn validate(doc: &InlineDocument, profile: &ProfilePack) -> ValidationRun {
    let report = doc.to_report();
    let text = BTreeMap::from([("{urn:example}Label".to_owned(), true)]);
    validate_filing(
        &FilingRunInput::new(
            &report,
            &doc.contexts,
            &doc.units,
            &DimensionTaxonomy::new(),
            profile,
            &[doc],
        )
        .with_text_fact_types(&text),
    )
}

fn rules(run: &ValidationRun, prefix: &str) -> Vec<String> {
    run.report
        .findings
        .iter()
        .filter(|f| f.rule_id.starts_with(prefix))
        .map(|f| f.rule_id.clone())
        .collect()
}

#[test]
fn serialized_markup_and_target_language_both_reach_duplicate_classification() {
    const SAME: &str = "XBRL.DUPLICATE_FACT.CONSISTENT";
    const CONFLICT: &str = "XBRL.DUPLICATE_FACT.INCONSISTENT";
    const FACTS: &str = r#"<ix:nonNumeric name="other:Label" contextRef="a" escape="true" continuedAt="tail"><b>A &amp; B</b><ix:exclude>omit</ix:exclude></ix:nonNumeric>
        <ix:continuation id="tail"><i> C</i></ix:continuation>
        <ix:nonNumeric name="alt:Label" contextRef="b" escape="1" xml:lang="EN-us"><b>A &amp; B</b><i> C</i></ix:nonNumeric>"#;
    let markup = FACTS.replace("<i> C</i></ix:nonNumeric>", "<em> C</em></ix:nonNumeric>");
    for (input, expected) in [
        (FACTS.to_string(), Some(SAME)),
        (markup.clone(), Some(CONFLICT)),
        (markup.replace("EN-us", "fr"), None),
        (markup.replace("EN-us", ""), None),
        (
            markup.replace("escape=\"1\"", "escape=\"0\""),
            Some(CONFLICT),
        ),
        (
            markup
                .replace("escape=\"1\"", "escape=\"0\"")
                .replace("escape=\"true\"", "escape=\"false\""),
            Some(SAME),
        ),
    ] {
        let doc = parse(&input);
        assert_eq!(doc.facts.len(), 2);
        assert_eq!(doc.facts[0].language.as_deref(), Some("en-US"));
        let value = if input.contains("escape=\"true\"") {
            "<b>A &amp; B</b><i> C</i>"
        } else {
            "A & B C"
        };
        assert_eq!(doc.facts[0].raw, value);
        let run = validate(&doc, &ProfilePack::default());
        assert_eq!(run.report.facts[0].value, value);
        assert_eq!(rules(&run, "XBRL.DUPLICATE_FACT."), expected.as_slice());
        assert_eq!(rules(&run, "XBRL.FACT.LANGUAGE"), Vec::<String>::new());
    }
}

#[test]
fn a_profile_error_preserves_an_independent_duplicate_and_nil_diagnostic() {
    let doc = parse(
        r#"<ix:nonNumeric name="alt:Label" contextRef="a" escape="true" xsi:nil="true"/>
        <ix:nonNumeric name="other:Label" contextRef="b" escape="true"><ix:exclude>hidden</ix:exclude></ix:nonNumeric>"#,
    );
    let mut profile = ProfilePack {
        id: "example".into(),
        required_facts: vec!["p:Label".into()],
        ..ProfilePack::default()
    };
    let legacy = validate(&doc, &profile);
    assert_eq!(
        rules(&legacy, "SEC."),
        ["SEC.PROFILE.REQUIRED_FACT_NAMESPACES"]
    );
    profile
        .required_fact_namespaces
        .insert("p".into(), vec!["urn:example".into()]);
    let mapped = validate(&doc, &profile);
    assert_eq!(rules(&mapped, "SEC.PROFILE."), Vec::<String>::new());
    for run in [legacy, mapped] {
        assert_eq!(
            rules(&run, "XBRL.DUPLICATE_FACT."),
            ["XBRL.DUPLICATE_FACT.INCONSISTENT"]
        );
        assert_eq!(
            rules(&run, "XBRL.INLINE.EMPTY_VALUE"),
            ["XBRL.INLINE.EMPTY_VALUE"]
        );
    }
}

#[test]
fn full_continuations_supply_transform_input_and_a_broken_chain_supplies_no_value() {
    let doc = parse(
        r#"<ix:nonNumeric name="alt:Period" contextRef="a" continuedAt="end" format="sec:durwordsen">one year and<ix:exclude>two years</ix:exclude></ix:nonNumeric>
        <ix:continuation id="end"> twenty-one days</ix:continuation>
        <ix:nonNumeric name="other:Vote" contextRef="a" format="sec:boolballotbox">☐<ix:exclude>x</ix:exclude></ix:nonNumeric>
        <ix:nonNumeric name="alt:Other" contextRef="b" format="sec:boolballotbox">☐ Example</ix:nonNumeric>
        <ix:nonNumeric name="alt:Broken" contextRef="b" format="sec:durwordsen" continuedAt="absent">one year</ix:nonNumeric>"#,
    );
    assert_eq!(doc.facts[0].raw, "one year and twenty-one days");
    let run = validate(&doc, &ProfilePack::default());
    assert_eq!(
        run.report
            .facts
            .iter()
            .map(|f| f.value.as_str())
            .collect::<Vec<_>>(),
        ["P1Y21D", "false", "☐ Example", ""]
    );
    assert_eq!(rules(&run, "XBRL.INLINE.CONTINUATION").len(), 1);
    assert_eq!(rules(&run, "XBRL.INLINE.UNTRANSFORMED_FORMAT").len(), 1);
}
