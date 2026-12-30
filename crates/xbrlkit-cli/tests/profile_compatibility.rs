//! A legacy profile is an unusable input, even if its files still deserialize.
use anyhow::Context as _;
use std::fs;
use std::process::Command;

#[test]
fn an_unmapped_required_prefix_exits_two_without_a_report() -> anyhow::Result<()> {
    let root = tempfile::tempdir().context("temporary profile root")?;
    let dir = root.path().join("profiles/legacy");
    fs::create_dir_all(&dir)?;
    for (name, data) in [
        ("profile.yaml", "id: legacy\nlabel: legacy\n"),
        ("required_facts.yaml", "required_facts: [dei:DocumentType]"),
        ("inline_rules.yaml", "{}"),
        ("accepted_taxonomies.yaml", "years: [2024, 2025, 2026]"),
        ("edgartaxonomies.xml", ""),
    ] {
        fs::write(dir.join(name), data)?;
    }
    let member = root.path().join("fixture.html");
    fs::write(&member, "<html/>")?;
    let output = Command::new(env!("CARGO_BIN_EXE_xbrlkit-cli"))
        .arg("--profile-root")
        .arg(root.path())
        .args(["validate-fixture", "--profile", "legacy", "--json"])
        .arg(member)
        .output()?;
    let error = String::from_utf8(output.stderr)?;
    assert_eq!(output.status.code(), Some(2), "{error}");
    assert_eq!(output.stdout, Vec::<u8>::new());
    assert!(error.contains("required_fact_namespaces"), "{error}");
    assert!(error.contains("dei:DocumentType"), "{error}");
    Ok(())
}
