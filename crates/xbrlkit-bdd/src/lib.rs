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
    ensure_grid_matches_parsed(grid, &parsed)?;
    let selected = select_by_tag(grid, tag);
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
    ensure_grid_matches_parsed(grid, &parsed)?;
    let selected = select_by_tag(grid, tag);
    Ok(selected
        .into_iter()
        .map(|scenario| scenario.scenario_id)
        .collect())
}
/// Selects BDD-executed scenarios from the compiled grid.
///
/// The grid is authoritative: it carries the lifecycle tags and the declared
/// execution mode. A scenario selected by tag is included only when it declares
/// `execution: bdd`; direct-mode scenarios are the direct runner's obligation
/// and are covered by the alpha gate's union check.
fn select_by_tag(grid: &FeatureGrid, tag: &str) -> Vec<ScenarioRecord> {
    grid.scenarios
        .iter()
        .filter(|scenario| scenario.is_bdd())
        .filter(|scenario| scenario.tags.iter().any(|candidate| candidate == tag))
        .cloned()
        .collect()
}

/// Requires the parsed feature files and the compiled grid to describe the same
/// scenario set.
///
/// A grid scenario without parsed steps cannot be executed, and a parsed
/// scenario without a grid record cannot be selected. Either case previously
/// disappeared silently through an ID intersection.
fn ensure_grid_matches_parsed(grid: &FeatureGrid, parsed: &[ParsedScenario]) -> anyhow::Result<()> {
    let parsed_ids = parsed
        .iter()
        .map(|scenario| scenario.scenario_id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let grid_ids = grid
        .scenarios
        .iter()
        .map(|scenario| scenario.scenario_id.as_str())
        .collect::<std::collections::BTreeSet<_>>();

    let missing_steps = grid_ids
        .difference(&parsed_ids)
        .copied()
        .collect::<Vec<_>>();
    if !missing_steps.is_empty() {
        anyhow::bail!(
            "bdd: grid scenarios have no parsed feature steps: {}",
            missing_steps.join(", ")
        );
    }
    let missing_grid = parsed_ids
        .difference(&grid_ids)
        .copied()
        .collect::<Vec<_>>();
    if !missing_grid.is_empty() {
        anyhow::bail!(
            "bdd: feature scenarios are missing from the compiled grid: {}",
            missing_grid.join(", ")
        );
    }

    // The grid is the compiled contract, but the feature file remains the
    // source of truth for steps. If the two disagree about tags, selection and
    // execution would use different lifecycle metadata; fail instead.
    let grid_by_id = grid
        .scenarios
        .iter()
        .map(|scenario| (scenario.scenario_id.as_str(), scenario))
        .collect::<BTreeMap<_, _>>();
    for scenario in parsed {
        let Some(record) = grid_by_id.get(scenario.scenario_id.as_str()) else {
            continue;
        };
        let mut parsed_tags = scenario.tags.clone();
        parsed_tags.sort();
        let mut grid_tags = record.tags.clone();
        grid_tags.sort();
        if parsed_tags != grid_tags {
            anyhow::bail!(
                "bdd: {} tags differ between the feature file ({parsed_tags:?}) and the compiled grid ({grid_tags:?})",
                scenario.scenario_id
            );
        }
    }
    Ok(())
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
    fn taxonomy_loader_scenarios_match_when_run_alone_or_in_cohort() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|path| path.parent())
            .expect("workspace root")
            .to_path_buf();
        let grid = xbrlkit_feature_grid::compile(&repo_root).expect("feature grid");
        let requirement = "@REQ-XK-TAXONOMY-LOADER";
        let selected_ids = super::selected_scenario_ids(&repo_root, &grid, requirement)
            .expect("taxonomy loader scenario ids");
        assert_eq!(
            selected_ids.len(),
            8,
            "expected the 8 taxonomy loader scenarios, got {selected_ids:?}"
        );

        let cohort =
            super::run(&repo_root, &grid, requirement).expect("taxonomy loader cohort run");
        let expected_cohort_notes = selected_ids
            .iter()
            .map(|scenario_id| format!("{scenario_id} passed"))
            .collect::<Vec<_>>();
        assert_eq!(
            cohort.receipt.notes, expected_cohort_notes,
            "cohort receipt notes must match selected scenario order"
        );
        assert_eq!(cohort.receipt.result, xbrlkit_receipts::RunResult::Success);
        let cohort_ids = cohort
            .selected
            .iter()
            .map(|scenario| scenario.scenario_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            cohort_ids,
            selected_ids.iter().map(String::as_str).collect::<Vec<_>>(),
            "cohort selection order must match the compiled grid"
        );

        for scenario_id in &selected_ids {
            let alone = super::run(&repo_root, &grid, &format!("@{scenario_id}"))
                .unwrap_or_else(|error| panic!("{scenario_id} failed when run alone: {error}"));
            assert_eq!(
                alone.selected.len(),
                1,
                "{scenario_id} should select exactly itself"
            );
            assert_eq!(alone.selected[0].scenario_id, *scenario_id);
            assert_eq!(
                alone.receipt.result, cohort.receipt.result,
                "{scenario_id} outcome differs between single and cohort runs"
            );
            let expected_note = format!("{scenario_id} passed");
            assert_eq!(
                alone.receipt.notes,
                vec![expected_note.clone()],
                "{scenario_id} single-run receipt note differs"
            );
            let cohort_note = cohort
                .receipt
                .notes
                .iter()
                .find(|note| **note == expected_note);
            assert_eq!(
                cohort_note,
                alone.receipt.notes.first(),
                "{scenario_id} receipt note differs between single and cohort runs"
            );
            let cohort_scenario = cohort
                .selected
                .iter()
                .find(|scenario| scenario.scenario_id == *scenario_id)
                .expect("cohort contains scenario");
            assert_eq!(cohort_scenario.ac_id, alone.selected[0].ac_id);
            assert_eq!(cohort_scenario.req_id, alone.selected[0].req_id);
            assert_eq!(cohort_scenario.tags, alone.selected[0].tags);
        }

        let repeat =
            super::run(&repo_root, &grid, requirement).expect("second taxonomy loader cohort run");
        assert_eq!(
            repeat.receipt.notes, cohort.receipt.notes,
            "consecutive cohort runs must produce identical receipt notes"
        );
        assert_eq!(repeat.receipt.result, cohort.receipt.result);
        assert_eq!(
            repeat
                .selected
                .iter()
                .map(|scenario| scenario.scenario_id.as_str())
                .collect::<Vec<_>>(),
            cohort_ids,
            "consecutive cohort runs must select the same scenario order"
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
    fn grid_record(id: &str, execution: &str, tag: &str) -> scenario_contract::ScenarioRecord {
        scenario_contract::ScenarioRecord {
            scenario_id: id.to_string(),
            ac_id: Some("AC-XK-TEST-001".to_string()),
            req_id: Some("REQ-XK-TEST".to_string()),
            feature_file: "specs/features/x/one.feature".to_string(),
            sidecar_file: "specs/features/x/one.meta.yaml".to_string(),
            layer: "test".to_string(),
            module: "x".to_string(),
            crates: Vec::new(),
            fixtures: Vec::new(),
            profile_pack: None,
            receipts: Vec::new(),
            allowed_edit_roots: Vec::new(),
            suite: Some("synthetic".to_string()),
            speed: Some("fast".to_string()),
            execution: Some(execution.to_string()),
            tags: vec![tag.to_string()],
        }
    }

    fn parsed(id: &str) -> super::ParsedScenario {
        super::ParsedScenario {
            scenario_id: id.to_string(),
            tags: vec!["@alpha-active".to_string()],
            steps: Vec::new(),
            source: std::path::PathBuf::from("specs/features/x/one.feature"),
        }
    }

    #[test]
    fn bdd_selection_excludes_direct_mode_scenarios() {
        let grid = scenario_contract::FeatureGrid {
            scenarios: vec![
                grid_record("SCN-XK-TEST-001", "bdd", "@alpha-active"),
                grid_record("SCN-XK-TEST-002", "direct", "@alpha-active"),
            ],
        };
        let selected = super::select_by_tag(&grid, "@alpha-active");
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].scenario_id, "SCN-XK-TEST-001");
    }

    #[test]
    fn grid_scenarios_without_parsed_steps_are_rejected() {
        let grid = scenario_contract::FeatureGrid {
            scenarios: vec![grid_record("SCN-XK-TEST-001", "bdd", "@alpha-active")],
        };
        let error = super::ensure_grid_matches_parsed(&grid, &[])
            .expect_err("grid scenario without steps must fail");
        assert!(error.to_string().contains("no parsed feature steps"));
    }

    #[test]
    fn parsed_scenarios_missing_from_the_grid_are_rejected() {
        let grid = scenario_contract::FeatureGrid {
            scenarios: Vec::new(),
        };
        let error = super::ensure_grid_matches_parsed(&grid, &[parsed("SCN-XK-TEST-001")])
            .expect_err("parsed scenario without a grid record must fail");
        assert!(error.to_string().contains("missing from the compiled grid"));
    }
}
