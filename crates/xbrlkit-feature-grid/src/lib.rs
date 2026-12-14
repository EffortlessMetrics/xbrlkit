//! Compile feature sidecars into a searchable grid.

use anyhow::Context;
use scenario_contract::{FeatureGrid, ScenarioRecord};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Deserialize)]
struct Sidecar {
    feature_id: String,
    layer: String,
    module: String,
    scenarios: BTreeMap<String, SidecarScenario>,
}

#[derive(Debug, Deserialize)]
struct SidecarScenario {
    ac_id: Option<String>,
    req_id: Option<String>,
    #[serde(default)]
    crates: Vec<String>,
    #[serde(default)]
    fixtures: Vec<String>,
    profile_pack: Option<String>,
    #[serde(default)]
    receipts: Vec<String>,
    #[serde(default)]
    allowed_edit_roots: Vec<String>,
    suite: Option<String>,
    speed: Option<String>,
    execution: Option<String>,
}

/// Compile feature sidecar metadata under a workspace into a searchable grid.
///
/// # Errors
///
/// Returns an error if a sidecar cannot be read or parsed.
pub fn compile(root: &Path) -> anyhow::Result<FeatureGrid> {
    let features_root = root.join("specs/features");
    let mut scenarios = Vec::new();
    for entry in WalkDir::new(&features_root)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let is_sidecar = path.extension().is_some_and(|ext| ext == "yaml")
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".meta.yaml"));
        if !is_sidecar {
            continue;
        }
        let content = xbrlkit_cli::corpus::read_to_string(path)?;
        let sidecar: Sidecar = serde_yaml::from_str(&content)
            .with_context(|| format!("parsing {}", path.display()))?;
        let feature_file = sibling_feature(path);
        let feature_tags = parse_feature_tags(&feature_file).with_context(|| {
            format!("reading tags from the feature file for {}", path.display())
        })?;
        let declared_ids = sidecar.scenarios.keys().cloned().collect::<Vec<_>>();
        for (scenario_id, meta) in sidecar.scenarios {
            let execution = meta.execution.as_deref().ok_or_else(|| {
                anyhow::anyhow!(
                    "{}: scenario {scenario_id} must declare execution: direct|bdd",
                    path.display()
                )
            })?;
            if execution != "direct" && execution != "bdd" {
                anyhow::bail!(
                    "{}: scenario {scenario_id} has invalid execution '{execution}' (expected direct|bdd)",
                    path.display()
                );
            }
            let tags = feature_tags.get(&scenario_id).cloned().ok_or_else(|| {
                anyhow::anyhow!(
                    "{}: scenario {scenario_id} is missing from {}",
                    path.display(),
                    feature_file.display()
                )
            })?;

            scenarios.push(ScenarioRecord {
                scenario_id,
                ac_id: meta.ac_id,
                req_id: meta.req_id,
                feature_file: repo_relative(root, &feature_file)?,
                sidecar_file: repo_relative(root, path)?,
                layer: sidecar.layer.clone(),
                module: format!("{}:{}", sidecar.feature_id, sidecar.module),
                crates: meta.crates,
                fixtures: meta.fixtures,
                profile_pack: meta.profile_pack,
                receipts: meta.receipts,
                allowed_edit_roots: meta.allowed_edit_roots,
                suite: meta.suite,
                speed: meta.speed,
                execution: Some(execution.to_string()),
                tags,
            });
        }
        // A scenario declared in the feature but absent from the sidecar would
        // silently disappear from selection; fail instead.
        for scenario_id in feature_tags.keys() {
            if !declared_ids.iter().any(|declared| declared == scenario_id) {
                anyhow::bail!(
                    "{}: scenario {scenario_id} is declared in {} but missing from the sidecar",
                    path.display(),
                    feature_file.display()
                );
            }
        }
    }
    scenarios.sort_by(|a, b| a.scenario_id.cmp(&b.scenario_id));
    // Duplicate scenario identity must fail before dispatch: a repeated ID
    // would otherwise silently overwrite/replace another scenario's record
    // when selected by ID.
    let mut duplicates = Vec::new();
    for pair in scenarios.windows(2) {
        if pair[0].scenario_id == pair[1].scenario_id {
            duplicates.push(format!(
                "{} ({} and {})",
                pair[0].scenario_id, pair[0].sidecar_file, pair[1].sidecar_file
            ));
        }
    }
    if !duplicates.is_empty() {
        anyhow::bail!(
            "duplicate scenario IDs in the feature grid: {}",
            duplicates.join(", ")
        );
    }
    Ok(FeatureGrid { scenarios })
}

fn sibling_feature(sidecar: &Path) -> PathBuf {
    let file_name = sidecar
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .replace(".meta.yaml", ".feature");
    sidecar.with_file_name(file_name)
}

fn repo_relative(root: &Path, path: &Path) -> anyhow::Result<String> {
    path.strip_prefix(root)
        .with_context(|| format!("stripping repo root from {}", path.display()))
        .map(|relative| relative.to_string_lossy().replace('\\', "/"))
}

/// Collects the Gherkin tags declared for each scenario in a feature file,
/// keyed by the `@SCN-…` identity.
fn parse_feature_tags(feature_path: &Path) -> anyhow::Result<BTreeMap<String, Vec<String>>> {
    let content = xbrlkit_cli::corpus::read_to_string(feature_path)?;
    let mut scenario_tags = BTreeMap::new();
    let mut pending: Vec<String> = Vec::new();
    let mut feature_tags: Vec<String> = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('@') {
            for token in trimmed.split_whitespace() {
                if token.starts_with('@') {
                    pending.push(token.to_string());
                }
            }
            continue;
        }
        if trimmed.starts_with("Feature:") {
            // Tags above `Feature:` apply to every scenario in the file.
            feature_tags.clone_from(&pending);
            pending.clear();
            continue;
        }
        if trimmed.starts_with("Scenario:") {
            let mut tags = feature_tags.clone();
            tags.extend(pending.iter().cloned());
            if let Some(id) = tags
                .iter()
                .find_map(|tag| tag.strip_prefix("@SCN-"))
                .map(str::to_string)
            {
                scenario_tags.insert(format!("SCN-{id}"), tags);
            }
            pending.clear();
        }
    }
    Ok(scenario_tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_case(
        root: &Path,
        execution: Option<&str>,
        feature_scenario: &str,
        sidecar_scenario: &str,
    ) {
        let dir = root.join("specs/features/x");
        std::fs::create_dir_all(&dir).expect("features dir");
        std::fs::write(
            dir.join("one.feature"),
            format!(
                "@REQ-XK-TEST\nFeature: test\n\n  @alpha-active @{feature_scenario}\n  Scenario: one\n    Given a step\n"
            ),
        )
        .expect("feature");
        let exec = execution.map_or_default(|value| format!("    execution: {value}\n"));
        std::fs::write(
            dir.join("one.meta.yaml"),
            format!(
                "feature_id: FEAT-XK-TEST\nlayer: test\nmodule: x\nscenarios:\n  {sidecar_scenario}:\n    ac_id: AC-XK-TEST-001\n    req_id: REQ-XK-TEST\n    suite: synthetic\n    speed: fast\n{exec}"
            ),
        )
        .expect("sidecar");
    }

    #[test]
    fn compile_requires_an_explicit_execution_mode() {
        let temp = tempfile::tempdir().expect("temp");
        write_case(temp.path(), None, "SCN-XK-TEST-001", "SCN-XK-TEST-001");
        let error = compile(temp.path()).expect_err("missing execution must fail");
        assert!(
            error.to_string().contains("must declare execution"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn compile_rejects_unknown_execution_modes() {
        let temp = tempfile::tempdir().expect("temp");
        write_case(
            temp.path(),
            Some("sometimes"),
            "SCN-XK-TEST-001",
            "SCN-XK-TEST-001",
        );
        let error = compile(temp.path()).expect_err("invalid execution must fail");
        assert!(
            error.to_string().contains("invalid execution"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn compile_rejects_sidecar_scenarios_missing_from_the_feature() {
        let temp = tempfile::tempdir().expect("temp");
        write_case(
            temp.path(),
            Some("bdd"),
            "SCN-XK-TEST-001",
            "SCN-XK-TEST-999",
        );
        let error = compile(temp.path()).expect_err("sidecar-only scenario must fail");
        assert!(
            error.to_string().contains("missing from"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn compile_rejects_feature_scenarios_missing_from_the_sidecar() {
        let temp = tempfile::tempdir().expect("temp");
        write_case(
            temp.path(),
            Some("bdd"),
            "SCN-XK-TEST-001",
            "SCN-XK-TEST-001",
        );
        // Add a second feature scenario that the sidecar does not declare.
        let feature = temp.path().join("specs/features/x/one.feature");
        let mut content = std::fs::read_to_string(&feature).expect("feature");
        content.push_str("\n  @SCN-XK-TEST-999\n  Scenario: two\n    Given a step\n");
        std::fs::write(&feature, content).expect("feature update");

        let error = compile(temp.path()).expect_err("feature-only scenario must fail");
        assert!(
            error.to_string().contains("missing from the sidecar"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn compiled_records_carry_tags_and_mode() {
        let temp = tempfile::tempdir().expect("temp");
        write_case(
            temp.path(),
            Some("bdd"),
            "SCN-XK-TEST-001",
            "SCN-XK-TEST-001",
        );
        let grid = compile(temp.path()).expect("grid");
        let scenario = &grid.scenarios[0];
        assert_eq!(scenario.execution.as_deref(), Some("bdd"));
        assert!(scenario.tags.iter().any(|tag| tag == "@alpha-active"));
        assert!(scenario.tags.iter().any(|tag| tag == "@SCN-XK-TEST-001"));
    }
}
