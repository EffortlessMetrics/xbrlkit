//! Exercise the filing boundary, with the same report, definitions, header
//! and member evidence available to the CLI.
use xbrlkit_inline::{InlineDocument, parse_inline_document};
use xbrlkit_profiles::{ProfilePack, load_packaged_profile};
use xbrlkit_receipts::RunResult;
use xbrlkit_report_types::ValidationFinding;
use xbrlkit_taxonomy_types::DimensionTaxonomy;
use xbrlkit_validation::{FilingHeader, FilingRunInput, ValidationRun, validate_filing};

const DOC: &str = r#"<ix:nonNumeric name="d:DocumentType" contextRef="doc">10-K</ix:nonNumeric>"#;
const CIK: &str =
    r#"<ix:nonNumeric name="d:EntityCentralIndexKey" contextRef="cik">0000123456</ix:nonNumeric>"#;
const END: &str = r#"<ix:nonNumeric name="d:DocumentPeriodEndDate" contextRef="doc" format="ixt:date-monthname-day-year-en">March 28, 2026</ix:nonNumeric>"#;
const DURATION: &str = "<x:startDate>2025-03-30</x:startDate><x:endDate>2026-03-28</x:endDate>";

fn profile() -> ProfilePack {
    let mut p = load_packaged_profile("sec/efm-77/opco").expect("packaged profile");
    p.required_facts.retain(|name| {
        matches!(
            name.as_str(),
            "dei:DocumentType" | "dei:EntityCentralIndexKey" | "dei:DocumentPeriodEndDate"
        )
    });
    assert_eq!(p.required_facts.len(), 3);
    p
}

fn header() -> FilingHeader {
    FilingHeader::new(
        Some("10-K".into()),
        vec!["0000123456".into()],
        Some("20260328".into()),
    )
}

fn parse(doc: &str, cik: &str, end: &str) -> InlineDocument {
    let xml = format!(
        r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL"
        xmlns:x="http://www.xbrl.org/2003/instance" xmlns:d="http://xbrl.sec.gov/dei/2025"
        xmlns:dei="http://extension.test/dei/2025" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
        xmlns:ixt="http://www.xbrl.org/inlineXBRL/transformation/2020-02-12"
        xmlns:ixt-sec="http://www.sec.gov/inlineXBRL/transformation/2015-08-31">
      <ix:header><ix:resources>
        <x:context id="doc"><x:entity><x:identifier scheme="http://www.sec.gov/CIK">0000123456</x:identifier></x:entity><x:period>{DURATION}</x:period></x:context>
        <x:context id="cik"><x:entity><x:identifier scheme="http://www.sec.gov/CIK">0000123456</x:identifier></x:entity><x:period>{DURATION}</x:period></x:context>
        <x:context id="segment"><x:entity><x:identifier scheme="http://www.sec.gov/CIK">0000123456</x:identifier><x:segment/></x:entity><x:period>{DURATION}</x:period></x:context>
        <x:context id="scenario"><x:entity><x:identifier scheme="http://www.sec.gov/CIK">0000123456</x:identifier></x:entity><x:period>{DURATION}</x:period><x:scenario/></x:context>
      </ix:resources></ix:header>
      {doc}{cik}{end}</html>"#
    );
    parse_inline_document(&xml, "cover.htm").expect("inline XML")
}

fn run(member: &InlineDocument, p: &ProfilePack, header: Option<&FilingHeader>) -> ValidationRun {
    let report = member.to_report();
    let taxonomy = DimensionTaxonomy::new();
    let members = [member];
    let mut input = FilingRunInput::new(
        &report,
        &member.contexts,
        &member.units,
        &taxonomy,
        p,
        &members,
    );
    if let Some(h) = header {
        input = input.with_header(h);
    }
    validate_filing(&input)
}

fn validate(doc: &str, cik: &str) -> ValidationRun {
    run(&parse(doc, cik, END), &profile(), Some(&header()))
}

fn sec(run: &ValidationRun) -> Vec<&ValidationFinding> {
    run.report
        .findings
        .iter()
        .filter(|f| f.rule_id.starts_with("SEC."))
        .collect()
}

fn check<'a>(run: &'a ValidationRun, ids: &[&str]) -> Vec<&'a ValidationFinding> {
    let findings = sec(run);
    assert_eq!(
        findings
            .iter()
            .map(|f| f.rule_id.as_str())
            .collect::<Vec<_>>(),
        ids,
        "{:?}",
        run.report.findings
    );
    assert!(findings.iter().all(|f| f.severity == "error"));
    assert_eq!(run.receipt.result == RunResult::Error, !ids.is_empty());
    findings
}

#[test]
fn distinct_ids_same_duration_and_entity_are_valid() {
    check(&validate(DOC, CIK), &[]);
}

#[test]
fn absent_nil_and_blank_have_separate_evidence() {
    for (fact, is_doc, missing) in [
        (DOC, true, "SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE"),
        (CIK, false, "SEC.REQUIRED_FACT.DEI_ENTITYCENTRALINDEXKEY"),
    ] {
        let evaluate = |v: &str| {
            if is_doc {
                validate(v, CIK)
            } else {
                validate(DOC, v)
            }
        };
        let empty = fact.replace(if is_doc { "10-K" } else { "0000123456" }, "");
        let nil = empty.replace(" name=", r#" xsi:nil="true" name="#);
        check(&evaluate(""), &[missing]);
        check(&evaluate(&nil), &["SEC.DEI.NIL"]);
        let blank = evaluate(&empty);
        check(&blank, &["SEC.DEI.EMPTY"]);
        assert!(
            blank
                .report
                .findings
                .iter()
                .any(|f| f.rule_id == "XBRL.INLINE.EMPTY_VALUE")
        );
    }
}

#[test]
fn expanded_identity_accepts_an_alias_and_rejects_an_extension_and_lexical_names() {
    check(
        &validate(&DOC.replace("d:", "dei:"), CIK),
        &["SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE"],
    );
    check(
        &validate(DOC, &CIK.replace("d:", "dei:")),
        &["SEC.REQUIRED_FACT.DEI_ENTITYCENTRALINDEXKEY"],
    );
    let mut member = parse(DOC, CIK, END);
    for name in ["DocumentType", "dei:DocumentType", "?d:DocumentType"] {
        member.facts[0].concept = name.into();
        check(
            &run(&member, &profile(), Some(&header())),
            &["SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE"],
        );
    }
}

#[test]
fn wrong_form_identifies_source_and_expected_submission() {
    let result = validate(&DOC.replace("10-K", "10-Q"), CIK);
    let f = check(&result, &["SEC.DEI.DOCUMENT_TYPE"])[0];
    assert_eq!(f.member.as_deref(), Some("cover.htm"));
    assert_eq!(
        f.subject.as_deref(),
        Some("{http://xbrl.sec.gov/dei/2025}DocumentType")
    );
    for value in ["doc", "10-Q", "10-K", "form"] {
        assert!(f.message.contains(value), "{f:?}");
    }
}

#[test]
fn transition_and_amendment_letters_are_value_significant() {
    let p = profile();
    for form in p.forms.iter().map(String::as_str).chain(["10-KT", "10-QT"]) {
        for amendment in [false, true] {
            let submitted = if amendment {
                format!("{form}/A")
            } else {
                form.to_string()
            };
            let mut h = header();
            h.form = Some(submitted.clone());
            for value in [form, &submitted] {
                check(
                    &run(&parse(&DOC.replace("10-K", value), CIK, END), &p, Some(&h)),
                    &[],
                );
            }
            let wrong = if form == "10-KT" {
                "10-K"
            } else if form == "10-QT" {
                "10-Q"
            } else {
                "10-KT"
            };
            check(
                &run(&parse(&DOC.replace("10-K", wrong), CIK, END), &p, Some(&h)),
                &["SEC.DEI.DOCUMENT_TYPE"],
            );
        }
    }
    check(
        &validate(&DOC.replace("10-K", "10-K/A"), CIK),
        &["SEC.DEI.DOCUMENT_TYPE"],
    );
    check(
        &validate(&DOC.replace("10-K", "10-k"), CIK),
        &["SEC.DEI.DOCUMENT_TYPE"],
    );
}

#[test]
fn context_is_case_sensitive_and_must_be_a_plain_sec_duration() {
    for ctx in ["scenario", "segment", "DOC"] {
        check(
            &validate(&DOC.replace(r#""doc""#, &format!(r#""{ctx}""#)), CIK),
            &["SEC.DEI.REQUIRED_CONTEXT"],
        );
        check(
            &validate(DOC, &CIK.replace(r#""cik""#, &format!(r#""{ctx}""#))),
            &["SEC.DEI.REQUIRED_CONTEXT"],
        );
    }
    for period in [
        xbrlkit_contexts::Period::Instant("2026-03-28".into()),
        xbrlkit_contexts::Period::Forever,
        xbrlkit_contexts::Period::Duration {
            start: "2025-04-01".into(),
            end: "2026-03-28".into(),
        },
        xbrlkit_contexts::Period::Duration {
            start: "2025-03-30".into(),
            end: "2026-03-27".into(),
        },
    ] {
        let mut member = parse(DOC, CIK, END);
        let same_report = member.to_report();
        let mut c = member.contexts.get("cik").expect("context").clone();
        c.period = period;
        member.contexts.insert(c);
        assert_eq!(member.to_report(), same_report);
        check(
            &run(&member, &profile(), Some(&header())),
            &["SEC.DEI.REQUIRED_CONTEXT"],
        );
    }
}

#[test]
fn other_contexts_neither_mask_nor_create_required_value_failures() {
    let extra = DOC
        .replace(r#""doc""#, r#""segment""#)
        .replace("10-K", "10-Q");
    for both in [format!("{extra}{DOC}"), format!("{DOC}{extra}")] {
        check(&validate(&both, CIK), &[]);
    }
    let extra = CIK
        .replace(r#""cik""#, r#""scenario""#)
        .replace("0000123456", "0000123457");
    for both in [format!("{extra}{CIK}"), format!("{CIK}{extra}")] {
        check(&validate(DOC, &both), &[]);
    }
}

#[test]
fn cik_has_two_independent_comparisons() {
    let bad = CIK.replace("0000123456", "0000123457");
    let result = validate(DOC, &bad);
    let fs = check(&result, &["SEC.DEI.CIK_CONTEXT", "SEC.DEI.CIK_SUBMISSION"]);
    for f in fs {
        assert_eq!(
            f.subject.as_deref(),
            Some("{http://xbrl.sec.gov/dei/2025}EntityCentralIndexKey")
        );
        for s in ["cik", "0000123457", "0000123456"] {
            assert!(f.message.contains(s), "{f:?}");
        }
    }
    let mut h = header();
    h.ciks = vec!["0000123457".into()];
    check(
        &run(&parse(DOC, CIK, END), &profile(), Some(&h)),
        &["SEC.DEI.CIK_SUBMISSION"],
    );
    check(
        &run(&parse(DOC, &bad, END), &profile(), Some(&h)),
        &["SEC.DEI.CIK_CONTEXT"],
    );
    h.ciks.push("123456".into());
    check(&run(&parse(DOC, CIK, END), &profile(), Some(&h)), &[]);
    for value in ["123456", "0000000000", "000012345x"] {
        check(
            &validate(DOC, &CIK.replace("0000123456", value)),
            &["SEC.DEI.CIK_VALUE"],
        );
    }
}

#[test]
fn period_discrepancy_is_a_warning_after_transformation() {
    let result = run(
        &parse(DOC, CIK, &END.replace("28,", "27,")),
        &profile(),
        Some(&header()),
    );
    let findings = sec(&result);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "SEC.DEI.PERIOD_END");
    assert_eq!(findings[0].severity, "warning");
    assert!(findings[0].message.contains("2026-03-27") && findings[0].message.contains("20260328"));
    assert_eq!(result.receipt.result, RunResult::Warning);
}

#[test]
fn absent_header_is_unchecked_and_a_scope_exclusion_is_respected() {
    let member = parse(DOC, CIK, END);
    let mut p = profile();
    for h in [
        None,
        Some(FilingHeader::default()),
        Some(FilingHeader::new(
            Some(" ".into()),
            vec![" ".into()],
            Some(" ".into()),
        )),
    ] {
        let result = run(&member, &p, h.as_ref());
        let fs = sec(&result);
        assert_eq!(fs.len(), 1);
        assert_eq!(fs[0].rule_id, "SEC.REQUIRED_FACTS.HEADER_UNAVAILABLE");
        assert_eq!(fs[0].severity, "warning");
    }
    p.required_fact_forms
        .insert("dei:DocumentType".into(), vec!["10-Q".into()]);
    check(&run(&parse("", CIK, END), &p, Some(&header())), &[]);
    let mut h = header();
    h.form = Some("NT 10-K".into());
    let result = run(&member, &profile(), Some(&h));
    let fs = sec(&result);
    assert_eq!(fs.len(), 1);
    assert_eq!(fs[0].rule_id, "SEC.REQUIRED_FACTS.FORM_NOT_DECLARED");
    assert_eq!(fs[0].severity, "warning");
}

#[test]
fn unknown_namespace_configuration_is_not_a_filing_error() {
    let mut p = profile();
    p.required_fact_namespaces.clear();
    let result = run(&parse(DOC, CIK, END), &p, Some(&header()));
    let f = check(&result, &["SEC.PROFILE.REQUIRED_FACT_NAMESPACES"])[0];
    assert_eq!(f.subject.as_deref(), Some(p.id.as_str()));
    assert_eq!(f.member, None);
}

#[test]
fn formatted_raw_document_type_never_supplies_a_required_value() {
    for format in [
        "ixt-sec:stateprovnameen",
        "ixt-sec:unsupported531",
        "ixt:date-monthname-day-year-en",
    ] {
        let formatted = DOC.replace(" name=", &format!(r#" format="{format}" name="#));
        let member = parse(&formatted, CIK, END);
        let plain = parse(DOC, CIK, END);
        assert_eq!(member.to_report().facts, plain.to_report().facts);
        assert_eq!(member.facts[0].raw, "10-K");
        let result = run(&member, &profile(), Some(&header()));
        let f = check(&result, &["SEC.REQUIRED_FACTS.VALUE_UNVERIFIED"])[0];
        assert!(f.message.contains(format) && f.message.contains("10-K"));
        assert!(result.report.findings.iter().any(|f| f.rule_id=="XBRL.INLINE.UNTRANSFORMED_FORMAT" && f.severity=="warning"));
        let unrelated = formatted.replace("d:DocumentType", "dei:Other");
        check(&validate(&format!("{unrelated}{DOC}"), CIK), &[]);
    }
}

#[test]
fn a_prior_duration_cannot_mask_a_current_nil_or_override_the_current_form() {
    let old = DOC.replace(r#""doc""#, r#""prior""#);
    let wrong = old.replace("10-K", "10-Q");
    let nil = DOC.replace(">10-K<", r#" xsi:nil="true"><"#);
    for (documents, expected) in [
        (format!("{old}{nil}"), vec!["SEC.DEI.NIL"]),
        (format!("{wrong}{DOC}"), vec![]),
        (format!("{DOC}{wrong}"), vec![]),
    ] {
        let mut member = parse(&documents, CIK, END);
        let mut prior = member
            .contexts
            .get("doc")
            .expect("current duration")
            .clone();
        prior.id = "prior".into();
        prior.period = xbrlkit_contexts::Period::Duration {
            start: "2024-03-31".into(),
            end: "2025-03-29".into(),
        };
        member.contexts.insert(prior);
        check(&run(&member, &profile(), Some(&header())), &expected);
    }
}

#[test]
fn exact_source_evidence_is_local_to_the_member_and_occurrence() {
    let formatted = CIK.replace(" name=", r#" format="ixt-sec:unsupported531" name="#);
    let member = parse(DOC, &formatted, END);
    let mut other = parse(DOC, CIK, END);
    other.member = "other.htm".into();
    let report = member.to_report();
    let result = validate_filing(
        &FilingRunInput::new(
            &report,
            &member.contexts,
            &member.units,
            &DimensionTaxonomy::new(),
            &profile(),
            &[&other, &member],
        )
        .with_header(&header()),
    );
    check(&result, &["SEC.REQUIRED_FACTS.VALUE_UNVERIFIED"]);
    // A separate, usable occurrence in the same member suffices.
    for pair in [format!("{formatted}{CIK}"), format!("{CIK}{formatted}")] {
        check(&validate(DOC, &pair), &[]);
    }
}

#[test]
fn concept_presence_alone_cannot_verify_a_filing_header() {
    let member = parse(&DOC.replace("10-K", "10-Q"), CIK, END);
    let p = profile();
    assert_eq!(
        xbrlkit_validation::efm::validate_required_facts(&member.to_report().facts, &p),
        Vec::<ValidationFinding>::new()
    );
    check(
        &run(&member, &p, Some(&header())),
        &["SEC.DEI.DOCUMENT_TYPE"],
    );
}

#[test]
fn a_rebound_profile_alias_still_checks_the_expanded_dei_name() {
    let member = parse(&DOC.replace("10-K", "10-Q"), CIK, END);
    let mut p = profile();
    p.required_fact_namespaces
        .insert("alias".into(), p.required_fact_namespaces["dei"].clone());
    for name in [
        "alias:DocumentType",
        "{http://xbrl.sec.gov/dei/2025}DocumentType",
    ] {
        p.required_facts = vec![name.into()];
        check(
            &run(&member, &p, Some(&header())),
            &["SEC.DEI.DOCUMENT_TYPE"],
        );
    }
    p.required_facts = vec!["{http://extension.test/dei/2025}DocumentType".into()];
    check(
        &run(
            &parse(&DOC.replace("d:", "dei:").replace("10-K", "10-Q"), CIK, END),
            &p,
            Some(&header()),
        ),
        &[],
    );
}

#[test]
fn the_same_identifier_in_a_different_scheme_is_not_a_filing_cik() {
    let mut member = parse(DOC, CIK, END);
    let mut c = member.contexts.get("cik").expect("context").clone();
    c.entity.scheme = "urn:extension:CIK".into();
    member.contexts.insert(c);
    let result = run(&member, &profile(), Some(&header()));
    let issue = check(&result, &["SEC.DEI.REQUIRED_CONTEXT"])[0];
    assert!(issue.message.contains("urn:extension:CIK") && issue.message.contains("0000123456"));
}

#[test]
fn period_header_edit_does_not_invalidate_a_shared_duration() {
    let mut h = header();
    h.period_of_report = Some("20260327".into());
    let result = run(&parse(DOC, CIK, END), &profile(), Some(&h));
    let issues = sec(&result);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].rule_id, "SEC.DEI.PERIOD_END");
    assert_eq!(issues[0].severity, "warning");
    assert_eq!(result.receipt.result, RunResult::Warning);
}

fn set_period(member: &mut InlineDocument, id: &str, start: &str, end: &str) {
    let mut c = member.contexts.get(id).expect("declared context").clone();
    c.period = xbrlkit_contexts::Period::Duration {
        start: start.into(),
        end: end.into(),
    };
    member.contexts.insert(c);
}

#[test]
fn agreement_between_the_header_and_end_date_exposes_a_stale_shared_context() {
    let mut member = parse(DOC, CIK, END);
    let original = member.to_report();
    for (start, end) in [("2024-03-31", "2025-03-29"), ("2025-03-29", "2025-03-29")] {
        for id in ["doc", "cik"] {
            set_period(&mut member, id, start, end);
        }
        assert_eq!(member.to_report(), original);
        let result = run(&member, &profile(), Some(&header()));
        let findings = sec(&result);
        assert_eq!(findings.len(), 3);
        for (i, issue) in findings.iter().enumerate() {
            assert_eq!(issue.rule_id, "SEC.DEI.REQUIRED_CONTEXT");
            assert_eq!(issue.severity, if i == 2 { "warning" } else { "error" });
            assert!(issue.message.contains("20260328"));
            assert!(issue.message.contains("2025-03-29"));
        }
    }
}

#[test]
fn a_potential_submission_day_can_follow_the_reporting_period() {
    let mut member = parse(DOC, CIK, END);
    for id in ["doc", "cik"] {
        set_period(&mut member, id, "2026-05-14", "2026-05-14");
    }
    check(&run(&member, &profile(), Some(&header())), &[]);
}

#[test]
fn a_day_before_the_reporting_period_end_cannot_supply_or_override_document_type() {
    let prior = DOC.replace(r#""doc""#, r#""prior""#);
    let wrong = prior.replace("10-K", "10-Q");
    let nil = DOC.replace(">10-K<", r#" xsi:nil="true"><"#);
    for (documents, expected) in [
        (format!("{prior}{nil}"), vec!["SEC.DEI.NIL"]),
        (format!("{wrong}{DOC}"), vec![]),
        (format!("{DOC}{wrong}"), vec![]),
    ] {
        let mut member = parse(&documents, CIK, END);
        let mut c = member.contexts.get("doc").unwrap().clone();
        c.id = "prior".into();
        member.contexts.insert(c);
        set_period(&mut member, "prior", "2025-03-29", "2025-03-29");
        check(&run(&member, &profile(), Some(&header())), &expected);
    }
}

#[test]
fn the_raw_fallback_of_a_rejected_date_does_not_establish_the_reporting_period() {
    let date = END.replace("March 28, 2026", "2026-03-28");
    let mut member = parse(DOC, CIK, &date);
    for id in ["doc", "cik"] {
        set_period(&mut member, id, "2024-03-31", "2025-03-29");
    }
    let result = run(&member, &profile(), Some(&header()));
    let findings = sec(&result);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "SEC.REQUIRED_FACTS.VALUE_UNVERIFIED");
    assert_eq!(findings[0].severity, "warning");
}

#[test]
fn usable_formatted_date_evidence_is_independent_of_source_order() {
    let fallback = END.replace("March 28, 2026", "2026-03-28");
    for dates in [
        END.to_string(),
        format!("{fallback}{END}"),
        format!("{END}{fallback}"),
    ] {
        let mut member = parse(DOC, CIK, &dates);
        let dates_seen = member
            .facts
            .iter()
            .filter(|f| f.concept.ends_with("}DocumentPeriodEndDate"))
            .collect::<Vec<_>>();
        assert_eq!(dates_seen.len(), if dates == END { 1 } else { 2 });
        assert!(
            dates_seen
                .iter()
                .all(|f| f.value == "2026-03-28" && f.context_ref.as_deref() == Some("doc"))
        );
        for id in ["doc", "cik"] {
            set_period(&mut member, id, "2024-03-31", "2025-03-29");
        }
        let result = run(&member, &profile(), Some(&header()));
        let findings = sec(&result);
        assert_eq!(
            findings
                .iter()
                .filter(|f| f.rule_id == "SEC.DEI.REQUIRED_CONTEXT" && f.severity == "error")
                .count(),
            2,
            "{findings:?}"
        );
        assert!(
            !findings
                .iter()
                .any(|f| f.rule_id == "SEC.REQUIRED_FACTS.VALUE_UNVERIFIED")
        );
        let warned =
            result.report.findings.iter().any(|f| {
                f.rule_id == "XBRL.INLINE.UNTRANSFORMED_FORMAT" && f.severity == "warning"
            });
        assert_eq!(warned, dates != END);
        assert_eq!(result.receipt.result, RunResult::Error);
    }
}

#[test]
fn a_valid_date_in_a_different_context_cannot_verify_the_raw_fallback() {
    let raw = END.replace("March 28, 2026", "2026-03-28");
    let other = END.replace(r#"contextRef="doc""#, r#"contextRef="segment""#);
    for dates in [
        raw.clone(),
        format!("{raw}{other}"),
        format!("{other}{raw}"),
    ] {
        let mut member = parse(DOC, CIK, &dates);
        for id in ["doc", "cik"] {
            set_period(&mut member, id, "2024-03-31", "2025-03-29");
        }
        assert_eq!(
            member
                .facts
                .iter()
                .filter(|f| f.context_ref.as_deref() == Some("segment"))
                .count(),
            usize::from(dates != raw)
        );
        let mut report = member.to_report();
        // The caller supplies only the raw date occurrence in the report.
        // A differently keyed occurrence is present in the parsed evidence.
        report.facts.retain(|f| f.context_ref != "segment");
        let result = validate_filing(
            &FilingRunInput::new(
                &report,
                &member.contexts,
                &member.units,
                &DimensionTaxonomy::new(),
                &profile(),
                &[&member],
            )
            .with_header(&header()),
        );
        let findings = sec(&result);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].rule_id, "SEC.REQUIRED_FACTS.VALUE_UNVERIFIED");
        assert_eq!(result.receipt.result, RunResult::Warning);
        let warned =
            result.report.findings.iter().any(|f| {
                f.rule_id == "XBRL.INLINE.UNTRANSFORMED_FORMAT" && f.severity == "warning"
            });
        assert!(warned);
    }
}
