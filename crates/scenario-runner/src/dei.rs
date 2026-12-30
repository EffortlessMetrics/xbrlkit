use super::{ScenarioExecution, ensure_report_has_no_error_findings};
use anyhow::Context;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use xbrlkit_profiles::ProfilePack;
use xbrlkit_receipts::RunResult;

// A single exact substitution in a shared SGML fixture keeps the original
// member, header and context declarations available to every direct test.
pub(super) fn execute(
    base: &Path,
    edits: &[PathBuf],
    profile: &ProfilePack,
) -> anyhow::Result<ScenarioExecution> {
    #[derive(Deserialize)]
    struct Edit {
        replace: String,
        with: String,
    }
    let mut text = std::fs::read_to_string(base.join("filing.txt"))?;
    anyhow::ensure!(edits.len() <= 1, "a filing control permits one edit");
    if let Some(dir) = edits.first() {
        let edit: Edit = serde_yaml::from_str(&std::fs::read_to_string(dir.join("edit.yaml"))?)?;
        anyhow::ensure!(
            text.matches(&edit.replace).count() == 1 && edit.replace != edit.with,
            "expected one unique filing edit in {}",
            dir.display()
        );
        text = text.replace(&edit.replace, &edit.with);
    }
    let assembly = xbrlkit_rs::assemble_submission(&text)?;
    let member = &assembly.inline;
    let run = xbrlkit_rs::validate_filing(
        &xbrlkit_rs::FilingRunInput::new(
            &assembly.report(),
            &member.contexts,
            &member.units,
            &xbrlkit_rs::DimensionTaxonomy::new(),
            profile,
            &[member],
        )
        .with_header(&assembly.manifest.filing.header()),
    );
    Ok(ScenarioExecution {
        validation_run: Some(run),
        ..ScenarioExecution::default()
    })
}

pub(super) fn check(
    execution: &ScenarioExecution,
    ids: &[&str],
    severity: &str,
) -> anyhow::Result<()> {
    let run = execution
        .validation_run
        .as_ref()
        .context("missing filing validation")?;
    let actual: Vec<_> = run
        .report
        .findings
        .iter()
        .filter(|f| f.rule_id.starts_with("SEC."))
        .map(|f| (f.rule_id.as_str(), f.severity.as_str()))
        .collect();
    let expected: Vec<_> = ids.iter().map(|&id| (id, severity)).collect();
    anyhow::ensure!(
        actual == expected,
        "expected {expected:?}, found {actual:?}"
    );
    if severity == "warning" {
        ensure_report_has_no_error_findings(execution)?;
    } else {
        anyhow::ensure!(
            run.receipt.result == RunResult::Error,
            "errors must fail the receipt"
        );
    }
    Ok(())
}
