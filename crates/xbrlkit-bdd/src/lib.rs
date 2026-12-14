//! Minimal BDD runner for the active alpha scenarios.

use anyhow::Context;
use scenario_contract::{FeatureGrid, ScenarioRecord};
use std::collections::BTreeMap;
use std::path::Path;
use xbrlkit_bdd_steps::{Step, World, run_scenario};
use xbrlkit_receipts::{Receipt, RunResult};

#[derive(Debug, Clone)]
pub struct BddRun {
    pub selected: Vec<ScenarioRecord>,
    pub receipt: Receipt,
}

#[derive(Debug, Clone)]
struct ParsedScenario {
    scenario_id: String,
    tags: Vec<String>,
    steps: Vec<Step>,
    /// Feature file that declared the scenario (duplicate-ID diagnostics).
    source: std::path::PathBuf,
}

pub fn run(repo_root: &Path, grid: &FeatureGrid, tag: &str) -> anyhow::Result<BddRun> {
    let parsed = parse_feature_scenarios(repo_root)?;
    let selected = select_by_tag(grid, &parsed, tag);
    if selected.is_empty() {
        anyhow::bail!("bdd: no scenarios matched {tag}");
    }

    let parsed_by_id = parsed
        .into_iter()
        .map(|scenario| (scenario.scenario_id.clone(), scenario))
        .collect::<BTreeMap<_, _>>();
    let mut receipt = Receipt::new("scenario.run", tag, RunResult::Success);
    for scenario in &selected {
        let parsed = parsed_by_id
            .get(&scenario.scenario_id)
            .with_context(|| format!("missing parsed feature for {}", scenario.scenario_id))?;
        // Scenario isolation: every scenario gets a fresh world. Reusing one
        // world leaked state (a taxonomy URL from the cache scenario changed
        // the entrypoint of the following import scenario) and forced manual
        // resets that were easy to forget.
        let mut world = World::new(repo_root.to_path_buf(), grid.clone());
        run_scenario(&mut world, scenario, &parsed.steps)?;
        receipt
            .notes
            .push(format!("{} passed", scenario.scenario_id));
    }

    // The executed set must equal the selected set exactly: a silently skipped
    // or duplicated scenario would otherwise look like a clean run.
    if receipt.notes.len() != selected.len() {
        anyhow::bail!(
            "bdd: {} scenarios selected but {} executed",
            selected.len(),
            receipt.notes.len()
        );
    }
    for scenario in &selected {
        let expected = format!("{} passed", scenario.scenario_id);
        if !receipt.notes.contains(&expected) {
            anyhow::bail!(
                "bdd: selected scenario {} did not execute",
                scenario.scenario_id
            );
        }
    }

    Ok(BddRun { selected, receipt })
}

/// Scenario IDs selected by a feature tag, without executing them.
///
/// Used by the alpha gate to derive its acceptance-criterion set from the
/// compiled scenario metadata instead of a hand-maintained list.
///
/// # Errors
/// Returns an error when the feature files cannot be parsed.
pub fn selected_scenario_ids(
    repo_root: &Path,
    grid: &FeatureGrid,
    tag: &str,
) -> anyhow::Result<Vec<String>> {
    let parsed = parse_feature_scenarios(repo_root)?;
    let selected = select_by_tag(grid, &parsed, tag);
    Ok(selected
        .into_iter()
        .map(|scenario| scenario.scenario_id)
        .collect())
}
fn select_by_tag(grid: &FeatureGrid, parsed: &[ParsedScenario], tag: &str) -> Vec<ScenarioRecord> {
    let selected_ids = parsed
        .iter()
        .filter(|scenario| scenario.tags.iter().any(|candidate| candidate == tag))
        .map(|scenario| scenario.scenario_id.as_str())
        .collect::<Vec<_>>();

    grid.scenarios
        .iter()
        .filter(|scenario| {
            selected_ids
                .iter()
                .any(|selected| *selected == scenario.scenario_id)
        })
        .cloned()
        .collect()
}

fn parse_feature_scenarios(repo_root: &Path) -> anyhow::Result<Vec<ParsedScenario>> {
    let features_root = repo_root.join("specs/features");
    let mut parsed = Vec::new();
    for entry in walkdir::WalkDir::new(&features_root)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file()
            || entry
                .path()
                .extension()
                .is_none_or(|extension| extension != "feature")
        {
            continue;
        }
        parsed.extend(parse_feature_file(entry.path())?);
    }

    // Scenario identity must be unambiguous before any map insertion or
    // dispatch: a duplicate ID would silently shadow the earlier declaration.
    let mut seen = BTreeMap::<&str, &Path>::new();
    for scenario in &parsed {
        if let Some(previous) = seen.insert(scenario.scenario_id.as_str(), &scenario.source) {
            anyhow::bail!(
                "duplicate scenario id {} declared in {} and {}",
                scenario.scenario_id,
                previous.display(),
                scenario.source.display()
            );
        }
    }
    Ok(parsed)
}

fn parse_feature_file(path: &Path) -> anyhow::Result<Vec<ParsedScenario>> {
    let content = xbrlkit_cli::corpus::read_to_string(path)?;
    let mut feature_tags = Vec::<String>::new();
    let mut pending_tags = Vec::<String>::new();
    let mut scenarios = Vec::<ParsedScenario>::new();
    let mut current: Option<ParsedScenario> = None;
    let mut feature_header_seen = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('@') {
            let tags = line
                .split_whitespace()
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            if !feature_header_seen && current.is_none() {
                feature_tags.extend(tags);
            } else {
                pending_tags.extend(tags);
            }
            continue;
        }
        if line.starts_with("Feature:") {
            feature_header_seen = true;
            continue;
        }
        if line.starts_with("Scenario:") {
            if let Some(scenario) = current.take() {
                scenarios.push(scenario);
            }
            let mut tags = feature_tags.clone();
            tags.append(&mut pending_tags);
            let scenario_id = tags
                .iter()
                .find_map(|tag| {
                    tag.strip_prefix("@SCN-")
                        .map(|suffix| format!("SCN-{suffix}"))
                })
                .with_context(|| {
                    format!("scenario in {} is missing an @SCN tag", path.display())
                })?;
            current = Some(ParsedScenario {
                scenario_id,
                tags,
                steps: Vec::new(),
                source: path.to_path_buf(),
            });
            continue;
        }
        if matches_step_line(line) {
            let step_text = line
                .split_once(' ')
                .map_or_default(|(_, remainder)| remainder.to_string());
            if let Some(scenario) = &mut current {
                scenario.steps.push(Step {
                    text: step_text,
                    table: Vec::new(),
                });
            }
            continue;
        }
        if line.starts_with('|')
            && let Some(scenario) = &mut current
            && let Some(step) = scenario.steps.last_mut()
        {
            step.table.push(parse_table_row(line));
        }
    }

    if let Some(scenario) = current {
        scenarios.push(scenario);
    }
    Ok(scenarios)
}

fn matches_step_line(line: &str) -> bool {
    ["Given ", "When ", "Then ", "And "]
        .iter()
        .any(|prefix| line.starts_with(prefix))
}

fn parse_table_row(line: &str) -> Vec<String> {
    line.trim_matches('|')
        .split('|')
        .map(str::trim)
        .filter(|cell| !cell.is_empty())
        .map(ToString::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{parse_feature_file, parse_table_row};
    use std::path::Path;

    #[test]
    fn taxonomy_scenarios_are_isolated_from_each_other() {
        // The cache scenario sets an entrypoint URL; before the per-scenario
        // world it leaked into the following import scenario, whose loader had
        // no offline content. Running the whole requirement in one pass is the
        // regression control.
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|path| path.parent())
            .expect("workspace root")
            .to_path_buf();
        let grid = xbrlkit_feature_grid::compile(&repo_root).expect("feature grid");

        let run = super::run(&repo_root, &grid, "@REQ-XK-TAXONOMY-LOADER")
            .expect("taxonomy loader scenarios run in sequence");
        assert!(
            run.selected.len() >= 6,
            "expected the taxonomy loader cohort, got {}",
            run.selected.len()
        );
    }

    #[test]
    fn duplicate_scenario_ids_are_rejected_before_dispatch() {
        let dir = tempfile::tempdir().expect("temp repo");
        let features = dir.path().join("specs/features/x");
        std::fs::create_dir_all(&features).expect("features dir");
        for name in ["one.feature", "two.feature"] {
            std::fs::write(
                features.join(name),
                "@SCN-XK-DUPLICATE-001\nScenario: duplicate\n  Given a fact\n",
            )
            .expect("write feature");
        }
        let error = super::parse_feature_scenarios(dir.path())
            .expect_err("duplicate scenario IDs must fail");
        assert!(
            error.to_string().contains("duplicate scenario id"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn parses_active_scenario_tags_and_steps() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|path| path.parent())
            .expect("workspace root")
            .join("specs/features/inline/ixds_assembly.feature");
        let scenarios = parse_feature_file(&path).expect("feature file should parse");

        assert!(
            scenarios
                .iter()
                .any(|scenario| scenario.tags.iter().any(|tag| tag == "@alpha-active"))
        );
        assert!(scenarios.iter().any(|scenario| {
            scenario
                .steps
                .iter()
                .any(|step| step.text == "I validate the filing")
        }));
    }

    #[test]
    fn parses_table_rows() {
        assert_eq!(
            parse_table_row("| dei:DocumentType |"),
            vec!["dei:DocumentType".to_string()]
        );
    }
}
