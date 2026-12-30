//! Edit only one occurrence in a fresh copy of the actual primary member.
//! The SGML header, filed instance and other documents remain intact.
use super::{
    APPLE, BOOT_BARN, StagedCorpus, findings_of, hex, manifest, parse_json, primary_payload_range,
    run_filing, submission_file_name,
};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};
use xbrlkit_rs::strip_xbrl_transport_wrapper;

fn check_edit(
    pin: &str,
    local: &str,
    edit: impl FnOnce(&str) -> String,
    expected: &[&str],
    level: &str,
) -> serde_json::Value {
    let m = manifest(pin);
    let corpus = StagedCorpus::stage(&m);
    let path = corpus.submission(&m);
    let text = fs::read_to_string(&path).expect("submission");
    assert_eq!(hex(Sha256::digest(&text)), m.submission.sha256);
    let (a, b) = primary_payload_range(&text, &m.primary.filename);
    let primary = &text[a..b];
    assert_eq!(
        hex(Sha256::digest(strip_xbrl_transport_wrapper(primary))),
        m.primary.payload_sha256
    );
    let name = format!(r#"name="dei:{local}""#);
    assert_eq!(primary.matches(&name).count(), 1);
    let pos = primary.find(&name).expect("named fact");
    let start = primary[..pos]
        .rfind("<ix:nonNumeric ")
        .expect("opening element");
    let close = "</ix:nonNumeric>";
    let end = pos + primary[pos..].find(close).expect("closing element") + close.len();
    let replacement = edit(&primary[start..end]);
    assert_ne!(replacement, &primary[start..end]);
    let mutated = format!("{}{replacement}{}", &primary[..start], &primary[end..]);
    fs::write(path, format!("{}{mutated}{}", &text[..a], &text[b..])).expect("staged edit");
    let output = run_filing(
        &corpus,
        Path::new(&submission_file_name(&m.submission.path)),
        true,
    );
    let json = parse_json(&output);
    assert_eq!(
        json["inline"]["payload_sha256"],
        hex(Sha256::digest(strip_xbrl_transport_wrapper(&mutated)))
    );
    let actual: Vec<_> = findings_of(&json["report"])
        .into_iter()
        .filter(|(id, _)| id.starts_with("SEC."))
        .collect();
    let wanted: Vec<_> = expected
        .iter()
        .map(|&id| (id.to_owned(), level.to_owned()))
        .collect();
    assert_eq!(actual, wanted, "{}", m.primary.filename);
    assert_eq!(json["receipt"]["result"], level);
    assert_eq!(output.status.code(), Some(i32::from(level == "error")));
    json
}

#[test]
fn nil_document_type_fails_both_filings() {
    for pin in [APPLE, BOOT_BARN] {
        check_edit(
            pin,
            "DocumentType",
            |f| {
                let (open, _) = f.split_once('>').expect("opening tag");
                format!(r#"{open} xsi:nil="true"></ix:nonNumeric>"#)
            },
            &["SEC.DEI.NIL"],
            "error",
        );
    }
}

#[test]
fn wrong_form_fails_both_filings() {
    for pin in [APPLE, BOOT_BARN] {
        check_edit(
            pin,
            "DocumentType",
            |f| f.replace("10-K", "10-Q"),
            &["SEC.DEI.DOCUMENT_TYPE"],
            "error",
        );
    }
}

#[test]
fn wrong_context_fails_both_filings_independently_of_dimension_checks() {
    for (pin, context) in [
        (APPLE, "c-181"),
        (
            BOOT_BARN,
            "Duration_12_28_2025_To_3_28_2026_ecd_IndividualAxis_boot_JamesWatkinsMember_r96trsoPkUiSy4pgij8t9g",
        ),
    ] {
        check_edit(
            pin,
            "DocumentType",
            |f| {
                let (open, rest) = f.split_once("contextRef=\"").expect("contextRef");
                let (_, tail) = rest.split_once('"').expect("context end");
                format!(r#"{open}contextRef="{context}"{tail}"#)
            },
            &["SEC.DEI.REQUIRED_CONTEXT"],
            "error",
        );
    }
}

#[test]
fn changed_boot_barn_cik_fails_both_relationships() {
    check_edit(
        BOOT_BARN,
        "EntityCentralIndexKey",
        |f| f.replace("0001610250", "0001610251"),
        &["SEC.DEI.CIK_CONTEXT", "SEC.DEI.CIK_SUBMISSION"],
        "error",
    );
}

#[test]
fn changed_boot_barn_period_is_warning_only() {
    check_edit(
        BOOT_BARN,
        "DocumentPeriodEndDate",
        |f| f.replace("March 28", "March 27"),
        &["SEC.DEI.PERIOD_END"],
        "warning",
    );
}

#[test]
fn rejected_and_unknown_formats_do_not_qualify_raw_text() {
    for (pin, format) in [(APPLE, "stateprovnameen"), (BOOT_BARN, "unsupported531")] {
        let json = check_edit(
            pin,
            "DocumentType",
            |f| {
                f.replacen("<ix:nonNumeric ",
            &format!(r#"<ix:nonNumeric xmlns:ixt-sec="http://www.sec.gov/inlineXBRL/transformation/2015-08-31" format="ixt-sec:{format}" "#),1)
            },
            &["SEC.REQUIRED_FACTS.VALUE_UNVERIFIED"],
            "error",
        );
        assert!(
            findings_of(&json["report"])
                .contains(&("XBRL.INLINE.UNTRANSFORMED_FORMAT".into(), "warning".into()))
        );
    }
}
