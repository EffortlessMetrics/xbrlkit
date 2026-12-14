//! Minimal step execution for the active BDD slices.

use scenario_contract::ScenarioRecord;
use scenario_runner::assert_scenario_outcome;

use crate::handlers::{given::handle_given, then::handle_then, when::handle_when};

mod handlers;
mod package_readiness;
mod streaming_fixtures;
mod support;
mod test_fixtures;
mod world;

pub use world::{
    BddWorldState, ContextCompletenessContext, DimensionContext, FindingConstructorContext,
    NumericValidationContext, TaxonomyLoaderContext, World,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub text: String,
    pub table: Vec<Vec<String>>,
}

pub fn run_scenario(
    world: &mut World,
    scenario: &ScenarioRecord,
    steps: &[Step],
) -> anyhow::Result<()> {
    if !world
        .grid
        .scenarios
        .iter()
        .any(|candidate| candidate.scenario_id == scenario.scenario_id)
    {
        anyhow::bail!(
            "scenario {} is not present in the feature grid",
            scenario.scenario_id
        );
    }

    for step in steps {
        run_step(world, scenario, step)?;
    }

    // Some scenarios (like dimension validation) validate via step assertions
    // and don't set execution. Skip scenario-level outcome check in that case.
    if let Some(execution) = world.execution.as_ref() {
        assert_scenario_outcome(scenario, execution)?;
    }

    Ok(())
}

fn run_step(world: &mut World, scenario: &ScenarioRecord, step: &Step) -> anyhow::Result<()> {
    if handle_given(world, scenario, step)? {
        return Ok(());
    }
    if handle_when(world, scenario, step)? {
        return Ok(());
    }
    handle_then(world, scenario, step)
}

#[cfg(test)]
mod tests_phase;
