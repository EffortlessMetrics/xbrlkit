//! Shared synthetic taxonomies for BDD steps and tests.
//!
//! Centralizes the inline `DimensionTaxonomy` fixtures previously duplicated
//! across step handlers so scenario setup cannot drift apart.

use xbrlkit_taxonomy_types::{Dimension, DimensionTaxonomy, Domain, DomainMember, Hypercube};

/// Statement-scenario taxonomy: explicit `us-gaap:StatementScenarioAxis`
/// over `us-gaap:ScenarioDomain` (Actual + Forecast members, with a child
/// member under Actual) plus a hypercube containing the axis.
#[must_use]
pub fn scenario_taxonomy() -> DimensionTaxonomy {
    let mut taxonomy = DimensionTaxonomy::new();

    let mut scenario_domain = Domain::new("us-gaap:ScenarioDomain");
    scenario_domain.add_member(DomainMember {
        qname: "us-gaap:ScenarioActualMember".to_string(),
        parent: None,
        order: 1,
        label: None,
    });
    scenario_domain.add_member(DomainMember {
        qname: "us-gaap:ScenarioActualChildMember".to_string(),
        parent: Some("us-gaap:ScenarioActualMember".to_string()),
        order: 2,
        label: None,
    });
    scenario_domain.add_member(DomainMember {
        qname: "us-gaap:ScenarioForecastMember".to_string(),
        parent: None,
        order: 3,
        label: None,
    });
    taxonomy.add_domain(scenario_domain);

    taxonomy.add_dimension(Dimension::Explicit {
        qname: "us-gaap:StatementScenarioAxis".to_string(),
        default_domain: Some("us-gaap:ScenarioDomain".to_string()),
        required: false,
    });
    taxonomy.dimension_domains.insert(
        "us-gaap:StatementScenarioAxis".to_string(),
        "us-gaap:ScenarioDomain".to_string(),
    );

    let mut hypercube = Hypercube::new("us-gaap:StatementTable");
    hypercube.add_dimension("us-gaap:StatementScenarioAxis", true);
    taxonomy.add_hypercube(hypercube);

    taxonomy
}
