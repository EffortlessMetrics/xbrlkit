//! Process-level contract of the CLI: exit codes, stdout failures and the
//! diagnostics for unusable input.

use anyhow::Context as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const PROFILE: &str = "sec/efm-77/opco";

fn cli(args: &[&str]) -> anyhow::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_xbrlkit-cli"))
        .args(args)
        .output()
        .context("running xbrlkit-cli")
}

#[test]
fn version_identifies_the_installed_package() -> anyhow::Result<()> {
    for flag in ["--version", "-V"] {
        let out = cli(&[flag])?;
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(stderr(&out), "");
        assert_eq!(
            String::from_utf8(out.stdout)?.trim_end(),
            concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"))
        );
    }
    Ok(())
}

/// Runs with a stdout whose reader is already gone.
fn cli_with_closed_stdout(args: &[&str]) -> anyhow::Result<Output> {
    let (reader, writer) = std::io::pipe().context("pipe")?;
    drop(reader);
    Command::new(env!("CARGO_BIN_EXE_xbrlkit-cli"))
        .args(args)
        .stdout(writer)
        .stderr(Stdio::piped())
        .output()
        .context("running xbrlkit-cli")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn fixture(path: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic")
        .join(path)
        .to_string_lossy()
        .into_owned()
}

fn write(dir: &tempfile::TempDir, name: &str, content: impl AsRef<[u8]>) -> anyhow::Result<String> {
    let path: PathBuf = dir.path().join(name);
    fs::write(&path, content).context("write input")?;
    Ok(path.to_string_lossy().into_owned())
}

/// A complete submission whose extension schema has the given body.
fn submission(schema_body: &str) -> String {
    format!(
        r#"<SEC-DOCUMENT>0000000001-26-000001.txt : 20260101
<SEC-HEADER>
ACCESSION NUMBER: 0000000001-26-000001
CONFORMED SUBMISSION TYPE: 10-K
CONFORMED PERIOD OF REPORT: 20251231
CENTRAL INDEX KEY: 0000000001
</SEC-HEADER>
<DOCUMENT>
<TYPE>10-K
<SEQUENCE>1
<FILENAME>example.htm
<TEXT>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:link="http://www.xbrl.org/2003/linkbase" xmlns:xlink="http://www.w3.org/1999/xlink"><body><ix:header><ix:references><link:schemaRef xlink:type="simple" xlink:href="example.xsd"/></ix:references></ix:header></body></html>
</TEXT>
</DOCUMENT>
<DOCUMENT>
<TYPE>EX-101.SCH
<SEQUENCE>2
<FILENAME>example.xsd
<TEXT>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:example">{schema_body}</xs:schema>
</TEXT>
</DOCUMENT>
</SEC-DOCUMENT>
"#
    )
}

const INSTANCE: &str = r#"<xbrli:xbrl xmlns:xbrli="http://www.xbrl.org/2003/instance"><xbrli:context id="c1"><xbrli:entity><xbrli:identifier scheme="http://www.sec.gov/CIK">0000000001</xbrli:identifier></xbrli:entity><xbrli:period><xbrli:instant>2025-12-31</xbrli:instant></xbrli:period></xbrli:context></xbrli:xbrl>"#;
const SCHEMA: &str =
    r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:example"/>"#;

#[test]
fn a_run_without_a_result_exits_2_and_an_error_verdict_exits_1() -> anyhow::Result<()> {
    let dir = tempfile::tempdir().context("temp dir")?;
    let valid = write(&dir, "valid.txt", submission(""))?;
    let not_utf8 = write(&dir, "latin1.txt", b"caf\xe9")?;
    let junk = write(&dir, "junk.txt", "not a filing")?;
    let missing = dir.path().join("missing.txt");
    let missing = missing.to_str().context("UTF-8 path")?;
    let empty_root = dir.path().to_str().context("UTF-8 path")?;
    let member = fixture("inline/ixds-single-file-01/member-a.html");
    let fraction = fixture("sec/inline/ix-fraction-01/member-a.html");

    let cases: &[(&[&str], i32)] = &[
        (&["validate-filing", missing], 2),
        (&["validate-filing", &not_utf8], 2),
        (&["validate-filing", &junk], 2),
        (&["validate-filing", &valid, "--profile", "no/such"], 2),
        (
            &["validate-filing", &valid, "--profile-root", empty_root],
            2,
        ),
        // The same submission assembles and is judged: a verdict, not a failure.
        (&["validate-filing", &valid], 1),
        (&["validate-fixture", "--profile", PROFILE, missing], 2),
        (&["validate-fixture", "--profile", PROFILE, &not_utf8], 2),
        (&["validate-fixture", "--profile", "no/such", &member], 2),
        (&["validate-fixture", "--profile", PROFILE, &member], 0),
        (&["validate-fixture", "--profile", PROFILE, &fraction], 1),
        (&["describe-profile", "--profile", "no/such"], 2),
        (&["inspect-submission", missing], 2),
        (&["inspect-submission", &junk], 2),
        (&["inspect-contexts", missing], 2),
        (&["inspect-contexts", &junk], 2),
        (&["inspect-taxonomy", missing], 2),
    ];
    for (args, expected) in cases {
        let output = cli(args)?;
        let stderr = stderr(&output);
        anyhow::ensure!(
            output.status.code() == Some(*expected),
            "{args:?}; stderr: {stderr}"
        );
        if *expected == 2 {
            anyhow::ensure!(output.stdout.is_empty(), "{args:?} wrote a result");
            anyhow::ensure!(!stderr.is_empty(), "{args:?} gave no reason");
        }
    }

    Ok(())
}

#[test]
fn exit_codes_are_documented_in_help() -> anyhow::Result<()> {
    for args in [
        &["--help"][..],
        &["validate-filing", "--help"],
        &["validate-fixture", "--help"],
    ] {
        let output = cli(args)?;
        let help = String::from_utf8_lossy(&output.stdout);
        anyhow::ensure!(help.contains("Exit codes:"), "{args:?}: {help}");
    }

    Ok(())
}

#[test]
fn a_closed_stdout_keeps_the_exit_code_and_is_quiet() -> anyhow::Result<()> {
    let dir = tempfile::tempdir().context("temp dir")?;
    let filing = write(&dir, "filing.txt", submission(""))?;
    let instance = write(&dir, "instance.xml", INSTANCE)?;
    let schema = write(&dir, "schema.xsd", SCHEMA)?;
    let member = fixture("inline/ixds-single-file-01/member-a.html");
    let fraction = fixture("sec/inline/ix-fraction-01/member-a.html");

    let cases: &[(&[&str], i32)] = &[
        (&["describe-profile", "--profile", PROFILE], 0),
        (&["describe-profile", "--profile", PROFILE, "--json"], 0),
        (&["inspect-submission", &filing], 0),
        (&["inspect-contexts", &instance], 0),
        (&["inspect-contexts", &instance, "--json"], 0),
        (&["inspect-taxonomy", &schema], 0),
        (&["validate-fixture", "--profile", PROFILE, &member], 0),
        (&["validate-fixture", "--profile", PROFILE, &fraction], 1),
        (&["validate-filing", &filing], 1),
    ];
    for (args, expected) in cases {
        let output = cli_with_closed_stdout(args)?;
        anyhow::ensure!(output.stderr.is_empty(), "{args:?}");
        anyhow::ensure!(output.status.code() == Some(*expected), "{args:?}");
    }

    Ok(())
}

#[test]
fn unresolved_taxonomy_findings_name_submission_documents_only() -> anyhow::Result<()> {
    let dir = tempfile::tempdir().context("temp dir")?;
    let filing = write(
        &dir,
        "filing.txt",
        submission(r#"<xs:import namespace="urn:absent" schemaLocation="absent.xsd"/>"#),
    )?;
    let cache = dir.path().join("cache");
    fs::create_dir(&cache).context("create cache")?;
    let args = [
        "validate-filing",
        &filing,
        "--taxonomy-cache",
        cache.to_str().context("UTF-8 path")?,
        "--json",
    ];

    let first = cli(&args)?;
    anyhow::ensure!(first.status.code() == Some(1), "{}", stderr(&first));
    let message = taxonomy_error(&first)?;
    anyhow::ensure!(
        message.contains("io error reading absent.xsd:"),
        "{message}"
    );
    anyhow::ensure!(!message.contains("xbrlkit-taxonomy-"), "{message}");
    anyhow::ensure!(
        first.stdout == cli(&args)?.stdout,
        "output is not repeatable"
    );

    let alias = dir.path().join("temp-alias");
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path(), &alias)?;
    #[cfg(not(unix))]
    fs::create_dir(&alias)?;
    let relocated = Command::new(env!("CARGO_BIN_EXE_xbrlkit-cli"))
        .args(args)
        .env("TMPDIR", &alias)
        .env("TMP", &alias)
        .env("TEMP", &alias)
        .output()?;
    anyhow::ensure!(taxonomy_error(&relocated)? == message);
    anyhow::ensure!(
        relocated.stdout == first.stdout,
        "staging path changed the receipt"
    );
    Ok(())
}

/// The message of the only taxonomy finding, which must fail the receipt.
fn taxonomy_error(output: &Output) -> anyhow::Result<String> {
    anyhow::ensure!(output.status.code() == Some(1), "{}", stderr(output));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).context("JSON output")?;
    anyhow::ensure!(json["receipt"]["result"] == "error");
    let findings: Vec<&serde_json::Value> = json["report"]["findings"]
        .as_array()
        .context("findings")?
        .iter()
        .filter(|finding| finding["rule_id"] == "XBRL.TAXONOMY.UNRESOLVED")
        .collect();
    let [finding] = findings.as_slice() else {
        anyhow::bail!("expected one taxonomy finding: {findings:?}");
    };
    anyhow::ensure!(finding["severity"] == "error");
    Ok(finding["message"].as_str().context("message")?.to_string())
}

#[test]
fn validate_filing_without_a_taxonomy_cache_is_an_error() -> anyhow::Result<()> {
    let dir = tempfile::tempdir().context("temp dir")?;
    let filing = write(&dir, "filing.txt", submission(""))?;
    let message = taxonomy_error(&cli(&["validate-filing", &filing, "--json"])?)?;
    anyhow::ensure!(message.contains("--taxonomy-cache"), "{message}");

    Ok(())
}

#[test]
fn taxonomy_document_names_cannot_leave_the_staging_directory() -> anyhow::Result<()> {
    for name in [
        "../escaped.xsd",
        "..\\escaped.xsd",
        "sub/escaped.xsd",
        "C:escaped.xsd",
        ".escaped.xsd",
    ] {
        let dir = tempfile::tempdir().context("temp dir")?;
        let filing = write(
            &dir,
            "filing.txt",
            submission("").replace("example.xsd", name),
        )?;
        // Staging happens in a subdirectory of `temp`, so `..` would land in it.
        let temp = dir.path().join("temp");
        fs::create_dir(&temp).context("create temp")?;
        let output = Command::new(env!("CARGO_BIN_EXE_xbrlkit-cli"))
            .args(["validate-filing", &filing, "--json", "--taxonomy-cache"])
            .arg(dir.path())
            .current_dir(&temp)
            .envs([("TMP", &temp), ("TEMP", &temp), ("TMPDIR", &temp)])
            .output()
            .context("running xbrlkit-cli")?;

        let message = taxonomy_error(&output)?;
        anyhow::ensure!(
            message.contains("Unsupported taxonomy document name"),
            "{name}: {message}"
        );
        let left: Vec<_> = fs::read_dir(&temp).context("read temp")?.collect();
        anyhow::ensure!(left.is_empty(), "{name} left {left:?}");
    }

    Ok(())
}

#[test]
fn members_sharing_a_file_name_are_reported_by_path() -> anyhow::Result<()> {
    let dir = tempfile::tempdir().context("temp dir")?;
    for sub in ["a", "b"] {
        fs::create_dir(dir.path().join(sub)).context("create directory")?;
    }
    let fraction =
        fs::read(fixture("sec/inline/ix-fraction-01/member-a.html")).context("fixture")?;
    let first = write(&dir, "a/member.html", &fraction)?;
    let second = write(&dir, "b/member.html", &fraction)?;
    let unique = write(&dir, "b/unique.html", &fraction)?;

    let output = cli(&[
        "validate-fixture",
        "--profile",
        PROFILE,
        "--json",
        &first,
        &second,
        &unique,
    ])?;
    anyhow::ensure!(output.status.code() == Some(1), "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).context("JSON output")?;
    let expected = [first.as_str(), second.as_str(), "unique.html"];
    anyhow::ensure!(json["members"] == serde_json::json!(expected));
    let banned: Vec<&str> = json["findings"]
        .as_array()
        .context("findings")?
        .iter()
        .filter(|finding| finding["rule_id"] == "SEC.INLINE.NO_IX_FRACTION")
        .filter_map(|finding| finding["member"].as_str())
        .collect();
    anyhow::ensure!(banned == expected);

    Ok(())
}

#[test]
fn inspect_contexts_rejects_documents_that_are_not_xbrl() -> anyhow::Result<()> {
    let dir = tempfile::tempdir().context("temp dir")?;
    for (name, content) in [
        ("empty.xml", ""),
        ("blank.xml", " \n"),
        (
            "plain.html",
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><body/></html>"#,
        ),
        ("schema.xsd", SCHEMA),
    ] {
        let output = cli(&["inspect-contexts", &write(&dir, name, content)?])?;
        anyhow::ensure!(output.status.code() == Some(2), "{name}");
        anyhow::ensure!(output.stdout.is_empty(), "{name}");
        anyhow::ensure!(stderr(&output).contains("unsupported input"), "{name}");
    }

    Ok(())
}

#[test]
fn inspect_contexts_accepts_xbrl_documents_without_contexts() -> anyhow::Result<()> {
    let dir = tempfile::tempdir().context("temp dir")?;
    let instance = write(
        &dir,
        "instance.xml",
        r#"<xbrl xmlns="http://www.xbrl.org/2003/instance"/>"#,
    )?;
    // An Inline XBRL member may keep its contexts in a sibling member.
    let member = fixture("inline/ixds-two-file-01/member-b.html");
    for file in [&instance, &member] {
        let output = cli(&["inspect-contexts", file])?;
        anyhow::ensure!(output.status.code() == Some(0), "{}", stderr(&output));
        anyhow::ensure!(output.stdout == b"contexts: 0\n");
    }

    Ok(())
}

#[test]
fn inspect_submission_text_reports_a_count_mismatch_and_every_registrant() -> anyhow::Result<()> {
    let dir = tempfile::tempdir().context("tempdir")?;
    let header = "PUBLIC DOCUMENT COUNT: 3\n\
FILER:\n\tCOMPANY DATA:\n\
\t\tCOMPANY CONFORMED NAME:\tParent Corp\n\t\tCENTRAL INDEX KEY:\t0000000001\n\
FILER:\n\tCOMPANY DATA:\n\
\t\tCOMPANY CONFORMED NAME:\tSubsidiary LLC\n\t\tCENTRAL INDEX KEY:\t0000000002\n\
</SEC-HEADER>";
    let text = submission("")
        .replace("CENTRAL INDEX KEY: 0000000001\n", "")
        .replace("</SEC-HEADER>", header);
    let output = cli(&["inspect-submission", &write(&dir, "filing.txt", text)?])?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    anyhow::ensure!(output.status.code() == Some(0), "{}", stderr(&output));
    for expected in [
        "declares 3 public document(s) but the submission contains 2",
        "0000000001 Parent Corp (FILER)",
        "0000000002 Subsidiary LLC (FILER)",
    ] {
        anyhow::ensure!(stdout.contains(expected), "missing {expected:?}: {stdout}");
    }

    Ok(())
}
