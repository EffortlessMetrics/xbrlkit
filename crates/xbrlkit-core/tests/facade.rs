//! What a consumer that depends only on the facade can do. Everything here is
//! named through `xbrlkit_rs`.

use anyhow::Context as _;
use xbrlkit_rs::{
    ContextError, FilingRunInput, NumericError, RunResult, TaxonomyLoader, TaxonomyLoaderError,
    TransformError, assemble_submission, export_json, get_dimensional_members,
    load_packaged_profile, normalize_numeric, parse_contexts, transform_by_name,
    transform_non_numeric, validate_filing,
};

const SUBMISSION: &str = r#"<SEC-DOCUMENT>0000000000-25-000001.txt : 20250101
<SEC-HEADER>0000000000-25-000001.hdr.sgml : 20250101
ACCESSION NUMBER:		0000000000-25-000001
CONFORMED SUBMISSION TYPE:	10-K
PUBLIC DOCUMENT COUNT:		2
CONFORMED PERIOD OF REPORT:	20241231

FILER:
	COMPANY DATA:
		COMPANY CONFORMED NAME:			Example Corp
		CENTRAL INDEX KEY:			0001234567
</SEC-HEADER>
<DOCUMENT>
<TYPE>10-K
<SEQUENCE>1
<FILENAME>example.htm
<TEXT>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:xbrli="http://www.xbrl.org/2003/instance" xmlns:dei="http://xbrl.sec.gov/dei/2024"><body>
<ix:header><ix:references><link:schemaRef xlink:type="simple" xlink:href="example.xsd"/></ix:references><ix:resources>
<xbrli:context id="c1"><xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">0001234567</xbrli:identifier></xbrli:entity><xbrli:period><xbrli:startDate>2024-01-01</xbrli:startDate><xbrli:endDate>2024-12-31</xbrli:endDate></xbrli:period></xbrli:context>
</ix:resources></ix:header>
<ix:nonNumeric name="dei:DocumentType" contextRef="c1">10-K</ix:nonNumeric>
</body></html>
</TEXT>
</DOCUMENT>
<DOCUMENT>
<TYPE>EX-101.SCH
<SEQUENCE>2
<FILENAME>example.xsd
<TEXT>
<XBRL>
<?xml version="1.0" encoding="UTF-8"?>
<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema" targetNamespace="http://example.com/2024"/>
</XBRL>
</TEXT>
</DOCUMENT>
</SEC-DOCUMENT>
"#;

#[test]
fn the_facade_alone_validates_a_submission() -> anyhow::Result<()> {
    let assembly = assemble_submission(SUBMISSION).context("submission assembles")?;
    let profile =
        load_packaged_profile("sec/efm-77/opco").context("the library ships the profile")?;

    let staged = tempfile::tempdir().context("staging directory")?;
    for document in assembly.taxonomy_documents() {
        let content = document.content().context("schema payload")?;
        std::fs::write(staged.path().join(&document.filename), content).context("staged")?;
    }
    let entrypoint = staged.path().join(
        assembly
            .schema_refs()
            .first()
            .context("schema entry point")?,
    );
    let taxonomy = TaxonomyLoader::offline()
        .load(&entrypoint.to_string_lossy())
        .context("filed schema loads")?;

    let report = assembly.report();
    let header = assembly.manifest.filing.header();
    let run = validate_filing(
        &FilingRunInput::new(
            &report,
            &assembly.inline.contexts,
            &assembly.inline.units,
            &taxonomy,
            &profile,
            &[&assembly.inline],
        )
        .with_header(&header),
    );

    // The packaged profile is in force: the filing omits most cover page facts.
    anyhow::ensure!(run.receipt.result == RunResult::Error);
    anyhow::ensure!(
        run.report
            .findings
            .iter()
            .any(|finding| finding.rule_id == "SEC.REQUIRED_FACT.DEI_ENTITYREGISTRANTNAME"),
        "{:?}",
        run.report.findings
    );
    let (json, _) = export_json(&run.report).context("export succeeds")?;
    let exported: serde_json::Value = serde_json::from_str(&json)?;
    let facts = exported
        .get("facts")
        .and_then(serde_json::Value::as_array)
        .context("facts array")?;
    anyhow::ensure!(
        facts.iter().any(|fact| {
            let field = |key: &str| fact.get(key).and_then(serde_json::Value::as_str);
            field("concept") == Some("{http://xbrl.sec.gov/dei/2024}DocumentType")
                && field("context_ref") == Some("c1")
                && field("value") == Some("10-K")
        }),
        "exported facts: {facts:?}"
    );

    Ok(())
}

#[test]
fn error_types_of_re_exported_functions_can_be_matched() -> anyhow::Result<()> {
    let number: Result<_, NumericError> = normalize_numeric("abc", None, None, 1);
    anyhow::ensure!(number.is_err());
    let text: Result<_, TransformError> = transform_by_name("http://example.com", "x", "a");
    anyhow::ensure!(text.is_err());
    anyhow::ensure!(transform_non_numeric("a", Some("ixt:unknown")) == None);
    let contexts: Result<_, ContextError> = parse_contexts("<unclosed");
    anyhow::ensure!(contexts.is_err());
    let taxonomy: Result<_, TaxonomyLoaderError> =
        TaxonomyLoader::offline().load("http://example.com/a.xsd");
    anyhow::ensure!(taxonomy.is_err());

    let assembly = assemble_submission(SUBMISSION).context("submission assembles")?;
    let context = assembly.inline.contexts.get("c1").context("context c1")?;
    anyhow::ensure!(get_dimensional_members(context).is_empty());

    Ok(())
}
