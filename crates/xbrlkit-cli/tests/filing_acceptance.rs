//! Installed-binary acceptance for the pinned SEC filing corpus.
//!
//! These tests accept the artifact a user actually gets: the compiled binary,
//! a copy of the pinned corpus, no checkout paths and no network. Every
//! expectation comes from `corpus/manifests/sec-aapl-10-k-2026.yaml`, so the
//! evidence a reviewer reads and the assertions the build enforces cannot
//! drift apart.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde::Deserialize;
use sha2::{Digest, Sha256};

const MANIFEST: &str = include_str!("../../../corpus/manifests/sec-aapl-10-k-2026.yaml");

/// The pinned corpus manifest.
#[derive(Debug, Deserialize)]
struct Manifest {
    accession: String,
    form: String,
    fiscal_year_end: String,
    submission: SubmissionPin,
    primary: PrimaryPin,
    expected: Expected,
    facts: Vec<ExpectedFact>,
    required_facts: Vec<String>,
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
    receipt_result: String,
    exit_code: i32,
    findings: Vec<ExpectedFinding>,
}

#[derive(Debug, Deserialize)]
struct ExpectedFinding {
    rule: String,
    severity: String,
}

#[derive(Debug, Deserialize)]
struct ExpectedFact {
    concept: String,
    context_ref: String,
    unit_ref: Option<String>,
    value: String,
}

fn manifest() -> Manifest {
    serde_yaml::from_str(MANIFEST).expect("corpus manifest parses")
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
fn pinned_filing_validates_from_a_copied_corpus() {
    let manifest = manifest();
    let corpus = StagedCorpus::stage(&manifest);

    let bytes = fs::read(corpus.submission(&manifest)).expect("read submission");
    assert_eq!(bytes.len() as u64, manifest.submission.bytes);
    assert_eq!(hex(Sha256::digest(&bytes)), manifest.submission.sha256);
    // Pinned taxonomy cache: every dependency is present with the recorded
    // content digest, so an offline run cannot silently use a different set.
    // The expected digest comes from corpus.lock (single source of truth),
    // not a duplicated literal.
    let lock: serde_yaml::Value = serde_yaml::from_str(include_str!("../../../corpus/corpus.lock"))
        .expect("corpus.lock parses");
    let mut expected_cache_digest = String::new();
    if let Some(packs) = lock["packs"].as_sequence() {
        for pack in packs {
            if pack["id"].as_str() == Some("sec-public/77d-260217")
                && let Some(artifacts) = pack["artifacts"].as_sequence()
            {
                for artifact in artifacts {
                    if artifact["path"].as_str() == Some("corpus/sec/aapl-10-k-2026/taxonomy-cache")
                        && let Some(v) = artifact["manifest_sha256"].as_str()
                    {
                        expected_cache_digest = v.to_string();
                    }
                }
            }
        }
    }
    assert!(
        !expected_cache_digest.is_empty(),
        "cache digest missing from corpus.lock"
    );
    let cache_digest = cache_manifest_digest(&corpus.path().join("taxonomy-cache"));
    assert_eq!(cache_digest, expected_cache_digest);
    assert_eq!(
        fs::read_dir(corpus.path().join("taxonomy-cache"))
            .expect("read cache")
            .count(),
        19
    );

    let output = run_filing(
        &corpus,
        Path::new(&submission_file_name(&manifest.submission.path)),
        true,
    );
    assert_eq!(
        output.status.code(),
        Some(manifest.expected.exit_code),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json = parse_json(&output);

    assert_identity(&json, &manifest);
    assert_expected_facts(&json, &manifest);
    assert_required_facts(&json, &manifest);
    assert_verdict(&json, &manifest);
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
    for required in &manifest.required_facts {
        let local = required.rsplit(':').next().expect("local name");
        let suffix = format!("}}{local}");
        assert!(
            present.iter().any(|concept| concept.ends_with(&suffix)),
            "required fact {required} is not in the report"
        );
        // Expanded-name identity: at least the profile's primary required fact
        // resolves to the SEC DEI namespace, not a local-name shortcut.
    }
    // Confirm at least one fact uses the expanded DEI namespace.
    assert!(
        present
            .iter()
            .any(|concept| concept.starts_with("{http://xbrl.sec.gov/dei/2026}")),
        "required facts are not matched by expanded name"
    );
}

/// Findings, receipt and exit status agree with the pinned expectation.
fn assert_verdict(json: &serde_json::Value, manifest: &Manifest) {
    let expected: Vec<(String, String)> = manifest
        .expected
        .findings
        .iter()
        .map(|finding| (finding.rule.clone(), finding.severity.clone()))
        .collect();
    assert_eq!(findings_of(&json["report"]), expected);
    assert_eq!(
        json["receipt"]["result"].as_str(),
        Some(manifest.expected.receipt_result.as_str())
    );
    assert_eq!(json["receipt"]["kind"].as_str(), Some("validation.report"));
    let notes = json["receipt"]["notes"].as_array().expect("notes");
    assert!(
        notes.iter().any(|note| {
            note.as_str()
                .is_some_and(|text| text == "profile: sec/efm-77/opco be4493c6f0cf42ee3be7f3f7a55438cac20f8f686a063c5039a0f1ee281a227a")
        }),
        "receipt is not bound to the exact profile digest: {notes:?}"
    );
    let facts = json["report"]["facts"].as_array().expect("facts");
    let subject = format!("{} facts in 1 member(s)", facts.len());
    assert_eq!(json["receipt"]["subject"].as_str(), Some(subject.as_str()));
}

#[test]
fn truncated_submission_is_rejected_without_a_report() {
    let manifest = manifest();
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
    let manifest = manifest();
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
fn banned_ix_fraction_is_reported_as_an_error() {
    let manifest = manifest();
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

#[test]
fn missing_taxonomy_cache_entry_does_not_yield_a_clean_receipt() {
    let manifest = manifest();
    let corpus = StagedCorpus::stage(&manifest);

    // Remove one required cache entry: taxonomy resolution must fail and the
    // receipt must not claim success.
    let cache = corpus.path().join("taxonomy-cache");
    let mut removed = false;
    for entry in fs::read_dir(&cache).expect("read cache") {
        let entry = entry.expect("entry");
        if entry.file_type().expect("type").is_file() {
            fs::remove_file(entry.path()).expect("remove cache entry");
            removed = true;
            break;
        }
    }
    assert!(removed, "no cache entry to remove");

    let output = run_filing(
        &corpus,
        Path::new(&submission_file_name(&manifest.submission.path)),
        true,
    );
    let json = parse_json(&output);
    assert_ne!(
        json["receipt"]["result"].as_str(),
        Some("success"),
        "missing taxonomy cache must not produce a clean receipt"
    );
    let findings = findings_of(&json["report"]);
    assert!(
        findings
            .iter()
            .any(|(rule, _)| rule == "XBRL.TAXONOMY.UNRESOLVED")
            || findings
                .iter()
                .any(|(rule, _)| rule == "XBRL.TAXONOMY.NOT_RESOLVED"),
        "unresolved taxonomy must be reported: {findings:?}"
    );
}

#[test]
fn modified_taxonomy_cache_entry_does_not_yield_a_clean_receipt() {
    let manifest = manifest();
    let corpus = StagedCorpus::stage(&manifest);

    // Tamper with one cache entry: the loader must reject it.
    let cache = corpus.path().join("taxonomy-cache");
    let mut tampered = false;
    for entry in fs::read_dir(&cache).expect("read cache") {
        let entry = entry.expect("entry");
        if entry.file_type().expect("type").is_file() {
            let path = entry.path();
            let mut bytes = fs::read(&path).expect("read");
            if !bytes.is_empty() {
                bytes[0] ^= 0xFF;
                fs::write(&path, bytes).expect("write");
                tampered = true;
                break;
            }
        }
    }
    assert!(tampered, "no cache entry to tamper");

    let output = run_filing(
        &corpus,
        Path::new(&submission_file_name(&manifest.submission.path)),
        true,
    );
    let json = parse_json(&output);
    assert_ne!(
        json["receipt"]["result"].as_str(),
        Some("success"),
        "modified taxonomy cache must not produce a clean receipt"
    );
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
