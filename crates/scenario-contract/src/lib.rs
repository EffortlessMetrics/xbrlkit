//! Scenario grid and bundle contracts.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ScenarioRecord {
    pub scenario_id: String,
    pub ac_id: Option<String>,
    pub req_id: Option<String>,
    pub feature_file: String,
    pub sidecar_file: String,
    pub layer: String,
    pub module: String,
    #[serde(default)]
    pub crates: Vec<String>,
    #[serde(default)]
    pub fixtures: Vec<String>,
    pub profile_pack: Option<String>,
    #[serde(default)]
    pub receipts: Vec<String>,
    #[serde(default)]
    pub allowed_edit_roots: Vec<String>,
    pub suite: Option<String>,
    pub speed: Option<String>,
    /// Declared execution mode: `direct` (fixture-driven `test-ac`) or `bdd`
    /// (Gherkin step runner). Absent means `direct` for compatibility; it must
    /// not be inferred from whichever runner happens to accept the scenario.
    #[serde(default)]
    pub execution: Option<String>,
    /// Gherkin tags declared for the scenario (for example @alpha-active).
    /// Compiled from the feature file so selection does not depend on a second
    /// parse that can disagree with the grid.
    #[serde(default)]
    pub tags: Vec<String>,
}

impl ScenarioRecord {
    /// True when the scenario is executed by the BDD step runner rather than
    /// by the fixture-driven direct runner.
    #[must_use]
    pub fn is_bdd(&self) -> bool {
        self.execution.as_deref() == Some("bdd")
    }

    /// True when `selector` names this scenario by id, AC or requirement.
    #[must_use]
    pub fn matches_selector(&self, selector: &str) -> bool {
        self.scenario_id == selector
            || self.ac_id.as_deref() == Some(selector)
            || self.req_id.as_deref() == Some(selector)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FeatureGrid {
    #[serde(default)]
    pub scenarios: Vec<ScenarioRecord>,
}

impl FeatureGrid {
    /// Select scenarios by id, AC or requirement using one shared rule.
    #[must_use]
    pub fn select(&self, selector: &str) -> Vec<ScenarioRecord> {
        self.scenarios
            .iter()
            .filter(|scenario| scenario.matches_selector(selector))
            .cloned()
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BundleManifest {
    pub selector: String,
    #[serde(default)]
    pub scenarios: Vec<ScenarioRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ImpactReport {
    #[serde(default)]
    pub changed_paths: Vec<String>,
    #[serde(default)]
    pub impacted_scenarios: Vec<String>,
}
