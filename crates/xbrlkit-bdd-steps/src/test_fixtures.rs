//! Shared synthetic taxonomies for BDD steps and tests.
//!
//! Centralizes the inline `DimensionTaxonomy` fixtures previously duplicated
//! across step handlers so scenario setup cannot drift apart.

use xbrlkit_report_types::ExpandedName;
use xbrlkit_taxonomy_types::{Dimension, DimensionTaxonomy, Domain, DomainMember, Hypercube};

/// Well-known prefixes used by the synthetic BDD scenarios. Step text stays
/// lexical; values stored in fixtures, manual contexts, and comparisons are
/// expanded through [`expand_test_qname`] using this map.
pub const TEST_PREFIX_NAMESPACES: &[(&str, &str)] = &[
    ("us-gaap", "http://fasb.org/us-gaap/2023"),
    ("dim", "http://example.com/dim"),
    ("demo", "http://example.com/demo"),
    ("custom", "http://example.com/custom"),
    ("dei", "http://xbrl.sec.gov/dei/2024"),
];

/// Expand a lexical test `QName` to its canonical expanded-name key.
///
/// - Known prefixes map through [`TEST_PREFIX_NAMESPACES`].
/// - Unprefixed tokens become unqualified local names.
/// - Unknown prefixes remain visibly unresolved as `?prefix:local`.
#[must_use]
pub fn expand_test_qname(lexical: &str) -> String {
    let trimmed = lexical.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some((prefix, local)) = trimmed.split_once(':') {
        if let Some((_, namespace)) = TEST_PREFIX_NAMESPACES
            .iter()
            .find(|(candidate, _)| *candidate == prefix)
        {
            return ExpandedName::new(*namespace, local).key();
        }
        return format!("?{trimmed}");
    }
    ExpandedName::unqualified(trimmed).key()
}

/// Statement-scenario taxonomy: explicit `us-gaap:StatementScenarioAxis`
/// over `us-gaap:ScenarioDomain` (Actual + Forecast members, with a child
/// member under Actual) plus a hypercube containing the axis.
///
/// All stored keys are canonical expanded names built via [`ExpandedName`].
#[must_use]
pub fn scenario_taxonomy() -> DimensionTaxonomy {
    let mut taxonomy = DimensionTaxonomy::new();

    let domain_key = expand_test_qname("us-gaap:ScenarioDomain");
    let axis_key = expand_test_qname("us-gaap:StatementScenarioAxis");
    let actual_key = expand_test_qname("us-gaap:ScenarioActualMember");
    let child_key = expand_test_qname("us-gaap:ScenarioActualChildMember");
    let forecast_key = expand_test_qname("us-gaap:ScenarioForecastMember");
    let table_key = expand_test_qname("us-gaap:StatementTable");

    let mut scenario_domain = Domain::new(domain_key.clone());
    scenario_domain.add_member(DomainMember {
        qname: actual_key.clone(),
        parent: None,
        order: 1,
        label: None,
    });
    scenario_domain.add_member(DomainMember {
        qname: child_key,
        parent: Some(actual_key),
        order: 2,
        label: None,
    });
    scenario_domain.add_member(DomainMember {
        qname: forecast_key,
        parent: None,
        order: 3,
        label: None,
    });
    taxonomy.add_domain(scenario_domain);

    taxonomy.add_dimension(Dimension::Explicit {
        qname: axis_key.clone(),
        default_domain: Some(domain_key.clone()),
        required: false,
    });
    taxonomy
        .dimension_domains
        .insert(axis_key.clone(), domain_key);

    let mut hypercube = Hypercube::new(table_key);
    hypercube.add_dimension(axis_key, true);
    taxonomy.add_hypercube(hypercube);

    taxonomy
}

#[cfg(test)]
mod tests {
    use super::{TEST_PREFIX_NAMESPACES, expand_test_qname, scenario_taxonomy};

    #[test]
    fn expands_known_prefixes_through_expanded_name() {
        assert_eq!(
            expand_test_qname("us-gaap:StatementScenarioAxis"),
            "{http://fasb.org/us-gaap/2023}StatementScenarioAxis"
        );
        assert_eq!(expand_test_qname("LocalOnly"), "LocalOnly");
        assert_eq!(expand_test_qname("unknown:Axis"), "?unknown:Axis");
        assert!(
            TEST_PREFIX_NAMESPACES
                .iter()
                .any(|(prefix, _)| *prefix == "dei")
        );
    }

    #[test]
    fn scenario_taxonomy_uses_canonical_keys() {
        let taxonomy = scenario_taxonomy();
        assert!(
            taxonomy
                .dimensions
                .contains_key(&expand_test_qname("us-gaap:StatementScenarioAxis"))
        );
        let domain = taxonomy
            .domains
            .get(&expand_test_qname("us-gaap:ScenarioDomain"))
            .expect("domain");
        assert!(
            domain
                .members
                .contains_key(&expand_test_qname("us-gaap:ScenarioActualMember"))
        );
    }
}
