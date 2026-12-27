//! Installed-binary acceptance for the pinned SEC filing corpus.
//!
//! These tests accept the artifact a user actually gets: the compiled binary,
//! a copy of the pinned corpus, no checkout paths and no network. Every
//! expectation comes from the pinned filing manifests and profile, so the
//! evidence a reviewer reads and the assertions the build enforces cannot
//! drift apart.

#[path = "filing_acceptance/required.rs"]
mod required;

use anyhow::Context as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde::Deserialize;
use sha2::{Digest, Sha256};

const APPLE: &str = include_str!("../../../corpus/manifests/sec-aapl-10-k-2026.yaml");
const BOOT_BARN: &str = include_str!("../../../corpus/manifests/sec-boot-barn-10-k-2026.yaml");
const REQUIRED_FACTS: &str = include_str!("../../../profiles/sec/efm-77/opco/required_facts.yaml");

/// The pinned corpus manifest.
#[derive(Debug, Deserialize)]
struct Manifest {
    pack: String,
    dei_year: u16,
    accession: String,
    form: String,
    fiscal_year_end: String,
    submission: SubmissionPin,
    primary: PrimaryPin,
    expected: Expected,
    facts: Vec<ExpectedFact>,
}

#[derive(Debug, Deserialize)]
struct SubmissionPin {
    path: String,
    bytes: u64,
    sha256: String,
    documents: usize,
}

#[derive(Debug, Deserialize)]
struct PrimaryPin {
    filename: String,
    payload_bytes: usize,
    payload_sha256: String,
    contexts: usize,
    units: usize,
    hidden_facts: usize,
}

#[derive(Debug, Deserialize)]
struct Expected {
    fact_count: usize,
    receipt_result: String,
    exit_code: i32,
    findings: Vec<ExpectedFinding>,
}

#[derive(Debug, Deserialize)]
struct ExpectedFinding {
    rule: String,
    severity: String,
    /// Exact message, pinned where the message carries the finding's scope.
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ExpectedFact {
    concept: String,
    context_ref: String,
    unit_ref: Option<String>,
    value: String,
}

fn manifest(source: &str) -> Manifest {
    serde_yaml::from_str(source).expect("corpus manifest parses")
}

#[derive(Deserialize)]
struct CorpusLock {
    packs: Vec<Pack>,
}

#[derive(Deserialize)]
struct Pack {
    id: String,
    artifacts: Vec<Artifact>,
}

#[derive(Deserialize)]
struct Artifact {
    path: String,
    files: Option<usize>,
    bytes: Option<u64>,
    manifest_sha256: Option<String>,
}

#[derive(Deserialize)]
struct RequiredFacts {
    required_facts: Vec<String>,
}

/// A throwaway directory holding one copy of the pinned corpus.
///
/// The binary runs with this directory as its working directory and only
/// relative paths, so nothing can reach back into the checkout.
struct StagedCorpus {
    dir: tempfile::TempDir,
}

impl StagedCorpus {
    fn stage(manifest: &Manifest) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let submission_name = submission_file_name(&manifest.submission.path);
        let source = repo_root().join(&manifest.submission.path);
        fs::copy(&source, dir.path().join(&submission_name)).expect("copy submission");
        let pack_root = source.parent().expect("pack root");
        copy_tree(
            &pack_root.join("taxonomy-cache"),
            &dir.path().join("taxonomy-cache"),
        );
        Self { dir }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn submission(&self, manifest: &Manifest) -> PathBuf {
        self.path()
            .join(submission_file_name(&manifest.submission.path))
    }
}

fn submission_file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .expect("submission file name")
        .to_string_lossy()
        .into_owned()
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("repository root")
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("create directory");
    for entry in fs::read_dir(from).expect("read directory") {
        let entry = entry.expect("directory entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("copy file");
        }
    }
}

fn hex(digest: impl AsRef<[u8]>) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for byte in digest.as_ref() {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Runs the installed binary against a staged submission.
fn run_filing(corpus: &StagedCorpus, submission: &Path, json: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_xbrlkit-cli"));
    command
        .current_dir(corpus.path())
        .arg("validate-filing")
        .arg(submission)
        .arg("--taxonomy-cache")
        .arg("taxonomy-cache");
    if json {
        command.arg("--json");
    }
    command.output().expect("running xbrlkit-cli")
}

fn cache_manifest_digest(root: &Path) -> String {
    let mut entries: Vec<(String, String)> = Vec::new();
    for entry in fs::read_dir(root).expect("read cache") {
        let entry = entry.expect("entry");
        if !entry.file_type().expect("type").is_file() {
            continue;
        }
        let bytes = fs::read(entry.path()).expect("read cache file");
        entries.push((
            entry.file_name().to_string_lossy().into_owned(),
            hex(Sha256::digest(&bytes)),
        ));
    }
    entries.sort();
    let mut listing = String::new();
    for (name, digest) in &entries {
        listing.push_str(name);
        listing.push(' ');
        listing.push_str(digest);
        listing.push('\n');
    }
    hex(Sha256::digest(listing.as_bytes()))
}
fn parse_json(output: &Output) -> serde_json::Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout is not JSON ({error}); stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn findings_of(report: &serde_json::Value) -> Vec<(String, String)> {
    report["findings"]
        .as_array()
        .expect("findings array")
        .iter()
        .map(|finding| {
            (
                finding["rule_id"].as_str().expect("rule_id").to_string(),
                finding["severity"].as_str().expect("severity").to_string(),
            )
        })
        .collect()
}

#[test]
fn pinned_v78_apple_filing_validates_from_a_copied_corpus() -> anyhow::Result<()> {
    assert_pinned_filing(&manifest(APPLE))?;

    Ok(())
}

#[test]
fn pinned_v77_boot_barn_filing_validates_from_a_copied_corpus() -> anyhow::Result<()> {
    assert_pinned_filing(&manifest(BOOT_BARN))?;

    Ok(())
}

fn assert_pinned_filing(manifest: &Manifest) -> anyhow::Result<()> {
    let corpus = StagedCorpus::stage(manifest);
    let bytes = fs::read(corpus.submission(manifest)).context("read submission")?;
    anyhow::ensure!(bytes.len() as u64 == manifest.submission.bytes);
    anyhow::ensure!(hex(Sha256::digest(&bytes)) == manifest.submission.sha256);

    let lock: CorpusLock = serde_yaml::from_str(include_str!("../../../corpus/corpus.lock"))
        .context("corpus.lock parses")?;
    let (submission_root, _) = manifest
        .submission
        .path
        .rsplit_once('/')
        .context("submission root")?;
    let pin_path = format!("{submission_root}/taxonomy-cache");
    let pin = lock
        .packs
        .iter()
        .find(|pack| pack.id == manifest.pack)
        .context("locked corpus pack")?
        .artifacts
        .iter()
        .find(|artifact| artifact.path == pin_path)
        .context("locked taxonomy cache")?;
    let cache = corpus.path().join("taxonomy-cache");
    anyhow::ensure!(
        cache_manifest_digest(&cache) == pin.manifest_sha256.as_deref().context("cache SHA-256")?
    );
    let entries: Vec<_> = fs::read_dir(&cache)
        .context("read cache")?
        .collect::<Result<_, _>>()
        .context("cache entries")?;
    anyhow::ensure!(entries.len() == pin.files.context("cache file count")?);
    let mut bytes = 0_u64;
    for entry in entries {
        anyhow::ensure!(
            entry.file_type()?.is_file(),
            "not a file: {}",
            entry.path().display()
        );
        bytes = bytes
            .checked_add(entry.metadata()?.len())
            .context("cache size overflow")?;
    }
    anyhow::ensure!(bytes == pin.bytes.context("cache byte count")?);

    let output = run_filing(
        &corpus,
        Path::new(&submission_file_name(&manifest.submission.path)),
        true,
    );
    anyhow::ensure!(
        output.status.code() == Some(manifest.expected.exit_code),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json = parse_json(&output);

    assert_identity(&json, manifest);
    assert_expected_facts(&json, manifest);
    assert_required_facts(&json, manifest);
    assert_verdict(&json, manifest)?;

    Ok(())
}

/// Filing identity, the primary member and its payload digest.
fn assert_identity(json: &serde_json::Value, manifest: &Manifest) {
    assert_eq!(
        json["manifest"]["filing"]["accession"].as_str(),
        Some(manifest.accession.as_str())
    );
    assert_eq!(
        json["manifest"]["filing"]["form"].as_str(),
        Some(manifest.form.as_str())
    );
    let period = manifest.fiscal_year_end.replace('-', "");
    assert_eq!(
        json["manifest"]["filing"]["period_of_report"].as_str(),
        Some(period.as_str())
    );
    assert_eq!(
        json["manifest"]["documents"]
            .as_array()
            .expect("documents")
            .len(),
        manifest.submission.documents
    );
    assert_eq!(
        json["inline"]["primary"].as_str(),
        Some(manifest.primary.filename.as_str())
    );
    assert_eq!(
        json["inline"]["payload_bytes"].as_u64(),
        Some(manifest.primary.payload_bytes as u64)
    );
    assert_eq!(
        json["inline"]["payload_sha256"].as_str(),
        Some(manifest.primary.payload_sha256.as_str())
    );
    assert_eq!(
        json["inline"]["contexts"].as_u64(),
        Some(manifest.primary.contexts as u64)
    );
    assert_eq!(
        json["inline"]["units"].as_u64(),
        Some(manifest.primary.units as u64)
    );
    assert_eq!(
        json["inline"]["hidden_facts"].as_u64(),
        Some(manifest.primary.hidden_facts as u64)
    );
    assert_eq!(
        json["report"]["members"],
        serde_json::json!([manifest.primary.filename])
    );
}

/// Representative concept/context/unit/value tuples, checked against the SEC's
/// own rendered statements when the manifest was pinned.
fn assert_expected_facts(json: &serde_json::Value, manifest: &Manifest) {
    let facts = json["report"]["facts"].as_array().expect("facts");
    for expected in &manifest.facts {
        let matching: Vec<&serde_json::Value> = facts
            .iter()
            .filter(|fact| {
                fact["concept"].as_str() == Some(expected.concept.as_str())
                    && fact["context_ref"].as_str() == Some(expected.context_ref.as_str())
                    && fact["unit_ref"].as_str() == expected.unit_ref.as_deref()
            })
            .collect();
        assert!(
            !matching.is_empty(),
            "no fact for {} in {}",
            expected.concept,
            expected.context_ref
        );
        for fact in matching {
            assert_eq!(
                fact["value"].as_str(),
                Some(expected.value.as_str()),
                "value of {} in {}",
                expected.concept,
                expected.context_ref
            );
        }
    }
}

/// Every profile-required fact resolved through the instance prefix map.
fn assert_required_facts(json: &serde_json::Value, manifest: &Manifest) {
    for finding in findings_of(&json["report"]) {
        assert!(
            !finding.0.starts_with("SEC.REQUIRED_FACT."),
            "required fact missing: {finding:?}"
        );
    }
    let facts = json["report"]["facts"].as_array().expect("facts");
    let present: Vec<&str> = facts
        .iter()
        .filter_map(|fact| fact["concept"].as_str())
        .collect();
    let required: RequiredFacts =
        serde_yaml::from_str(REQUIRED_FACTS).expect("required facts profile parses");
    assert_eq!(required.required_facts.len(), 14);
    for fact in required.required_facts {
        let local = fact.strip_prefix("dei:").expect("SEC DEI fact");
        let expanded = format!("{{http://xbrl.sec.gov/dei/{}}}{local}", manifest.dei_year);
        assert!(
            present.contains(&expanded.as_str()),
            "required fact {expanded} is not in the report"
        );
    }
}

/// The digest of the taxonomy documents recorded in the receipt.
fn taxonomy_note(json: &serde_json::Value) -> Option<&str> {
    json.pointer("/receipt/notes")?
        .as_array()?
        .iter()
        .find_map(|note| note.as_str()?.strip_prefix("taxonomy: sha256 "))
}

/// Findings, receipt and exit status agree with the pinned expectation.
fn assert_verdict(json: &serde_json::Value, manifest: &Manifest) -> anyhow::Result<()> {
    let expected: Vec<(String, String)> = manifest
        .expected
        .findings
        .iter()
        .map(|finding| (finding.rule.clone(), finding.severity.clone()))
        .collect();
    anyhow::ensure!(findings_of(&json["report"]) == expected);
    let findings = json["report"]["findings"].as_array().context("findings")?;
    for (finding, expected) in findings.iter().zip(&manifest.expected.findings) {
        if let Some(message) = &expected.message {
            anyhow::ensure!(finding["message"].as_str() == Some(message.as_str()));
        }
    }
    anyhow::ensure!(
        json["receipt"]["result"].as_str() == Some(manifest.expected.receipt_result.as_str())
    );
    anyhow::ensure!(json["receipt"]["kind"].as_str() == Some("validation.report"));
    let notes = json["receipt"]["notes"].as_array().context("notes")?;
    anyhow::ensure!(
        notes.iter().any(|note| {
            note.as_str()
                .is_some_and(|text| text == "profile: sec/efm-77/opco be4493c6f0cf42ee3be7f3f7a55438cac20f8f686a063c5039a0f1ee281a227a")
        }),
        "receipt is not bound to the exact profile digest: {notes:?}"
    );
    anyhow::ensure!(
        taxonomy_note(json).is_some_and(|digest| digest.len() == 64),
        "receipt does not identify the taxonomy content: {notes:?}"
    );
    let facts = json["report"]["facts"].as_array().context("facts")?;
    anyhow::ensure!(facts.len() == manifest.expected.fact_count);
    let subject = format!("{} facts in 1 member(s)", facts.len());
    anyhow::ensure!(json["receipt"]["subject"].as_str() == Some(subject.as_str()));

    Ok(())
}

#[test]
fn truncated_submission_is_rejected_without_a_report() {
    let manifest = manifest(APPLE);
    let corpus = StagedCorpus::stage(&manifest);

    let bytes = fs::read(corpus.submission(&manifest)).expect("read submission");
    fs::write(corpus.submission(&manifest), &bytes[..1_000_000])
        .expect("write truncated submission");

    let output = run_filing(
        &corpus,
        Path::new(&submission_file_name(&manifest.submission.path)),
        true,
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(
        output.stdout.is_empty(),
        "a rejected submission must not produce a report: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("malformed submission"),
        "unexpected error: {stderr}"
    );
}
#[test]
fn missing_required_dei_fact_is_reported_as_an_error() {
    let manifest = manifest(APPLE);
    let corpus = StagedCorpus::stage(&manifest);

    let submission = corpus.submission(&manifest);
    let text = fs::read_to_string(&submission).expect("read submission");
    let (start, end) = primary_payload_range(&text, &manifest.primary.filename);
    let mut payload = text[start..end].to_string();
    assert_eq!(payload.matches("name=\"dei:DocumentType\"").count(), 1);
    payload = payload.replace(
        "name=\"dei:DocumentType\"",
        "name=\"dei:DocumentTypeRemoved\"",
    );
    let mutated = format!("{}{}{}", &text[..start], payload, &text[end..]);
    fs::write(&submission, mutated).expect("write mutated submission");

    let output = run_filing(
        &corpus,
        Path::new(&submission_file_name(&manifest.submission.path)),
        true,
    );
    assert_eq!(output.status.code(), Some(1));
    let json = parse_json(&output);

    let findings = findings_of(&json["report"]);
    assert!(
        findings.contains(&(
            "SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE".to_string(),
            "error".to_string()
        )),
        "missing required fact was not reported: {findings:?}"
    );
    assert!(
        !findings.contains(&("SEC.INLINE.NO_IX_FRACTION".to_string(), "error".to_string())),
        "banned element must not be reported here: {findings:?}"
    );
    assert_eq!(
        json["report"]["facts"].as_array().expect("facts").len(),
        1242
    );
    assert_eq!(json["receipt"]["result"].as_str(), Some("error"));
    let notes = json["receipt"]["notes"].as_array().expect("notes");
    assert!(
        notes.iter().any(|note| {
            note.as_str()
                .is_some_and(|text| text == "profile: sec/efm-77/opco be4493c6f0cf42ee3be7f3f7a55438cac20f8f686a063c5039a0f1ee281a227a")
        }),
        "receipt is not bound to the exact profile digest: {notes:?}"
    );
}

#[test]
fn invalid_typed_dimension_value_is_reported_as_an_error() -> anyhow::Result<()> {
    let manifest = manifest(APPLE);
    let corpus = StagedCorpus::stage(&manifest);

    // The axis is an xbrli:stringItemType; its us-gaap domain element is a date.
    let submission = corpus.submission(&manifest);
    let text = fs::read_to_string(&submission).context("read submission")?;
    let (start, end) = primary_payload_range(&text, &manifest.primary.filename);
    let value = "<us-gaap:date.domain>2029-09-30<";
    let original = text.get(start..end).context("primary payload")?;
    anyhow::ensure!(original.contains(value));
    let payload = original.replace(value, "<us-gaap:date.domain>not-a-date<");
    let mutated = format!(
        "{}{}{}",
        text.get(..start).context("prefix")?,
        payload,
        text.get(end..).context("suffix")?
    );
    fs::write(&submission, mutated).context("write mutated submission")?;

    let output = run_filing(
        &corpus,
        Path::new(&submission_file_name(&manifest.submission.path)),
        true,
    );
    anyhow::ensure!(output.status.code() == Some(1));
    let findings = findings_of(parse_json(&output).get("report").context("report")?);
    anyhow::ensure!(
        findings.contains(&(
            "XBRL.DIMENSION.INVALID_TYPED_VALUE".to_string(),
            "error".to_string()
        )),
        "invalid typed value was not reported: {findings:?}"
    );

    Ok(())
}

#[test]
fn banned_ix_fraction_is_reported_as_an_error() {
    let manifest = manifest(APPLE);
    let corpus = StagedCorpus::stage(&manifest);

    let submission = corpus.submission(&manifest);
    let text = fs::read_to_string(&submission).expect("read submission");
    let (start, end) = primary_payload_range(&text, &manifest.primary.filename);
    let mut payload = text[start..end].to_string();
    assert_eq!(payload.matches("</body>").count(), 1);
    payload = payload.replace(
        "</body>",
        "<ix:fraction name=\"us-gaap:Assets\" contextRef=\"c-1\" unitRef=\"usd\" \
         numerator=\"1\" denominator=\"2\"></ix:fraction></body>",
    );
    let mutated = format!("{}{}{}", &text[..start], payload, &text[end..]);
    fs::write(&submission, mutated).expect("write mutated submission");

    let output = run_filing(
        &corpus,
        Path::new(&submission_file_name(&manifest.submission.path)),
        true,
    );
    assert_eq!(output.status.code(), Some(1));
    let json = parse_json(&output);

    let findings = findings_of(&json["report"]);
    assert!(
        findings.contains(&("SEC.INLINE.NO_IX_FRACTION".to_string(), "error".to_string())),
        "banned element was not reported: {findings:?}"
    );
    assert!(
        !findings.contains(&(
            "SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE".to_string(),
            "error".to_string()
        )),
        "required fact must not be reported here: {findings:?}"
    );
    assert_eq!(
        json["report"]["facts"].as_array().expect("facts").len(),
        1242
    );
    assert_eq!(json["receipt"]["result"].as_str(), Some("error"));
}

fn required_dei_cache(corpus: &StagedCorpus, manifest: &Manifest) -> PathBuf {
    let url = format!(
        "https://xbrl.sec.gov/dei/{0}/dei-{0}.xsd",
        manifest.dei_year
    );
    let cache = corpus
        .path()
        .join("taxonomy-cache")
        .join(format!("{}.taxonomy", hex(Sha256::digest(url))));
    assert!(
        cache.is_file(),
        "pinned DEI import missing from staged corpus"
    );
    cache
}

fn assert_taxonomy_rejected(
    corpus: &StagedCorpus,
    manifest: &Manifest,
    detail: &str,
) -> anyhow::Result<()> {
    let output = run_filing(
        corpus,
        Path::new(&submission_file_name(&manifest.submission.path)),
        true,
    );
    let json = parse_json(&output);
    anyhow::ensure!(
        output.status.code() == Some(1),
        "{:?}",
        json["report"]["findings"]
    );
    anyhow::ensure!(json["receipt"]["result"].as_str() == Some("error"));
    anyhow::ensure!(taxonomy_note(&json) == None);
    let taxonomy_findings: Vec<_> = json["report"]["findings"]
        .as_array()
        .context("findings")?
        .iter()
        .filter(|finding| finding["rule_id"] == "XBRL.TAXONOMY.UNRESOLVED")
        .collect();
    anyhow::ensure!(taxonomy_findings.len() == 1);
    let finding = taxonomy_findings[0];
    anyhow::ensure!(finding["severity"] == "error");
    let message = finding
        .get("message")
        .and_then(serde_json::Value::as_str)
        .context("message")?;
    anyhow::ensure!(
        message.contains(detail),
        "{message:?} does not mention {detail:?}"
    );

    Ok(())
}

#[test]
fn missing_required_taxonomy_cache_entry_fails_validation() -> anyhow::Result<()> {
    for source in [APPLE, BOOT_BARN] {
        let manifest = manifest(source);
        let corpus = StagedCorpus::stage(&manifest);
        fs::remove_file(required_dei_cache(&corpus, &manifest)).context("remove DEI schema")?;
        let url = format!(
            "https://xbrl.sec.gov/dei/{0}/dei-{0}.xsd",
            manifest.dei_year
        );
        assert_taxonomy_rejected(&corpus, &manifest, &url)?;
    }

    Ok(())
}

#[test]
fn malformed_required_taxonomy_cache_entry_fails_validation() -> anyhow::Result<()> {
    let manifest = manifest(APPLE);
    let corpus = StagedCorpus::stage(&manifest);
    fs::write(required_dei_cache(&corpus, &manifest), b"<xs:schema")
        .context("replace DEI schema with malformed XML")?;
    assert_taxonomy_rejected(&corpus, &manifest, "xml parse error")?;

    Ok(())
}

#[test]
fn unrelated_schema_cannot_satisfy_required_taxonomy_import() -> anyhow::Result<()> {
    let manifest = manifest(APPLE);
    let corpus = StagedCorpus::stage(&manifest);
    fs::write(required_dei_cache(&corpus, &manifest),
        br#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:unrelated"/>"#)
        .context("replace with a valid but unrelated schema")?;
    assert_taxonomy_rejected(&corpus, &manifest, "expected imported namespace")?;

    Ok(())
}

#[test]
fn missing_declared_schema_does_not_fall_back_to_another_submission_schema() -> anyhow::Result<()> {
    let manifest = manifest(APPLE);
    let corpus = StagedCorpus::stage(&manifest);
    let submission = corpus.submission(&manifest);
    let text = fs::read_to_string(&submission).context("read submission")?;
    let (start, end) = primary_payload_range(&text, &manifest.primary.filename);
    let payload = &text[start..end];
    let declared = "xlink:href=\"aapl-20260926.xsd\"";
    anyhow::ensure!(payload.matches(declared).count() == 1);
    let mutated = payload.replace(declared, "xlink:href=\"not-in-submission.xsd\"");
    fs::write(
        submission,
        format!("{}{}{}", &text[..start], mutated, &text[end..]),
    )
    .context("write mutated submission")?;
    assert_taxonomy_rejected(&corpus, &manifest, "not-in-submission.xsd")?;

    Ok(())
}

#[test]
fn filed_schema_cannot_reference_files_outside_the_submission() -> anyhow::Result<()> {
    let manifest = manifest(APPLE);
    let corpus = StagedCorpus::stage(&manifest);
    // The submission is staged one level below the system temp directory, so
    // `../<name>` from the filed schema reaches this existing file.
    let outside = tempfile::Builder::new()
        .suffix("_def.xml")
        .tempfile()
        .context("outside file")?;
    fs::write(
        outside.path(),
        r#"<link:linkbase xmlns:link="http://www.xbrl.org/2003/linkbase"/>"#,
    )
    .context("write outside linkbase")?;
    let name = outside
        .path()
        .file_name()
        .context("name")?
        .to_string_lossy();

    let submission = corpus.submission(&manifest);
    let text = fs::read_to_string(&submission).context("read submission")?;
    let filed = "xlink:href=\"aapl-20260926_def.xml\"";
    anyhow::ensure!(text.matches(filed).count() == 1);
    fs::write(
        submission,
        text.replace(filed, &format!("xlink:href=\"../{name}\"")),
    )
    .context("write mutated submission")?;
    assert_taxonomy_rejected(&corpus, &manifest, "outside the permitted directory")?;

    Ok(())
}

/// Byte range of the primary member's `<TEXT>` payload inside the submission.
fn primary_payload_range(submission: &str, filename: &str) -> (usize, usize) {
    let document = submission
        .find(&format!("<FILENAME>{filename}"))
        .expect("primary document block");
    let start = submission[document..]
        .find("<TEXT>")
        .map(|offset| document + offset + "<TEXT>".len())
        .expect("primary <TEXT> start");
    let end = submission[start..]
        .find("</TEXT>")
        .map(|offset| start + offset)
        .expect("primary <TEXT> end");
    (start, end)
}
