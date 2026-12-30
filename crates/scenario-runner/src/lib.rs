//! Shared scenario execution for repo-local developer flows.

mod dei;

use anyhow::Context;
use scenario_contract::ScenarioRecord;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use xbrlkit_profiles::{ProfilePack, load_profile_from_workspace};
use xbrlkit_receipts::{Receipt, RunResult};
use xbrlkit_report_types::{CanonicalReport, Fact};
use xbrlkit_validation::{
    TaxonomyResolutionRun, ValidationRun, resolve_taxonomy_entry_points, validate_duplicate_report,
    validate_html_members, validate_taxonomy_entry_points,
};

#[derive(Debug, Clone, Default)]
pub struct ScenarioExecution {
    pub validation_run: Option<ValidationRun>,
    pub taxonomy_resolution: Option<TaxonomyResolutionRun>,
    pub ixds_receipt: Option<Receipt>,
    pub export_receipt: Option<Receipt>,
}

#[derive(Debug, Deserialize)]
struct EntryPointsFixture {
    #[serde(default)]
    entry_points: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
struct ReportFixture {
    #[serde(default)]
    facts: Vec<Fact>,
}

pub fn execute_scenario(
    repo_root: &Path,
    scenario: &ScenarioRecord,
) -> anyhow::Result<ScenarioExecution> {
    let fixture_dirs = scenario
        .fixtures
        .iter()
        .map(|fixture| repo_root.join("fixtures").join(fixture))
        .collect::<Vec<_>>();
    if fixture_dirs.is_empty() {
        anyhow::bail!("scenario {} has no fixtures", scenario.scenario_id);
    }

    if let [base, edits @ ..] = fixture_dirs.as_slice()
        && base.join("filing.txt").is_file()
    {
        let profile = load_profile_for_scenario(repo_root, scenario)?;
        return dei::execute(base, edits, &profile);
    }

    if fixture_dirs
        .iter()
        .all(|fixture_dir| fixture_dir.join("entrypoints.yaml").exists())
    {
        let profile = load_profile_for_scenario(repo_root, scenario)?;
        let entry_points = load_entry_points(&fixture_dirs)?;
        if scenario
            .receipts
            .iter()
            .any(|receipt| receipt == "taxonomy.resolve.v1")
        {
            return Ok(ScenarioExecution {
                taxonomy_resolution: Some(resolve_taxonomy_entry_points(&entry_points, &profile)),
                ..ScenarioExecution::default()
            });
        }
        return Ok(ScenarioExecution {
            validation_run: Some(validate_taxonomy_entry_points(&entry_points, &profile)),
            ..ScenarioExecution::default()
        });
    }

    if fixture_dirs
        .iter()
        .all(|fixture_dir| fixture_dir.join("report.yaml").exists())
    {
        let report = load_fixture_facts(&fixture_dirs)?;
        let run = if let [dir] = fixture_dirs.as_slice()
            && dir.join("decoded-profile.yaml").is_file()
        {
            validate_decoded_report(dir, &report)?
        } else {
            validate_duplicate_report(report)
        };
        return Ok(ScenarioExecution {
            validation_run: Some(run),
            ..ScenarioExecution::default()
        });
    }

    if let [dir] = fixture_dirs.as_slice()
        && dir.join("filing.xhtml").is_file()
    {
        // A report fixture cannot carry the context and unit declarations.
        let xml = std::fs::read_to_string(dir.join("filing.xhtml"))?;
        let member = xbrlkit_rs::parse_inline_document(&xml, "filing.xhtml")?;
        let run = xbrlkit_rs::validate_filing(&xbrlkit_rs::FilingRunInput::new(
            &member.to_report(),
            &member.contexts,
            &member.units,
            &xbrlkit_rs::DimensionTaxonomy::new(),
            &ProfilePack::default(),
            &[&member],
        ));
        return Ok(ScenarioExecution {
            validation_run: Some(run),
            ..ScenarioExecution::default()
        });
    }

    let profile = load_profile_for_scenario(repo_root, scenario)?;
    let owned_members = load_html_members(&fixture_dirs)?;
    let members = owned_members
        .iter()
        .map(|(member, html)| (member.as_str(), html.as_str()))
        .collect::<Vec<_>>();
    let validation_run = validate_html_members(&members, &profile);
    let ixds_receipt = scenario
        .receipts
        .iter()
        .any(|receipt| receipt == "ixds.assembly.v1")
        .then(|| ixds_assembly_receipt(&validation_run.report));
    let export_receipt = scenario
        .receipts
        .iter()
        .any(|receipt| receipt == "export.report.v1")
        .then(|| xbrlkit_rs::export_json(&validation_run.report).map(|(_, receipt)| receipt))
        .transpose()?;
    Ok(ScenarioExecution {
        validation_run: Some(validation_run),
        taxonomy_resolution: None,
        ixds_receipt,
        export_receipt,
    })
}

/// Exercise callers that already have a decoded profile and a canonical report.
/// The synthetic facts only need context ids for the required-concept checks.
fn validate_decoded_report(dir: &Path, report: &CanonicalReport) -> anyhow::Result<ValidationRun> {
    use xbrlkit_rs::{ContextSet, DimensionTaxonomy, FilingRunInput, UnitSet, validate_filing};

    let path = dir.join("decoded-profile.yaml");
    let raw =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let profile: ProfilePack =
        serde_yaml::from_str(&raw).with_context(|| format!("decoding {}", path.display()))?;
    let mut contexts = ContextSet::new();
    for fact in &report.facts {
        contexts.insert(xbrlkit_rs::Context {
            id: fact.context_ref.clone(),
            ..xbrlkit_rs::Context::default()
        });
    }
    Ok(validate_filing(&FilingRunInput::new(
        report,
        &contexts,
        &UnitSet::default(),
        &DimensionTaxonomy::new(),
        &profile,
        &[],
    )))
}

pub fn load_fixture_facts(fixture_dirs: &[PathBuf]) -> anyhow::Result<CanonicalReport> {
    let mut report = CanonicalReport::default();
    for fixture_dir in fixture_dirs {
        let path = fixture_dir.join("report.yaml");
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        let fixture: ReportFixture = serde_yaml::from_str(&content)
            .with_context(|| format!("parsing {}", path.display()))?;
        report.members.push(fixture_dir.display().to_string());
        report.facts.extend(fixture.facts);
    }
    Ok(report)
}

pub fn load_html_members(fixture_dirs: &[PathBuf]) -> anyhow::Result<Vec<(String, String)>> {
    let mut members = Vec::new();
    for fixture_dir in fixture_dirs {
        let mut html_paths = std::fs::read_dir(fixture_dir)
            .with_context(|| format!("reading {}", fixture_dir.display()))?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "html")
            })
            .collect::<Vec<_>>();
        html_paths.sort();
        for path in html_paths {
            let html = std::fs::read_to_string(&path)
                .with_context(|| format!("reading {}", path.display()))?;
            let member_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string();
            members.push((member_name, html));
        }
    }
    if members.is_empty() {
        anyhow::bail!("no html members found in fixture directories");
    }
    Ok(members)
}

#[must_use]
pub fn ixds_assembly_receipt(report: &CanonicalReport) -> Receipt {
    let mut receipt = Receipt::new(
        "ixds.assembly",
        format!("{} members", report.members.len()),
        RunResult::Success,
    );
    receipt
        .notes
        .push(format!("assembled {} fact(s)", report.facts.len()));
    receipt
}

pub fn write_execution_receipts(
    repo_root: &Path,
    execution: &ScenarioExecution,
) -> anyhow::Result<()> {
    if let Some(validation_run) = &execution.validation_run {
        write_json(
            &repo_root.join("artifacts/validation/validation.report.v1.json"),
            &validation_run.receipt,
        )?;
    }
    if let Some(ixds_receipt) = &execution.ixds_receipt {
        write_json(
            &repo_root.join("artifacts/ixds/ixds.assembly.v1.json"),
            ixds_receipt,
        )?;
    }
    if let Some(taxonomy_resolution) = &execution.taxonomy_resolution {
        write_json(
            &repo_root.join("artifacts/taxonomy/taxonomy.resolve.v1.json"),
            &taxonomy_resolution.receipt,
        )?;
    }
    if let Some(export_receipt) = &execution.export_receipt {
        write_json(
            &repo_root.join("artifacts/export/export.report.v1.json"),
            export_receipt,
        )?;
    }
    Ok(())
}

pub fn assert_scenario_outcome(
    scenario: &ScenarioRecord,
    execution: &ScenarioExecution,
) -> anyhow::Result<()> {
    // Table-driven AC assertions — add new ACs here
    match scenario.ac_id.as_deref() {
        // Integrated DEI evidence
        Some("AC-XK-SEC-DEI-001" | "AC-XK-SEC-DEI-008" | "AC-XK-SEC-DEI-009") => {
            dei::check(execution, &[], "warning")
        }
        Some("AC-XK-SEC-DEI-002") => dei::check(execution, &["SEC.DEI.NIL"], "error"),
        Some("AC-XK-SEC-DEI-003") => dei::check(execution, &["SEC.DEI.DOCUMENT_TYPE"], "error"),
        Some("AC-XK-SEC-DEI-004") => dei::check(execution, &["SEC.DEI.REQUIRED_CONTEXT"], "error"),
        Some("AC-XK-SEC-DEI-005") => dei::check(
            execution,
            &["SEC.DEI.CIK_CONTEXT", "SEC.DEI.CIK_SUBMISSION"],
            "error",
        ),
        Some("AC-XK-SEC-DEI-006") => dei::check(execution, &["SEC.DEI.PERIOD_END"], "warning"),
        Some("AC-XK-SEC-DEI-007") => {
            dei::check(execution, &["SEC.REQUIRED_FACTS.VALUE_UNVERIFIED"], "error")
        }

        // SEC Inline Restrictions
        Some("AC-XK-SEC-INLINE-001") => {
            check_validation_rule(execution, "SEC.INLINE.NO_IX_FRACTION")
        }
        Some("AC-XK-SEC-INLINE-002") => check_validation_rule(execution, "SEC.INLINE.NO_IX_TUPLE"),

        // SEC Required Facts
        Some("AC-XK-SEC-REQUIRED-001") => {
            check_validation_rule(execution, "SEC.REQUIRED_FACT.DEI_ENTITYREGISTRANTNAME")
        }
        Some("AC-XK-SEC-REQUIRED-002") => ensure_report_has_no_error_findings(execution),
        Some("AC-XK-SEC-REQUIRED-003") => {
            check_validation_rule(execution, "SEC.PROFILE.REQUIRED_FACT_NAMESPACES")?;
            check_validation_no_rule(execution, "SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE")
        }
        Some("AC-XK-SEC-REQUIRED-004") => {
            check_validation_rule(execution, "SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE")?;
            check_validation_no_rule(execution, "SEC.PROFILE.REQUIRED_FACT_NAMESPACES")
        }

        // Taxonomy
        Some("AC-XK-TAXONOMY-001") => {
            ensure_taxonomy_resolution_succeeds(execution)?;
            ensure_taxonomy_resolution_resolves_at_least(execution, 1)
        }
        Some("AC-XK-TAXONOMY-002") => check_validation_rule(execution, "SEC.TAXONOMY.SAME_YEAR"),

        // Duplicates
        Some("AC-XK-DUPLICATES-001") => {
            check_validation_no_rule(execution, "XBRL.DUPLICATE_FACT.INCONSISTENT")
        }

        Some("AC-XK-DUPLICATES-002") => {
            check_validation_rule(execution, "XBRL.DUPLICATE_FACT.CONSISTENT")?;
            check_validation_no_rule(execution, "XBRL.DUPLICATE_FACT.INCONSISTENT")
        }
        Some("AC-XK-DUPLICATES-005") => {
            ensure_report_fact_count(execution, 2)?;
            check_validation_no_rule(execution, "XBRL.DUPLICATE_FACT.INCONSISTENT")?;
            check_validation_no_rule(execution, "XBRL.DUPLICATE_FACT.CONSISTENT")
        }
        Some("AC-XK-DUPLICATES-003" | "AC-XK-DUPLICATES-004" | "AC-XK-DUPLICATES-006") => {
            check_validation_rule(execution, "XBRL.DUPLICATE_FACT.INCONSISTENT")?;
            check_validation_no_rule(execution, "XBRL.DUPLICATE_FACT.CONSISTENT")
        }

        // IXDS Assembly
        Some("AC-XK-IXDS-001") => check_ixds_assembly(execution, 1),
        Some("AC-XK-IXDS-002") if scenario.scenario_id == "SCN-XK-IXDS-003" => {
            check_escaped_ixds(execution)
        }
        Some("AC-XK-IXDS-002") => check_ixds_assembly(execution, 2),

        // Export
        Some("AC-XK-EXPORT-001") => {
            if execution.export_receipt.is_none() {
                anyhow::bail!("export receipt was not emitted");
            }
            Ok(())
        }

        // Everything else is dispatched by the BDD step runner, which owns the
        // acceptance assertions for those scenarios. The direct runner must not
        // report a pass it did not verify.
        _ => anyhow::bail!(
            "{} ({}) is verified by BDD steps, not by the direct runner; run \
             `cargo xtask bdd --tags @{}`",
            scenario.scenario_id,
            scenario.ac_id.as_deref().unwrap_or("no AC"),
            scenario.scenario_id
        ),
    }
}

/// Acceptance criteria whose outcome the fixture-driven direct runner can
/// actually verify. `test-ac` and the alpha gate use this capability registry
/// instead of a per-release list: an AC is direct-qualified only if a real
/// assertion exists for it here.
#[must_use]
pub fn direct_assertion_supported(ac_id: &str) -> bool {
    matches!(
        ac_id,
        "AC-XK-SEC-DEI-001"
            | "AC-XK-SEC-DEI-002"
            | "AC-XK-SEC-DEI-003"
            | "AC-XK-SEC-DEI-004"
            | "AC-XK-SEC-DEI-005"
            | "AC-XK-SEC-DEI-006"
            | "AC-XK-SEC-DEI-007"
            | "AC-XK-SEC-DEI-008"
            | "AC-XK-SEC-DEI-009"
            | "AC-XK-SEC-INLINE-001"
            | "AC-XK-SEC-INLINE-002"
            | "AC-XK-SEC-REQUIRED-001"
            | "AC-XK-SEC-REQUIRED-002"
            | "AC-XK-SEC-REQUIRED-003"
            | "AC-XK-SEC-REQUIRED-004"
            | "AC-XK-TAXONOMY-001"
            | "AC-XK-TAXONOMY-002"
            | "AC-XK-DUPLICATES-001"
            | "AC-XK-DUPLICATES-002"
            | "AC-XK-DUPLICATES-003"
            | "AC-XK-DUPLICATES-004"
            | "AC-XK-DUPLICATES-005"
            | "AC-XK-DUPLICATES-006"
            | "AC-XK-IXDS-001"
            | "AC-XK-IXDS-002"
            | "AC-XK-EXPORT-001"
    )
}

/// Helper: Check validation report contains expected rule
fn check_validation_rule(execution: &ScenarioExecution, rule_id: &str) -> anyhow::Result<()> {
    let validation_run = execution
        .validation_run
        .as_ref()
        .context("missing validation run")?;
    ensure_report_contains_rule(validation_run, rule_id)
}

/// Helper: Check validation report does NOT contain rule
fn check_validation_no_rule(execution: &ScenarioExecution, rule_id: &str) -> anyhow::Result<()> {
    let validation_run = execution
        .validation_run
        .as_ref()
        .context("missing validation run")?;
    ensure_report_does_not_contain_rule(validation_run, rule_id)
}

fn check_escaped_ixds(execution: &ScenarioExecution) -> anyhow::Result<()> {
    ensure_ixds_member_count(execution, 4)?;
    ensure_report_fact_count(execution, 16)?;
    ensure_report_has_no_error_findings(execution)?;
    let validation = execution
        .validation_run
        .as_ref()
        .context("missing validation run")?;
    for (concept, expected) in [
        ("ex:MarkupNote", "<b>A &amp; B</b><br/><i> C</i>"),
        ("ex:PlainNote", "A & B C"),
    ] {
        let mut values = validation
            .report
            .facts
            .iter()
            .filter(|f| f.concept == concept)
            .map(|f| f.value.as_str());
        anyhow::ensure!(
            values.next() == Some(expected) && values.next().is_none(),
            "expected one {concept} with value {expected:?}"
        );
    }
    Ok(())
}

/// Helper: Check IXDS assembly with expected member count and standard DEI concepts
fn check_ixds_assembly(
    execution: &ScenarioExecution,
    expected_members: usize,
) -> anyhow::Result<()> {
    ensure_ixds_member_count(execution, expected_members)?;
    ensure_report_fact_count(execution, 14)?;
    ensure_report_concept_set(
        execution,
        &[
            "dei:EntityRegistrantName",
            "dei:DocumentType",
            "dei:DocumentPeriodEndDate",
            "dei:AmendmentFlag",
            "dei:EntityCentralIndexKey",
            "dei:CurrentFiscalYearEndDate",
            "dei:DocumentAnnualReport",
            "dei:EntityAddressAddressLine1",
            "dei:EntityAddressCityOrTown",
            "dei:EntityAddressStateOrProvince",
            "dei:EntityAddressPostalZipCode",
            "dei:AuditorName",
            "dei:AuditorFirmId",
            "dei:AuditorLocation",
        ],
    )
}

pub fn ensure_report_contains_rule(
    validation_run: &ValidationRun,
    rule_id: &str,
) -> anyhow::Result<()> {
    if validation_run
        .report
        .findings
        .iter()
        .any(|finding| finding.rule_id == rule_id)
    {
        Ok(())
    } else {
        anyhow::bail!("validation report is missing expected rule {rule_id}")
    }
}

pub fn ensure_report_does_not_contain_rule(
    validation_run: &ValidationRun,
    rule_id: &str,
) -> anyhow::Result<()> {
    if validation_run
        .report
        .findings
        .iter()
        .any(|finding| finding.rule_id == rule_id)
    {
        anyhow::bail!("validation report unexpectedly contains rule {rule_id}")
    }
    Ok(())
}

pub fn ensure_report_has_no_error_findings(execution: &ScenarioExecution) -> anyhow::Result<()> {
    let validation_run = execution
        .validation_run
        .as_ref()
        .context("missing validation run")?;
    if validation_run
        .report
        .findings
        .iter()
        .any(|finding| finding.severity == "error")
    {
        anyhow::bail!("validation report contains unexpected error findings")
    }
    Ok(())
}

pub fn ensure_ixds_member_count(
    execution: &ScenarioExecution,
    expected: usize,
) -> anyhow::Result<()> {
    let validation_run = execution
        .validation_run
        .as_ref()
        .context("missing validation run for IXDS assertion")?;
    if validation_run.report.members.len() == expected {
        Ok(())
    } else {
        anyhow::bail!(
            "expected {} IXDS member(s), found {}",
            expected,
            validation_run.report.members.len()
        )
    }
}

pub fn ensure_taxonomy_resolution_succeeds(execution: &ScenarioExecution) -> anyhow::Result<()> {
    let taxonomy_resolution = execution
        .taxonomy_resolution
        .as_ref()
        .context("missing taxonomy resolution run")?;
    if taxonomy_resolution.receipt.result == RunResult::Success {
        Ok(())
    } else {
        anyhow::bail!("taxonomy resolution did not succeed")
    }
}

pub fn ensure_taxonomy_resolution_resolves_at_least(
    execution: &ScenarioExecution,
    expected: usize,
) -> anyhow::Result<()> {
    let taxonomy_resolution = execution
        .taxonomy_resolution
        .as_ref()
        .context("missing taxonomy resolution run")?;
    if taxonomy_resolution.dts.namespaces.len() >= expected {
        Ok(())
    } else {
        anyhow::bail!(
            "expected at least {} namespaces, found {}",
            expected,
            taxonomy_resolution.dts.namespaces.len()
        )
    }
}

pub fn ensure_report_fact_count(
    execution: &ScenarioExecution,
    expected: usize,
) -> anyhow::Result<()> {
    let validation_run = execution
        .validation_run
        .as_ref()
        .context("missing validation run")?;
    if validation_run.report.facts.len() == expected {
        Ok(())
    } else {
        anyhow::bail!(
            "expected {} facts, found {}",
            expected,
            validation_run.report.facts.len()
        )
    }
}

pub fn ensure_report_concept_set(
    execution: &ScenarioExecution,
    expected: &[&str],
) -> anyhow::Result<()> {
    let validation_run = execution
        .validation_run
        .as_ref()
        .context("missing validation run")?;
    let actual = validation_run
        .report
        .facts
        .iter()
        .map(|fact| fact.concept.clone())
        .collect::<BTreeSet<_>>();
    let expected = expected
        .iter()
        .map(|concept| (*concept).to_string())
        .collect::<BTreeSet<_>>();
    if actual == expected {
        Ok(())
    } else {
        anyhow::bail!("unexpected concept set: expected {expected:?}, found {actual:?}")
    }
}

fn load_profile_for_scenario(
    repo_root: &Path,
    scenario: &ScenarioRecord,
) -> anyhow::Result<ProfilePack> {
    let profile_pack = scenario
        .profile_pack
        .as_deref()
        .with_context(|| format!("scenario {} is missing profile_pack", scenario.scenario_id))?;
    load_profile_from_workspace(repo_root, profile_pack)
}

fn load_entry_points(fixture_dirs: &[PathBuf]) -> anyhow::Result<Vec<String>> {
    let mut entry_points = Vec::new();
    for fixture_dir in fixture_dirs {
        let path = fixture_dir.join("entrypoints.yaml");
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        let fixture: EntryPointsFixture = serde_yaml::from_str(&content)
            .with_context(|| format!("parsing {}", path.display()))?;
        entry_points.extend(fixture.entry_points);
    }
    Ok(entry_points)
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let bytes = serde_json::to_vec_pretty(value).context("serializing json")?;
    std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}
